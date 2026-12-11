Visible Dave 0.8.0 adds shared BLE music playback and the integrated Pure Data editor and catalog since the last public 0.6.0 release.

- Music and Pd views use published **e_midi 0.3.1**, **gpui-pd 0.1.0** and **pd-runtime 0.1.0**. The catalog includes embedded MIDI, effects, Stage II arrangements, Salsa and Bachata, with stereo meters, volume and mute.
- Native BLE pairing offers Host/Join. Android hosts support independent client channels; Chrome/WASM joins directly through device selection. BLE carries the remote clock and scheduled playback controls.
- Windows shares its native BLE link with browser tabs through a loopback bridge. Browser reloads and closing the last BLE tab can reconnect while native stays joined. The Windows GATT sharing fix is pinned to [bluest PR #51](https://github.com/alexmoon/bluest/pull/51).
- Android media Play/Pause controls remain visible while paused and preserve the music session. They use the exempt media notification and require no normal-notification permission request.

Windows-first and Chrome-first connection orders were tested with an Android host, including native plus two browser clients, disconnect isolation, Pd meters and scheduled pause. The desktop process must stay running for bridged browser clients. Public HTTPS loopback permission handling, macOS/Linux BLE hardware and large physical groups remain untested. Software drift telemetry is not an acoustic synchronization measurement.

Downloads include portable and Bonjour Windows EXEs, a release-key-signed Android ARM64 APK, and Apple Silicon/Intel DMGs, plus checksums and verified Sigstore bundles. The portable EXE does not require Bonjour. macOS applications are ad-hoc signed, not Apple-notarized; Windows EXEs are not Authenticode signed.

All artifacts are built from this release tag. Publication waits for every platform build and signature verification. The signing workflow retries transient service failures while still requiring verification for every file.
