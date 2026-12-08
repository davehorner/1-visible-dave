# Synchronized playback through the iceoryx2 tunnel

The [original desktop/phone comparison](transport-comparison.md) and
[fixed rerun](transport-comparison-fixed.md) measure CPU, memory, APK size,
drift, reconnects and background playback. The rerun confirms substantially
lower tunnel CPU and no repeated desktop private-memory growth after the fixes.
Direct Zenoh remains lighter and stays the default; the tunnel is experimental.

The opt-in viewer uses e_midi's **scheduled session protocol** on the iceoryx2
`e_midi_sync_v1` service. The same library changes live in `C:\w\e_midi` and the
viewer's development copy. Its published 0.2.0 base is patched locally; the new
`network-iox` feature is not yet published.

`Player::use_ipc_network(true)` selects IPC for normal network controls.
`start_network_over_ipc(options)` selects it for one session. Clock estimation,
preparation/acknowledgment, scheduled starts, score parts, catch-up and group
gates remain in the original session state machine. The scheduler and browser
gateway share a bounded transport bus. Only the managed tunnel opens a Zenoh
network session; native scheduled packets have no direct Zenoh bypass. WASM
keeps its existing WebSocket and Web Audio implementation, without native IPC
or Zenoh dependencies. Direct Zenoh remains the default without the new option.

## Live test: December 7, 2026

These tests used the actual desktop and Android apps and the real local WASM
viewer over Wi-Fi, with Android listening for the tunnel and desktop connecting.

| Test | Observed result |
| --- | --- |
| WASM requests Play together | Host accepts and schedules sequence 1 for desktop, phone and browser |
| Perform groups from WASM | Sequence 2: desktop Group A, phone + WASM Group B; A call, B response, then unison |
| Native group gates | 42 desktop and 42 phone samples; every sampled A/B/unison gate matched its group |
| WASM leave/rejoin | Host membership 2 → 1 → 2; browser catches up mid-song; native sequence remains 2 |
| Trade bars requested from phone | Sequence 3, exactly one ready guest; 9 desktop and 10 phone samples match alternating bar parity |
| Pause requested from phone | Host schedules sequence 4; both native players become silent |
| WASM joins paused host | Shows “Joined paused host 0:49”; stays silent and clock-ready |

Across **41 audible phone samples**, estimated drift was **−7.30 to +5.69 ms**,
median **−0.16 ms**. WASM displayed approximately −2.4 ms during shared playback
and −0.3 ms during groups. These are software estimates, not acoustic calibration.
Background/Doze behavior, owner-death recovery and long-duration stability were
not established. The viewers are left connected and paused for inspection.

Evidence is saved locally in `inspection/tunnel-sync2-desktop.err`,
`inspection/tunnel-sync2-phone.log` and `inspection/tunnel-sync-summary.json`.
`scripts/summarize-tunnel-session.py` validates recorded group gates and bar parity.
The initial failed run is retained under `inspection/tunnel-sync-*` and is not
counted as successful.

26 native e_midi tests, five viewer tests and three browser audio tests passed. Windows executable,
Android APK and current WASM library builds succeeded; strict e_midi Clippy
passed. Strict viewer Clippy still finds pre-existing camera/animation/native-mesh
lints, including approximate angle constants; it is not reported as passing.

## Configuration

The tunnel mirrors services using its node's **local default capacities**.
Configure these defaults identically before creating services or starting links:

```toml
[defaults.publish-subscribe]
max-publishers = 16
max-subscribers = 16
subscriber-max-buffer-size = 32
```

The session subscriber uses 32 slots; native dispatch/outgoing channels use 256;
browser dispatch uses 32, and closed subscriptions unregister. The tunnel exports
only `e_midi_events_v010` and `e_midi_sync_v1`. Do not reuse services created with
smaller capacities. The Android app uses the new private `iceoryx2-sync-v1`
directory; the desktop test uses `C:\Temp\visible-dave-tunnel-sync-v1`.

Build Android with `./scripts/build-android.ps1 -TunnelTest`, install the debug
APK, and launch with `--ez emidi-tunnel true`. The phone automatically joins
the IPC-backed session and listens for the tunnel on TCP 7457.

Build the desktop `visible-dave-tunnel` executable with
`--features experimental-iox-tunnel`, then set:

```powershell
$env:VISIBLE_DAVE_TUNNEL = 'join'
$env:VISIBLE_DAVE_TUNNEL_ENDPOINT = 'tcp/PHONE_IP:7457'
$env:VISIBLE_DAVE_IPC_ROOT = 'C:\Temp\visible-dave-tunnel-sync-v1'
$env:RUST_LOG = 'info'
./target/debug/visible-dave-tunnel.exe
```

The desktop automatically hosts the session. Its browser gateway is TCP 7468;
use the normal browser join link and Join groups control. An ignored local
endpoint file can be requested with `EMIDI_BROWSER_ENDPOINT_FILE` for testing;
its pairing token must not be published. Experimental mode is off by default.
