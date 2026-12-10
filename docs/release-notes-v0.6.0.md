# Visible Dave v0.6.0 - Atlas structure tour

The new Tour view explores registered atlas structures in 3D alongside the matching MRI slices. Open `?tour`, use `visible-dave --tour`, or select Tour in the view bar.

- Starts with All (No broad tissue): 141 labels. All includes all 147 nonzero atlas labels, including the six broad tissue classes and the one-voxel cerebellar region.
- Searchable structure dropdown with Up/Down, Enter and Escape navigation; selecting a region pauses playback for inspection.
- Grey whole-brain context, optional light-grey surrounding structures, automatic rotation, and linked sagittal/axial/coronal MRI with smooth transitions. DICOM is on and crosshairs are hidden by default.
- Individual or combined binary STL downloads preserve native MRI coordinates in millimeters. Combined downloads contain separate closed region shells, exclude the reference brain, and do not store colors or names.
- GPUI Kit docked shot editor with named sections/keyframes, camera motion, generated scripts, playback following, and progressive loading from the script's first view. See [shot editor](shot-editor.md).
- Updated README with actual desktop and Android Chrome tour screenshots and atlas provenance.

## Validation

Local checks: 48 core tests and 19 viewer tests passed; five GPU tests are excluded from the normal suite. The tour transparency and existing cutaway GPU checks were also run explicitly and passed. All 18 browser/script tests and the immutable web-asset test passed. Desktop and WASM builds passed. Actual WASM worker exports were checked for both combined selections; region inclusion, registration, and the tiny cerebellar surface are covered by core tests. The tour default, orientation controls, crosshair toggle and selection were tested in Android Chrome over USB.

Native packages and the public web build are generated from the release commit by the repository's signed-release and GitHub Pages workflows. Local phone testing used Chrome; the new signed APK is built by CI.

Atlas data retains its separate CC BY-SA 4.0 license and the registration limitations documented in [atlas provenance](../assets/atlas/README.md).
