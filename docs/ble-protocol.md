# BLE music protocol v2

BLE transports clock probes and the existing e_midi session JSON. Audio and song
assets remain on each participant. All integer fields are little endian.

Service: `770e3200-65ba-44cc-9e24-816dba9222c0`.
RX (write with response): `770e3201-65ba-44cc-9e24-816dba9222c0`.
TX (notify): `770e3202-65ba-44cc-9e24-816dba9222c0`.

Each logical client chooses a random 32-bit channel, subscribes to TX, and writes
HELLO. Native hosts keep advertising while connected. On Android, a peer is keyed
by the physical central and channel; multiple applications may share a central.
Receivers discard foreign channels before decoding fragments or clock replies.

| Type | Fields after the type byte | Purpose |
| --- | --- | --- |
| 7 | channel u32 | HELLO; create a peer and receive session announcements |
| 8 | channel u32 | BYE; remove only this peer |
| 4 | channel u32, UTF-8 fragment | Newline-terminated session JSON |
| 5 | channel u32, sequence u16 | Clock probe |
| 6 | channel u32, sequence u16, receive time f64, processing microseconds u32 | Clock reply |

Clock replies are 19 bytes and fit the minimum ATT payload. Send timestamps are
captured at the actual GATT write operation; the receive time uses the host audio
clock. The reply reconstructs host send time from receive time plus processing
delay. JSON pongs do not contribute fragmented timing samples.

Each peer has separate bounded input/output queues, identity, clock state, and
lifetime. Hosts schedule peers fairly and expire channels after ten seconds of
inactivity. Disconnecting a physical central removes its channels, preserving
other centrals. Hosts cap logical channels at 64; this is not a promise of 64
simultaneous physical Bluetooth connections.

Browser probes run independently of UI rendering. Joined audio continues when
the tab is hidden. Same-origin browser tabs coordinate GATT operations with Web
Locks and retry the specific transient "operation already in progress" failure.
Operations and clock loss have bounded timeouts.

A logical browser leave sends BYE and removes that channel's notification
listener, retaining the discovered GATT connection for reuse in the same page.
It does not disconnect other clients or start clock traffic for the idle channel.
The browser still releases its device connection when the document closes.
Cross-tab lock callbacks have their own deadline, and queued lock requests are
aborted on timeout so an unresolved platform operation cannot retain the lock.

## Windows discovery recovery

The application-level leave/rejoin path has been hardware-tested while a Windows
native follower stays clock-ready. Closing or reloading the last Chrome BLE
document while native Windows holds the physical link can leave Chrome reporting
a GATT connection with no new discovery started. The loopback bridge described
below avoids that browser discovery path when a native link is available.
The Bluetooth-only device log showed no `StartGattDiscovery` for failed attempts,
while native clock replies continued. Waiting 45 seconds, enumerating all
services on both sides, and an isolated experimental GATT session handler did
not reliably fix it; the longer timeout and native enumeration experiment were
removed. No browser flags are required by the application changes.

This differs from the prior sharing violation, addressed by opening the Windows
service with SharedReadAndWrite. Chromium's connection/discovery lifecycle is in
[`BluetoothDeviceWinrt`](https://chromium.googlesource.com/chromium/src/+/HEAD/device/bluetooth/bluetooth_device_winrt.cc)
and [`BluetoothDevice::CreateGattConnection`](https://chromium.googlesource.com/chromium/src/+/HEAD/device/bluetooth/bluetooth_device.cc).
Firefox lacks direct Web Bluetooth support.

Windows native followers now expose their existing BLE link through a loopback
bridge. WASM detects available links when BLE pairing is clicked and displays a
GPUI device picker. Each tab has its own protocol channel; the native worker
continues serving those channels if the desktop player disconnects. Closing a
tab sends BYE only for that channel. The remote clock probes and controls still
travel over BLE, with the local WebSocket hop included in the measured RTT.
Without an available desktop link, the browser uses its Web Bluetooth chooser.

Discovery listens on loopback ports 17631–17635. Each link has a random loopback
WebSocket port and a random capability token. Both endpoints validate Host and
Origin; production origins are explicitly supplied by the application. Clients
cannot write to another channel. Queues and frame sizes are bounded; overflow
disconnects the affected client rather than dropping JSON fragments silently.

Hardware checks on Windows/Chrome and an Android host passed native-first,
browser-first, last-tab reload, last-tab closure followed by a new page, two
browser tabs plus native, and native-player disconnect while browser tabs
continue. Fuego playback showed stereo meters; a browser pause request paused
Android and WASM at the displayed 0:11 position. These are software clock/UI
observations, not measurements of acoustic synchronization.

Public HTTPS sites may require Chrome's local/loopback network permission for
the bridge; discovery allows time to answer the prompt. See Chrome's
[Local Network Access guide](https://developer.chrome.com/docs/modern-web-guidance/guides/security/local-network-access).
Public-origin permission handling, Firefox, and macOS/Linux BLE hardware have
not been hardware-tested with this bridge. No browser security flags are needed.

The v2 UUIDs intentionally differ from the earlier single-client prototype to
avoid reusing cached GATT schemas. Mixed protocol builds cannot join each other.
