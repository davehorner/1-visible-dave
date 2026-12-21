# Visible Dave — Rust / GPUI brain viewer

A GPUI viewer that embeds the 124 MRI DICOM files and calculates the brain surface on the receiving machine. It reads the images with **dicom-rs** (`dicom-object` 0.10.1) and runs marching cubes in Rust, constrained by a compact native MRI brain mask shared with the registered atlas. No precomputed STL is required at runtime.

## Atlas structure tour

Open the [interactive tour](https://dave.thehorners.com/1-visible-dave/?tour) or choose **Tour** in the view bar. It starts with **All (No broad tissue)**, linked MRI slices enabled, and crosshairs hidden.

| Desktop: registered structures and linked MRI | Phone: stacked 3D and MRI views |
| --- | --- |
| [![Atlas tour on desktop, showing All (No broad tissue) and the matching sagittal MRI overlay](docs/images/atlas-tour-desktop.png)](docs/images/atlas-tour-desktop.png) | [<img src="docs/images/atlas-tour-phone.png" alt="Atlas tour running in Android Chrome with the same default selection and linked MRI" width="250">](docs/images/atlas-tour-phone.png) |

Actual desktop and Android Chrome screenshots, December 10, 2026. See [tour controls and STL exports](#tour-controls-and-stl-exports) below.

| Linked DICOM slices and registered atlas | Atlas colors on the 3D quarter cut |
| --- | --- |
| [![Current desktop DICOM viewer with atlas overlays on sagittal, coronal and axial MRI slices and a linked 3D cutaway](docs/images/atlas-dicom-view.jpg)](docs/images/atlas-dicom-view.jpg) | [![Current desktop Cutaway showing registered atlas colors on both exposed brain faces and semitransparent skin](docs/images/atlas-cutaway-view.jpg)](docs/images/atlas-cutaway-view.jpg) |

Current desktop screenshots (December 9, 2026): shared atlas labels appear in
the MRI panels and on the exposed 3D brain surfaces. The camera-facing half of
the skin is 50% transparent. Click either screenshot for full size. See
[Brain regions](#linked-dicom-viewer) for the registration target and atlas sources.

| Integrated skin, skull and brain | Detailed intensity-derived brain |
| --- | --- |
| [![Current WASM integrated cutaway with independent camera views](inspection/wasm-all-layers.jpg)](inspection/wasm-all-layers.jpg) | [![Current WASM detailed brain surface with visible folds](inspection/wasm-brain.jpg)](inspection/wasm-brain.jpg) |
| **Skull — Rust MRI segmentation** | **Skin / outer head** |
| [![Current WASM MRI-segmented skull surface](inspection/wasm-skull.jpg)](inspection/wasm-skull.jpg) | [![Current WASM skin surface](inspection/wasm-skin.jpg)](inspection/wasm-skin.jpg) |

Screenshots from the current published WASM viewer (December 6, 2026), showing independent animated views with controls hidden. Click an image for full size. The brain is the detailed intensity-derived STL choice; skull segmentation is unvalidated. Source MRI slices and extraction checks remain in [the inspection folder](inspection/).

The [native release workflow](docs/releases.md) builds Android APK, Windows EXE and macOS DMG downloads with checksums and Sigstore signatures. Android release signing uses a persistent key configured once through the setup script.

Windows has a portable edition without Bonjour and an edition with automatic discovery that requires Bonjour (`dnssd.dll`) installed separately. Our downloads do not redistribute Apple's Bonjour DLLs or installer; see the [Windows runtime notes](docs/releases.md).

The default view combines **skin, the MRI-segmented skull, and the detailed brain surface** in a registered cutaway. The skin is brown, the skull is gold, and the brain shows registered region colors in DICOM/Cutaway. **Coarse extraction mask** shows the locally computed approximate extraction boundary, using intensity thresholds, physical-distance morphology, connected components, Gaussian filtering and hole filling. Detailed brain reconstruction and the brain cap texture use the same offline MRI-derived anatomical support, avoiding extra tissue outside the brain. The earlier Python/ITK outputs remain in `exports/` as references.

In **All layers (cutaway)**, **Download scene STL (mm)** exports skin, skull and brain together at the current cutaway setting, with closed cut surfaces. **Download detailed brain STL (mm)** remains available separately; from the coarse-mask view it switches to the detailed brain surface. The skin and skull views each offer their own full-surface STL download. It preserves every triangle without decimation, uses life-size millimeter coordinates, and names the file `brain-intensity-derived-threshold-28-life-size-mm.stl` (with the current threshold). The coarse mask is an extraction boundary, not the recommended print surface. Detail remains limited by the original 1 x 1 x 1.5 mm MRI sampling. A GitHub repository button opens the source from the viewer.

## View navigation and controls

**Scan** opens the desktop Nightshade scanning chamber: a looping red scan,
irregular skin fractures that change each loop, separating anatomical layers,
surface point cloud, and linked MRI monitor.
Launch with `visible-dave --scan` or `visible-dave '?scan'`. See the
[chamber guide](docs/scanning-chamber.md) for controls, local dependency
setup, and renderer inspection. Scan and Printer run on desktop, web, and Android.

[Chamber 05 / CHARM](docs/charm.md) follows Supernova. Explore the eyes, skin
and subcutaneous fat individually or side by side. **All labels** opens the
full local segmentation catalog with linked MRI overlays.

The compact scan monitor links transverse, sagittal, and coronal MRI to draggable
scanner heads. **Printer** prepares the current fractured/split surfaces for a
custom bed, with skin wall thickness, part rotation, multiple plates, nine-head
assignments, per-plate Layout/3D/Both previews, and STL exports (compressed ZIPs on web and Android). Skin shards are rebuilt as closed printable volumes;
export blocks shards that fail manifold, winding, or volume checks. See [print-bed preparation](docs/printing.md).

The interface uses GPUI Kit 0.13 with a shared dark theme, keyboard-focusable
buttons, active view tabs, and an indeterminate loading indicator. The persistent
**Scene / Cutaway / Skin / Skull / Brain** selector stays visible with controls
collapsed and in the cutaway view, on desktop and narrow screens. **Controls**
opens rendering, music, export, and advanced anatomy options. View switches update
the browser URL without a page reload and preserve other query settings and the
music pairing fragment.

The Android APK starts the continuous demo and music automatically on launch.
Web entry URLs without view parameters (or `?demo`) start the demo; direct view
URLs such as `?cutaway` open that view without autoplay.

## Interactive cutaway

Open `?cutaway` to show skin, skull, and brain with a front quarter removed
through all three layers. It rotates continuously and sweeps through all four quarters, closing the cut before changing sides. Manual interaction pauses motion; it resumes after eight seconds of inactivity.
The camera-facing half of the skin is 50% transparent in Cutaway and the linked
DICOM 3D view, keeping the head outline visible while revealing the inner layers.

- **Left-drag** moves the side cut horizontally and the front cut vertically.
- **Right-drag** rotates. **Shift-drag** pans; the wheel zooms.
- **Drag: slice / Drag: rotate** changes the primary drag tool, including touch.
- **Model**, **DICOM**, and **Both** choose colored tissue sections, grayscale MRI
  sections, or a blended overlay on the two exposed faces. Outer surfaces stay visible.
- **Reset quarter** restores centered cuts; **Fit view** reframes the head.
- **All layers view** returns to the regular viewer.

The MRI is sampled from the embedded DICOM volume using its patient origin,
orientation, and spacing. Oblique patient coordinates are preserved. Display uses
an intensity window of 0–176 and linear interpolation; phone previews sample at
half resolution. Tissue colors use the same approximate segmentation fields as
the meshes, including the unvalidated skull segmentation. Slicing updates GPU
planes without reconstructing the surfaces. This view does not change STL exports.

Native entry point: `cargo run -p brain-viewer -- --cutaway-view`.
To render a preview, use `--render inspection/cutaway.png --cutaway-view`, optionally
with `--slice-surface model`, `dicom`, or `both`.

## Linked DICOM viewer

Open `?dicom` or `?DICOM` (or use the **DICOM** navigation button) for four panels: sagittal, coronal and axial MRI reslices plus one 3D cutaway. These use the embedded MRI series and the same physical registration as the cut surfaces.

- Scroll over a DICOM panel, or use its minus/plus buttons, to move that slice.
- Click or drag its crosshair to move the other two planes.
- The 3D cutaway follows all three planes, including a horizontal axial cut. Dragging the cutaway updates the DICOM crosshairs too.
- **Center slices** returns all three planes to their midpoint. Right-drag the 3D panel to rotate; hold both left and right buttons while dragging to pan. Left-drag moves the cut planes.

The DICOM view opens directly without demo autoplay. Native builds also accept `--dicom-view`.

**Brain regions:** DICOM and Cutaway show offline-registered Harvard–Oxford and
Diedrichsen cerebellar atlas colors. In DICOM, tap a slice or exposed 3D region to show its
name and highlight it. Cutaway shows the colors without naming a single region. The **Brain regions** controls toggle colors
and, in DICOM, clear selection. The subject MRI is registered to matching MNI152 space
offline, and discrete atlas labels are inverse warped onto the original DICOM
grid. These are atlas estimates; source left/right orientation remains unverified.
Registration includes a final 1 mm nonlinear level. Conservative native MRI
white-matter segmentation fills unassigned gaps under its own tissue label,
preserving existing atlas regions.

The registration target is **FSL's MNI152 T1 1 mm brain template**, matched to
the **Harvard–Oxford cortical/subcortical** and **Diedrichsen cerebellar
(MNI152 FNIRT)** maximum-probability atlases at a **25% probability threshold**.
The offline pipeline uses **SynthStrip** for brain extraction, **ANTsPy affine
+ SyN** for registration with a final 1 mm refinement, **SimpleITK N4** for bias
correction, and seeded **Atropos** for native white/gray matter gap filling.
The embedded map supports **147 nonzero region/tissue IDs**, including 28
cerebellar regions and two separate native MRI tissue estimates. The same labels
color the linked DICOM slices, exposed cut faces, and 3D brain surface; uncertain
areas can remain unassigned. Registration does not increase the acquired MRI
resolution of 1 × 1 × 1.5 mm.

[![Native MRI slices above registered atlas colors and the brain extraction boundary below](docs/images/atlas-frontal-label-review.png)](docs/images/atlas-frontal-label-review.png)

Native MRI slices at three frontal levels (top), with registered atlas/tissue
colors and the extraction boundary (bottom). These are offline quality-review
images of the data embedded in the viewer, rather than screenshots of the older
published viewer shown above.

See [atlas provenance, license, and rebuilding instructions](assets/atlas/README.md).
For the complete offline workflow, extraction-mask review, seeded tissue
classification, tests and app rebuild commands, see the
[atlas pipeline guide](docs/atlas-pipeline.md). **Brain mask NIfTI** in the
DICOM/Cutaway controls downloads the exact native mask embedded in the viewer.
During DICOM demo playback, the region name follows the moving cut intersection;
manual selections remain fixed when playback is paused.

## JavaScript cinema scripts

Open **`?editor`** (desktop: `--editor`) for the separate GPUI Kit docked shot
editor. Capture with **Add keyframe**, arrange named sections,
set transition/hold times, and preview a section or the whole sequence. Movement
and appearance can be updated independently. Generate/copy an executable script
with named parameters, or copy project JSON to keep an editable backup. Drafts
autosave locally. See the [shot editor guide](docs/shot-editor.md).
Camera direction presets (Orbit, Swirl, Push in, Pull back, Pan, and Crane) keep
shots moving like a film, independently of transitions between keyframes.

Expanded controls and the model share a vertically scrollable page. The model keeps a substantial viewport height, so scroll down to bring it into view. With controls expanded, the wheel scrolls the page; Ctrl+wheel zooms the 3D view (or moves a DICOM slice). The status bar stays fixed.

A persistent bottom status bar shows preparation/loading, demo state, current view and triangle count. On the web, an entry URL without query parameters or with `?demo` automatically starts the demo after preparation. Other query URLs (for example `?cutaway`) open the requested view without autoplay. The Demo button remains available in every view.

The demo is approximately five and a half minutes long, includes the integrated Scene with animated layer cuts and linked DICOM sweeps, and repeats continuously; its controls show the loop number. Pause and Stop remain available.

The **Demo** button before Scene runs the shared `scripts/cinema-demo/timeline.js` sequence. In the browser, JavaScript queues commands into the Rust/WASM cinema player; on native builds with scripting enabled, GPUI Shell runs the same sequence. Web playback does not embed GPUI Shell or QuickJS. Demo can be queued during upfront preparation and starts when the views are ready.

Build with the opt-in **scripting** feature to run JavaScript through GPUI Shell
0.13. The normal web and mobile builds do not include Shell or its JavaScript VM.

```powershell
cargo run -p brain-viewer --features scripting -- --script scripts/cinema-demo/main.js
# After building, scripts can change without rebuilding Rust:
./target/debug/visible-dave.exe --script scripts/cinema-demo/main.js
```

The native sample wraps the shared timeline in a GPUI Shell `View`. Its `init()` queues presentation commands from
`visible-dave`; Rust then plays them in order. Ordinary JavaScript functions,
loops, and calculations can generate the shots. The playback clock waits for
upfront view preparation, model loading and pauses; interpolation and rendering stay in Rust.

| Command | Meaning |
| --- | --- |
| `view(name)` | `scene`, `cutaway`, `dicom`, `skin`, `skull`, `brain`, or `mask` |
| `quarterTour(seconds = 48)` | In Cutaway, rotate and sweep all four quarters, alternating atlas colors, grayscale MRI, and both every 12 seconds |
| `aspect()` | Read the viewport width/height ratio for responsive scripted layouts |
| `model(name, x, y, z, rx = 0, ry = 0, rz = 0, scale = 1, seconds = 0, openTop = 0, ghost = 0)` | Animate skin, skull or brain independently; translations in mm, rotations in radians |
| `camera(yaw, pitch, zoom, seconds = 0)` | Set or smoothly move the camera; angles are radians |
| `shot(yaw, pitch, zoom, side, front, seconds = 0)` | Animate camera and both cut planes together |
| `pan(x, y, seconds = 0)` | Move the projection center in viewer units |
| `cut(side, front, seconds = 0)` | Move both cuts; positions range from −0.98 to +0.98, with 0 centered |
| `surface(mode)` | `model`, `dicom`, or `both` on the exposed faces |
| `wait(seconds)` | Hold the current shot |
| `caption(text)` | Set the presentation caption |
| `dicomShot(yaw, pitch, zoom, sagittal, coronal, axial, seconds = 0)` | Rotate the 3D cutaway while moving the linked DICOM planes |
| `sceneShot(yaw, pitch, zoom, cutaway, seconds = 0)` | Animate the Scene camera and layer cutaway together; cutaway is 0-100 percent |
| `slices(sagittal, coronal, axial, seconds = 0)` | Animate all three linked DICOM planes; positions range from -0.98 to +0.98 |
| `repeat()` | Repeat the whole timeline until paused or stopped |

`shot`, `cut` and `surface` require the Cutaway view. Camera zoom is 0.25–3; pitch is
−1.56–1.56 radians. Durations are 0–600 seconds per cue. Programs are limited to
2048 validated cues; a bad script reports an error without playing partial cues.

Layer and surface changes crossfade over 0.7 seconds. Camera framing carries across layers, and the sample uses timed camera moves instead of instant resets. Playback waits for the incoming frame and fade before advancing. With Controls collapsed, the demo keeps a fixed viewport; Stop restores the normal view tools.

The cinema bar offers **Pause / Resume**, **Replay**, **Edit script**, and **Stop**. Direct camera or cut changes pause the program; choosing a view tab stops it. Replay uses the loaded program. Edit script opens a JavaScript code editor and pauses playback. **Run changes** validates and restarts browser playback with the edited timeline, keeping changes in this tab until refresh. Native scripting builds show the source path and **Save and run**. Errors remain visible in the editor so they can be corrected; Cancel returns to the previous program. Cinema playback uses one viewport except for the linked DICOM section and leaves the final view visible for non-looping scripts. Movie export is not implemented.

GPUI Shell generates editor declarations beside the script; these are ignored by
Git. The host exports only the presentation commands, without filesystem,
network, or process grants to the script.

## Music with e_midi

The workspace vendors [zeroconf 0.18.0](vendor/zeroconf/VENDOR.md) with an Android
NSD backend for the network-playback work. Its standard Rust registration and
discovery interfaces wrap Android's NsdManager; the app packages and initializes
the crate's Java bridge. The root Cargo patch selects this copy for dependencies
that use zeroconf. LAN playback is an opt-in native prototype.

Open **Show controls**, choose a song, and tap **Play**. **Pause**, **Mute / Unmute**,
and **Vol − / Vol +** control playback independently of the camera animation.
Audio is off initially. The browser pauses local audio when its tab is hidden;
joined playback and BLE clock probes continue in the background.
Native Android continues music in the background with exempt media Play/Pause
notification controls that remain available while paused. Its process-wide player and single-mesh cache preserve playback
and the loaded surface when the viewer activity is recreated.

The viewer uses e_midi `0.5.3` from crates.io with the Postcard session codec.
Update LAN, browser and BLE participants together. Default features are disabled. WASM enables `web-network`, desktop enables `audio-ipc`
and `network` (optional Bonjour discovery), and Android enables `zeroconf-discovery`. The catalog
contains three Joplin pieces, twelve short effects, and five Pd arrangements
when the optional `pd` feature is enabled. Parsing, synthesis and
network playback live in e_midi, with at most 32 PCM/Web Audio voices and no
SoundFont download.

Music and PD are enabled alongside Scan by default. Cargo resolves `gpui-pd` 0.1.9,
`pd-runtime` 0.1.6 and `pd-engine-sys` 0.1.5 from crates.io.
Help catalogs load only when opening
Help or using its search control; download errors stay in the editor console
and the next help request retries. Help patch/media packs load on opening an item.

For native LAN music, choose **Host LAN** on the desktop and **Join LAN** on the
phone. Once the guest is ready, **Play together** starts the selected song on
both. **Trade bars** alternates score-defined bars between host and guest;
**Pause together** pauses both. The host plays odd-numbered bars and the guest
plays even-numbered bars. [Network music details and live tests](docs/network-music.md)
explain timing, background playback and the current prototype limits.

**Perform groups** uses the actual `up:` / `down:` MIDI parts: assign devices to
Group A or B, select Full score or a part for each group, and perform an
**A → B → All** cycle. Each cue defaults to four score bars. Multiple devices
can belong to a group; matching parts play in unison during All, while upper
and lower parts combine as an ensemble. Group/part changes apply on the next start.

The WASM viewer can join the same groups through e_midi's WebSocket gateway.
On a native participant, choose **Copy browser join link**, open that link in
the browser, then tap **Join groups** to enable audio. Choose **Next group A/B**
before the host starts **Perform groups**. Browsers use the same score parts,
bar boundaries and scheduled cues as desktop and Android; no audio is streamed.
Once ready, WASM offers **Play together**, **Trade bars**, **Perform groups**,
and **Pause together** as requests to the native host, with acceptance or rejection
shown in the viewer. The host validates and schedules every shared action.
New phone and browser participants automatically catch up to an ongoing shared
song after clock synchronization and a two-second scheduling buffer. Existing
players keep playing; group parts and turns stay aligned to the current score bar.
See [browser joining and connection limits](docs/network-music.md#browser-participants).

The always-visible music badge identifies **this device's group, current bar,
cue, score part and pitch**. A green dot means its output is enabled for the
current turn; gray with **Waiting for turn**, **Muted**, or **Stopped / ready**
explains silence. This reflects the playback schedule, not microphone feedback.
Source MIDI tracks `up:` and `down:` appear as **Upper part (higher notes)** and
**Lower part (lower notes)**. **This device pitch** cycles Original → +1 octave
→ −1 octave independently on each device through e_midi. For an audible identity
check, leave desktop original, set phone +1 octave and browser −1 octave; timing
and group turns stay unchanged. Return all to Original for same-pitch unison.

Desktop JSON IPC now uses iceoryx2 **0.10.1** with service **`e_midi_events_v010`**
to avoid incompatible 0.7 shared-memory descriptors. Clients must upgrade together.
The typed `MidiNoteEvent` payload is separate from the JSON service. Android uses
Zenoh for network commands; cross-process shared-memory IPC is not enabled.

## Separate layer views

| View | Browser link | Download |
| --- | --- | --- |
| All three layers (default cutaway) | [Integrated head](https://dave.thehorners.com/1-visible-dave/) | Scene STL at the current cutaway |
| Skin / outer head | [Skin: `?skin`](https://dave.thehorners.com/1-visible-dave/?skin) | `skin-mri-derived-life-size-mm.stl` |
| Skull (Rust MRI segmentation) | [Skull: `?skull`](https://dave.thehorners.com/1-visible-dave/?skull) | `skull-mri-life-size-mm.stl` |
| Detailed brain | [Brain: `?brain`](https://dave.thehorners.com/1-visible-dave/?brain) | `brain-intensity-derived-threshold-28-life-size-mm.stl` |

These query URLs select viewer modes, not server-generated STL responses. All geometry is calculated locally. No recognized layer flag, or multiple layer flags together, selects the integrated view. The layer buttons also work on desktop and Android.

Skin is an approximate outer-head boundary obtained with intensity thresholding, morphology, hole filling and smoothing. **Skull** uses the Rust MRI intensity/morphology segmentation described below, including in the default integrated view; the previous distance-based cranial envelope has been removed. The segmentation is unvalidated and may misclassify sinuses, skull base, neck and thin bone. All three layers retain their shared DICOM patient geometry; the cutaway affects the scene preview and scene STL export. Individual layer downloads contain complete surfaces, without the scene cutaway. The older `?skull=experimental` URL remains an alias for `?skull`.


## Printing at life size

At the default **28% intensity threshold**, the detailed brain STL measures approximately **135.1 × 187.7 × 157.6 mm** (**13.5 × 18.8 × 15.8 cm**, or **5.3 × 7.4 × 6.2 inches**).

Import the STL into your slicer with units set to **millimeters** and print at **100% scale** for life-size proportions. Check that the imported dimensions match those above before slicing; rotating the model can change their displayed order. Dimensions can vary when you change the intensity threshold.

The **1 × 1 × 1.5 mm** MRI sampling describes the size of each source voxel, not the overall model dimensions.

## Run

GitHub repository: <https://github.com/davehorner/1-visible-dave>.

The GitHub Pages workflow builds the WASM app on pushes to `main` and deploys it under `/1-visible-dave/`. The intended site URL is <https://davehorner.github.io/1-visible-dave/>. In the repository's **Settings → Pages**, the build source must be **GitHub Actions**. Publishing this build also makes its embedded DICOM data publicly downloadable; the browser calculates the mesh locally, but the MRI bytes are part of the downloaded application.

To reproduce the Pages build locally:

```powershell
pwsh -File scripts/build-web.ps1 -ReleaseBuild -PublicUrl /1-visible-dave/ -OutputDirectory dist/pages
```

### Desktop

```powershell
cargo run -p brain-viewer
# Optimized build:
cargo run -p brain-viewer --release
```

The [native release workflow](docs/releases.md) builds the Windows EXE, Android APK,
and separate macOS DMGs for Apple Silicon and Intel. macOS app bundles are ad-hoc
signed; downloads receive Sigstore signatures, with no Apple notarization yet.
Windows is the desktop target tested in this workspace. macOS packaging includes
a CLI startup test on macOS runners; GUI/audio behavior still needs Mac testing.
The GPUI platform dependency also supplies a Linux backend.

Windows downloads include a **portable EXE without Bonjour** and a separate
Bonjour-enabled edition for automatic LAN discovery. Local Windows builds are
portable by default; add `--features bonjour` to enable discovery. In the portable
edition, copy `tcp/HOST:7447` and use **Join copied address** for shared playback.

### Browser / WASM

Requires the `wasm32-unknown-unknown` Rust target, Trunk, and a browser with WebGPU enabled. Serve on localhost or HTTPS.

```powershell
rustup target add wasm32-unknown-unknown
pwsh -File scripts/build-web.ps1 -Serve
# Or create static files in dist/web:
pwsh -File scripts/build-web.ps1 -ReleaseBuild
```

The application, DICOM decoding, brain masking, surface extraction, STL generation, UI and renderer are Rust compiled to WASM. The bundled reconstruction worker contains the original DICOMs; JavaScript starts each worker and transfers its results. There is no model-processing server. The browser build uses GPUI's single-threaded web platform plus a separate disposable worker for reconstruction, and does not require cross-origin isolation headers or shared WASM memory. This version requires WebGPU; it does not provide a WebGL fallback.

### Android

Arm64 APK using GPUI Mobile, Vulkan and NativeActivity. Requires Android API 26+, a Vulkan-capable device, Android SDK platform 35, NDK 28.2.13676358, and JDK 17 or newer. The PowerShell script detects the SDK and Android Studio's JDK on Windows. Set `ANDROID_HOME`, `ANDROID_NDK_HOME`, and `JAVA_HOME` to override.

```powershell
pwsh -File scripts/build-android.ps1 -CheckOnly
pwsh -File scripts/build-android.ps1
# Debug Rust build with faster compilation:
pwsh -File scripts/build-android.ps1 -DebugBuild
```

On narrow screens, the viewer uses a compact header with the main layers, cutaway and export controls. **More** reveals the remaining view and threshold controls.

The script builds the native Rust library, copies it into the Gradle project, and packages `android/app/build/outputs/apk/debug/app-debug.apk`. Gradle's debug APK is development-signed. No device installation is performed automatically. GPUI Mobile is an experimental upstream backend; device behavior needs validation on the intended hardware.

## Animation, WebP and responsive views

**Animate starts on by default.** Each view follows its own looping camera tour with orbit, elevation changes, zoom and framing movement. Tall portrait windows stack three views vertically. Other narrow windows show one view; windows at least 1050 logical pixels wide show two side by side, and at least 1700 show three. Anatomy selection is shared; each view has its own camera, cutaway, animation toggle and manual framing.

Controls start hidden. **Show controls / Hide controls**, next to **GitHub**, restores or collapses the controls and gives the views the remaining window space.

Under **Show controls → Rendering**, choose a preview budget. **Automatic** needs no query parameters: touch browsers use a 480-pixel maximum render edge and up to 10 FPS; desktop uses 800 pixels with multiple views (1000 with one) and up to 20 FPS. **Low memory** uses 480 pixels / 10 FPS, **High FPS** uses 480 pixels / up to 30 FPS, and **Sharper preview** uses the desktop pixel budget / 20 FPS. The browser remembers your selection; choose Automatic to restore device defaults. These settings change preview pixels and cadence, not reconstruction or STL resolution. The existing `?detail=full` geometry override remains available.

Camera tours advance independently while a shared GPU render batch is in flight, so interacting with one view does not suspend the other views' animation clocks. Actual frame rate depends on device load. Lower preview budgets reduce rendering pressure but cannot guarantee recovery from Android terminating the browser process for low memory.

Click a view's title or interact with its scene to select it. Main controls and exports apply to the selected view. Manual adjustments pause that view's tour. After **8 seconds without interaction**, it resumes from the adjusted camera position and smoothly returns to fitted framing over 2 seconds. **Animate: off** keeps the view paused until enabled again. **Reset view** restores centered framing. Automatic tours and WebP exports fit the complete model inside the camera frame; manual camera controls remain free.

**Export animated WebP** renders the selected view as a **12-second, 10 fps, infinitely looping lossless WebP** with scene colors, lighting and cutaway, without UI controls. The output-size button cycles between **320 × 240 small preview (default)**, **640 × 480 preview**, **1080 × 1350 portrait**, and **1080 × 1080 square**. Frames are rendered and encoded sequentially in Rust, including in WASM; no recording service or Python is required. Export renders a complete tour from the selected view's current framing, even when live animation is paused. Desktop prompts for a file, WASM downloads it, and Android saves to the app's files directory and provides **Open export** / **Share export** buttons. The latest saved export remains available after restarting the app.

In the browser, export once and then use **Copy WebP** to copy the completed animation where supported. Browsers may only support a `web image/webp` custom clipboard format; other apps may paste the accompanying PNG still instead. **Copy still PNG** explicitly copies a nonanimated first frame. Clipboard access requires HTTPS (or localhost) and browser permission. Use the downloaded `.webp` file when preserving animation matters.

- One finger or left mouse drag: orbit.
- Two fingers: pinch to zoom and move together to pan.
- Shift-drag or right mouse drag: pan on desktop.
- Trackpad pinch: zoom; Shift + scrolling: pan. Two-finger touch gestures pinch and pan.
- Mouse wheel: zoom toward the pointer in the selected view. Zoom buttons zoom toward the center.

On Android and WASM, a scene-only raw-touch bridge handles multiple contacts because the pinned GPUI portable recognizer does not implement pinch. Contacts on ordinary controls retain GPUI tap handling. The GPUI Mobile submodule is unchanged.

```powershell
cargo run -p brain-viewer -- --webp exports/scene-camera-tour.webp --all --cutaway 50
```

## Controls

- Drag with the mouse or one finger to orbit.
- Scroll, or use **Zoom + / Zoom −**.
- Choose side, front, top or bottom views.
- **Move light** changes illumination to reveal surface structure.
- In **All layers**, **Cutaway − / +** adjusts the cut in 5% increments. The default and **Reset cutaway** use **25%**, retaining the nose while exposing the inner layers. **No cutaway** shows complete layers, and **Hide outer layers** leaves the whole brain visible.
- **Download scene STL (mm)** exports the combined scene at the selected cutaway. Skin and skull are reconstructed with closed cut surfaces; the brain is kept whole. STL contains geometry without the displayed layer colors, as nested bodies rather than a Boolean-unioned single solid. Use millimeters and 100% scale in your slicer.
- **Facets** toggles flat triangle shading; it does not alter mesh geometry.
- **All layers / Skin / Skull / Detailed intensity surface / Coarse extraction mask** changes the surface calculated from the DICOM volume.
- **Threshold − / Threshold +** regenerates the tissue surface at a different intensity threshold.
- **Recalculate** rebuilds the mesh locally. Desktop and Android reuse decoded images and masks. WASM starts a fresh worker for each reconstruction so those caches are released afterward.
- **Download detailed brain STL (mm)** exports the detailed brain geometry, switching from the coarse-mask view if necessary. Skin and skull views export their respective complete surfaces. Desktop opens a save dialog, WASM downloads the file, and Android saves to the app's external-files directory (or internal-files directory if external storage is unavailable).

The physical extent is shown in millimeters. The renderer centers the object for viewing and divides coordinates by 100 internally; it does not change the stored STL files or their physical scale. Anatomical left/right remains unverified because the original series geometry was synthetic.

## Structure

| Path | Responsibility |
| --- | --- |
| `crates/viewer-core/build.rs` | Losslessly packs the original DICOM files into the binary at build time |
| `crates/viewer-core/src/volume.rs` | dicom-rs decoding, slice sorting and patient geometry validation |
| `crates/viewer-core/src/segmentation.rs` | On-device approximate brain extraction |
| `crates/viewer-core/src/reconstruction.rs` | On-device marching cubes at native image sampling |
| `crates/viewer-core/src/mesh.rs` | Mesh connectivity, normals, physical dimensions, binary STL serialization and import |
| `crates/viewer-core/src/renderer.rs` | Shared wgpu depth-buffered 3D rasterizer and camera |
| `crates/viewer-core/src/brain.wgsl` | Shared smooth/facet shading and directional lighting |
| `crates/viewer/src/ui.rs` | GPUI controls, event handling, on-demand image updates |
| `crates/viewer/src/lib.rs` | Desktop, WASM and Android GPUI entry points |
| `crates/viewer/src/web_worker.rs` | Browser worker lifecycle, mesh transfer and STL download |
| `crates/reconstruction-worker/` | Disposable Rust/WASM reconstruction and STL jobs |
| `data/visibledave-SAGITTAL_wrapped_spaced_fixed/` | The embedded DICOM source series |
| `android/` | NativeActivity host, read-only export content provider, and Gradle packaging |
| `web/` | Trunk entry page and reconstruction worker bootstrap |

The portable GPUI integration renders the mesh with wgpu into an offscreen texture and transfers RGBA pixels into a GPUI image. Frames are requested for active tours or when camera, lighting, model or shading changes. Live tours target up to 20 updates per second, with one batch of GPU rendering in flight. This currently incurs a GPU readback and image upload per changed frame; it is not a zero-copy shared-texture integration. Superseded GPUI images are explicitly released from the sprite atlas.

Reconstruction streams marching-cubes slabs into vertex welding instead of retaining a full-volume triangle soup. DICOM decompression is streamed, segmentation scratch arrays are released after their last use, and integrated meshes reserve their final capacities once. Native sampling and STL triangle counts are preserved. The GPU uses 20-byte display vertices (full-precision positions with packed normals/colors), reusable color/depth textures and one reusable readback buffer. WebP export borrows the live renderer instead of allocating a second GPU mesh.

After the first model appears, the application prepares Scene/Cutaway, Skin, Skull, Brain and the mask upfront. Navigation shows preparation progress and becomes available when the pass finishes; scripts wait too. The browser reuses one worker during preparation so decoding and segmentation caches survive across these jobs, then releases it. Prepared views reuse an in-memory LRU mesh cache (192 MiB maximum on desktop, 48 MiB for phone previews and Android; actual allocation follows the models). Keys include layer, brain threshold and preview resolution. Scene and Cutaway share geometry; Cutaway also retains its registered slice volume. Changing the brain threshold triggers another preparation pass. Evicted views or a preparation failure can still require reconstruction. The previous image stays visible while a view prepares. Reloading the application clears this cache; no patient data is persisted.

In WASM, a separate Rust worker owns the MRI volume, segmentation caches and reconstruction scratch memory. Its WASM module is downloaded and compiled once per page session, then shared with disposable worker instances. Finished mesh ArrayBuffers are transferred into the viewer's bounded cache, then the worker is terminated before GPU upload. STL generation also uses a fresh worker; its transferred STL buffer is downloaded directly without copying it into viewer WASM memory. Success, errors and a five-minute timeout all terminate the worker. Only cache misses pay the decoding/segmentation cost again.

Touch devices automatically use a lighter live preview, sampling every second meshing-grid point along each axis. This reduces the transferred mesh and its CPU/GPU storage; the header identifies the phone preview. **STL downloads always reconstruct at full resolution**, including on phones. Desktop previews retain native detail. For testing or an explicit override, append `detail=phone` or `detail=full` to the URL; the full-detail preview can exceed a low-memory phone's budget. Preview dimensions can differ slightly because of the coarser display sampling; use the downloaded native STL for printing dimensions.

In WASM, loss of either the scene or GPUI display GPU device shows a recovery notice and restarts the viewer with saved layer, camera, threshold and control settings. Before starting GPUI, a bounded readiness check waits for a usable WebGPU adapter/device and verifies a small GPU submission. If Chrome still withholds graphics access, the page keeps a visible **Retry graphics** button instead of attempting initialization against an unavailable GPU. Automatic recovery is limited to two attempts within two minutes, followed by a manual **Retry viewer** button. An Android-killed browser renderer cannot execute recovery code; reload the tab after an “Aw, Snap!” page. For a deliberate device-loss test, open the viewer with `?gpu-test` and click **Test GPU recovery**; this destroys the active test page's GPU devices and exercises the complete recovery path.

The build script compresses DICOM bytes only; it does not calculate masks or meshes. Decoding, masking, marching cubes and STL serialization execute at runtime on desktop, Android or in the browser. Native reconstruction runs on GPUI's background executor. Masking uses a 2 mm in-plane working grid; tissue meshing samples the native 256 × 256 × 124 MRI pixels at 1 × 1 × 1.5 mm. The largest connected surface is retained and coincident generated vertices are welded using a 0.0001 mm grid and neighboring-cell checks to avoid numerical cracks. The embedded series is uncompressed, implicit-VR little-endian, single-channel 16-bit MRI; this is not a general DICOM import application.

GPUI is pinned to official `gpui` 0.3.0 with GPUI Kit/Shell 1.0.0; the local mobile backend uses the same GPUI types. The renderer uses wgpu 31.0.1 and nalgebra-glm 0.21. GPUI Mobile is a submodule at commit `eab9997` from <https://github.com/davehorner/gpui-mobile>, carrying our mobile adaptations of the upstream project. `Cargo.lock` pins the dependency graph. The Inter font is distributed with its SIL Open Font License in `assets/Inter-OFL.txt`.

## Skull segmentation in Rust

Choose **Skull** on desktop, Android or WASM, or open `?skull` in the browser. The Rust core calculates an experimental skull candidate directly from the embedded DICOMs at native **1 × 1 × 1.5 mm** sampling, then extracts both inner and outer mesh boundaries. WASM, desktop and Android share this implementation. No Python, ITK runtime, precomputed skull STL, or segmentation server is needed by the app.

This is an adaptation of the intensity/morphology method described by [Dogdas et al. (2005)](https://pmc.ncbi.nlm.nih.gov/articles/PMC6871678/):

1. Gaussian denoising and an empirical low-signal skull threshold outside the runtime brain mask.
2. Scalp thresholding, physical-distance morphology, hole filling and large-box opening to restrict the search region.
3. Inner and outer skull candidates derived from low/high MRI intensities and constrained by brain/scalp masks.
4. A 4 mm maximum-thickness prior and native-resolution marching cubes, retaining inner and outer surfaces.

This Rust adaptation uses the **Rust brain prior and Gaussian denoising**, whereas the earlier offline experiment used an atlas-based ITK brain mask and ITK curvature diffusion. Their meshes differ. The scan-specific scalp threshold remains 22 intensity units. The brain intensity +/- buttons do not change these skull parameters; **Recalculate skull** runs reconstruction again using the cached segmentation.

The result is **unvalidated**: skull base, sinuses, neck, marrow and thin bone can be misclassified, and the thickness prior can underestimate thicker bone. The default integrated view and the standalone **Skull** view use this same segmentation.

```powershell
cargo run -p brain-viewer -- --render inspection/mri-skull/rust-skull-preview.png --skull
cargo run -p brain-viewer -- --export exports/skull-rust-experimental-life-size-mm.stl --skull
```

## Verification and headless inspection

An offline MRI skull-segmentation experiment is available in `scripts/segment-mri-skull.py`. It uses ITK edge-preserving denoising, the existing ITKSkullStrip brain mask, MRI intensity thresholds, and an adaptation of [Dogdas et al. (2005)](https://pmc.ncbi.nlm.nih.gov/articles/PMC6871678/). It requires the local `inspection/volume.npy`, `inspection/itk-skullstrip/brain-mask-itk.npy`, and Python dependencies under `inspection/python-libs`.

Run `python scripts/segment-mri-skull.py` to write candidate masks, orthogonal MRI overlays and a report under `inspection/mri-skull/`, plus `exports/skull-mri-experimental-life-size-mm.stl`. These generated artifacts remain local and ignored by Git. This earlier Python experiment is a reference for the runtime Rust method. Inspection recovered parts of the cranial vault but showed false positives around the sinuses, skull base and neck, with substantial threshold sensitivity. It is **not a validated anatomical skull or a print-ready result**.

```powershell
cargo test -p brain-viewer-core
cargo check -p brain-viewer
cargo check -p brain-viewer --lib --target wasm32-unknown-unknown
pwsh -File scripts/build-android.ps1 -CheckOnly
cargo run -p brain-viewer -- --inspect exports/brain-high-resolution-life-size-mm.stl
cargo run -p brain-viewer -- --render inspection/rust-tissue-preview.png
cargo run -p brain-viewer -- --render inspection/rust-mask-preview.png --mask
cargo run -p brain-viewer -- --render inspection/integrated-head-preview.png --all --cutaway 50
cargo run -p brain-viewer -- --export exports/scene-cutaway-50-life-size-mm.stl --all --cutaway 50
cargo run -p brain-viewer -- --render inspection/skin-preview.png --skin
cargo run -p brain-viewer -- --render inspection/skull-preview.png --skull
cargo run -p brain-viewer -- --export exports/brain-local-life-size-mm.stl --threshold 28
```

Tests validate the embedded DICOM grid and patient coordinates, physical-distance calculations, reconstruction from the actual MRI, and millimeter STL round-tripping. They require only the checked-in DICOM source series, not the optional reference exports. A headless render exercises the actual GPU shader and readback path used by the GPUI viewport.

The local mask boundary encloses the extracted brain, including some spaces between folds. It is smoother than the intensity-derived MRI tissue mesh. Changing display shading cannot reconstruct folds absent from a mask. Intensity surfaces can include noise and threshold artifacts; they are not a validated cortical segmentation.

The Cutaway and DICOM views include a Remove dropdown for Left front, Left back, Right front, and Right back (patient sides). Download STL exports the current slice positions and selected quarter as capped, full-resolution skin, skull, and brain geometry in life-size millimeters. DICOM horizontal slicing is included in the export.

Web entry points: no query (or `?demo`) starts the cinema demo; browser music waits for Click to play or a Demo click; `?scene` opens the scene directly. The compact blue Play/red Mute button stays beside Controls in every view.

Only the cinema demo preloads the other views. Direct view links and manual navigation calculate views on demand and reuse cached results.

View navigation stays enabled while calculating. Choosing another view immediately cancels the previous web worker and loads the new selection. The Entertainer, Maple Leaf Rag, and The Easy Winners repeat as a local playlist; pause and mute remain under user control.

The demo starts animating the visible Scene while other views prepare. Skin, Skull and Brain reuse the scene's registered geometry rather than rerunning reconstruction. Model transforms affect the presentation only; STL exports keep their physical patient geometry. Cutaway and DICOM views restore aligned layers.

For example, `model("skin", -90, 0, 0, 0, -0.25, 0, 1, 4)` moves skin left by 90 mm and rotates it over four seconds. `model("skin", 0, 0, 0)` restores its pose. The default timeline includes an exploded-layer sequence and reassembly.

The exploded demo and standalone Exploded view face the camera, stack layers vertically on portrait phones and spread them horizontally in wider windows. They lift the brain above the opened skull, lower it inside, close the skull cap, then restore the skin. The camera-facing skin half is 50% transparent during assembly. `model()` accepts optional `openTop` and `ghost` amounts from 0 to 1 after its duration; these display effects preserve source geometry and exports. Scripts can use `aspect()` to choose their layout.

The Exploded navigation button (or `?exploded`) opens the interactive layered model independently of cinema playback. Edit script uses GPUI Kit Base Editor with line numbers, wrapped source, touch scrolling and the phone keyboard; editor and expanded-control gestures bypass the 3D orbit bridge.

Android APKs bundle the same timeline as validated cues generated by `node scripts/compile-android-demo.mjs` during the Android build. Signed Windows and macOS releases include GPUI Shell scripting and materialize the bundled demo in a writable temporary directory, so Demo and Edit script work without a source checkout.

## Music QR pairing

Open **Controls → Music connection → QR pairing** to display or scan a music connection. A native host starts **Host LAN** first; its single QR includes the native TCP address and browser WebSocket address/token. The host advertises a reachable interface address instead of a loopback URL. Camera scanning and QR-image import are available on web, Android, Windows and macOS (Linux uses a V4L2 webcam).

**Join music** connects using the existing network. QR codes carry music connection addresses and the browser pairing token; they do not contain Wi-Fi credentials or configure networks. Devices must already have a reachable connection.

Browsers require HTTPS/localhost for camera access, and OS/browser camera or local-network permissions still apply. Desktop scanning includes a named camera selector. Scanning and decoding happen locally, and camera streams stop when scanning succeeds or the dialog closes.

Android packaging verifies scanner runtime class definitions with `scripts/test-android-apk.py`, catching missing AndroidX classes before installation. QR tests cover transport/image round trips, resampled screenshots, camera cancellation and current-network probing.

## Tour controls and STL exports

Use `?tour` on the web, `visible-dave --tour` on desktop, or **Tour** in the view bar. The tour starts with **All (No broad tissue)** selected. The same registered atlas labels drive the 3D meshes and MRI overlays.

| Structure selection | Included labels | Display and STL download |
| --- | --- | --- |
| **All (No broad tissue)** — default | 141 | Every label except the six broad tissue classes |
| **All** | 147 | Every nonzero registered label, including all tissue classes |
| A named region or tissue | 1 | That selected label in its native MRI position |

The six broad labels are left/right cerebral white matter, left/right generic cerebral cortex, native MRI white matter, and native MRI cortical gray matter. They remain individually selectable and are included in **All**. Both combined options retain the one-voxel cerebellar Vermis Crus I. Label 0 is unassigned background. These are all labels in our registered atlas, not an exhaustive inventory of brain anatomy.

- **Structure:** type part of a region name to filter the dropdown. Up/Down moves through matches, Enter selects, and Escape dismisses. Selection pauses automatic playback for inspection.
- **Play/Pause**, **Previous**, **Next:** rotate the preview and move between structures. Combined selections remain selected while playing.
- **Show all:** show the other structures in translucent light grey around an individually selected region. Broad tissue context uses lower opacity to keep the selected structure visible. A grey whole-brain reference preserves anatomical context.
- **DICOM:** enabled by default. It shows registered MRI with the selected region or set colored. Choose sagittal, axial, or coronal; use **− slice / + slice** to inspect nearby tissue. While playing, the orientations cycle every four seconds with 450 ms crossfades. Manual orientation changes also crossfade, including while paused.
- **Show lines / Hide lines:** crosshairs are hidden by default. Toggling them preserves the MRI and atlas colors.
- **Download STL / Download all STL:** export exactly the selected label set. Each region is a separate closed shell in native patient coordinates, in millimeters. The grey reference brain is excluded. STL stores geometry, without colors or region names; the combined file is not a boolean union. The all-label export is approximately 76 MB; the version without broad tissue is approximately 53 MB.

Meshes use zero-padded marching cubes over the registered native labels, retaining each label's largest connected component. The single-voxel region is retained at its measured voxel scale. Preview framing does not change STL coordinates, so separately downloaded regions align when imported together. Surface generation uses existing labels and the brain-support mask; no registration is repeated at runtime. MRI decoding for the optional slice viewer happens separately in the background.

The labels adapt the Harvard–Oxford cortical/subcortical and Diedrichsen cerebellar atlases, registered offline against the matching FSL MNI152 T1 1 mm brain template with affine + ANTs SyN and final 1 mm refinement. They are atlas-derived estimates, not new subject-specific segmentations. See the [offline reproduction guide](docs/atlas-pipeline.md) and [atlas data provenance and CC BY-SA 4.0 license](assets/atlas/README.md).

## BLE music sessions (development)

### Following host views

Build both devices with the session cue changes. Start a LAN or BLE host from Music
and join it on the second device. Leave playback stopped. On the host, select Skin
in the navigation bar. Both viewers schedule the selection 400 ms ahead on the host
clock. The model may take longer to load on a device without a cached mesh.
A late joiner receives the latest selection after its clock settles. Changing pages
on a follower stays local until the next host selection.

The `VDV1` selection uses stable IDs 1–13 for Demo, Scene, Cutaway, Exploded, Skin,
Skull, Brain, Tour, DICOM, Editor, Music, Pd and Scan. Unavailable pages are ignored.
The host samples the current presentation about every 400 ms, even when music is
stopped. Each sample carries the page revision and its host timestamp. Guests
apply the newest sample after the clock settles and compensate for its age.
A slow BLE link can skip intermediate samples.

* Pd follows the primary patch in the editor. Start an installed example on the
  native host. Guests with the same example installed load it locally. For a
  custom patch, open and start matching copies yourself on each device. Browser
  guests may need a gesture to allow audio. The host sends the rendered playhead
  and run state along with visual snapshots. It sends no patch source or audio.
  A guest advances Pd silently in batches until it reaches the shared playhead.
  Long sessions and expensive patches can take time to catch up.
* Slider and bang controls play immediately without ready peers. With guests,
  the native host sends a compact update directly from the editor. Native
  followers queue controls from the network thread and account for the audio
  driver's predicted playback time. The scheduling lead is the larger of
  30 ms plus 75% of the slowest ready peer's RTT and 12 ms plus the highest
  reported 90th percentile delivery time. It stays within 36 to 160 ms.
  Native BLE peers refresh timing reports about every two seconds. Periodic
  checkpoints carry up to 32 recent controls and 32 older slider values. Repeated events are deduplicated. A late packet applies overdue
  controls on the next audio block. Changes on guest devices stay local.
  Triggers outside the retained history, live inputs and random patch behavior
  can produce differences. This is playback sync for one primary patch. It
  does not replicate edits, files or a multi-document mixer.
* If a native follower consistently sounds late after driver compensation,
  set `GPUI_PD_OUTPUT_TRIM_MS` to the measured signed speaker offset before
  launching it. A positive value advances follower playback. A negative value
  delays it. The default is zero and the accepted range is −250 to 250 ms.
  Recalibrate after switching speakers or transport. See the
  [Moto timing measurements](docs/pd-timing.md).
* Demo and Exploded carry the current motion, caption, loop and pause state.
  Both builds need matching scripts. The scripts and assets stay on each device.
* Camera updates include orbit, zoom, pan, cutaway, animation phase and the
  active camera for a single-view guest.
* Scan follows chamber changes, elapsed time, pauses, manual slices, point cloud
  and camera controls. Each checkpoint carries the active fracture seed and piece
  count plus up to eight previous seeds and counts for the current chamber.
  Older groups repeat so a late joiner can fill gaps. The viewer rebuilds each
  completed fall in order at 60 physics steps per second of simulated time,
  then uses its settled pieces as colliders for the next fall. Meshes and
  per-body transforms stay local. Long sessions take longer to reconstruct.
  Matching builds and assets matter. Small platform differences may change
  the exact positions of debris.
* The two Scan YouTube sources share playback, placement and measured positions.
  The player corrects drift over 650 ms, waits through buffering and spaces normal
  seeks at least two seconds apart. Autoplay restrictions, network access and
  seek accuracy can affect playback independently on each device.

To test late joining, pause in the middle of a Demo shot, then connect another
viewer. Check its camera and caption before resuming. In Scan, change chamber,
seek and rotate the view. Start both reference players and reconnect the guest
while they are running. Repeat using LAN and BLE with music stopped.

### Pairing
The Windows service-sharing fix is pinned to `davehorner/bluest` commit
`ba8cdbc0d18a1db56fd02839667089b517898519` ([upstream PR #51](https://github.com/alexmoon/bluest/pull/51)).
These additions were not included in the earlier Visible Dave `v0.7.0` build.

On Android and native desktop, **BLE pairing** opens a **Host / Join** dialog. Host advertises the current music session and keeps playback running. Join scans nearby music hosts; selecting a device connects to its clock and catches up with its playback. The desktop backend uses the default `ble` feature; hosting requires an adapter and driver that support BLE peripheral mode. Android requests Nearby devices permission.

On WASM, **BLE pairing opens device selection directly**, without an extra Join step. On Windows, pages served from `localhost`, `127.0.0.1` or `[::1]` can offer an existing desktop BLE link in the GPUI picker. Public and LAN pages open the Web Bluetooth chooser directly. Browsers can join, but cannot advertise a BLE host. The desktop app must remain running while browsers share its link; disconnecting its player preserves active browser clients.

The BLE link carries clock probes, scheduled playback controls, and acknowledgements. Each device renders its own embedded MIDI/Pd assets. Hosts support multiple followers with independent channel identities, clock probes, packet queues, and disconnect handling. The protocol allows up to 64 logical clients; the Bluetooth adapter and operating system determine the number of physical connections. Multiple applications on one central device can share its connection. All participants need the current BLE protocol build.

Android hosting has been tested with three simultaneous logical clients: Windows native and two Chrome WASM tabs. All reached clock readiness and played Fuego with stereo meters. One browser left while the remaining clients continued, then Android, Windows, and WASM paused at the same displayed 0:45 position. Automated checks exercise eight isolated peers, including one disconnecting while the others keep working. Browser clock probes run independently of rendering so switching tabs does not stop the transport heartbeat.

Browser leave/rejoin now closes only that logical BLE channel and reuses the live GATT session for the page. Hardware testing confirmed a browser can leave and rejoin while Windows remains clock-ready. Timed-out GATT requests also release their cross-tab lock instead of blocking later clients.

Local Windows pages can use a loopback bridge to the desktop's BLE link, preserving the remote BLE clock. Hardware tests passed Windows-first and Chrome-first, last-tab reload, closing the last tab and opening a new page, and desktop-player disconnect while two browser clients continued. Each browser owns an isolated BLE channel. A browser pause request paused Android and WASM at the displayed 0:11 position.

The bridge listens only on loopback, checks website origins and per-link tokens, and bounds client queues. The public site skips loopback discovery. Firefox, macOS/Linux BLE hardware, and large physical device groups also remain untested. RTT and estimated drift describe software timing, not measured acoustic alignment. See [BLE protocol and recovery](docs/ble-protocol.md).


Source dependency revisions are pinned in `scripts/source-dependencies.json`.
After cloning with submodules, run `python scripts/prepare-source-dependencies.py`
to prepare the sibling Nightshade checkout and apply compatibility patches.
Existing checkouts are verified without resetting local work. CI runs the same
preparation before building web, Windows, macOS and Android releases.
