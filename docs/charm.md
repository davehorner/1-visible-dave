# Chamber 05 / CHARM

Launch directly with `visible-dave --scan --charm` on desktop, or open Scan and click the chamber name until **CHAMBER 05 / CHARM** appears after Supernova. Each stop lasts ten seconds. Use **Eyes**, **Skin**, **Subcutaneous fat** or **Compare** to jump directly. **All labels** lists each non-background class present in this MRI, with its SimNIBS ID and native voxel count. Choosing a row starts playback at that label.

The MRI views and scanner heads sweep through the selected label on each axis. Drag a slice to inspect the 3D cut. Compare separates the three meshes for viewing and shows the full segmentation on MRI. During slice inspection the meshes return to their registered positions.

These are estimates from one SPGR volume. Eyes are both globes in one label. Skin is the CHARM skin class. The subcutaneous fat estimate selects CHARM Fat voxels within 6 mm of a Skin voxel. This heuristic can omit thick subcutaneous deposits and include nearby deeper fat. Choose **525 Fat** for the unfiltered class, including orbital fat. Thin boundaries, cropped anatomy and small structures may be inaccurate. Use the MRI overlays to check them. This visualization is unsuitable for diagnosis.

## Reproduce locally

The embedded labels use `--noneck` and `mesh_stiffness = 0.05`. To inspect the lower face, start the desktop viewer with `visible-dave --scan --charm --skin`. This opens Chamber 05 paused on Skin.

Run these commands from a private work directory under the repository, such as `target/sn`, with the SimNIBS 4.6.0 Python environment and pydicom available. Use a fresh subject ID if the output directory already exists.

```sh
python ../../scripts/charm-input.py
python -c "from pathlib import Path; import simnibs; s=Path(simnibs.__file__).with_name('charm.ini').read_text(); assert s.count('mesh_stiffness = 0.1') == 1; Path('soft05.ini').write_text(s.replace('mesh_stiffness = 0.1', 'mesh_stiffness = 0.05'))"
python -m simnibs.cli.charm dave_soft05 native.nii.gz --initatlas --segment --noneck --usesettings soft05.ini
python ../../scripts/charm-input.py --pack m2m_dave_soft05/segmentation/labeling.nii.gz
```

The converter sorts sagittal slices by patient position, converts DICOM LPS to NIfTI RAS and sets both qform and sform. The packer samples the detailed segmentation on the original 256 × 256 × 124 grid with nearest-neighbor interpolation. It reads the v1.1 atlas lookup table and skips background and outside-volume voxels. The viewer embeds `assets/charm.json` and `assets/charm.bin.gz`. Byte zero denotes background. Other bytes are one-based catalog indices, with the first voxel axis varying fastest. Byte 3 is the derived estimate, with a null source ID. The complete Fat label combines bytes 3 and 4. Each voxel represents 1.5 mm³.

Keep the NIfTI, logs and intermediate results private. The embedded labels also contain identifiable facial anatomy. Review before publishing any build or assets.
