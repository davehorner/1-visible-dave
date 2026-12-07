//! Isolated experiment: the released e_midi IPC type through the upstream tunnel.
//! host/join isolate probe traffic; explicit control modes operate the real player.
use anyhow::{Context, Result};
use e_midi_shared::ipc::{Event, IpcPayload};
use iceoryx2::prelude::*;
use iceoryx2_integrations_zenoh_link_carrier::ZenohCarrier;
use iceoryx2_link::Link;
use iceoryx2_link_tunnel::Tunnel;
use std::time::{Duration, Instant};

const SERVICE: &str = "emidi_tunnel_probe_v010";

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../../vendor/iceoryx2-pal-posix/tests/android_shared_memory_tests.rs"]
mod shm_tests;

fn main() -> Result<()> {
    iceoryx2_log::set_log_level_from_env_or(iceoryx2_log::LogLevel::Warn);
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "android")]
    if args.get(1).is_some_and(|s| s.starts_with("shm-")) {
        return shm_tests::android::run(&args).map_err(|e| anyhow::anyhow!("{e}"));
    }
    let role = args
        .get(1)
        .context("usage: emidi-tunnel-probe host|join|control|local-control [tcp/host:port] [seconds]")?;
    anyhow::ensure!(
        role == "host" || role == "join" || role == "control" || role == "local-control",
        "unknown role"
    );
    let controlling = role == "control" || role == "local-control";
    let service_name = if controlling {
        "e_midi_events_v010"
    } else {
        SERVICE
    };
    let endpoint = args
        .get(2)
        .map(String::as_str)
        .unwrap_or("tcp/0.0.0.0:7457");
    let seconds: u64 = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(30);
    let mut config = zenoh::Config::default();
    for (key, value) in [
        ("mode", "\"peer\"".to_owned()),
        ("scouting/multicast/enabled", "false".to_owned()),
        (
            "listen/endpoints",
            if role == "host" {
                serde_json::to_string(&[endpoint])?
            } else {
                "[]".into()
            },
        ),
        (
            "connect/endpoints",
            if role != "host" && role != "local-control" {
                serde_json::to_string(&[endpoint])?
            } else {
                "[]".into()
            },
        ),
    ] {
        config
            .insert_json5(key, &value)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let mut ipc_config = iceoryx2::config::Config::global_config().clone();
    if let Ok(root) = std::env::var("EMIDI_IPC_ROOT") {
        std::fs::create_dir_all(&root)?;
        ipc_config
            .global
            .set_root_path(&iceoryx2_bb_system_types::path::Path::new(root.as_bytes())?);
    }
    let node = NodeBuilder::new()
        .config(&ipc_config)
        .create::<ipc::Service>()
        .map_err(|e| anyhow::anyhow!("node: {e:?}"))?;
    let service = node
        .service_builder(&ServiceName::new(service_name)?)
        .publish_subscribe::<IpcPayload>()
        .max_publishers(16)
        .max_subscribers(16)
        .open_or_create()
        .map_err(|e| anyhow::anyhow!("service: {e:?}"))?;
    let publisher = service
        .publisher_builder()
        .create()
        .map_err(|e| anyhow::anyhow!("publisher: {e:?}"))?;
    let subscriber = service
        .subscriber_builder()
        .create()
        .map_err(|e| anyhow::anyhow!("subscriber: {e:?}"))?;
    let mut tunnel = if role == "local-control" {
        None
    } else {
        let carrier =
            ZenohCarrier::create(config).map_err(|e| anyhow::anyhow!("carrier: {e:?}"))?;
        let tunnel_node = NodeBuilder::new()
            .config(&ipc_config)
            .create::<ipc::Service>()
            .map_err(|e| anyhow::anyhow!("tunnel node: {e:?}"))?;
        Some(
            Link::new(tunnel_node, Tunnel::new(carrier, &ipc_config))
                .with_filter(move |name: &ServiceName| name.as_str() == service_name),
        )
    };
    let start = Instant::now();
    let mut last_send = Instant::now() - Duration::from_secs(1);
    let mut received = 0;
    let mut control_stage = 0;
    let mut app_verified = false;
    println!("READY role={role} endpoint={endpoint} service={service_name}");
    while start.elapsed() < Duration::from_secs(seconds) {
        if let Some(tunnel) = &mut tunnel {
            tunnel
                .discover()
                .map_err(|e| anyhow::anyhow!("discover: {e:?}"))?;
            tunnel
                .propagate()
                .map_err(|e| anyhow::anyhow!("propagate: {e:?}"))?;
        }
        if (role == "host" || (controlling && control_stage == 0))
            && last_send.elapsed() >= Duration::from_secs(1)
        {
            let event = Event::MidiCommandSongListRequest {
                timestamp: start.elapsed().as_millis() as u64,
            };
            publisher
                .send_copy(encode(&event)?)
                .map_err(|e| anyhow::anyhow!("send: {e:?}"))?;
            last_send = Instant::now();
        }
        while let Some(sample) = subscriber
            .receive()
            .map_err(|e| anyhow::anyhow!("receive: {e:?}"))?
        {
            let event: Event = serde_json::from_slice(sample.payload())?;
            match event {
                Event::MidiSongListUpdated { song_count, .. }
                    if controlling && control_stage == 0 =>
                {
                    println!("APP catalog songs={song_count}; sending Play song=0");
                    publisher
                        .send_copy(encode(&Event::MidiCommandPlay {
                            song_index: 0,
                            timestamp: 0,
                        })?)
                        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    control_stage = 1;
                }
                Event::StateResponse { data, .. } if controlling => {
                    let state: serde_json::Value = serde_json::from_slice(&data)?;
                    let playing = state["is_playing"].as_bool().unwrap_or(false);
                    let position = state["progress_ms"].as_u64().unwrap_or(0);
                    println!(
                        "APP state playing={playing} position_ms={position} song={}",
                        state["current_song_name"]
                    );
                    received += 1;
                    if control_stage == 1 && playing && position >= 1500 {
                        publisher
                            .send_copy(encode(&Event::MidiCommandPause { timestamp: 0 })?)
                            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                        control_stage = 2;
                    } else if control_stage == 2 && !playing {
                        app_verified = true;
                    }
                }
                Event::MidiCommandSongListRequest { timestamp } if role == "join" => {
                    received += 1;
                    publisher
                        .send_copy(encode(&Event::MidiCommandPause { timestamp })?)
                        .map_err(|e| anyhow::anyhow!("reply: {e:?}"))?;
                }
                Event::MidiCommandPause { timestamp } if role == "host" => {
                    received += 1;
                    println!(
                        "ROUNDTRIP sequence={received} elapsed_ms={}",
                        start
                            .elapsed()
                            .as_millis()
                            .saturating_sub(timestamp as u128)
                    );
                }
                _ => {}
            }
        }
        if app_verified {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    println!("RESULT role={role} received={received}");
    anyhow::ensure!(received > 0, "no remote e_midi IPC events received");
    anyhow::ensure!(
        !controlling || app_verified,
        "application play/progress/pause verification failed"
    );
    Ok(())
}

fn encode(event: &Event) -> Result<IpcPayload> {
    let json = serde_json::to_vec(event)?;
    anyhow::ensure!(json.len() <= 4096, "IPC payload too large");
    let mut bytes = [b' '; 4096];
    bytes[..json.len()].copy_from_slice(&json);
    Ok(bytes)
}
