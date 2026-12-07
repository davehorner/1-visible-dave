//! Bounded session bus shared by the native scheduler and browser gateway.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use zenoh::Wait;

#[derive(Clone)]
pub(crate) struct Bus(Arc<Inner>);
struct Inner {
    mode: Mode,
    stop: Arc<AtomicBool>,
}
enum Mode {
    Zenoh(zenoh::Session),
    #[cfg(feature = "network-iox")]
    Ipc {
        send: mpsc::SyncSender<Vec<u8>>,
        hub: Arc<ipc::Hub>,
    },
}
pub(crate) struct Subscription {
    pub(crate) rx: mpsc::Receiver<Vec<u8>>,
    _zenoh: Option<zenoh::pubsub::Subscriber<()>>,
    #[cfg(feature = "network-iox")]
    ipc: Option<(std::sync::Weak<ipc::Hub>, usize)>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        #[cfg(feature = "network-iox")]
        if let Some((hub, id)) = &self.ipc {
            if let Some(hub) = hub.upgrade() {
                hub.listeners.lock().unwrap().remove(id);
            }
        }
    }
}
impl Bus {
    pub(crate) fn zenoh(session: zenoh::Session, stop: Arc<AtomicBool>) -> Self {
        Self(Arc::new(Inner {
            mode: Mode::Zenoh(session),
            stop,
        }))
    }
    pub(crate) fn send(&self, bytes: &[u8]) -> anyhow::Result<()> {
        anyhow::ensure!(bytes.len() <= 4096, "oversized session packet");
        match &self.0.mode {
            Mode::Zenoh(session) => {
                session
                    .put(crate::network::TOPIC, bytes)
                    .wait()
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            }
            #[cfg(feature = "network-iox")]
            Mode::Ipc { send, .. } => send
                .try_send(bytes.to_vec())
                .map_err(|e| anyhow::anyhow!("IPC session send: {e}"))?,
        }
        Ok(())
    }
    pub(crate) fn subscribe(&self, capacity: usize) -> anyhow::Result<Subscription> {
        let (tx, rx) = mpsc::sync_channel(capacity);
        match &self.0.mode {
            Mode::Zenoh(session) => {
                let sub = session
                    .declare_subscriber(crate::network::TOPIC)
                    .callback(move |s| {
                        if s.payload().len() <= 4096 {
                            let _ = tx.try_send(s.payload().to_bytes().into_owned());
                        }
                    })
                    .wait()
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                Ok(Subscription {
                    rx,
                    _zenoh: Some(sub),
                    #[cfg(feature = "network-iox")]
                    ipc: None,
                })
            }
            #[cfg(feature = "network-iox")]
            Mode::Ipc { hub, .. } => {
                let mut listeners = hub.listeners.lock().unwrap();
                anyhow::ensure!(listeners.len() < 16, "too many IPC session subscribers");
                let id = hub.next.fetch_add(1, Ordering::Relaxed);
                listeners.insert(id, tx);
                Ok(Subscription {
                    rx,
                    _zenoh: None,
                    ipc: Some((Arc::downgrade(hub), id)),
                })
            }
        }
    }
    pub(crate) fn close(&self) -> anyhow::Result<()> {
        self.0.stop.store(true, Ordering::Relaxed);
        match &self.0.mode {
            Mode::Zenoh(session) => {
                session
                    .clone()
                    .close()
                    .wait()
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            }
            #[cfg(feature = "network-iox")]
            Mode::Ipc { .. } => {}
        }
        Ok(())
    }
    #[cfg(feature = "network-iox")]
    pub(crate) fn ipc(stop: Arc<AtomicBool>) -> anyhow::Result<Self> {
        ipc::open(stop)
    }
}

#[cfg(feature = "network-iox")]
mod ipc {
    use super::*;
    use iceoryx2::prelude::*;
    use std::{
        collections::HashMap,
        sync::{atomic::AtomicUsize, Mutex},
        time::Duration,
    };
    pub(super) struct Hub {
        pub(super) listeners: Mutex<HashMap<usize, mpsc::SyncSender<Vec<u8>>>>,
        pub(super) next: AtomicUsize,
    }
    pub(super) fn open(stop: Arc<AtomicBool>) -> anyhow::Result<Bus> {
        let hub = Arc::new(Hub {
            listeners: Mutex::new(HashMap::new()),
            next: AtomicUsize::new(0),
        });
        let shared = hub.clone();
        let (send, outgoing) = mpsc::sync_channel::<Vec<u8>>(256);
        let (ready, started) = mpsc::sync_channel(1);
        let stopping = stop.clone();
        std::thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                let node = NodeBuilder::new()
                    .create::<iceoryx2::service::ipc::Service>()
                    .map_err(|e| anyhow::anyhow!("session node: {e:?}"))?;
                let service = node
                    .service_builder(&ServiceName::new("e_midi_sync_v1")?)
                    .publish_subscribe::<[u8; 4096]>()
                    .max_publishers(16)
                    .max_subscribers(16)
                    .subscriber_max_buffer_size(32)
                    .open_or_create()
                    .map_err(|e| anyhow::anyhow!("session service: {e:?}"))?;
                let publisher = service
                    .publisher_builder()
                    .create()
                    .map_err(|e| anyhow::anyhow!("session publisher: {e:?}"))?;
                let subscriber = service
                    .subscriber_builder()
                    .buffer_size(32)
                    .create()
                    .map_err(|e| anyhow::anyhow!("session subscriber: {e:?}"))?;
                let _ = ready.send(Ok(()));
                while !stopping.load(Ordering::Relaxed) {
                    for bytes in outgoing.try_iter().take(256) {
                        let mut payload = [b' '; 4096];
                        payload[..bytes.len()].copy_from_slice(&bytes);
                        publisher
                            .send_copy(payload)
                            .map_err(|e| anyhow::anyhow!("session publish: {e:?}"))?;
                    }
                    for _ in 0..256 {
                        let Some(sample) = subscriber
                            .receive()
                            .map_err(|e| anyhow::anyhow!("session receive: {e:?}"))?
                        else {
                            break;
                        };
                        let bytes = sample.payload().as_slice();
                        let end = bytes.iter().rposition(|b| *b != b' ').map_or(0, |i| i + 1);
                        for listener in shared.listeners.lock().unwrap().values() {
                            let _ = listener.try_send(bytes[..end].to_vec());
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            };
            if let Err(error) = run() {
                let _ = ready.try_send(Err(error.to_string()));
                log::error!("e_midi IPC session: {error}");
                stopping.store(true, Ordering::Relaxed);
            }
        });
        started
            .recv_timeout(Duration::from_secs(3))
            .map_err(|e| anyhow::anyhow!("IPC session startup: {e}"))?
            .map_err(anyhow::Error::msg)?;
        log::info!(
            "e_midi session transport=iceoryx2 service=e_midi_sync_v1 (no direct Zenoh session)"
        );
        Ok(Bus(Arc::new(Inner {
            mode: Mode::Ipc { send, hub },
            stop,
        })))
    }
}

#[cfg(all(test, feature = "network-iox"))]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ipc_bus_delivers_to_local_peers_and_releases_gateway_subscriptions() {
        let first = Bus::ipc(Arc::new(AtomicBool::new(false))).unwrap();
        let second = Bus::ipc(Arc::new(AtomicBool::new(false))).unwrap();
        let a = first.subscribe(4).unwrap();
        let b = second.subscribe(4).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let bytes = br#"{"type":"transport-test","text":"bounded session"}"#;
        first.send(bytes).unwrap();
        assert_eq!(a.rx.recv_timeout(Duration::from_secs(2)).unwrap(), bytes);
        assert_eq!(b.rx.recv_timeout(Duration::from_secs(2)).unwrap(), bytes);
        assert!(first.send(&[0; 4097]).is_err());
        let gateway = first.subscribe(1).unwrap();
        if let Mode::Ipc { hub, .. } = &first.0.mode {
            assert_eq!(hub.listeners.lock().unwrap().len(), 2);
            drop(gateway);
            assert_eq!(hub.listeners.lock().unwrap().len(), 1);
        } else {
            panic!("expected IPC bus");
        }
        first.close().unwrap();
        second.close().unwrap();
    }
}
