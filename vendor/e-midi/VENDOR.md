This snapshot is retained for regression checks and reference. Viewer builds use published e_midi/e_midi_shared 0.2.0 from crates.io, not this directory.

# e_midi development snapshot

Based on davehorner/e_midi commit
`9b780ecf880f0ddf8679863215e8d80c0a976974` (published e_midi 0.1.15), with
development versions e_midi/e_midi_shared 0.2.0. These versions are not published.
The upstream MIT license is preserved in LICENSE. Only tracked upstream MIDI
assets were copied; unrelated local media from the author's checkout is excluded.

Changes live inside the actual e_midi library, not a parallel viewer player:

- iceoryx2 0.10.1 and a versioned JSON service, e_midi_events_v010. Both ends
  must migrate; old 0.7 shared-memory descriptors are not compatible.
- Optional `network` and `zeroconf-discovery` features with TCP-only Zenoh
  1.10.2 and zeroconf 0.18.0, including the vendored Android backend.
- Catalog hashing, periodic clock estimates, two-second scheduled transport,
  bounded queues, telemetry and session cleanup.
- Score-derived bar starts honoring MIDI tempo/meter changes, plus alternating
  host/guest output with short ramps and sustained-note continuity.
- Original note track IDs and score-part metadata, plus explicit multi-group
  call/response/unison arrangements. A/B part and cue-length controls live in
  the viewer; the arrangement and audio scheduling live inside e_midi.
- Shared JSON subscriber accepts zero-padded payloads from its publisher.

The final application workspace patches zeroconf for Android NSD support. CPAL 0.18.2 is consumed directly from crates.io and includes upstream Android timestamp fixes. No CPAL vendor patch is needed. This standalone workspace applies the zeroconf patch for library tests. Applications use normal Player methods: start_network(Options),
network_status(), play_together(), trade_bars(), pause_together(), leave_network().
No network session starts by default. WASM enables `web-network`, using the
shared Rust session protocol and arrangement engine over WebSocket. Native
network sessions expose a bounded, token-paired WebSocket gateway on port+1.
Browser audio uses scheduled Web Audio starts, output-clock estimates, part
filtering and group gain ramps, with no Zenoh or CPAL dependency in WASM.

See ../../docs/network-music.md for usage, live-test results and limitations.
The network_session example provides a reproducible desktop audio/LAN smoke test.

The dependency refresh mirrors davehorner/e_midi branch `deps/cpal018-and-refresh` at `7ac8334`, including CPAL 0.18.2, the coordinated Rodio/Midir upgrade, modern native/browser dependencies and the MusicXML/hash regression tests. The lightweight vendor workspace and its Android zeroconf override remain local application integration.
