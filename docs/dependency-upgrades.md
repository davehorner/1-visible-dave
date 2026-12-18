# Dependency upgrades — December 17, 2026

The lockfile refresh updates 55 package names to newer versions and adds three
new package names. It preserves the existing Scan, Printer and video changes.

## Direct Rust upgrades

| Dependency | Previous | Updated |
| --- | --- | --- |
| e_midi, all platform configurations | 0.2.0 | 0.4.0 |
| zip, viewer and print worker | 8.6.0 | 9.9.0 |
| earcutr, viewer and print worker | 0.4.3 | 0.5.0 |

The remaining compatible updates include JNI 0.22.5, Tokio 1.54.2, rustls
0.23.49, swash 0.2.11 and image codec/build-tool dependencies. MIDI browser tests
now resolve the actual crate selected by Cargo.lock, rather than testing the old
vendored snapshot. Run `python scripts/test-midi-browser.py` after building WASM.

## Android upgrades

| Dependency | Previous | Updated |
| --- | --- | --- |
| Android Gradle plugin | 8.9.1 | 8.13.2 |
| Gradle wrapper | 8.14 | 8.14.9 |
| Kotlin BOM | 2.0.21 | 2.3.21 |
| AndroidX Core | 1.16.0 | 1.18.0 |
| AndroidX Fragment | 1.8.9 | 1.9.2 |
| Compile SDK | 35 | 36 |

Target SDK remains 35, minimum SDK remains 26, and NDK remains 28.2.13676358.
The release workflow now installs compile SDK 36. The Gradle distribution has its
official SHA-256 checksum pinned.

## GPUI, GPU and math migration

| Dependency | Previous | Updated |
| --- | --- | --- |
| GPUI Kit / Shell | 0.13.0 | 1.0.0 |
| GPUI | gpui-pre 0.3.16 | official gpui 0.3.0 |
| wgpu | 30.0.2 core / 29.0.4 Nightshade | 31.0.1 throughout |
| Naga | mixed versions | 31.0.1 |
| nalgebra | 0.34.2 | 0.35.0 |
| nalgebra-glm | 0.20 | 0.21 |
| Nightshade glam | 0.30 | 0.34.3 |

The local GPUI Mobile backend now shares official GPUI and renderer types with
desktop and WASM. The fallback atlas implements the new invalidation interface.
Nightshade and the readback bridge were migrated for wgpu 31 descriptors,
presentation, vertex buffers, texture views and fallible mapped-buffer access.
The previous Android shader argument workarounds remain in place. Binding-array
WGSL now declares its extension, and shader composition enables validation of
linear interpolation.

Changes also live in the adjacent `../gpui-nightshade` checkout. Its
`patches/nightshade/0013-wgpu31-math.patch`, applied by `scripts/init.ps1`, preserves
the Nightshade migration independently of the submodule working tree. The bridge
source changes, `upstream/naga-oil-31` (naga_oil 0.23 ported to Naga 31), and
`upstream/enum2schema-math` (enum2schema 0.1.2 using glm 0.21) must travel with that
checkout. Both local compatibility crates retain their upstream licenses.
The old wgpu web compatibility override is no longer selected by this app.
The inherited WGSL composer suite passes all 50 tests; expected diagnostic and
WGSL formatting snapshots were refreshed for Naga 31.

Only the Nightshade features used by this application were built and tested;
this does not validate every optional plugin in the upstream workspace.

## Remaining toolchain boundaries

- AGP 9 and Kotlin 2.5 are held for a coordinated Android toolchain migration.
  AndroidX Core 1.19/1.20 requires compile SDK 37 and AGP 9.1, as verified from its
  published AAR metadata; Core 1.18 supports our installed SDK 36 toolchain.

References: [GPUI Kit 1.0](https://crates.io/crates/gpui-kit/1.0.0),
[AGP 8.13 compatibility](https://developer.android.com/build/releases/agp-8-13-0-release-notes),
[Kotlin Android compatibility](https://developer.android.com/build/kotlin-support).

## Validation

- Desktop: all-targets compile checks passed with default features and with scripting.
- Rust: 89 tests passed across worker, viewer and core; ten explicit stress/GPU
  tests remain ignored by the normal test command.
- MIDI: six browser-audio tests passed from the resolved e_midi 0.4.0 package.
- Android: debug APK built with the upgraded toolchain; native dependencies and
  seven required scanner/runtime class definitions verified. The GPU migration APK
  was installed on the Moto G 5G (2024); live Scan, DICOM and video player loading
  were visually verified. Playback was not retested during this smoke test.
- WASM: full viewer and both workers built successfully; the built print worker
  passed automatic fitting and compressed ZIP export, including ZIP CRC checks.
- Formatting: `git diff --check` passed.

## GPU migration runtime validation

- Desktop: built a separate `desktop-smoke` example with scripting and visually
  verified the live Scan chamber, DICOM image and both official video players.
  Run `cargo run --locked -p brain-viewer --example desktop-smoke --features scripting -- --scan`.
- GPU: plate/camera rendering, fracture reroll and all three linked slice/export
  tests passed. Actual MRI export produced 41 closed parts on four plates without
  warnings. These are in addition to the 89 regular workspace tests.
- WASM: rebuilt viewer and workers; visually verified the live chamber, DICOM and
  Printer Both view with automatic fit. Built print-worker fitting/head assignment
  and ZIP export passed. Localhost YouTube error 150 remains a separate issue.
- Android: final debug APK rebuilt successfully after the shader changes and
  package verification passed; live rendering confirmed on the connected Moto.


## Music and PD restoration

Merged upstream main through `cdfe721` (0.8.3) while retaining Scan, Printer,
H3C/atlas 3MF support and the GPUI/wgpu/math upgrades. Default viewer features
include the Music and PD editor integration on desktop, WASM and Android.

`gpui-pd`, `pd-runtime` and `pd-engine-sys` now use the sibling `../gpui-pd`
checkout. There is no active vendored editor copy. The sibling checkout uses
Kit/Shell 1.0 to match this application. Its existing session, group and editor
changes are preserved. Native help catalog downloads run in a background thread
only after help is requested. Browser help uses the same lazy, retryable behavior.
`node scripts/test-pd-help.mjs` exercises startup, request sharing and retry;
`cargo test --locked -p brain-viewer --test pd_help` covers offline native startup.

Browser assets are staged from Cargo's resolved SDK checkout, including every
support JavaScript module and the pinned help settings. Android PD open/save and
printer export use separate activity request codes (6410, 6411 and 6412).

The embedded browser host rewrites engine imports in every staged JavaScript
module, including `engine-module-cache.js`, to the shared `pd-runtime` assets.
Staging also writes the engine hash metadata expected by that loader. The
tracked `gpui-pd-audio-retry.patch` clears failed compilation requests for retry
and prevents closed or replaced audio contexts from emitting stale errors;
dependency preparation applies it to the pinned SDK. Run
`node --test scripts/test-pd-audio.mjs` after staging to check asset resolution,
download retry and audio-context recovery.

The WASM app uses a synchronous `icon_assets!` bundle containing only icons
referenced by the viewer, Pd editor and their shared controls. The SDK's default
browser source downloads `/assets/icons`
on demand and returns an error while waiting, which caused repeated per-frame
errors on this project-path deployment. Regenerate `ui_assets.rs` after changing
the icon SDK with `python scripts/update-ui-icons.py`; CI verifies the catalog
with `--check`. `cargo test -p brain-viewer --lib ui_assets_tests` checks that
every selected icon loads immediately as SVG without network requests.


The exact sibling SDK revisions are recorded in `scripts/source-dependencies.json`.
Run `python scripts/prepare-source-dependencies.py` after cloning with submodules.
This also applies the tracked GPUI Mobile compatibility patch; existing checkouts
are verified without resetting local work. Web and native release jobs run the
same preparation.

GPUI Shell 1.0.0 is preserved in `vendor/gpui-shell` with its three QuickJS
dependencies aligned to 0.15.1. The pinned PD SDK uses that version; mixing
0.14.1 and 0.15.1 causes duplicate native QuickJS symbols. Upstream source and
licenses are retained, and `LOCAL-CHANGES.md` records the manifest-only change.
