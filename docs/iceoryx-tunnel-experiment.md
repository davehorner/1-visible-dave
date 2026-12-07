# iceoryx2 / Zenoh tunnel experiment

The scheduled-session integration is now implemented and tested in the actual
desktop, Android and WASM viewers. See [current synchronized tunnel results](tunnel-synchronized-playback.md).
The sections below retain the earlier shared-memory and immediate-command experiments.

Tested December 7, 2026 with released iceoryx2 and link/carrier crates **0.10.1**,
Zenoh **1.10.2**, and crates.io **e_midi_shared 0.2.0**.

## Patched result

The Android shared-memory patch is vendored in `vendor/iceoryx2-pal-posix` and
selected by the viewer and probe workspaces' `[patch.crates-io]`. It uses named files with `MAP_SHARED`
in an explicitly configured, UID-owned private directory. Other platforms are
unchanged. e_midi remains the released 0.2.0 crate. The viewer tunnel is opt-in.

## Actual application test

The experiment was then integrated into **both Visible Dave applications**, not
only the probe. `experimental-iox-tunnel` enables Android audio IPC and an
embedded tunnel filtered to the real `e_midi_events_v010` service. It is off by
default. A separate `visible-dave-tunnel` desktop executable runs the same
viewer UI while leaving the user's normal desktop viewer open.

On the physical phone the debug APK uses private app storage, not the shell's
test directory. Java sets up the private directory before NativeActivity starts;
the existing process-wide e_midi player enables IPC, and its embedded tunnel
listens on TCP 7457. The desktop viewer connects to that listener.

A **local-only** IPC controller attached to the desktop viewer's IPC namespace
requested the catalog, sent Play for song 0, observed advancing position, and
sent Pause. The controller opens no Zenoh session in this mode: network
delivery is performed by the applications' embedded tunnels. Both application
logs confirm `Playing 0:00`, `Playing 0:01`, and then `Paused 0:01` for
“The Entertainer.” The phone log also confirms IPC and embedded-tunnel readiness.

Evidence: `inspection/tunnel-application-control-2.log`,
`inspection/tunnel-app-desktop.err`, and `inspection/tunnel-android-startup.log`.
The first run showed only desktop progress; it is not counted as a pass. After
restarting the phone app with startup logging, a TCP connection was established
and both application state transitions were verified. Sustained reconnect and
background lifecycle behavior still require testing.

This validates actual application command handling and audio-clock progress.
It does **not** establish synchronized starts, drift control, or group scheduling
through the tunnel. The legacy IPC commands execute immediately. Existing
scheduled session packets and the WASM gateway continue on their direct Zenoh
path; moving those semantics onto a common tunneled protocol is separate work.

Build and run the opt-in application experiment:

```powershell
./scripts/build-android.ps1 -TunnelTest
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
adb shell am force-stop org.visibledave.brain
adb shell am start -n org.visibledave.brain/.MainActivity --ez emidi-tunnel true
cargo build --locked -p brain-viewer --bin visible-dave-tunnel --features experimental-iox-tunnel
$env:VISIBLE_DAVE_TUNNEL = 'join'
$env:VISIBLE_DAVE_TUNNEL_ENDPOINT = 'tcp/PHONE_IP:7457'
$env:VISIBLE_DAVE_IPC_ROOT = 'C:\Temp\visible-dave-tunnel-app'
$env:RUST_LOG = 'info'
./target/debug/visible-dave-tunnel.exe
# Another terminal: same IPC namespace, no network session in the controller.
$env:EMIDI_IPC_ROOT = 'C:\Temp\visible-dave-tunnel-app'
./tools/iceoryx-tunnel-probe/target/debug/emidi-tunnel-probe.exe local-control tcp/127.0.0.1:1 30
```

`TunnelTest` cannot be combined with release APK signing. The test intent is
accepted only by a debuggable APK. To stop opting in, force-stop the phone app
and launch it normally; the environment is set only for the test process.

The patch and upstream regression test are on
[davehorner/iceoryx2, android-named-shared-memory](https://github.com/davehorner/iceoryx2/tree/android-named-shared-memory).
The Android patch is submitted for design review in
[upstream draft PR #2320](https://github.com/eclipse-iceoryx/iceoryx2/pull/2320),
tracking [issue #2319](https://github.com/eclipse-iceoryx/iceoryx2/issues/2319),
from the fork's `iox2-2319-android-named-shared-memory` branch. The draft links
the isolated viewer experiment branch and controlled comparison results.
Contributor ECA/email association remains unverified and is noted in the PR.

## Isolated transport test

The live Wi-Fi test succeeded with **Android listening and Windows connecting**:
25 e_midi request events reached Windows and 25 replies returned to Android.
Round-trip times were **25–99 ms**, with a **37 ms median**, for this polling
diagnostic. Both processes exited successfully. This is transport validation,
not a synchronized-audio timing or battery benchmark. The Windows-listener run
had no delivery; the inbound network path needs separate investigation. No
firewall rules were changed.

The Android regression executable passed cross-process mapped writes,
exclusive creation, enumeration, unlink lifetime, invalid-name and symlink
rejection, and close-on-exec checks. The test source also checks directory
privacy. Run it with an existing 0700 directory owned by the current UID.

Evidence is in `inspection/tunnel-reverse-phone.log`,
`inspection/tunnel-reverse-windows.log`, and
`inspection/iceoryx-android-shm-regression.log`. The first two use the actual
LAN addresses, not an adb-forwarded socket. The test service carries the
published e_midi event/payload types, without sending commands to the player.

This establishes the shared-memory fix and tunnel interoperability. The
Android backend still logs upstream TODOs for mutex protocol/robust attributes;
crash recovery, production background service integration, app-sandbox execution,
and synchronized playback through the tunnel remain to be validated. The adb
test runs as the Android shell UID. Separate Android apps are not supported by
this private-directory scheme.

WASM continues to use the existing gateway. The experiment does not replace the
network protocol or add tunnel dependencies to the browser. An adapter between
e_midi session packets and the tunneled service would still be needed for a
production migration.

## Unpatched baseline

The isolated probe builds for Windows x86-64 and Android arm64. Windows creates
its iceoryx2 service and starts the Zenoh tunnel. On the connected Android phone,
`ipc::Service` fails before the tunnel can start:

```text
Failed to open posix_shared_memory::DynamicStorage ... UnknownError(38)
Unable to generate unique id since the global management segment could not be opened.
Error: node: UnableToGenerateUniqueNodeId
```

38 is ENOSYS. In the released Android platform implementation,
`iceoryx2-pal-posix/src/android/mman.rs`, `shm_open` and `shm_unlink` explicitly
return ENOSYS. An application-writable `Config.global.root_path` does not resolve
this: the global management segment still uses the POSIX shared-memory backend.
This was reproduced as the Android shell user, not inside the viewer application.
In this baseline there was no successful cross-device delivery or playback.

Logs from the live attempt are saved locally in `inspection/tunnel-android.log`,
`inspection/tunnel-desktop.log`, and `inspection/tunnel-desktop.err`. The desktop
reported `READY` followed by `received=0`. No production playback service was
bridged, no APK was replaced, and no release transport was changed.

## Probe

`tools/iceoryx-tunnel-probe` is an independent Cargo workspace, keeping the
experimental dependencies out of the viewer, its APK, and its WASM binary.
It uses the published e_midi `Event` and fixed 4096-byte `IpcPayload` types and
the same publisher/subscriber capacity as e_midi's audio IPC. Only the isolated
`emidi_tunnel_probe_v010` service is allowed through the tunnel.

The host sends a song-list request once per second. The joiner replies with a
pause-shaped event on this **test-only** service; it never controls audio. Host
success requires an actual reply, not its locally echoed request. Run peers on
different machines: two probes sharing one IPC namespace would not demonstrate
network traversal. The diagnostic loop polls at 2 ms and is not a production
power-management design or a latency benchmark.

```powershell
cargo build --locked --manifest-path tools/iceoryx-tunnel-probe/Cargo.toml
./tools/iceoryx-tunnel-probe/target/debug/emidi-tunnel-probe.exe host tcp/0.0.0.0:7457 30
```

For Android, set the installed NDK linker, then build:

```powershell
$toolchain = "$env:LOCALAPPDATA/Android/Sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/windows-x86_64/bin"
$env:CARGO_TARGET_DIR = "$PWD/target/tunnel-probe-android"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$toolchain/aarch64-linux-android26-clang.cmd"
$env:CC_aarch64_linux_android = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
$env:AR_aarch64_linux_android = "$toolchain/llvm-ar.exe"
cargo build --locked --manifest-path tools/iceoryx-tunnel-probe/Cargo.toml --target aarch64-linux-android
adb push target/tunnel-probe-android/aarch64-linux-android/debug/emidi-tunnel-probe /data/local/tmp/emidi-tunnel-probe
adb shell chmod 755 /data/local/tmp/emidi-tunnel-probe
# Substitute the desktop's LAN IPv4 address.
adb shell 'mkdir -p /data/local/tmp/emidi-shm && chmod 700 /data/local/tmp/emidi-shm'
adb shell 'cd /data/local/tmp && IOX2_ANDROID_SHM_DIRECTORY=/data/local/tmp/emidi-shm ./emidi-tunnel-probe shm-test'
adb shell 'cd /data/local/tmp && IOX2_ANDROID_SHM_DIRECTORY=/data/local/tmp/emidi-shm EMIDI_IPC_ROOT=/data/local/tmp/emidi-tunnel-ipc ./emidi-tunnel-probe host tcp/0.0.0.0:7457 30'
# In another terminal, use the phone's LAN address and a private probe namespace:
$env:EMIDI_IPC_ROOT = 'C:\Temp\emidi-tunnel-probe'
./tools/iceoryx-tunnel-probe/target/debug/emidi-tunnel-probe.exe join tcp/PHONE_IP:7457 25
```

## Architecture decision

The tunnel is useful when applications already expose iceoryx2 services and need
to extend those services across supported hosts without rewriting their callers.
Local delivery retains shared-memory semantics; remote delivery goes through
Zenoh. This could make native e_midi IPC tools usable over the network.

For this viewer, retaining direct Zenoh currently has these benefits:

- Android network playback does not depend on unimplemented POSIX shared memory.
- The current Zenoh dependency enables TCP only. The released tunnel carrier
  unconditionally enables authentication, QUIC, QUIC datagrams, TLS, UDP,
  Unix sockets, vsock, WebSocket, multilink, and unstable Zenoh APIs. Its manifest
  offers no TCP-only carrier feature switch.
- It avoids an additional service discovery/propagation loop, resource cleanup,
  and shared-memory namespace management on every network participant.
- Existing serialized session packets and the browser gateway already carry
  clock estimates, future transport deadlines, catch-up, and group arrangements.
  Tunneling legacy play/pause commands does not supply those musical semantics.

A common e_midi messaging interface can still select local iceoryx2 and network
Zenoh backends. The vendored patch now supplies a tested Android shared-memory
prototype and the cross-device transport test succeeds. Replacing both backends
still needs lifecycle and synchronization validation. It also needs a
gateway adapter: the existing browser gateway publishes session packets on
Zenoh keys, not on the tunnel's internal service-fingerprinted keys. A native
tunnel does not itself give browser WASM access to iceoryx2.

The default viewer therefore keeps its direct Zenoh transport and existing WASM
gateway. The opt-in application experiment adds tunneled legacy IPC alongside
it. This work does not modify `C:/w/e_midi` or publish another crate version.

Upstream references: [0.10.1 tunnel implementation](https://github.com/eclipse-iceoryx/iceoryx2/blob/v0.10.1/integrations/zenoh/link-tunnel-cli/src/tunnel.rs),
[Android shared-memory implementation](https://github.com/eclipse-iceoryx/iceoryx2/blob/v0.10.1/iceoryx2-pal/posix/src/android/mman.rs),
[carrier features](https://docs.rs/crate/iceoryx2-integrations-zenoh-link-carrier/0.10.1/source/Cargo.toml).
