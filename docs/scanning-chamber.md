# Dave scanning chamber

## Object names and descriptions

Chamber 03 (Atlas) and Chamber 05 (CHARM) show the current object's name above
the model. A sign spans the wall below both videos. The sentence also appears
in the viewport so it remains readable when you rotate or zoom past the sign.

During each single-label tour step, the three MRI views and scanner heads
start inside the selected region, sweep to both limits of its labeled voxels
on each axis and return to the starting point. Manual slicing takes over
until you resume the tour. Atlas and CHARM omit MRI crosshairs. Atlas places
each slice name above or below colored tissue, using the header when space
is tight. In CHARM, choosing a label starts playback. The three-layer
comparison stays fixed.

Edit [anatomy-descriptions.json](../assets/anatomy-descriptions.json) and rebuild
to change the text. Keys match the exact model names, so both catalogs can
use the same sentence for a shared name. The coverage test checks each catalog
entry, the Atlas overview and the three-layer CHARM comparison.

The descriptions summarize anatomy for orientation. A region may contribute
to several functions. References include [Johns Hopkins' brain overview](https://www.hopkinsmedicine.org/health/conditions-and-diseases/anatomy-of-the-brain),
[the cerebral cortex](https://www.ncbi.nlm.nih.gov/books/NBK575742/),
[basal ganglia](https://www.ncbi.nlm.nih.gov/books/NBK537141/),
[cerebellar functional anatomy](https://pubmed.ncbi.nlm.nih.gov/18835452/)
and [visual pathways](https://pubmed.ncbi.nlm.nih.gov/23733119/).

## Launch

Open **Scan** in the view navigation, or launch:

```powershell
cargo run -p brain-viewer -- --scan
cargo run -p brain-viewer -- '?scan'
```

The selector is `scan`. The desktop executable also accepts a URL containing
`?scan`, including additional query parameters and a pairing fragment. Open `?scan` in the browser, or choose **Scan** on Android. Android development
launches also accept the boolean intent extra `scan`. The same Nightshade scene
runs on all three platforms; the browser uses asynchronous GPU setup/readback.
Printer preparation supports desktop, web, and Android, with per-plate Layout, 3D, and Both views. Web and Android export compressed ZIP print sets.

The 28-second loop establishes the chamber, sweeps a red scanner over Dave,
separates the skin into irregular thick shards and opens the skull halves to expose the
registered brain, switches to a dark surface point-cloud monitor with red bounds,
and reassembles. The compact monitor shows transverse (axial), sagittal, and
coronal slices from the same embedded MRI series. Pause,
restart, phase selection, a point-cloud override, camera orbit, zoom, and camera
reset are available. Returning to the anatomy viewer releases the scan worker.

## Linked slice inspection

Drag the **S**, **T**, or **C** scanner head in the Nightshade chamber to move its
slice. Inspection pauses the demo, reassembles the anatomy, and shows the matching
MRI on the exposed cut. Click or drag a DICOM image to move the shared crosshairs;
the other views and scanner heads follow. Scroll over a DICOM image or use its
minus/plus buttons to step that orientation. **Center slices** restores the
shared center. **Resume demo** leaves inspection. Right-drag or drag empty scene
space to orbit; scroll over the scene to zoom.

**Printer** captures the current fracture pattern and split anatomy, including
an active inspection cut. See [print-bed preparation](printing.md).

The fracture changes on each loop. Surface Voronoi cells use randomly placed,
weighted sites and warped boundaries, producing different shard shapes and sizes.
Each shard has its own pivot, separation distance, rotation, and timing. **New
fracture** generates another pattern immediately, including while paused; the
monitor shows its shard count and seed. Reassembly restores the original surface.

The skin shards are an artistic separation effect, not a physical fracture
simulation. Geometry comes from the existing lower-memory reconstruction; the
anatomical source and STL export code are unchanged. The skull remains an
unvalidated MRI-derived estimate. No reference-video models or soundtrack are
bundled.

## Renderer and local source dependency

The default desktop `scan` feature embeds `gpui-nightshade::host::SceneHost` and
Nightshade's mesh/material pipeline. A dedicated worker owns its GPU device and
scene. A bounded three-slot asynchronous readback ring supplies completed frames
to a single coalesced GPUI mailbox. This initial integration uses our existing
GPUI 0.3.16 compositor; it does not use Nightshade's GPUI 0.3.14 components or
the Windows shared-texture extension.

This development integration expects the existing sibling checkout at
`../gpui-nightshade`, with its patched Nightshade sources initialized. It uses
that checkout's current scene host and renderer support. These source
paths must be available when Cargo resolves dependencies, including builds with
`--no-default-features`. Packaging this dependency for independent checkouts is
still required before CI/release distribution. No files in the sibling checkout
are modified by the chamber integration.

## Headless inspection

Render the actual Nightshade scene without opening GPUI:

```powershell
cargo run -p brain-viewer -- --scan-render inspection/scan-sweep.png --scan-time 7
cargo run -p brain-viewer -- --scan-render inspection/scan-open.png --scan-time 14
cargo run -p brain-viewer -- --scan-render inspection/scan-cloud.png --scan-time 19
```

`WGPU_BACKEND` can override the default Vulkan backend, for example `dx12`.

The fracture tests check seeded variation, preservation of source triangles,
closed shard thickness, and exact restoration of the surface at rest. The GPU
regression replaces fragments in the same running Nightshade scene, compares
the rendered images, and checks regeneration at the loop boundary:

```powershell
cargo test -p brain-viewer --lib scan
cargo test -p brain-viewer --lib scan_rerolls -- --ignored --nocapture
cargo test -p brain-viewer --lib scan_room_surfaces_cull -- --ignored --nocapture
```

The GPU check writes `inspection/scan-fracture-a.png` and
`inspection/scan-fracture-b.png` for visual comparison.

The floor and back wall, including the floor grid and wall ribs, are single-sided
surfaces facing into the room. Their backs are culled so they do not obscure the
anatomy when viewed from underneath or behind the room.

## Reference videos

Scan overlays two official YouTube players (`IXRrc9gljB0` and `RFglU47Mxyg`) on
two of the three DICOM images. Slice headers and the third MRI stay available.
The two persistent players randomly trade MRI slots every 12–24 seconds.
**Shuffle** moves them immediately without recreating the players.

Click **Video** or either player's Play control to start. Audible turns alternate
every 22–35 seconds with an 850 ms volume fade; **Next track** hands over immediately.
Each video keeps its own main song position. The waiting player stays muted and
shows random 6–11 second clips, without overwriting its main song position.
When its audible turn returns, it resumes the main position. **Pause videos** pauses
both. **DICOM** hides the overlays and stops their playback. Hidden or offscreen
players pause and mute; there is no background YouTube audio.

YouTube controls, branding and ads remain intact. Fallback links appear only for a
failed player or a loading timeout, and disappear after successful loading/playback.
Unavailable players are hidden so their C/S/T images and slice interactions are
restored. Other available players can continue; if both fail, the panels return
to the compact DICOM layout. External YouTube links remain available.
Loading players initialize invisibly, even when their slot is partly clipped.
They leave the underlying MRI and its touch controls available; a player overlay
appears only once ready and fully inside the reference panel's visible area.
There is no media download, custom stream extraction, or bundled video. Browser
restrictions may require pressing Play in a YouTube player after an early start request.

Desktop Windows/macOS use platform WebViews through Wry; Android uses Android WebView;
WASM places same-origin controller frames above the GPUI canvas. Windows serves the
bundled controller under the app's HTTPS virtual origin. Android uses the app identity
with `loadDataWithBaseURL`. Each controller uses the official IFrame Player API.
The viewport of each visible embedded player is at least 200 × 200 logical pixels.
Narrow layouts stack and scroll the MRI panels; partially offscreen players pause.
Other desktop platforms retain the external fallback. Windows playback is tested;
macOS embedding remains untested.

The workspace patches WGPU 29 to the adjacent `gpui-nightshade/upstream/wgpu-web-compat`
copy: private internal WebGPU string enums avoid duplicate wasm-bindgen exports
when GPUI's WGPU 30 is linked into the same module.

Playback-state regressions run with `node --test web/tests/reference-player.test.mjs`.
They verify retained song progress, muted preview isolation, fades, hidden-player pause,
player-initiated starts, and error recovery. Rust tests verify randomized unique MRI slots.

Android device verification and the Adreno shader workaround are recorded in [android-scan-test.md](android-scan-test.md).

Chrome on the Moto g 5G / Adreno 619 rejected the full PBR mesh
pipelines with `CreateGraphicsPipelines failed with VK_ERROR_UNKNOWN`, leaving
black frames beneath the S/T/C overlays. The full shader fix reads material
fields directly from storage and gives the reveal helpers only their required
fields, avoiding copies and by-value arguments of the large `Material` record.
PBR, transparency, skinning, reveal clipping and lighting remain enabled.
The worker also stops submitting renders while all three readback slots are
occupied, keeping GPU work bounded and retaining the matching presentation
metadata until the images arrive on slower devices.
The portable patch is `vendor/patches/nightshade-adreno-materials.patch`;
source-dependency preparation applies it after the pinned SDK integration patch.
Opaque, double-sided, transparent and skinned full pipeline compilation passed
in isolated ADB/CDP tests. The final production WASM build was then served over
ADB reverse to Chrome on the phone: `?scan&materials=full` reached LIVE and
animated beyond startup without injected shaders or mesh pipeline errors.
The desktop GPU fracture regression, 15 scan unit tests, WASM check and clean
pinned-source patch preparation checks passed. Evidence is under
`inspection/phone-scan-full-fixed.png` and `inspection/phone-full-fixed-log.json`.
The deployed website has not yet been updated; extended phone stability remains
outside this smoke test. An earlier injected test without render backpressure
crashed and another stalled on its first frame.

The Scan page fits the available height, keeping the chamber and bottom controls
visible. Reference panels scroll independently when their contents need more
space, including the official players' minimum sizes on phones and short windows.
Scrolling over the reference players scrolls that panel area. Browser embeds use
native scroll chaining around the official iframe; native desktop forwards wheel
events and Android forwards vertical swipes while ordinary taps stay with YouTube.

YouTube can reject particular videos in an embedded browser. Error 101/150 is
shown explicitly, with Open in YouTube offered only when playback fails. A
December 17 browser check reproduced error 150 for both reference music videos
in a plain official-player page, while Google's embedded-player demo video played.
This restriction is independent of WASM rendering; changing to the official
privacy-enhanced embed host did not resolve it.


**New fracture ▾** opens the fracture menu. Its searchable numeric combobox
starts at **4** pieces and offers 1–128. Select a count, then choose **Fracture**
to generate a fresh irregular pattern. The count stays selected for subsequent
fractures and loop restarts. Printer captures the same seed and piece count,
including when preparation runs in the web worker; the export manifest records
`fracture_pieces`. Tiny source meshes are limited to their number of triangles.
