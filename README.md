# Visible Dave — Rust / GPUI brain viewer

A GPUI viewer that embeds the 124 MRI DICOM files and calculates the brain surface on the receiving machine. It reads the images with **dicom-rs** (`dicom-object` 0.9.1), computes an approximate brain mask, and runs marching cubes in Rust. No precomputed STL or brain mask is bundled or required at runtime.

| MRI slice | Brain extraction checks |
| --- | --- |
| [![Sagittal MRI slice](inspection/grid.png)](inspection/grid.png) | [![Brain extraction contours and masked slices](inspection/brain-check-final.png)](inspection/brain-check-final.png) |
| **Layer boundaries** | **Intensity-derived 3D surface** |
| [![Skin, illustrative skull envelope, and brain boundaries](inspection/layer-check.png)](inspection/layer-check.png) | [![Detailed intensity-derived brain surface](inspection/rust-dicom-preview.png)](inspection/rust-dicom-preview.png) |

Existing inspection outputs; click an image for full size. The skull envelope is illustrative, not segmented bone. The 3D intensity-derived surface is the detailed STL choice.

The default view is an MRI tissue intensity surface. **Coarse extraction mask** shows the locally computed extraction boundary. The masking pipeline uses intensity thresholds, physical-distance morphology, connected components, Gaussian filtering and hole filling. This is an approximate atlas-free method; it does not run ITKSkullStrip. The earlier Python/ITK outputs remain in `exports/` as references.

The **Download detailed STL (mm)** button always exports the intensity-derived surface, even when the coarse mask preview is selected. It preserves every triangle without decimation, uses life-size millimeter coordinates, and names the file `brain-intensity-derived-threshold-28-life-size-mm.stl` (with the current threshold). The coarse mask is an extraction boundary, not the recommended print surface. Detail remains limited by the original 1 x 1 x 1.5 mm MRI sampling. A GitHub repository button opens the source from the viewer.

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

Windows is the desktop target built in this workspace. The GPUI platform dependency also supplies Linux and macOS backends; those operating systems require their own toolchains and have not been runtime-tested here.

### Browser / WASM

Requires the `wasm32-unknown-unknown` Rust target, Trunk, and a browser with WebGPU enabled. Serve on localhost or HTTPS.

```powershell
rustup target add wasm32-unknown-unknown
pwsh -File scripts/build-web.ps1 -Serve
# Or create static files in dist/web:
pwsh -File scripts/build-web.ps1 -ReleaseBuild
```

The application, DICOM decoding, brain masking, surface extraction, STL generation, UI and renderer are Rust compiled to WASM. JavaScript is the generated WASM bootstrap. The original DICOMs and the font are bundled; there is no model-processing server. The browser build uses GPUI's single-threaded web platform and does not require cross-origin isolation headers. This version requires WebGPU; it does not provide a WebGL fallback. CPU reconstruction can briefly pause the browser UI on slower devices.

### Android

Arm64 APK using GPUI Mobile, Vulkan and NativeActivity. Requires Android API 26+, a Vulkan-capable device, Android SDK platform 35, NDK 28.2.13676358, and JDK 17 or newer. The PowerShell script detects the SDK and Android Studio's JDK on Windows. Set `ANDROID_HOME`, `ANDROID_NDK_HOME`, and `JAVA_HOME` to override.

```powershell
pwsh -File scripts/build-android.ps1 -CheckOnly
pwsh -File scripts/build-android.ps1
# Debug Rust build with faster compilation:
pwsh -File scripts/build-android.ps1 -DebugBuild
```

The script builds the native Rust library, copies it into the Gradle project, and packages `android/app/build/outputs/apk/debug/app-debug.apk`. Gradle's debug APK is development-signed. No device installation is performed automatically. GPUI Mobile is an experimental upstream backend; device behavior needs validation on the intended hardware.

## Controls

- Drag with the mouse or one finger to orbit.
- Scroll, or use **Zoom + / Zoom −**.
- Choose side, front, top or bottom views.
- **Move light** changes illumination to reveal surface structure.
- **Facets** toggles flat triangle shading; it does not alter mesh geometry.
- **Detailed intensity surface / Coarse extraction mask** changes the surface calculated from the DICOM volume.
- **Threshold − / Threshold +** regenerates the tissue surface at a different intensity threshold.
- **Recalculate** rebuilds the mesh locally; decoded images and the calculated brain mask are reused in memory.
- **Download detailed STL (mm)** exports the detailed intensity-derived geometry, switching from the coarse mask if necessary. Desktop opens a save dialog, WASM downloads the file, and Android saves to the app's external-files directory (or internal-files directory if external storage is unavailable).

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
| `data/visibledave-SAGITTAL_wrapped_spaced_fixed/` | The embedded DICOM source series |
| `android/` | Minimal NativeActivity Android host and Gradle packaging |
| `web/` | Trunk browser entry page |

The portable GPUI integration renders the mesh with wgpu into an offscreen texture and transfers RGBA pixels into a GPUI image. Frames are requested only when the camera, lighting, model or shading changes. This currently incurs a GPU readback and image upload per changed frame; it is not a zero-copy shared-texture integration. Superseded GPUI images are explicitly released from the sprite atlas.

The build script compresses DICOM bytes only; it does not calculate masks or meshes. Decoding, masking, marching cubes and STL serialization execute at runtime on desktop, Android or in the browser. Native reconstruction runs on GPUI's background executor. Masking uses a 2 mm in-plane working grid; tissue meshing samples the native 256 × 256 × 124 MRI pixels at 1 × 1 × 1.5 mm. The largest connected surface is retained and coincident generated vertices are welded with a 0.0001 mm quantization key. The embedded series is uncompressed, implicit-VR little-endian, single-channel 16-bit MRI; this is not a general DICOM import application.

GPUI is pinned to the `gpui-pre` 0.3.12 snapshot to match the mobile backend. GPUI Mobile is vendored at commit `5f6afdb570ac2d14f239c8b1e81e483392e9afdd` from <https://github.com/itsbalamurali/gpui-mobile>. `Cargo.lock` pins the dependency graph. The Inter font is distributed with its SIL Open Font License in `assets/Inter-OFL.txt`.

## Verification and headless inspection

```powershell
cargo test -p brain-viewer-core
cargo check -p brain-viewer
cargo check -p brain-viewer --lib --target wasm32-unknown-unknown
pwsh -File scripts/build-android.ps1 -CheckOnly
cargo run -p brain-viewer -- --inspect exports/brain-high-resolution-life-size-mm.stl
cargo run -p brain-viewer -- --render inspection/rust-tissue-preview.png
cargo run -p brain-viewer -- --render inspection/rust-mask-preview.png --mask
cargo run -p brain-viewer -- --export exports/brain-local-life-size-mm.stl --threshold 28
```

Tests validate the embedded DICOM grid and patient coordinates, physical-distance calculations, reconstruction from the actual MRI, and millimeter STL round-tripping. They require only the checked-in DICOM source series, not the optional reference exports. A headless render exercises the actual GPU shader and readback path used by the GPUI viewport.

The local mask boundary encloses the extracted brain, including some spaces between folds. It is smoother than the intensity-derived MRI tissue mesh. Changing display shading cannot reconstruct folds absent from a mask. Intensity surfaces can include noise and threshold artifacts; they are not a validated cortical segmentation.
