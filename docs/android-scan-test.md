# Android Scan device test — 2026-12-17

Device: Moto g 5G (2024), Android 15, Qualcomm Adreno 619. Installed the debug APK built with `scripts/build-android.ps1 -DebugBuild` and launched `org.visibledave.brain/.MainActivity` with boolean intent extra `scan=true`.

## Latest shader-workaround retest — passed

Scan now reaches LIVE on the same Moto g 5G / Adreno 619. Both former compiler crash points were passed. The final APK remained running through several minutes of interaction, rotation and video playback without another native crash.

Verified on the final installed build:

- Chamber animation and fractured surfaces render.
- All three linked MRI views render in DICOM mode.
- Clicking MRI updates the other slices and corresponding scanner heads.
- Dragging the sagittal scanner head changed its slice from 50% to 90%.
- Dragging within sagittal MRI changed transverse/coronal slices to 38%/24%.
- Landscape renders the chamber beside the three MRI panels; rotating back preserves the scene.
- Both official YouTube players run alongside the chamber. A sample showed video 2 unmuted at volume 100 and video 1 playing a random clip muted at volume 0. Automatic turns were observed; manual Next track reversed the roles and resumed each saved song position.
- Pause videos leaves both players paused and muted. Offscreen players also pause, as intended.

The shader fix is in the adjacent Nightshade checkout: culling now projects corners from four vectors without passing arrays to helpers; animation helpers receive the specific fields or matrix columns they use instead of whole buffer structs/matrices. Direct buffer-field reads avoid copying larger records. All culling and skeletal-animation stages remain installed.

Android head dragging additionally needed raw touch contacts routed to Scan's existing drag handlers; the mouse-only path was not handling touch movement.

A portable copy of the two shader changes is saved at `vendor/patches/nightshade-adreno-shaders.patch`. It applies to the adjacent Nightshade upstream commit `630c74c973f1f1e047123f2fb3090be5a26ba6b9`; it is already applied in this workspace. The lockfile also selects Windows 0.62.2 for gpu-allocator so its Direct3D types match wgpu-hal during desktop validation.

Validation: Android debug build and APK checks passed; the desktop GPU fracture/reroll regression passed with the changed shaders; all three playback-state JavaScript tests and diff whitespace checks passed.

Limitation: initial shader compilation on this phone is slow and can take minutes before LIVE appears. This was a device smoke test, not a long-duration or full skeletal-animation correctness test. Small portrait layouts scroll; a player moved into an offscreen MRI slot pauses until visible again.

Evidence: `inspection/android-scan-test/column-arguments-later.png`, `head-drag-fixed.png`, `mri-drag-fixed.png`, `landscape.png`, `live-both-playing.png`, `live-both-playing.json`, `live-handoff.json`, `live-paused.json`, and `desktop-shader-test.log`.

## Earlier test history

### Initial Scan view — failed

The Scan page opens, but the chamber never reaches its first rendered frame. The scan worker crashes inside Qualcomm's Vulkan compiler while creating the mesh culling compute pipeline (`MeshPass::new`, `constructor.rs`, `build::compute`). The native stack ends in `vkCreateComputePipelines` / `/vendor/lib64/libllvm-glnext.so`, SIGSEGV at address 0x8. The final reproduction used approximately 399 MB RSS. This blocked the initial test; the subsequent shader changes and passing retest are described above.

Earlier runs also hit Android low-memory termination and a graphics pipeline compiler crash. Changes made while testing:

- Skip the automatic anatomy demo when Android launches directly into Scan.
- Start Android Scan at 320 × 180 and cap its render resolution at 640 pixels.
- Use mobile texture-array and shadow-atlas budgets, portable material arrays and compact materials in the adjacent Nightshade checkout.
- Compact Android shader modules before submitting them to the driver. This did not resolve the remaining compute compiler crash.

OpenGL ES was investigated, but Nightshade requires `INDIRECT_FIRST_INSTANCE`, which this phone's GLES backend does not expose. Experimental GLES selection and culling shader rewrites were removed. The final build uses Vulkan and the original culling shader.

## Both reference videos — short playback and controls passed

On-device WebView inspection verified the actual official YouTube players, not mocks:

| Check | Observed result |
| --- | --- |
| Both videos load | Both player APIs ready; expected video IDs and playable metadata |
| Video button | `IXRrc9gljB0` playing, unmuted, volume 100; `RFglU47Mxyg` playing a random clip, muted, volume 0 |
| Next track | Second video playing unmuted at volume 100; first video playing a muted random clip; first song position retained separately |
| Pause videos | Both players paused (`getPlayerState() == 2`), muted, volume 0 |
| Background app | Both controllers suspended; both players paused, muted, volume 0 |
| Successful embeds | No app fallback links displayed |

Fixed invisible Android players by using a separate non-focusable `PopupWindow` surface for each retained WebView. NativeActivity owns its main window surface, so ordinary child WebViews could load and play while remaining invisible beneath the native rendering. Overlay windows move with the DICOM slots, dismiss on hide/pause and restore on resume. WebView debugging is enabled only for debuggable builds. Player panels include space for the 200 × 200 minimum viewport and their slice header.

The initial test was limited to short controls because startup crashed. The latest retest above covers the repaired Scan path; prolonged background/resume and a long-duration soak remain outside this test.

## Build and evidence

Android debug build and APK native/dependency/class checks passed. All three JavaScript playback-state regression tests passed; `git diff --check` passed.

Local evidence is under `inspection/android-scan-test/`: `started.json`, `initial-playback.json`, `handoff.json`, `paused.json`, `background.json`, `playing.png`, `handoff.png`, and `final-crash.log`. The initial test left the phone on its home screen with both players stopped. The latest retest leaves Scan paused with its videos stopped.
