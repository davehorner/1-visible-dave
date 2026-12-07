# e_midi development copy

Based on published e_midi/e_midi_shared 0.2.0 source from davehorner/e_midi
develop (9cc2f11), with unreleased network-iox changes mirrored in C:\w\e_midi.
The viewer selects this copy through its crates.io patch until that feature is
released. The MIT license is preserved. Only tracked upstream songs and source
were copied; unrelated local media and experiments are excluded.

The tested library transport is committed in the standalone repository as
`b8ed611` (develop); it has not been published as a new crate version.

The transport and gateway adapter live inside the actual e_midi library.
Player::use_ipc_network(true) makes normal network controls use the bounded
e_midi_sync_v1 iceoryx2 service. A managed iceoryx2/Zenoh tunnel extends it across
machines. The same scheduler owns clock estimation, scheduled starts, catch-up,
parts and group gates. The browser gateway shares the bus and retains the same
WebSocket protocol. Direct Zenoh remains the default without this option.

The viewer's experimental-iox-tunnel feature enables the new native path.
Native tunnel dependencies do not enter WASM. Android needs the consumer-side
shared-memory patch in vendor/iceoryx2-pal-posix; its zeroconf NSD patch also stays
in the viewer. CPAL 0.18.2 is unpatched crates.io. The standalone e_midi repository
contains neither vendored dependency.

See ../../docs/tunnel-synchronized-playback.md for live application results,
matching mirror capacities, build settings and software drift measurements.
