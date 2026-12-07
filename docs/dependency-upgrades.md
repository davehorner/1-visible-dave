# Dependency updates

Run `./scripts/audit-dependencies.ps1 -IncludePinned` to inspect eligible direct
updates in the viewer and embedded e_midi workspaces without changing files.
Update coherent groups, migrate call sites, and commit the corresponding lockfiles.
The standalone e_midi repository documents its update batches in
`support/DEPENDENCIES.md` and tests optional media backends separately in Linux CI.

## 2026-12-07 audio and data update

The viewer uses released CPAL 0.18.2 directly from crates.io. Its AAudio backend
includes the upstream clock-origin and hardware-frame projection fixes. The CPAL
vendor directory and overrides have been removed; Android zeroconf remains patched.
Rodio 0.23 and Midir 0.11.2 are coordinated with CPAL's ALSA dependency range.

Other migrated direct dependencies include DICOM 0.10, glam 0.34, lin_alg 1.4,
Pollster 1, SHA-2 0.11, Tungstenite 0.30, Getrandom 0.4, Ratatui 0.30,
Rand 0.10, Quick-XML 0.42 and the latest compatible transitive dependencies.
The standalone e_midi TidalCycles member also updates Sysinfo, ZIP and Dirs.
GStreamer/GLib versions respect e_midi's declared Rust-version requirement.
The MusicXML string API, SHA-256 hex representation, Rodio decoder ownership,
CPAL configuration/errors and native CLI APIs have explicit migration changes.

## Graphics batch

GPUI and the mobile backend are updated together to 0.3.16. Window creation now awaits GPUI's task before installing touch hooks. Both mobile fallback atlases implement selective removal and report zero GPU texture bytes because they retain metadata only. The existing safe-area changes are preserved.

wgpu remains at 30.0.2 to match GPUI 0.3.16's wgpu 30 dependency. Although wgpu 31.0.1 is available, adding a second major GPU stack would duplicate code and resources in WASM. Move that pin with a GPUI renderer release supporting wgpu 31.

## Validation

Check desktop, Android and WASM builds; run the geometry/physical-scale tests,
e_midi workspace and audio/IPC/network tests, MusicXML parsing, browser audio,
Clippy, and release packaging. Linux CI checks optional Rodio/GStreamer features.
Do not substitute cross-compilation for live Android audio validation.

This batch passed 12 core tests, five viewer tests, the explicit GPU resource-reuse
test, strict core Clippy, and desktop/Android/WASM builds. e_midi's dependency
branch (`deps/cpal018-and-refresh`, `7ac8334`) passed workspace, native network/IPC,
browser, optional media, and clean-runner release-package CI. The mobile backend
adaptation is published as `3352d2c` on `davehorner/gpui-mobile`'s
`visible-dave-safe-area` branch. The final desktop GUI opened and the Android
application was installed and started after the GPUI migration.

The CPAL-only live desktop/phone test used no CPAL patch. The user confirmed both
devices played and sounded aligned. Fourteen audible telemetry samples had
estimated drift from -17.4 to +5.4 ms (median +1.1 ms). This measures software
timing, not acoustic calibration; the audio/data dependency batch was also tested for three minutes. Its 32 audible connected samples ranged from -3.7 to +6.3 ms (median +3.1 ms), including a late rejoin retaining the host sequence. No audio errors were logged.
