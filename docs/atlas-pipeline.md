# Offline atlas registration and MRI tissue labels

Visible Dave ships native-space anatomical labels and a reviewed brain mask.
Registration and tissue classification run offline; the desktop, Android, and
WASM viewers only reconstruct surfaces and sample the bundled results.

This workflow targets the repository's existing 124-image MRI series. Its
native grid is **256 × 256 × 124**, with **1 × 1 × 1.5 mm** spacing. Processing at
1 mm does not add acquired MRI detail. Source left/right orientation remains
unverified; displayed region names are anatomical estimates.

## What is committed

| File | Purpose |
| --- | --- |
| `scripts/register-atlas.py` | DICOM conversion, registration, seeded tissue classification, native label generation and QC |
| `scripts/requirements-atlas.txt` | Pinned offline processing packages for Python 3.11 |
| `scripts/extract-brain-mask.py` | Reviewed official SynthStrip script/model runner; checks downloaded hashes |
| `scripts/requirements-brain-mask.txt` | Optional CPU-only extraction dependencies |
| `scripts/atlas-inputs/brain-mask.nii.gz` | Reviewed SynthStrip extraction in the native DICOM grid |
| `scripts/atlas-inputs/brain-mask.provenance.json` | Extraction method, source MRI, official script/model hashes and citation |
| `assets/atlas/labels.bin.gz` | X-fast uint8 labels, IDs 0–147, compressed for embedding |
| `assets/atlas/regions.json` | Names, colors, native geometry, input hashes, processing settings and quality results |
| `assets/atlas/brain-mask.bits.gz` | X-fast packed brain support, little-endian bit order, used by reconstruction |
| `assets/atlas/brain-mask.nii.gz` | uint8 NIfTI of that exact viewer support mask, available for download |
| `scripts/test-register-atlas.py` | Preservation, mask/NIfTI equality and cortical-rim tests |
| `crates/viewer-core/examples/atlas_coverage.rs` | Actual brain surface sampling and diagnostic exports |

Downloaded templates, atlas inputs, model weights, environments, transforms and
QC intermediates stay under ignored `inspection/`. They are not app dependencies
or release assets. Keep the small reviewed masks, final labels and provenance
in Git so ordinary app builds require no Python or registration tools.

## Rebuild labels using the reviewed mask

Run these commands from the repository root in PowerShell:

```powershell
py -3.11 -m venv inspection/atlas-venv
./inspection/atlas-venv/Scripts/python.exe -m pip install -r scripts/requirements-atlas.txt
./inspection/atlas-venv/Scripts/python.exe -u scripts/register-atlas.py
./inspection/atlas-venv/Scripts/python.exe scripts/test-register-atlas.py
```

The default work directory is `inspection/atlas` and the output is `assets/atlas`.
The script downloads missing matching FSL atlas/reference inputs and records
their URLs and SHA-256 hashes. It reuses cached registration and segmentation
only when the relevant input keys match. `--fetch-only` downloads inputs without
processing. `--force` recomputes final refinement and tissue classification;
a matching coarse alignment can still be reused.

For a fresh registration, use a new work directory rather than deleting an
existing audit trail. Review its outputs before replacing the embedded assets:

```powershell
./inspection/atlas-venv/Scripts/python.exe -u scripts/register-atlas.py --work-dir inspection/atlas-clean --output inspection/atlas-candidate
```

The processing defaults to four ITK threads. Set
`ITK_GLOBAL_DEFAULT_NUMBER_OF_THREADS` before launching to change that. Floating
point registration can vary across platforms or thread configurations; compare
geometry, QC and metrics, and retain the hashes of the accepted outputs.

## Regenerate the extraction mask

Use this when reviewing extraction, especially after a source-image change:

```powershell
./inspection/atlas-venv/Scripts/python.exe scripts/register-atlas.py --prepare-native
./inspection/atlas-venv/Scripts/python.exe -m pip install -r scripts/requirements-brain-mask.txt
./inspection/atlas-venv/Scripts/python.exe -u scripts/extract-brain-mask.py
```

`--prepare-native` writes `inspection/atlas/native.nii.gz` directly from DICOM,
without downloading atlases or requiring a valid extraction mask. SynthStrip
writes `inspection/atlas/brain-mask-synthstrip.nii.gz` and its provenance JSON.
It runs the official v1 model on CPU with the default 1 mm border. The runner
applies a local boolean-array compatibility conversion for Surfa with NumPy 2 /
SciPy 1.15; it does not change the model or anatomical transforms.

Inspect the proposed boundary against the original MRI in all three planes.
Only then adopt it and regenerate labels:

```powershell
Copy-Item inspection/atlas/brain-mask-synthstrip.nii.gz scripts/atlas-inputs/brain-mask.nii.gz
Copy-Item inspection/atlas/brain-mask-synthstrip.provenance.json scripts/atlas-inputs/brain-mask.provenance.json
./inspection/atlas-venv/Scripts/python.exe -u scripts/register-atlas.py
```

Changing the mask hash invalidates the previous subject alignment and tissue
cache. For another subject or acquisition, update the DICOM input, fixed geometry
checks and runtime embedding together; this is not a general DICOM importer.

## Registration and tissue classification

1. DICOM slices are ordered in physical patient space. Pixel spacing, slice
   spacing, origin and orientation define the native NIfTI geometry.
2. A 2 mm affine/SyN alignment initializes registration to the matching FSL
   MNI152 template. A residual SyN CC pass uses a 4/2/1 mm pyramid and finishes
   at 1 mm. The forward and inverse transform chains are composed explicitly.
3. Harvard–Oxford cortical/subcortical maximum-probability maps (25%, 1 mm) and
   the Diedrichsen cerebellar **MNI152 FNIRT** variant are combined. The reference
   and maps come from the same FSL distribution; MNI variants are not assumed
   interchangeable. This mirror's subcortical values are FreeSurfer aseg IDs,
   remapped using its accompanying table before applying XML names.
4. Discrete labels are inverse transformed once to the original native grid
   using `genericLabel`, with only affine matrices inverted explicitly. No
   linearly interpolated label numbers are used.
5. SimpleITK N4 correction reduces intensity variation for tissue classification.
   Robust intensity priors come from eroded atlas white-matter cores, cortical
   gray-matter ribbon samples and ventricular CSF samples. Sparse distributed
   seeds initialize three-class Atropos EM/MRF. Unseeded WM-core agreement is
   recorded. The viewer continues to display the original DICOM intensities.
6. Existing regional labels are preserved. High-confidence native WM fills
   unassigned tissue as ID 146. It requires posterior ≥ 0.90, an interior margin
   > 1 mm, and confident components ≥ 30 mm³. ID 147 is a generic native cortical
   GM estimate, requiring posterior ≥ 0.90 and cortical atlas proximity ≤ 3 mm.
7. Cortical atlas labels just outside the extraction mask survive only within
   2 mm and with native GM posterior ≥ 0.90 or WM ≥ 0.95. Generic GM filling is
   restricted to the original mask. Final support is extraction plus retained
   labeled rim, shared by brain geometry and the cap texture.

The app's **Brain mask NIfTI** button exports that final support mask: 1 means
brain support, 0 outside. It has exactly the same voxel values as the packed
runtime mask and may differ slightly from the extraction input at a supported
cortical rim. It is an extraction boundary, not the threshold-dependent tissue
occupancy or a parcel-label volume.

For printing, the atlas label map is not itself a subject-specific outer
surface. The current detailed STL is an MRI intensity isosurface constrained by
brain support. Surfacing the corrected binary mask with gentle mesh smoothing
would produce a smoother alternative, with some loss of sulcal detail; that
separate printable mask-surface mode is not implemented here. The NIfTI export
provides the aligned binary input for such a workflow.

## Acceptance checks and the frontal-mask failure

The previous ITK mask excluded genuine superior frontal cortex. Aggregate
registration metrics and coverage *inside that mask* obscured the omission.
Clipping labels or surfaces to it therefore hid valid brain. Adding seeds or
increasing colors could not restore tissue excluded before classification.

Review masks independently against MRI, including native **Y=45, 55 and 65**.
The red boundary below is the incomplete extraction; green is the accepted
SynthStrip boundary. The labeled slices show the regenerated result.

![Frontal extraction review: original red boundary and corrected green boundary](images/atlas-frontal-mask-review.png)

![Original MRI and regenerated labels at the inspected axial levels](images/atlas-frontal-label-review.png)

Automated checks include native geometry agreement, preservation of existing
labels during filling, forward/inverse geometric point round-trips, comparison
with the coarse alignment on the same 1 mm reference, exact packed-mask/NIfTI
equality, and regression points in the previously excluded frontal gyri.
Whole-surface coverage is a sampling diagnostic, not anatomical accuracy.

The script writes `native-overlay-qc.png` and `wm-gap-fill-qc.png` into its work
directory. Inspect them along with the original MRI; uncertain tissue and CSF
can remain unassigned. The shipped atlas keeps the 25% probability cutoff.
Lower-confidence cortical coloring was discussed but has **not** been enabled.

```powershell
./inspection/atlas-venv/Scripts/python.exe scripts/test-register-atlas.py
cargo test -p brain-viewer-core --lib
cargo test -p brain-viewer-core renderer::cutaway_tests -- --ignored
cargo run -p brain-viewer-core --example atlas_coverage
cargo check --features scripting
```

The ignored tests require a GPU and verify caps, picking and animated layers.
After geometry intentionally changes, review the MRI/mesh and update expected
native triangle counts. Do not weaken geometry or coverage tests merely to
accept an incomplete mask.

## Viewer integration and demo names

`Atlas` validates embedded geometry and labels, provides CPU lookup and a shared
GPU palette, and exposes the native brain support. DICOM reslices, cut-surface
textures and brain vertex colors use the same registered map. Native and preview
resolution samplers retain physical alignment. Skin and skull remain separate
layers; the coarse extraction-mask reference view retains its original method.

During active cinema playback in DICOM, the region name and highlight are sampled at the
current linked cut-plane intersection each render. Cutaway displays the colored regions without a single region caption. With no axial cut, its
reference height is the midpoint of the vertical cuts. The caption explicitly
says **Cut intersection estimate**. Camera rotation alone need not change that
reference region. Manual selection pauses playback and keeps the selected name;
loading or leaving anatomical views clears stale automatic selection. This
prevents a previous tap, such as “Left Hippocampus,” from sticking through a
scripted slice sweep.

The Android APK starts the looping cinema demo and requests local music
playback on app-window creation. Browser startup still respects explicit view
query parameters and browser audio gesture requirements.

Rebuild after changing embedded assets or viewer code:

```powershell
cargo build --features scripting
./scripts/build-web.ps1
./scripts/build-android.ps1 -DebugBuild
```

On a phone, verify the previously affected frontal axial level, move the linked
slices, run a DICOM demo sweep, and export the NIfTI. Check the exported bytes
against the embedded asset. Keep useful QC evidence and provenance; do not
commit virtual environments, model weights, downloaded template caches or
build outputs. See [release instructions](releases.md) for publishing.

## Attribution

Harvard–Oxford and Diedrichsen atlas data and their registered adaptation are
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), separately from
the viewer's code. See [asset provenance and license](../assets/atlas/README.md)
and the [FSL license statement](https://fsl.fmrib.ox.ac.uk/fsl/docs/license.html).
SynthStrip: Hoopes et al., *NeuroImage* 260 (2022), 119474,
[doi:10.1016/j.neuroimage.2022.119474](https://doi.org/10.1016/j.neuroimage.2022.119474).
