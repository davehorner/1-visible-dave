//! Opt-in application integration for testing the upstream iceoryx2 tunnel.
use anyhow::Result;
use iceoryx2::prelude::*;
use iceoryx2_integrations_zenoh_link_carrier::ZenohCarrier;
use iceoryx2_link::Link;
use iceoryx2_link_tunnel::Tunnel;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub fn enabled() -> bool {
    std::env::var_os("VISIBLE_DAVE_TUNNEL").is_some()
}

pub fn configure() -> Result<()> {
    if !enabled() && crate::music::benchmark_mode().is_none() {
        return Ok(());
    }
    if let Ok(root) = std::env::var("VISIBLE_DAVE_IPC_ROOT") {
        std::fs::create_dir_all(&root)?;
        let config_path = std::path::Path::new(&root).join("iceoryx2.toml");
        std::fs::write(
            &config_path,
            format!(
                "[global]\nroot-path = {}\n[defaults.publish-subscribe]\nmax-publishers = 16\nmax-subscribers = 16\nsubscriber-max-buffer-size = 32\n",
                serde_json::to_string(&root)?
            ),
        )?;
        let path = iceoryx2_bb_system_types::file_path::FilePath::new(
            config_path
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("invalid IPC path"))?
                .as_bytes(),
        )?;
        iceoryx2::config::Config::setup_global_config_from_file(&path)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    }
    Ok(())
}

pub fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if !enabled() {
        return;
    }
    STARTED.get_or_init(|| {
        std::thread::Builder::new()
            .name("visible-dave-tunnel".into())
            .spawn(|| {
                if let Err(error) = run() {
                    log::error!("Visible Dave experimental tunnel: {error}");
                }
            })
            .expect("spawn experimental tunnel");
    });
}

fn run() -> Result<()> {
    let mut config = zenoh::Config::default();
    let endpoint = std::env::var("VISIBLE_DAVE_TUNNEL_ENDPOINT").ok();
    for (key, value) in [
        ("mode", "\"peer\"".to_owned()),
        ("scouting/multicast/enabled", "false".to_owned()),
        (
            "listen/endpoints",
            if endpoint.is_none() {
                "[\"tcp/0.0.0.0:7457\"]".into()
            } else {
                "[]".into()
            },
        ),
        (
            "connect/endpoints",
            serde_json::to_string(&endpoint.into_iter().collect::<Vec<_>>())?,
        ),
    ] {
        config
            .insert_json5(key, &value)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let ipc_config = iceoryx2::config::Config::global_config();
    let node = NodeBuilder::new()
        .config(ipc_config)
        .create::<ipc::Service>()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let carrier = ZenohCarrier::create(config).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut link =
        Link::new(node, Tunnel::new(carrier, ipc_config)).with_filter(|name: &ServiceName| {
            matches!(name.as_str(), "e_midi_events_v010" | "e_midi_sync_v1")
        });
    log::info!(
        "Visible Dave experimental tunnel ready; services=e_midi_events_v010,e_midi_sync_v1"
    );
    // Discovery enumerates files, permissions, shared-memory and node state.
    // It is control-plane work, not a prerequisite for forwarding every packet.
    // Keep the existing 2 ms forwarding bound while discovering new/removed
    // services at 4 Hz. Never replay missed discovery ticks after a slow scan.
    let mut next_discovery = Instant::now();
    loop {
        if Instant::now() >= next_discovery {
            link.discover().map_err(|e| anyhow::anyhow!("{e:?}"))?;
            next_discovery = Instant::now() + Duration::from_millis(250);
        }
        link.propagate().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        std::thread::sleep(Duration::from_millis(2));
    }
}
