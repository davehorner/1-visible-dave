//! Desktop BLE transport. Audio scheduling remains owned by e_midi.
use ble_peripheral_rust::{
    Peripheral, PeripheralImpl,
    gatt::{
        characteristic::Characteristic,
        peripheral_event::{PeripheralEvent as E, RequestResponse, WriteRequestResponse},
        properties::{AttributePermission as A, CharacteristicProperty as P},
        service::Service,
    },
};
use futures_util::StreamExt;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
const SERVICE: Uuid = Uuid::from_u128(0x770e320065ba44cc9e24816dba9222c0);
const RX: Uuid = Uuid::from_u128(0x770e320165ba44cc9e24816dba9222c0);
const READY: Uuid = Uuid::from_u128(0x770e320365ba44cc9e24816dba9222c0);
const TX: Uuid = Uuid::from_u128(0x770e320265ba44cc9e24816dba9222c0);
static BOUND_PEERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn bound_peers() -> usize {
    BOUND_PEERS.load(Ordering::Relaxed)
}
static STATUS: Mutex<String> = Mutex::new(String::new());
static DEVICES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static SELECTED: Mutex<Option<String>> = Mutex::new(None);
static STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

struct HostPeripheral {
    peripheral: Peripheral,
    events: tokio::sync::mpsc::Receiver<E>,
    service_registered: bool,
}

// The macOS backend starts only one manager per process. Its command handle
// and matching event receiver must survive disconnects and failed host starts.
#[cfg(target_os = "macos")]
static MAC_HOST: tokio::sync::Mutex<Option<HostPeripheral>> = tokio::sync::Mutex::const_new(None);

pub fn status() -> String {
    STATUS.lock().unwrap().clone()
}
pub fn enabled() -> bool {
    STOP.lock()
        .unwrap()
        .as_ref()
        .is_some_and(|stop| !stop.load(Ordering::Relaxed))
}
pub fn devices() -> Vec<(String, String)> {
    DEVICES.lock().unwrap().clone()
}
pub fn select(id: String) {
    *SELECTED.lock().unwrap() = Some(id);
}
pub fn stop() {
    if let Some(stop) = STOP.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
    DEVICES.lock().unwrap().clear();
    *SELECTED.lock().unwrap() = None;
    STATUS.lock().unwrap().clear();
    BOUND_PEERS.store(0, Ordering::Relaxed);
}
fn launch(initial: &str, work: impl FnOnce(Arc<AtomicBool>) -> Result<(), String> + Send + 'static) {
    stop();
    *STATUS.lock().unwrap() = initial.into();
    let stop = Arc::new(AtomicBool::new(false));
    *STOP.lock().unwrap() = Some(stop.clone());
    std::thread::spawn(move || {
        let result = work(stop.clone());
        if let Err(error) = &result { log::warn!("BLE transport stopped: {error}"); }
        stop.store(true, Ordering::Relaxed);
        let current = STOP.lock().unwrap();
        if current
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &stop))
        {
            *STATUS.lock().unwrap() = result
                .err()
                .map_or_else(|| "BLE stopped".into(), |e| format!("BLE: {e}"));
        }
    });
}
fn channel_frame(kind: u8, channel: u32) -> Vec<u8> {
    let mut frame = vec![kind];
    frame.extend(channel.to_le_bytes());
    frame
}
fn channel(frame: &[u8]) -> Option<u32> {
    (frame.len() >= 5).then(|| u32::from_le_bytes(frame[1..5].try_into().unwrap()))
}
// MaxNotificationSize already excludes ATT overhead. Reserve our kind and channel.
#[cfg(any(target_os="windows",test))]
fn notification_payload(limit: u16) -> usize {
    usize::from(limit.clamp(20, 512)) - 5
}

fn frames(channel: u32, text: &str, payload:usize) -> Vec<Vec<u8>> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(b'\n');
    bytes
        .chunks(payload)
        .map(|c| {
            let mut v = channel_frame(4, channel);
            v.extend(c);
            v
        })
        .collect()
}
fn receive(buffer: &mut Vec<u8>, frame: &[u8]) -> Result<Vec<String>, String> {
    if frame.len() < 5 || frame.first() != Some(&4) {
        return Err("Invalid BLE session frame".into());
    }
    buffer.extend_from_slice(&frame[5..]);
    if buffer.len() > 4097 {
        return Err("BLE packet exceeds limit".into());
    }
    let mut messages = vec![];
    while let Some(n) = buffer.iter().position(|b| *b == b'\n') {
        let line: Vec<_> = buffer.drain(..=n).collect();
        messages.push(String::from_utf8(line[..n].to_vec()).map_err(|e| e.to_string())?);
    }
    Ok(messages)
}
// WinRT shares CCCD state across handles. Bluest starts an asynchronous
// unsubscribe on stream drop, so a replacement must wait for its completion.
#[cfg(target_os = "windows")]
static SUBSCRIPTION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn scan(transport: e_midi::follower_transport::FollowerTransport) {
    launch("Scanning for BLE music hosts…", move |stop| {
        tokio::runtime::Runtime::new().map_err(|e|e.to_string())?.block_on(async move{
        let adapter=bluest::Adapter::default().await.map_err(|e|e.to_string())?;
        adapter.wait_available().await.map_err(|e|e.to_string())?;
        let mut found:Vec<(String,bluest::Device)>=Vec::new();let mut scan=adapter.scan(&[SERVICE]).await.map_err(|e|e.to_string())?;
        let device=loop{
            if stop.load(Ordering::Relaxed){return Ok(());}
            let selected={
                let mut selected=SELECTED.lock().unwrap();
                if stop.load(Ordering::Relaxed){return Ok(());}
                selected.take()
            };
            if let Some(id)=selected{if let Some((_,device))=found.iter().find(|(key,_)|key==&id){break device.clone();}}
            tokio::select!{
                event=scan.next()=>{let Some(event)=event else{return Err("BLE scan ended".into());};
                    let id=format!("{:?}",event.device.id());
                    if !found.iter().any(|(key,_)|key==&id){let mut devices=DEVICES.lock().unwrap();if stop.load(Ordering::Relaxed){return Ok(());}devices.push((id.clone(),event.device.name().unwrap_or_else(|_|"BLE music host".into())));found.push((id,event.device));}
                }
                _=tokio::time::sleep(std::time::Duration::from_millis(50))=>{}
            }
        };
        drop(scan);
        {
            let mut devices=DEVICES.lock().unwrap();
            if stop.load(Ordering::Relaxed){return Ok(());}
            devices.clear();
            *STATUS.lock().unwrap()="Connecting BLE clock…".into();
        }
        #[cfg(target_os="windows")]
        let _subscription = tokio::time::timeout(std::time::Duration::from_secs(8), SUBSCRIPTION.lock())
            .await.map_err(|_| "Previous BLE connection is still in use. Close any joined browser clients and retry.".to_owned())?;
        if stop.load(Ordering::Relaxed) { return Ok(()); }
        adapter.connect_device(&device).await.map_err(|e|format!("Connecting: {e}"))?;
        let service=device.discover_services_with_uuid(SERVICE).await.map_err(|e|e.to_string())?.into_iter().next().ok_or("Music service missing")?;
        let chars=service.discover_characteristics().await.map_err(|e|e.to_string())?;
        let rx=chars.iter().find(|c|c.uuid()==RX).ok_or("BLE receive characteristic missing")?;
        let tx=chars.iter().find(|c|c.uuid()==TX).ok_or("BLE notification characteristic missing")?;
        if stop.load(Ordering::Relaxed) { return Ok(()); }
        let mut notifications=tx.notify().await.map_err(|e|format!("Subscribing to clock: {e}"))?;
        let channel_id=(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u32 ^ std::process::id()).max(1);
        // Bluest's notification queue is small. Drain it even while the
        // session is waiting for a write response or forwarding a bridge write.
        let (incoming, inbox) = tokio::sync::mpsc::channel(256);
        let read_notifications = async {
            let incoming = incoming;
            loop {
                let notification = tokio::select! {
                    _ = incoming.closed() => break,
                    notification = notifications.next() => notification,
                };
                let Some(notification) = notification else { break; };
                if incoming.send(notification).await.is_err() {
                    break;
                }
            }
        };
        let run_session = async {
        let mut inbox = inbox;
        let mut buffer = Vec::new();
        if stop.load(Ordering::Relaxed) { return Ok(()); }
        rx.write(&channel_frame(7,channel_id)).await.map_err(|e|format!("Opening clock channel: {e}"))?;
        let bridge=if cfg!(target_os="windows") {
            match e_midi::ble_bridge::BleBridge::start(device.name().unwrap_or_else(|_|"Desktop BLE link".into()),channel_id,&["https://dave.thehorners.com","https://davehorner.github.io"]){Ok(bridge)=>Some(bridge),Err(error)=>{log::warn!("BLE loopback bridge unavailable: {error}");None}}
        }else{None};
        let mut native_active=true;
        let mut identity:Option<(String,String)>=None;let mut sequence=0u16;let mut probes=std::collections::HashMap::new();
        {
            let mut status=STATUS.lock().unwrap();
            if stop.load(Ordering::Relaxed){return Ok(());}
            *status="Connected over BLE".into();
        }
        while !stop.load(Ordering::Relaxed)||bridge.as_ref().is_some_and(|bridge|bridge.clients()>0){
            if native_active&&stop.load(Ordering::Relaxed){let _=rx.write(&channel_frame(8,channel_id)).await;native_active=false;}
            tokio::select!{
                frame=inbox.recv()=>{let frame=frame.ok_or("BLE disconnected")?.map_err(|e|e.to_string())?;
                    if let Some(bridge)=&bridge{bridge.notification(&frame);}
                    if native_active&&channel(&frame)==Some(channel_id){
                    if frame.len()==19&&frame[0]==6{
                        let seq=u16::from_le_bytes(frame[5..7].try_into().unwrap());
                        if let (Some(t0),Some((node,host)))=(probes.remove(&seq),identity.as_ref()){
                            let t1=f64::from_le_bytes(frame[7..15].try_into().unwrap());let t2=t1+u32::from_le_bytes(frame[15..19].try_into().unwrap()) as f64/1000.;
                            transport.send(&serde_json::json!({"type":"pong","node":node,"host":host,"t0":t0,"t1":t1,"t2":t2}).to_string()).map_err(|e|e.to_string())?;
                        }
                    } else {
                        for text in receive(&mut buffer, &frame)? {
                            match serde_json::from_str::<serde_json::Value>(&text) {
                                Ok(packet) if packet["type"] != "pong" => {
                                    if let Err(error) = transport.send(&text) {
                                        if error.downcast_ref::<serde_json::Error>().is_none() {
                                            return Err(error.to_string());
                                        }
                                        log::warn!("Discarding malformed BLE message: {error}");
                                    }
                                }
                                Ok(_) => {}
                                // The newline has already been consumed, so the next
                                // message can be decoded without dropping the connection.
                                Err(error) => log::warn!("Discarding malformed BLE message: {error}"),
                            }
                        }
                    }}
                }
                _=tokio::time::sleep(std::time::Duration::from_millis(2))=>{}
            }
            if let Some(bridge)=&bridge{if let Some(write)=bridge.try_write(){let result=rx.write(&write.bytes).await.map_err(|e|e.to_string());write.complete(result);}}
            if native_active {if let Ok(text)=transport.try_receive(){
                let packet:serde_json::Value=serde_json::from_str(&text).map_err(|e|e.to_string())?;
                if packet["type"]=="ping"{
                    if identity.is_some(){sequence=sequence.wrapping_add(1);if probes.len()>=16{probes.clear();}probes.insert(sequence,transport.clock_now());let mut frame=channel_frame(5,channel_id);frame.extend(sequence.to_le_bytes());rx.write(&frame).await.map_err(|e|e.to_string())?;continue;}
                    identity=Some((packet["node"].as_str().ok_or("Missing BLE node")?.into(),packet["host"].as_str().ok_or("Missing BLE host")?.into()));
                }
                // Use the negotiated GATT payload for timing reports. Serial
                // 15-byte writes can otherwise delay controls for many intervals.
                let payload=rx.max_write_len_async().await.unwrap_or(20).clamp(20,512)-5;
                for frame in frames(channel_id,&text,payload){rx.write(&frame).await.map_err(|e|e.to_string())?;}
            }}
        }
        Ok(())
        };
        let result = tokio::select! {
            result = run_session => result,
            _ = read_notifications => Err("BLE disconnected".into()),
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), rx.write(&channel_frame(8, channel_id))).await;
        drop(notifications);
        #[cfg(target_os="windows")]
        {
            // Read the descriptor after the queued disable, before releasing the guard.
            let disabled = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while tx.is_notifying().await.unwrap_or(false) {
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                }
            }).await;
            if disabled.is_err() { log::warn!("BLE unsubscribe did not settle before the deadline"); }
        }
        let _ = adapter.disconnect_device(&device).await;
        result
    })
    });
}
struct HostPeer {
    owner: String,
    transport: e_midi::peer_transport::PeerTransport,
    input: Vec<u8>,
    output: std::collections::VecDeque<Vec<u8>>,
    clocks: std::collections::VecDeque<(u16, f64)>,
    seen: std::time::Instant,
    bound: bool,
    payload: usize,
}
impl HostPeer {
    fn new(owner: String, host: &e_midi::peer_transport::PeerHost) -> Self {
        Self {
            owner,
            transport: host.connect_with_local_clock_replies(),
            input: vec![],
            output: Default::default(),
            clocks: Default::default(),
            seen: std::time::Instant::now(),
            bound: false,
            payload: 15,
        }
    }
}
pub fn host(host: e_midi::peer_transport::PeerHost) {
    launch("Starting BLE host…", move |stop| {
        tokio::runtime::Runtime::new().map_err(|e|e.to_string())?.block_on(async move {
        use std::collections::{HashMap,VecDeque};
        #[cfg(target_os = "macos")]
        let mut cached = MAC_HOST.lock().await;
        #[cfg(target_os = "macos")]
        let slot = &mut *cached;
        #[cfg(not(target_os = "macos"))]
        let slot = &mut None;
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if slot.is_none() {
            let (tx, events) = tokio::sync::mpsc::channel(256);
            let peripheral = Peripheral::new(tx).await.map_err(|e| e.to_string())?;
            *slot = Some(HostPeripheral { peripheral, events, service_registered: false });
        }
        let HostPeripheral { peripheral, events, service_registered } = slot.as_mut().unwrap();
        #[cfg(target_os = "macos")]
        while let Ok(event) = events.try_recv() {
            if matches!(event, E::StateUpdate { is_powered: false }) {
                *service_registered = false;
            }
        }
        if !peripheral.is_powered().await.map_err(|e| e.to_string())? {
            *service_registered = false;
            #[cfg(not(target_os = "macos"))]
            return Err("Turn Bluetooth on before hosting".into());
            #[cfg(target_os = "macos")]
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    match events.recv().await {
                        Some(E::StateUpdate { is_powered: true }) => return Ok(()),
                        Some(_) => {}
                        None => return Err("BLE host stopped"),
                    }
                }
            }).await.map_err(|_| "Turn Bluetooth on before hosting")??;
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !*service_registered {
            peripheral.add_service(&Service{uuid:SERVICE,primary:true,characteristics:vec![
                Characteristic{uuid:READY,properties:vec![P::Write],permissions:vec![A::Writeable],..Default::default()},
                Characteristic{uuid:RX,properties:vec![P::Write],permissions:vec![A::Writeable],..Default::default()},
                Characteristic{uuid:TX,properties:vec![P::Notify],..Default::default()},
            ]}).await.map_err(|e| e.to_string())?;
            *service_registered = true;
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let result = async {
        peripheral.start_advertising("Visible Dave",&[SERVICE]).await.map_err(|e| e.to_string())?;
        let mut peers:HashMap<u32,HostPeer>=HashMap::new();
        let mut order=VecDeque::new();
        let mut shown=usize::MAX;
        #[cfg(target_os="windows")]
        let mut sending=std::collections::HashSet::new();
        #[cfg(target_os="windows")]
        let mut notifications=futures_util::stream::FuturesUnordered::new();
        // Leave time for centrals with small notification queues to drain each burst.
        #[cfg(target_os = "macos")]
        let mut next_notification = std::time::Instant::now();
        while !stop.load(Ordering::Relaxed) {
            tokio::select! {
                event=events.recv()=>match event.ok_or("BLE host stopped")? {
                    E::CharacteristicSubscriptionUpdate{request,subscribed:false} if request.characteristic==TX=>{
                        peers.retain(|_,peer|peer.owner!=request.client);
                    }
                    E::WriteRequest{request,value,offset,responder}=>{
                        let compact = request.characteristic == READY && value.len() == 18 && value[0] == 9;
                        let mut valid = offset == 0 && (compact ||
                            (request.characteristic == RX && value.len() <= 512 && value.first() != Some(&9)));
                        if let Some(id)=channel(&value).filter(|_|valid) {
                            if value[0]==7&&value.len()==5 {
                                if !peers.contains_key(&id)&&peers.len()<64 {
                                    peers.insert(id,HostPeer::new(request.client.clone(),&host));order.push_back(id);
                                }
                            }
                            valid=peers.get(&id).is_some_and(|peer|peer.owner==request.client);
                            if valid {
                                if value[0]==8&&value.len()==5 {peers.remove(&id);}
                                else if let Some(peer)=peers.get_mut(&id) {
                                    peer.seen=std::time::Instant::now();
                                    match value[0] {
                                        7 if value.len()==5=>{},
                                        9 if compact && peer.bound => {
                                            let flags = value[5];
                                            let rtt = u16::from_le_bytes(value[6..8].try_into().unwrap());
                                            log::debug!("BLE channel {id} ready RTT {} ms",f64::from(rtt)/100.);
                                            let delivery = u16::from_le_bytes(value[8..10].try_into().unwrap());
                                            let offset = f32::from_le_bytes(value[10..14].try_into().unwrap());
                                            let token = u32::from_le_bytes(value[14..18].try_into().unwrap());
                                            valid = offset.is_finite() && peer.transport.report_ready(
                                                f64::from(rtt)/100., f64::from(offset), flags & 0x7f,
                                                (delivery != u16::MAX).then_some(f64::from(delivery)/10.),
                                                (flags & 0x80 != 0).then_some(token),
                                            ).is_ok();
                                        }
                                        5 if value.len()==7=>{
                                            if peer.clocks.len()<4 {
                                                peer.clocks.push_back((u16::from_le_bytes(value[5..7].try_into().unwrap()),peer.transport.clock_now()));
                                                let _=peer.transport.clock_heartbeat();
                                            }else{valid=false;}
                                        }
                                        4=>match receive(&mut peer.input,&value) {
                                            Ok(messages)=>for text in messages {
                                                match peer.transport.send(&text) {
                                                    Ok(())=>peer.bound=true,
                                                    Err(error)=>{valid=false;log::warn!("Rejected BLE channel packet: {error}");}
                                                }
                                            },
                                            Err(_)=>{peer.input.clear();valid=false;}
                                        },
                                        _=>valid=false,
                                    }
                                }
                            }
                        }else{valid=false;}
                        let _=responder.send(WriteRequestResponse{response:if valid{RequestResponse::Success}else{RequestResponse::RequestNotSupported}});
                    }
                    E::StateUpdate{is_powered:false}=>{
                        *service_registered = false;
                        return Err("Bluetooth was turned off".into());
                    }
                    _=>{},
                },
                _=tokio::time::sleep(std::time::Duration::from_millis(2))=>{},
            }
            // Keep servicing writes while Windows completes a notification. Limit
            // each subscriber to one outstanding fragment to preserve ordering.
            #[cfg(target_os="windows")]
            {
                use futures_util::{FutureExt, StreamExt};
                while let Some(Some((id,result)))=notifications.next().now_or_never() {
                    sending.remove(&id);
                    match result {
                        Ok(limit) => if let Some(peer)=peers.get_mut(&id) {
                            let payload=notification_payload(limit);
                            if peer.payload!=payload {
                                log::info!("BLE channel {id} payload {payload} bytes");
                                peer.payload=payload;
                            }
                        },
                        Err(error) => {
                            log::warn!("BLE notification failed on channel {id}: {error}");
                            peers.remove(&id);
                        }
                    }
                }
            }
            peers.retain(|_,peer|peer.seen.elapsed()<std::time::Duration::from_secs(10));
            order.retain(|id|peers.contains_key(id));
            BOUND_PEERS.store(peers.values().filter(|peer|peer.bound).count(),Ordering::Relaxed);
            if shown!=peers.len(){shown=peers.len();*STATUS.lock().unwrap()=format!("Hosting BLE clock · {shown} connected client(s)");}
            // Poll and transmit in round-robin order. One slow client cannot
            // monopolize the host, and every frame carries its logical channel.
            for _ in 0..order.len().min(4) {
                #[cfg(target_os = "macos")]
                if std::time::Instant::now() < next_notification {
                    break;
                }
                let Some(id)=order.pop_front() else{break;};order.push_back(id);
                #[cfg(target_os="windows")]
                if sending.contains(&id){continue;}
                let Some(peer)=peers.get_mut(&id) else{continue;};
                if peer.output.is_empty() {
                    if let Ok(text)=peer.transport.try_receive() {
                        let packet:serde_json::Value=serde_json::from_str(&text).map_err(|e|e.to_string())?;
                        let kind=packet["type"].as_str().unwrap_or("");
                        let skip=kind=="announce"&&peer.bound;
                        if !skip {
                            log::debug!("BLE sending {kind} ({} bytes)",text.len());
                            peer.output.extend(frames(id,&text,peer.payload));
                        }
                    }
                }
                let clock_reply = peer.clocks.front().copied();
                let frame = if let Some((seq, t1)) = clock_reply {
                    let mut frame = channel_frame(6, id);
                    frame.extend(seq.to_le_bytes());
                    frame.extend(t1.to_le_bytes());
                    let delay = ((peer.transport.clock_now() - t1) * 1000.)
                        .clamp(0., u32::MAX as f64) as u32;
                    frame.extend(delay.to_le_bytes());
                    Some(frame)
                } else {
                    peer.output.front().cloned()
                };
                if let Some(frame) = frame {
                    #[cfg(target_os = "macos")]
                    {
                        let queued = peripheral.try_update_characteristic(TX, frame).await
                            .map_err(|e| e.to_string())?;
                        next_notification = std::time::Instant::now()
                            + std::time::Duration::from_millis(10);
                        if !queued {
                            // Keep the fragment at the head of the queue. The event loop
                            // must stay responsive to incoming GATT writes while we retry.
                            log::debug!("CoreBluetooth notification queue full; retrying");
                            break;
                        }
                    }
                    #[cfg(target_os="windows")]
                    {
                        let owner=peer.owner.clone();
                        let server=&*peripheral;
                        sending.insert(id);
                        notifications.push(async move {
                            let result=tokio::time::timeout(
                                std::time::Duration::from_secs(2),
                                server.notify_client(TX,&owner,frame),
                            ).await.map_err(|_|"notification timeout".to_owned())
                                .and_then(|r|r.map_err(|e|e.to_string()));
                            (id,result)
                        });
                    }
                    #[cfg(not(any(target_os = "macos",target_os="windows")))]
                    if let Err(error) = tokio::time::timeout(
                        std::time::Duration::from_secs(2),
                        peripheral.update_characteristic(TX, frame),
                    ).await.map_err(|_| "notification timeout".to_owned())
                        .and_then(|result|result.map_err(|e|e.to_string())) {
                        // A subscriber can vanish while a notification is in flight.
                        // Retire its incomplete stream, keeping the advertiser alive.
                        log::warn!("BLE notification failed on channel {id}: {error}");
                        peers.remove(&id);
                        break;
                    }
                    if clock_reply.is_some() {
                        peer.clocks.pop_front();
                    } else {
                        peer.output.pop_front();
                    }
                }
            }
        }
        Ok(())
        }.await;
        if peripheral.is_powered().await.unwrap_or(false) {
            let _ = peripheral.stop_advertising().await;
        }
        result
    })
    });
}

#[cfg(test)]
mod ble_frame_tests {
    #[test]
    fn negotiated_frames_preserve_channel_and_line() {
        let message = "v".repeat(316);
        for (limit, count) in [(20, 22), (185, 2), (512, 1)] {
            let frames = super::frames(7, &message, super::notification_payload(limit));
            assert_eq!(frames.len(), count);
            assert!(frames.iter().all(|f| super::channel(f)==Some(7) && f.len()<=limit as usize));
            let data: Vec<_> = frames.iter().flat_map(|f| f[5..].iter().copied()).collect();
            assert_eq!(data, format!("{message}\n").into_bytes());
        }
    }
}
