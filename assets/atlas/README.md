# Registered brain regions and native white matter

`labels.bin.gz` and `regions.json` contain an adaptation of the Harvard–Oxford
cortical and subcortical atlases and the Diedrichsen cerebellar atlas in MNI152 FNIRT space, distributed with FSL. Atlas data and this
registered adaptation are licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
Credit: Harvard–Oxford and Diedrichsen cerebellar atlas contributors, distributed by the FMRIB Software
Library; see the [FSL atlas documentation](https://fsl.fmrib.ox.ac.uk/fsl/docs/other/datasets.html)
and [atlas license statement](https://fsl.fmrib.ox.ac.uk/fsl/docs/license.html).
This data license is separate from the viewer's code license.

Changes: maximum-probability maps (25% threshold, 1 mm) were combined, cortical
regions split by MNI hemisphere, subcortical IDs remapped, and labels inverse
warped onto Visible Dave's original DICOM grid. The subject was registered to
the matching FSL MNI152 reference using affine + ANTs SyN registration, now with
a final 1 mm nonlinear level and local cross-correlation (CC) metric. Discrete
labels were resampled using `genericLabel`, never linear intensity interpolation.

The 147 region IDs include generic white matter and cortical labels as well as
named structures. There are 28 named cerebellar regions. Uncovered voxels remain unassigned. Labels are registration estimates,
not subject-specific parcellation. Left/right follows the source DICOM
orientation and remains unverified. Current registration metrics are recorded in
`regions.json`. Both the old and new transforms are evaluated on the same 1 mm
reference using brain-mask Dice, MRI correlation, and internal edge correlation;
these automated metrics do not establish anatomical accuracy by themselves.
Forward/inverse transform composition is also checked with physical points
throughout the brain interior. Image round-trip correlation is recorded as a
diagnostic, since interpolation blur affects it even with correct transforms.

ID 146, **White matter (native MRI segmentation)**, is a separate tissue estimate
from native-space three-class Atropos EM/MRF segmentation of the T1 MRI. N4 bias
correction (SimpleITK) reduces spatial intensity variation before classification.
Conservative eroded atlas white-matter cores and confident gray/CSF locations
supply sparse tissue seeds; unseeded white-matter core agreement is recorded.
The original DICOM intensities and registration are not altered by this step. It fills
only unassigned voxels with white-matter posterior >= 0.90, at least 1 mm inside
the processing brain mask, belonging to a confident WM component >= 30 mm³.
Existing atlas labels are preserved. CSF, uncertain tissue, and small isolated
components remain unassigned. This generic tissue label does not assign tract
or cortical names. The native acquisition remains 1 x 1 x 1.5 mm; 1 mm
registration resampling does not create additional acquired detail.

At the cortical rim, original atlas labels up to 2 mm outside the conservative
processing mask are retained only with native GM posterior >= .90 or WM >= .95
and an actual cortical atlas label. Inside the mask, confirmed unassigned GM
within 3 mm of cortical atlas support gets ID 147, **Cortical gray matter (native
MRI segmentation)**. This generic label deliberately carries no parcel name.
Generic GM filling is prohibited outside the original mask, avoiding a halo.
Coverage metrics use the original mask as their denominator; retained outside
rim voxels are reported separately.

The compressed native label map, lookup table, packed native brain
support mask, and a downloadable uint8 NIfTI of that exact support mask ship in
the app. Registration, template images, and Python are not runtime dependencies.
Colors are shared by CPU DICOM slices, GPU caps, and brain surface vertices.
The support mask also constrains marching-cubes brain geometry and the cap's
brain occupancy. It uses the complete native SynthStrip extraction, not the
earlier incomplete ITK mask, which excluded real superior frontal cortex.
The separate coarse-mask reference view retains its approximate extractor.
**Brain mask NIfTI** in DICOM/Cutaway controls exports `brain-mask.nii.gz` in the
original DICOM physical grid (1 = brain support, 0 = outside). Automated tests
verify it matches the packed viewer mask voxel-for-voxel and preserves spacing,
origin, and direction. This final viewer mask may include MRI-supported rim
voxels beyond the extraction input kept in `scripts/atlas-inputs`.

## Rebuilding

See the [complete reproducibility and review guide](../../docs/atlas-pipeline.md)
for extraction, registration, tissue seeds, failure analysis and app builds.

From the repository root, create a Python 3.11 virtual environment and install
`scripts/requirements-atlas.txt`, then run `python scripts/register-atlas.py`.
The script downloads matching atlas/reference files into `inspection/atlas`,
records their URLs and SHA-256 hashes, validates the native brain mask's physical
geometry, and caches 1 mm registration transforms and native tissue probabilities
there. Use `--force` to recompute. Inspect `inspection/atlas/native-overlay-qc.png`
and `inspection/atlas/wm-gap-fill-qc.png` before accepting new assets. The latter
compares native MRI, registered atlas alone, and atlas plus white-matter fill.
When the previous `registration.json` is available for the same subject/mask,
the script checks the refined transform against it before writing runtime assets.
Run `python scripts/test-register-atlas.py` for tissue-fill preservation checks.
`cargo run -p brain-viewer-core --example atlas_coverage` measures actual
reconstructed brain surface assignment, including the superior third.

The processing input `scripts/atlas-inputs/brain-mask.nii.gz` is a SynthStrip v1
extraction of this repository's MRI, in native DICOM physical coordinates.
Its accompanying provenance JSON records official script/model hashes and the
source MRI hash. Regenerate it with `scripts/extract-brain-mask.py` after installing
`scripts/requirements-brain-mask.txt`; the default output stays in inspection
until its axial, sagittal, and coronal boundaries have been reviewed against MRI.
The prior ITK mask missed substantial frontal cortex and must not be reused.
Pass `--brain-mask PATH` to replace the processing input;
matching dimensions alone do not establish matching physical coordinates.
SynthStrip citation: Hoopes et al., *NeuroImage* 260 (2022), 119474,
[doi:10.1016/j.neuroimage.2022.119474](https://doi.org/10.1016/j.neuroimage.2022.119474).
Torch, Surfa, and SynthStrip weights are only offline extraction dependencies;
none are linked or shipped in native, APK, or web viewers.

`regions.json` records source hashes, native geometry, registration settings,
quality metrics, label names, colors, voxel counts, and raw label SHA-256.
