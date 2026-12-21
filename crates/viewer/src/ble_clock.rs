//! Android GATT bridge to e_midi's shared monotonic session clock.
use e_midi::ble_codec::BlePacket;
use jni::objects::{JByteArray, JObject, JValue};

unsafe fn read_packet(raw: *mut c_void) -> Option<BlePacket> {
    gpui_mobile::android::jni::with_env(|env| {
        let array = unsafe { JByteArray::from_raw(env, raw as jni::sys::jbyteArray) };
        let bytes = env.convert_byte_array(&array).map_err(|e| e.to_string())?;
        BlePacket::decode(&bytes).map_err(str::to_owned)
    })
    .ok()
}

use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
static ENABLED: AtomicBool = AtomicBool::new(false);
static PEER: Mutex<Option<e_midi::peer_transport::PeerTransport>> = Mutex::new(None);
static HOST_PEERS: std::sync::LazyLock<
    Mutex<std::collections::HashMap<String, e_midi::peer_transport::PeerTransport>>,
> = std::sync::LazyLock::new(Default::default);
unsafe fn peer_key<T: Default>(raw: *mut c_void, action: impl FnOnce(String) -> T) -> T {
    gpui_mobile::android::jni::with_env(|env| {
        let object = unsafe { JObject::from_raw(env, raw as jni::sys::jobject) };
        let key = gpui_mobile::android::jni::get_string(env, &object);
        Ok(action(key))
    })
    .unwrap_or_default()
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerOpen(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
) -> u8 {
    unsafe {
        peer_key(key, |key| {
            if key.len() > 128 {
                return 0;
            }
            let mut peers = HOST_PEERS.lock().unwrap();
            if peers.contains_key(&key) {
                return 1;
            }
            if peers.len() >= 64 {
                return 0;
            }
            match crate::music::android_player()
                .lock()
                .unwrap()
                .peer_transport()
            {
                Ok(peer) => {
                    peers.insert(key, peer);
                    1
                }
                Err(error) => {
                    log::warn!("Could not open BLE host peer: {error}");
                    0
                }
            }
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerClose(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
) {
    unsafe {
        peer_key(key, |key| {
            HOST_PEERS.lock().unwrap().remove(&key);
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerNow(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
) -> f64 {
    unsafe {
        peer_key(key, |key| {
            HOST_PEERS
                .lock()
                .unwrap()
                .get(&key)
                .map_or(f64::NAN, |peer| peer.clock_now())
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerHeartbeat(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
) {
    unsafe {
        peer_key(key, |key| {
            if let Some(peer) = HOST_PEERS.lock().unwrap().get(&key) {
                let _ = peer.clock_heartbeat();
            }
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerWrite(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
    text: *mut c_void,
) -> u8 {
    let Some(packet) = (unsafe { read_packet(text) }) else {
        return 0;
    };
    unsafe {
        peer_key(key, |key| {
            HOST_PEERS
                .lock()
                .unwrap()
                .get(&key)
                .is_some_and(|peer| peer.send_ble(packet).is_ok()) as u8
        })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePeerPoll(
    _: *mut c_void,
    _: *mut c_void,
    key: *mut c_void,
) {
    let key = unsafe { peer_key(key, |key| key) };
    let packet = HOST_PEERS
        .lock()
        .unwrap()
        .get(&key)
        .and_then(|peer| peer.try_receive_ble().ok());
    if let Some(packet) = packet {
        let Ok(bytes) = packet.encode() else {
            return;
        };
        let _ = gpui_mobile::android::jni::with_env(|env| {
            let class = gpui_mobile::android::jni::find_app_class(
                env,
                "org.visibledave.brain.MainActivity",
            )?;
            let activity = gpui_mobile::android::jni::activity(env)?;
            let key = env.new_string(key).map_err(|e| e.to_string())?;
            let data = env
                .byte_array_from_slice(&bytes)
                .map_err(|e| e.to_string())?;
            env.call_static_method(
                &class,
                jni::jni_str!("deliverBlePeerPacket"),
                jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;[BZ)V"),
                &[
                    JValue::Object(&activity),
                    JValue::Object(&key),
                    JValue::Object(&data),
                    JValue::Bool(matches!(
                        packet,
                        BlePacket::Application {
                            snapshot: Some(_),
                            ..
                        }
                    )),
                ],
            )
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
            Ok(())
        });
    }
}
static FOLLOWER: Mutex<Option<e_midi::follower_transport::FollowerTransport>> = Mutex::new(None);
static DEVICES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
// Debug intent requests can arrive before the native viewer exists. Start
// discovery on the UI tick so the regular Join and Disconnect paths own it.
static NAMED_JOIN: Mutex<Option<(String, Option<std::time::Instant>)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_bleJoinNamed(
    _: *mut c_void,
    _: *mut c_void,
    name: *mut c_void,
) {
    unsafe {
        peer_key(name, |name| {
            if !name.is_empty() {
                *NAMED_JOIN.lock().unwrap() = Some((name, None));
            }
        });
    }
}

pub fn poll_named_join() -> Result<bool, String> {
    let Some((name, started)) = NAMED_JOIN.lock().unwrap().take() else {
        return Ok(false);
    };
    let Some(started) = started else {
        join()?;
        let mut pending = NAMED_JOIN.lock().unwrap();
        pending.get_or_insert((name, Some(std::time::Instant::now())));
        return Ok(false);
    };
    if !enabled() {
        return Err(status());
    }
    let elapsed = started.elapsed();
    if elapsed.as_millis() >= 900 {
        let found = devices();
        let mut matches = found.iter().filter(|(_, n)| n.eq_ignore_ascii_case(&name));
        if let Some((address, _)) = matches.next() {
            if matches.next().is_some() {
                stop()?;
                return Err(format!("Multiple BLE hosts named {name}"));
            }
            select(address)?;
            log::info!("BLE named join selected {name}");
            return Ok(true);
        }
    }
    if elapsed.as_secs() >= 15 {
        stop()?;
        return Err(format!("BLE host {name} not found"));
    }
    NAMED_JOIN
        .lock()
        .unwrap()
        .get_or_insert((name, Some(started)));
    Ok(false)
}

pub fn devices() -> Vec<(String, String)> {
    DEVICES.lock().unwrap().clone()
}
pub fn join() -> Result<(), String> {
    NAMED_JOIN.lock().unwrap().take();
    DEVICES.lock().unwrap().clear();
    gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        env.call_static_method(
            &class,
            jni::jni_str!("bleJoin"),
            jni::jni_sig!("(Landroid/app/Activity;)V"),
            &[JValue::Object(&activity)],
        )
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    })?;
    ENABLED.store(true, Ordering::Relaxed);
    Ok(())
}
pub fn select(address: &str) -> Result<(), String> {
    NAMED_JOIN.lock().unwrap().take();
    DEVICES.lock().unwrap().clear();
    gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        let address = env.new_string(address).map_err(|e| e.to_string())?;
        env.call_static_method(
            &class,
            jni::jni_str!("bleChoose"),
            jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),
            &[JValue::Object(&activity), JValue::Object(&address)],
        )
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_bleFound(
    _: *mut c_void,
    _: *mut c_void,
    address: *mut c_void,
    name: *mut c_void,
) {
    let _ = gpui_mobile::android::jni::with_env(|env| {
        let address = unsafe { JObject::from_raw(env, address as jni::sys::jobject) };
        let name = unsafe { JObject::from_raw(env, name as jni::sys::jobject) };
        let address = gpui_mobile::android::jni::get_string(env, &address);
        let name = gpui_mobile::android::jni::get_string(env, &name);
        let mut devices = DEVICES.lock().unwrap();
        if devices.len() < 64 && !devices.iter().any(|(id, _)| id == &address) {
            devices.push((address, name));
        }
        Ok(())
    });
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleClientConnected(
    _: *mut c_void,
    _: *mut c_void,
) {
    *PEER.lock().unwrap() = None;
    *FOLLOWER.lock().unwrap() = Some(
        crate::music::android_player()
            .lock()
            .unwrap()
            .join_ble_transport(),
    );
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleClientDisconnected(
    _: *mut c_void,
    _: *mut c_void,
) {
    *FOLLOWER.lock().unwrap() = None;
}
static STATUS: Mutex<String> = Mutex::new(String::new());
pub fn bound_peers() -> usize {
    HOST_PEERS.lock().unwrap().len()
}
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
pub fn status() -> String {
    STATUS.lock().unwrap().clone()
}
pub fn host() -> Result<(), String> {
    set_enabled(true)
}
pub fn stop() -> Result<(), String> {
    set_enabled(false)
}
fn set_enabled(enabled: bool) -> Result<(), String> {
    NAMED_JOIN.lock().unwrap().take();
    if enabled {
        let mut player = crate::music::android_player().lock().unwrap();
        crate::music::ensure_ble_host(&mut player);
        player.peer_host().map_err(|e| e.to_string())?;
    }
    gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        env.call_static_method(
            &class,
            jni::jni_str!("bleClock"),
            jni::jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&activity), JValue::Bool(enabled)],
        )
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    })?;
    ENABLED.store(enabled, Ordering::Relaxed);
    Ok(())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleConnected(
    _: *mut c_void,
    _: *mut c_void,
) {
    let peer = crate::music::android_player()
        .lock()
        .unwrap()
        .peer_transport();
    match peer {
        Ok(peer) => *PEER.lock().unwrap() = Some(peer),
        Err(error) => *STATUS.lock().unwrap() = format!("BLE: {error}"),
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleDisconnected(
    _: *mut c_void,
    _: *mut c_void,
) {
    *PEER.lock().unwrap() = None;
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleClockNow(
    _: *mut c_void,
    _: *mut c_void,
) -> f64 {
    FOLLOWER
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.clock_now())
        .unwrap_or_else(|| {
            PEER.lock()
                .unwrap()
                .as_ref()
                .map_or(f64::NAN, |p| p.clock_now())
        })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_bleClockHeartbeat(
    _: *mut c_void,
    _: *mut c_void,
) {
    if let Some(peer) = PEER.lock().unwrap().as_ref() {
        let _ = peer.clock_heartbeat();
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_bleWriteSession(
    _: *mut c_void,
    _: *mut c_void,
    text: *mut c_void,
) -> u8 {
    let Some(packet) = (unsafe { read_packet(text) }) else {
        return 0;
    };
    match packet {
        BlePacket::Pong { .. } => 1,
        packet => deliver_session(packet),
    }
}

fn deliver_session(packet: BlePacket) -> u8 {
    if let Some(follower) = FOLLOWER.lock().unwrap().as_ref() {
        follower.send_ble(packet).is_ok() as u8
    } else {
        PEER.lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.send_ble(packet).is_ok()) as u8
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_blePong(
    _: *mut c_void,
    _: *mut c_void,
    identity: *mut c_void,
    t0: f64,
    t1: f64,
    t2: f64,
) -> u8 {
    let Some(BlePacket::Ping { node, host, .. }) = (unsafe { read_packet(identity) }) else {
        return 0;
    };
    deliver_session(BlePacket::Pong {
        node,
        host,
        t0,
        t1,
        t2,
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_org_visibledave_brain_MainActivity_bleStatus(
    _: *mut c_void,
    _: *mut c_void,
    text: *mut c_void,
) {
    let _ = gpui_mobile::android::jni::with_env(|env| {
        let object = unsafe { JObject::from_raw(env, text as jni::sys::jobject) };
        let text = gpui_mobile::android::jni::get_string(env, &object);
        if text.starts_with("BLE: ") {
            ENABLED.store(false, Ordering::Relaxed);
        }
        *STATUS.lock().unwrap() = text;
        Ok(())
    });
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_blePollSession(
    _: *mut c_void,
    _: *mut c_void,
) {
    let packet = FOLLOWER
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|p| p.try_receive_ble().ok())
        .or_else(|| {
            PEER.lock()
                .unwrap()
                .as_ref()
                .and_then(|p| p.try_receive_ble().ok())
        });
    if let Some(packet) = packet {
        let Ok(bytes) = packet.encode() else {
            return;
        };
        let _ = gpui_mobile::android::jni::with_env(|env| {
            let class = gpui_mobile::android::jni::find_app_class(
                env,
                "org.visibledave.brain.MainActivity",
            )?;
            let activity = gpui_mobile::android::jni::activity(env)?;
            let data = env
                .byte_array_from_slice(&bytes)
                .map_err(|e| e.to_string())?;
            let mut compact = Vec::new();
            if let BlePacket::Ready {
                group,
                rtt,
                delivery_ms,
                offset,
                application_ready,
                ..
            } = packet
            {
                compact.push(group | if application_ready.is_some() { 128 } else { 0 });
                compact.extend(((100. * rtt).round() as u16).to_le_bytes());
                compact.extend(
                    delivery_ms
                        .map_or(u16::MAX, |ms| (10. * ms).round() as u16)
                        .to_le_bytes(),
                );
                compact.extend((offset as f32).to_le_bytes());
                compact.extend(application_ready.unwrap_or_default().to_le_bytes());
            }
            let report = env
                .byte_array_from_slice(&compact)
                .map_err(|e| e.to_string())?;
            env.call_static_method(
                &class,
                jni::jni_str!("deliverBlePacket"),
                jni::jni_sig!("(Landroid/app/Activity;[B[B)V"),
                &[
                    JValue::Object(&activity),
                    JValue::Object(&data),
                    JValue::Object(&report),
                ],
            )
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
            Ok(())
        });
    }
}
