"""Offline subject -> FSL MNI152 registration and inverse atlas-label mapping.

Run with the Python packages in requirements-atlas.txt. The optional subject
brain mask must have the original DICOM geometry; it is never assumed aligned
just because its array dimensions match. No registration runs in the viewer.
"""
from pathlib import Path
import argparse
import colorsys
import gzip
import hashlib
import json
import os
import time
import urllib.request
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
BASE = "https://www.freesurfer.net/pub/dist/freesurfer/tutorial_packages_centos6/OSX/fsl_501/data/"
INPUTS = {
    "reference.nii.gz": "standard/MNI152_T1_1mm_brain.nii.gz",
    "reference-mask.nii.gz": "standard/MNI152_T1_1mm_brain_mask.nii.gz",
    "cortical.nii.gz": "atlases/HarvardOxford/HarvardOxford-cort-maxprob-thr25-1mm.nii.gz",
    "subcortical.nii.gz": "atlases/HarvardOxford/HarvardOxford-sub-maxprob-thr25-1mm.nii.gz",
    "cortical.xml": "atlases/HarvardOxford-Cortical.xml",
    "subcortical.xml": "atlases/HarvardOxford-Subcortical.xml",
    "subcortical-remap.txt": "atlases/HarvardOxford/labels",
    "cerebellum.nii.gz": "atlases/Cerebellum/Cerebellum-MNIfnirt-maxprob-thr25-1mm.nii.gz",
    "cerebellum.xml": "atlases/Cerebellum_MNIfnirt.xml",
}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fill_white_matter(labels, probability, brain_mask, spacing, region_id):
    """Fill only unassigned, high-confidence native WM, away from mask edges.

    Posterior >= 0.90 is deliberately conservative. A 1 mm interior margin
    excludes skull-strip boundary contamination; 26-connected WM components
    smaller than 30 mm^3 are discarded. Components are filtered before atlas
    intersection so thin genuine gaps in a larger WM structure are retained.
    Existing region labels, CSF, and uncertain tissue are never overwritten.
    """
    import numpy as np
    from scipy import ndimage
    interior = ndimage.distance_transform_edt(brain_mask, sampling=spacing) > 1.0
    confident = (probability >= 0.90) & interior
    components, _ = ndimage.label(confident, structure=np.ones((3, 3, 3)))
    sizes = np.bincount(components.ravel()) * float(np.prod(spacing))
    keep = sizes >= 30.0
    keep[0] = False
    additions = (labels == 0) & keep[components]
    result = labels.copy()
    result[additions] = region_id
    return result, additions


def native_white_matter(native, mask, work, source_key, force, atlas_labels):
    """Three-class native-space Atropos EM/MRF; T1 brightest class is WM."""
    import ants
    import numpy as np
    import SimpleITK as sitk
    settings = {"method": "N4 + seeded Atropos", "initialization": "Robust atlas-core tissue intensity priors", "segmentation_rim_mm": 2.0,
                "mrf": "[0.15,1x1x1]", "convergence": "[10,0.0001]",
                "wm_posterior_min": 0.90, "interior_margin_mm": 1.0,
                "minimum_component_mm3": 30.0, "ants": ants.__version__,
                "bias_correction": {"SimpleITK": sitk.Version_VersionString(), "N4_iterations": [30,20,10], "shrink": 2},
                "seed_prior_weight": 0.25, "wm_seed_erosion_mm": 1.5}
    key = {**source_key, "settings": settings, "atlas_sha256": hashlib.sha256(atlas_labels.tobytes()).hexdigest()}
    cache = work / "native-tissues.json"
    probability_path = work / "native-wm-probability.nii.gz"
    gray_path = work / "native-gm-probability.nii.gz"
    if cache.exists() and probability_path.exists() and gray_path.exists() and not force:
        info = json.loads(cache.read_text())
        if info["inputs"] == key:
            return ants.image_read(str(probability_path)).numpy(), ants.image_read(str(gray_path)).numpy(), info
    print("Segmenting native MRI into CSF / gray matter / white matter (Atropos)", flush=True)
    from scipy import ndimage
    # Classify the immediate cortical rim too. Labels outside the original
    # mask are subsequently retained only with native tissue + atlas support.
    expanded = ndimage.distance_transform_edt(mask.numpy() <= 0, sampling=mask.spacing) <= 2.0
    segmentation_mask = mask.new_image_like(expanded.astype(np.float32))
    mask_path = work / "native-segmentation-mask.nii.gz"
    ants.image_write(segmentation_mask, str(mask_path))
    # Correct low-frequency MRI brightness variation before classifying tissue.
    # SimpleITK is used here because this ANTsPy Windows build's N4 wrapper
    # fails with an access violation. Neither changes geometry or viewer MRI.
    print("N4 bias correction for native tissue classification", flush=True)
    image_sitk = sitk.ReadImage(str(work / "native.nii.gz"), sitk.sitkFloat32)
    mask_sitk = sitk.Cast(sitk.ReadImage(str(mask_path)) > 0, sitk.sitkUInt8)
    corrector = sitk.N4BiasFieldCorrectionImageFilter()
    corrector.SetNumberOfThreads(4)
    corrector.SetMaximumNumberOfIterations([30,20,10])
    corrector.Execute(sitk.Shrink(image_sitk, [2]*3), sitk.Shrink(mask_sitk, [2]*3))
    log_bias = corrector.GetLogBiasFieldAsImage(image_sitk)
    corrected = image_sitk / sitk.Exp(log_bias)
    corrected_path = work / "native-bias-corrected.nii.gz"
    sitk.WriteImage(corrected, str(corrected_path))
    corrected_native = ants.image_read(str(corrected_path))
    wm_core = ndimage.distance_transform_edt(np.isin(atlas_labels,[97,108]), sampling=mask.spacing) > 1.5
    image = corrected_native.numpy()
    ventricular = np.isin(atlas_labels,[99,110])
    csf_core = ventricular & (image <= np.median(image[ventricular]))
    wm_mean = float(np.median(image[wm_core]))
    csf_mean = float(np.median(image[csf_core]))
    span = wm_mean-csf_mean
    interior_mm = ndimage.distance_transform_edt(mask.numpy()>0,sampling=mask.spacing)
    gm_core = ((atlas_labels>=1)&(atlas_labels<=96)) & (interior_mm>=1.) & (interior_mm<=5.) & (image>csf_mean+.35*span) & (image<wm_mean-.2*span)
    cores = [csf_core,gm_core,wm_core]
    centers = [float(np.median(image[c])) for c in cores]
    deviations = [float(np.clip(np.median(np.abs(image[c]-mu))*1.4826,6.,14.)) for c,mu in zip(cores,centers)]
    if not centers[0]<centers[1]<centers[2]:
        raise RuntimeError(f"Trusted tissue seed centers are invalid: {centers}")
    # Initialize the three classes from known tissue cores, not global kmeans:
    # rare bright extracranial voxels must not steal the WM class.
    priors = [np.maximum(np.exp(-.5*((image-mu)/sigma)**2)/sigma,1e-12) for mu,sigma in zip(centers,deviations)]
    normalizer = sum(priors)
    priors = [p/normalizer for p in priors]
    # Sparse, distributed trusted seeds; retain independent atlas-core voxels
    # for a classification agreement check rather than seeding every voxel.
    grid = np.indices(atlas_labels.shape, sparse=True)
    seed_grid = ((grid[0]+grid[1]+grid[2]) % 4) == 0
    seeds = [csf_core & seed_grid & expanded, gm_core & ~wm_core & seed_grid & expanded, wm_core & seed_grid & expanded]
    seed_image = np.zeros_like(atlas_labels, dtype=np.uint8)
    for tissue, selected in enumerate(seeds):
        seed_image[selected] = tissue+1
        for k in range(3):
            priors[k][selected] = .98 if k==tissue else .01
    print("Tissue seed counts CSF/GM/WM:", [int(s.sum()) for s in seeds], flush=True)
    ants.image_write(native.new_image_like(seed_image.astype(np.float32)), str(work / "native-tissue-seeds.nii.gz"))
    result = ants.atropos(a=corrected_native, x=segmentation_mask,
                          i=[native.new_image_like(p) for p in priors], priorweight=.25,
                          m=settings["mrf"], c=settings["convergence"])
    segmentation = result["segmentation"].numpy()
    image = corrected_native.numpy()
    means = [float(np.mean(image[segmentation == i])) for i in (1, 2, 3)]
    if not all(np.isfinite(means)) or not means[0] < means[1] < means[2]:
        raise RuntimeError(f"Unexpected T1 tissue-class intensities: {means}")
    probability = result["probabilityimages"][2]
    ants.image_write(result["segmentation"], str(work / "native-tissues.nii.gz"))
    ants.image_write(probability, str(probability_path))
    ants.image_write(result["probabilityimages"][1], str(gray_path))
    info = {"inputs": key, "class_mean_intensities": means,
            "class_voxels": [int((segmentation == i).sum()) for i in (1, 2, 3)],
            "seed_voxels_csf_gm_wm": [int(s.sum()) for s in seeds],
            "seed_mean_intensities_csf_gm_wm": centers,
            "seed_intensity_std_csf_gm_wm": deviations,
            "wm_core_unseeded_agreement": float((segmentation[wm_core & ~seed_grid]==3).mean())}
    cache.write_text(json.dumps(info, indent=2), encoding="utf-8")
    return probability.numpy(), result["probabilityimages"][1].numpy(), info


def cortical_rim_labels(raw_labels, gray_probability, white_probability, mask, spacing, gray_id):
    """Retain MRI-supported cortical labels at the native rim; label GM separately.

    Allow at most 2 mm beyond the processing mask, with native GM posterior
    >= .90 or WM posterior >= .95 AND an actual cortical atlas label.
    Unassigned GM gets a generic tissue label within 3 mm of cortical atlas
    support, never a neighboring parcel's anatomical name.
    """
    import numpy as np
    from scipy import ndimage
    cortical = ((raw_labels >= 1) & (raw_labels <= 96)) | np.isin(raw_labels, [98, 109])
    near_mask = ndimage.distance_transform_edt(~mask, sampling=spacing) <= 2.0
    confident = (gray_probability >= .90) | (white_probability >= .95)
    retained = (~mask) & near_mask & cortical & confident
    result = raw_labels.copy()
    result[~(mask | retained)] = 0
    near_cortex = ndimage.distance_transform_edt(~cortical, sampling=spacing) <= 3.0
    # Outside the original mask, only actual supported atlas labels survive;
    # generic filling cannot create a halo around the brain.
    added = (result == 0) & mask & near_cortex & (gray_probability >= .90)
    result[added] = gray_id
    return result, retained, added


def registration_quality(fixed, fixed_mask, moving, mask, transforms, warped_output=None):
    """Evaluate all candidates on the same 1 mm reference, including edges."""
    import ants
    import numpy as np
    from scipy import ndimage
    warped = ants.apply_transforms(fixed=fixed, moving=moving, transformlist=transforms)
    if warped_output is not None:
        ants.image_write(warped, str(warped_output))
    warped_mask = ants.apply_transforms(fixed=fixed, moving=mask,
        transformlist=transforms, interpolator="nearestNeighbor").numpy() > 0.5
    target = fixed_mask.numpy() > 0.5
    interior = ndimage.distance_transform_edt(target, sampling=fixed.spacing) > 3.0
    reference = fixed.numpy()
    image = warped.numpy()
    gradient_a = ndimage.gaussian_gradient_magnitude(reference, 1.0)
    gradient_b = ndimage.gaussian_gradient_magnitude(image, 1.0)
    return {"brain_mask_dice": float(2 * (warped_mask & target).sum() / (warped_mask.sum() + target.sum())),
            "mri_correlation": float(np.corrcoef(reference[target], image[target])[0, 1]),
            "interior_edge_correlation": float(np.corrcoef(gradient_a[interior], gradient_b[interior])[0, 1])}


def transform_roundtrip(fixed_mask, registration):
    """Validate composition/inversion in millimeters, without image blur.

    ANTs point mapping runs opposite to image resampling: image-forward
    transforms take MNI points into native coordinates, then image-inverse
    transforms return them to MNI. Sample across the brain interior.
    """
    import ants
    import numpy as np
    import pandas as pd
    from scipy import ndimage
    indices = np.argwhere(ndimage.distance_transform_edt(fixed_mask.numpy() > 0,
        sampling=fixed_mask.spacing) > 5.0)[::1000]
    points = pd.DataFrame(np.asarray(fixed_mask.origin) +
        (indices * np.asarray(fixed_mask.spacing)) @ np.asarray(fixed_mask.direction).T,
        columns=["x", "y", "z"])
    native_points = ants.apply_transforms_to_points(3, points, registration["fwdtransforms"])
    inverse = registration["invtransforms"]
    returned = ants.apply_transforms_to_points(3, native_points, inverse,
        whichtoinvert=[str(p).endswith(".mat") for p in inverse])
    errors = np.linalg.norm(returned[["x", "y", "z"]].values - points.values, axis=1)
    metrics = {"points": len(errors), "rmse_mm": float(np.sqrt(np.mean(errors ** 2))),
               "p95_mm": float(np.percentile(errors, 95)), "max_mm": float(errors.max())}
    if not np.isfinite(errors).all() or metrics["rmse_mm"] > 0.5 or metrics["max_mm"] > 1.0:
        raise RuntimeError(f"Forward/inverse geometric roundtrip failed: {metrics}")
    return metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work-dir", type=Path, default=ROOT / "inspection/atlas")
    parser.add_argument("--output", type=Path, default=ROOT / "assets/atlas")
    parser.add_argument("--brain-mask", type=Path, default=ROOT / "scripts/atlas-inputs/brain-mask.nii.gz")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--fetch-only", action="store_true")
    modes.add_argument("--prepare-native", action="store_true", help="Export native MRI NIfTI without registration or an extraction mask")
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args()
    work = args.work_dir.resolve()
    work.mkdir(parents=True, exist_ok=True)
    records = []
    for name, remote in ([] if args.prepare_native else INPUTS.items()):
        path = work / name
        if not path.exists():
            print("Downloading", name, flush=True)
            with urllib.request.urlopen(BASE + remote, timeout=90) as response:
                path.write_bytes(response.read())
        records.append({"file": name, "url": BASE + remote, "sha256": sha(path), "bytes": path.stat().st_size})
    if not args.prepare_native:
        (work / "inputs.json").write_text(json.dumps(records, indent=2), encoding="utf-8")
    if args.fetch_only:
        return
    os.environ.setdefault("ITK_GLOBAL_DEFAULT_NUMBER_OF_THREADS", "4")
    import ants
    import numpy as np
    import pydicom
    from PIL import Image, ImageDraw

    started = time.monotonic()
    slices = []
    source_hash = hashlib.sha256()
    for path in sorted((ROOT / "data/visibledave-SAGITTAL_wrapped_spaced_fixed").glob("*.dcm")):
        source_hash.update(path.read_bytes())
        ds = pydicom.dcmread(path)
        c, r = np.array(ds.ImageOrientationPatient, dtype=float).reshape(2, 3)
        n = np.cross(c, r)
        origin = np.array(ds.ImagePositionPatient, dtype=float)
        array = ds.pixel_array.T.astype(np.float32)
        array = array * float(getattr(ds, "RescaleSlope", 1)) + float(getattr(ds, "RescaleIntercept", 0))
        slices.append((float(origin @ n), origin, array))
    slices.sort(key=lambda item: item[0])
    spacing = (float(ds.PixelSpacing[1]), float(ds.PixelSpacing[0]), slices[1][0] - slices[0][0])
    origin = tuple(slices[0][1])
    direction = np.column_stack([c, r, n])
    native = ants.from_numpy(np.stack([s[2] for s in slices], axis=2), origin=origin, spacing=spacing, direction=direction)
    assert native.shape == (256, 256, 124)
    ants.image_write(native, str(work / "native.nii.gz"))
    if args.prepare_native:
        print(f"Saved native MRI: {work / 'native.nii.gz'}", flush=True)
        return
    if not args.brain_mask.exists():
        raise RuntimeError("Supply --brain-mask with a skull-stripped mask in the original DICOM geometry")
    mask = ants.image_read(str(args.brain_mask))
    assert mask.shape == native.shape
    assert np.allclose(mask.spacing, spacing) and np.allclose(mask.origin, origin)
    assert np.allclose(mask.direction, direction), "Brain-mask orientation differs from DICOM"
    brain = native * (mask > 0)
    ants.image_write(brain, str(work / "native-brain.nii.gz"))
    reference = ants.image_read(str(work / "reference.nii.gz"))
    reference_mask = ants.image_read(str(work / "reference-mask.nii.gz"))
    # Final nonlinear registration level is now 1 mm (pyramid 4/2/1 mm).
    # The original 1 x 1 x 1.5 mm DICOM sampling is preserved in shipped labels.
    fixed = reference
    fixed_mask = reference_mask
    moving = ants.resample_image(brain, (1, 1, 1), use_voxels=False, interp_type=0)
    # Mutual-information registration uses the original skull-stripped intensities.
    # No additional bias correction is required for this preprocessing run.
    source_key = {"source_dicom_sha256": source_hash.hexdigest(), "mask_sha256": sha(args.brain_mask)}
    settings = {"resolution_mm": 1, "transform": "2mm affine/SyN + 1mm SyNOnly refinement",
                "syn_metric": "CC", "syn_radius": 2, "grad_step": 0.1,
                "reg_iterations": [20, 15, 12], "threads": os.environ["ITK_GLOBAL_DEFAULT_NUMBER_OF_THREADS"]}
    key = {**source_key, "inputs": records, "ants": ants.__version__, "settings": settings}
    registration_file = work / "registration-1mm.json"
    cached = json.loads(registration_file.read_text()) if registration_file.exists() else None
    if cached and cached["inputs"] == key and not args.force:
        registration = cached["transforms"]
    else:
        baseline_path = work / "registration.json"
        baseline = json.loads(baseline_path.read_text()) if baseline_path.exists() else None
        if baseline and all(baseline["inputs"].get(k) == v for k, v in source_key.items()) and all(Path(p).exists() for p in baseline["transforms"]["fwdtransforms"] + baseline["transforms"]["invtransforms"]):
            coarse = baseline["transforms"]
        else:
            print("Computing initial 2 mm affine/SyN alignment", flush=True)
            coarse_result = ants.registration(
                fixed=ants.resample_image(fixed, (2, 2, 2), use_voxels=False, interp_type=0),
                moving=ants.resample_image(brain, (2, 2, 2), use_voxels=False, interp_type=0),
                type_of_transform="SyN", outprefix=str(work / "subject-to-mni-coarse-"),
                mask=ants.resample_image(fixed_mask, (2, 2, 2), use_voxels=False, interp_type=1)>0,
                mask_all_stages=True, reg_iterations=(80, 40, 20), singleprecision=True)
            coarse = {k: coarse_result[k] for k in ("fwdtransforms", "invtransforms")}
            baseline_path.write_text(json.dumps({"inputs": source_key, "transforms": coarse}, indent=2), encoding="utf-8")
        # Optimize a small residual deformation in MNI space. Compose its
        # transforms with the coarse alignment, then sample the ORIGINAL image
        # or labels once for final output (no twice-interpolated label maps).
        aligned = ants.apply_transforms(fixed=fixed, moving=moving, transformlist=coarse["fwdtransforms"])
        print("Refining existing alignment at 1 mm with SyN CC (4/2/1 mm pyramid)", flush=True)
        result = ants.registration(
            fixed=fixed, moving=aligned, type_of_transform="SyNOnly", initial_transform="Identity",
            outprefix=str(work / "subject-to-mni-refinement-1mm-"), mask=(fixed_mask > 0), mask_all_stages=True,
            syn_metric="CC", syn_sampling=2,
            reg_iterations=tuple(settings["reg_iterations"]), grad_step=settings["grad_step"],
            singleprecision=True, verbose=True,
        )
        registration = {"fwdtransforms": result["fwdtransforms"] + coarse["fwdtransforms"],
                        "invtransforms": coarse["invtransforms"] + result["invtransforms"]}
        direct = ants.apply_transforms(fixed=fixed, moving=moving, transformlist=registration["fwdtransforms"])
        target = fixed_mask.numpy() > 0.5
        composition_correlation = float(np.corrcoef(result["warpedmovout"].numpy()[target], direct.numpy()[target])[0, 1])
        if composition_correlation < 0.98:
            raise RuntimeError(f"Refinement transform composition failed validation: {composition_correlation}")
        registration["composition_mri_correlation"] = composition_correlation
        registration_file.write_text(json.dumps({"inputs": key, "transforms": registration}, indent=2), encoding="utf-8")
    regions = [{"id": 0, "name": "Unassigned", "color": [0, 0, 0]}]
    cortical_names = [node.text.strip() for node in ET.parse(work / "cortical.xml").findall(".//label")]
    sub_names = [node.text.strip().replace("Ventrical", "Ventricle") for node in ET.parse(work / "subcortical.xml").findall(".//label")]
    for side in ("Left", "Right"):
        for name in cortical_names:
            i = len(regions)
            rgb = colorsys.hsv_to_rgb((i * 0.61803398875) % 1, 0.66, 0.95)
            regions.append({"id": i, "name": f"{side} {name}", "color": [round(v * 255) for v in rgb]})
    for name in sub_names:
        i = len(regions)
        rgb = colorsys.hsv_to_rgb((i * 0.61803398875) % 1, 0.62, 0.92)
        regions.append({"id": i, "name": name, "color": [round(v * 255) for v in rgb]})
    cortical = ants.image_read(str(work / "cortical.nii.gz"))
    subcortical = ants.image_read(str(work / "subcortical.nii.gz"))
    assert cortical.shape == reference.shape == subcortical.shape
    for image in (cortical, subcortical):
        assert np.allclose(image.origin, reference.origin) and np.allclose(image.direction, reference.direction) and np.allclose(image.spacing, reference.spacing)
    cortex = cortical.numpy().round().astype(np.uint8)
    sub_raw = subcortical.numpy().round().astype(np.uint8)
    # This FreeSurfer-hosted FSL copy remaps the subcortical image to
    # FreeSurfer aseg IDs; its accompanying table restores XML label order.
    remap = [int(v) for v in (work / "subcortical-remap.txt").read_text().split()]
    assert len(remap) == len(sub_names)
    assert set(np.unique(sub_raw)).issubset({0, *remap})
    sub = np.zeros_like(sub_raw)
    for index, value in enumerate(remap, 1):
        sub[sub_raw == value] = index
    # Split bilateral cortical labels at MNI midline in LPS physical space.
    indices = np.indices(cortex.shape, dtype=np.float32)
    lps_x = cortical.origin[0] + sum(indices[i] * cortical.spacing[i] * cortical.direction[0, i] for i in range(3))
    combined = np.where(cortex > 0, cortex + np.where(lps_x < 0, 48, 0), 0).astype(np.uint8)
    # Specific subcortical structures override cortex; generic cerebral cortex
    # and white matter only fill otherwise-unassigned voxels.
    specific = ~np.isin(sub, [0, 1, 2, 12, 13])
    take = (sub > 0) & ((combined == 0) | specific)
    combined[take] = 96 + sub[take]
    # The MNI152 FNIRT variant shares this reference grid; the SUIT-space
    # variant does not. Fill only unassigned voxels, preserving brain stem.
    cerebellum = ants.image_read(str(work / "cerebellum.nii.gz"))
    assert cerebellum.shape == reference.shape
    assert np.allclose(cerebellum.origin, reference.origin) and np.allclose(cerebellum.direction, reference.direction) and np.allclose(cerebellum.spacing, reference.spacing)
    cb = cerebellum.numpy().round().astype(np.uint8)
    cb_names = [node.text.strip() for node in ET.parse(work / "cerebellum.xml").findall(".//label")]
    assert set(np.unique(cb)).issubset(set(range(len(cb_names)+1)))
    offset = len(regions)-1
    for name in cb_names:
        i = len(regions)
        rgb = colorsys.hsv_to_rgb((i * 0.61803398875) % 1, 0.66, 0.95)
        regions.append({"id": i, "name": f"Cerebellum {name}", "color": [round(v * 255) for v in rgb]})
    take = (cb > 0) & (combined == 0)
    combined[take] = offset + cb[take]
    atlas_mni = cortical.new_image_like(combined.astype(np.float32))
    ants.image_write(atlas_mni, str(work / "mni-regions.nii.gz"))
    print("Mapping labels back to native DICOM grid (genericLabel)", flush=True)
    inverse = registration["invtransforms"]
    roundtrip_geometry = transform_roundtrip(fixed_mask, registration)
    # Check both transform directions on native tissue before sampling labels.
    forward_mri = ants.apply_transforms(fixed=fixed, moving=brain, transformlist=registration["fwdtransforms"])
    roundtrip = ants.apply_transforms(fixed=native, moving=forward_mri, transformlist=inverse,
        whichtoinvert=[str(p).endswith(".mat") for p in inverse])
    native_inside = mask.numpy() > 0.5
    roundtrip_correlation = float(np.corrcoef(brain.numpy()[native_inside], roundtrip.numpy()[native_inside])[0, 1])
    # The image correlation also includes interpolation and boundary losses;
    # use the interpolation-free geometric check above as the inversion gate.
    labels_image = ants.apply_transforms(fixed=native, moving=atlas_mni, transformlist=inverse,
        whichtoinvert=[str(p).endswith(".mat") for p in inverse], interpolator="genericLabel")
    labels = labels_image.numpy().round().astype(np.uint8)
    raw_labels = labels.copy()
    wm_probability, gm_probability, tissue_info = native_white_matter(native, mask, work, source_key, args.force, raw_labels)
    ants.image_write(labels_image, str(work / "native-regions-unclipped.nii.gz"))
    labels[mask.numpy() <= 0] = 0
    atlas_labels = labels.copy()
    ants.image_write(native.new_image_like(atlas_labels.astype(np.float32)), str(work / "native-atlas-regions.nii.gz"))
    atlas_wm = np.isin(atlas_labels, [97, 108])
    wm_agreement = float((wm_probability[atlas_wm] >= 0.5).mean())
    if not np.isfinite(wm_agreement) or wm_agreement < 0.65:
        raise RuntimeError(f"Native WM segmentation disagrees with registered atlas WM: {wm_agreement}")
    wm_id = len(regions)
    regions.append({"id": wm_id, "name": "White matter (native MRI segmentation)", "color": [230, 218, 170],
                    "source": "Native T1 Atropos tissue estimate; fills unassigned voxels only"})
    gray_id = len(regions)
    regions.append({"id": gray_id, "name": "Cortical gray matter (native MRI segmentation)", "color": [190, 154, 203],
                    "source": "Native T1 tissue estimate near cortex; no regional parcel assigned"})
    labels, retained_rim, gray_additions = cortical_rim_labels(raw_labels, gm_probability, wm_probability,
        mask.numpy() > 0, spacing, gray_id)
    ants.image_write(native.new_image_like(labels.astype(np.float32)), str(work / "native-regions-before-wm.nii.gz"))
    labels, wm_additions = fill_white_matter(labels, wm_probability, mask.numpy() > 0, spacing, wm_id)
    ants.image_write(native.new_image_like(wm_additions.astype(np.float32)), str(work / "native-wm-gap-fill.nii.gz"))
    assert labels.max() < len(regions)
    labels_image = native.new_image_like(labels.astype(np.float32))
    ants.image_write(labels_image, str(work / "native-regions.nii.gz"))
    quality = registration_quality(fixed, fixed_mask, moving, mask, registration["fwdtransforms"], work / "mni-subject-1mm.nii.gz")
    dice, correlation = quality["brain_mask_dice"], quality["mri_correlation"]
    previous = work / "registration.json"
    if previous.exists():
        baseline = json.loads(previous.read_text())
        if all(baseline["inputs"].get(k) == v for k, v in source_key.items()):
            before = registration_quality(fixed, fixed_mask, moving, mask, baseline["transforms"]["fwdtransforms"], work / "mni-subject-previous-2mm.nii.gz")
            quality["previous_2mm_evaluated_at_1mm"] = before
            print("Registration comparison:", json.dumps({"before": before, "after": {k: quality[k] for k in before}}), flush=True)
            if dice < before["brain_mask_dice"]-0.01 or correlation < before["mri_correlation"]-0.005 or quality["interior_edge_correlation"] < before["interior_edge_correlation"]-0.01:
                raise RuntimeError("1 mm registration regressed against the existing transform; inspect before replacing assets")
    coverage = float(((labels > 0) & (mask.numpy() > 0)).sum() / (mask.numpy() > 0).sum())
    quality.update({"atlas_label_coverage": float((atlas_labels > 0).sum() / (mask.numpy() > 0).sum()),
                    "label_coverage": coverage, "native_wm_added_voxels": int(wm_additions.sum()),
                    "transform_roundtrip_mri_correlation": roundtrip_correlation,
                    "transform_roundtrip_geometry": roundtrip_geometry,
                    "atlas_wm_native_segmentation_agreement": wm_agreement,
                    "native_wm_added_mm3": float(wm_additions.sum() * np.prod(spacing)),
                    "retained_cortical_rim_voxels": int(retained_rim.sum()),
                    "native_gm_added_voxels": int(gray_additions.sum())})
    print(f"Brain-mask Dice={dice:.4f}, MRI correlation={correlation:.4f}, atlas coverage={coverage:.4f}", flush=True)
    if dice < 0.75 or correlation < 0.45 or coverage < 0.45:
        raise RuntimeError("Registration did not pass the minimum automated checks; inspect alignment before bundling")
    palette = np.array([r["color"] for r in regions], dtype=np.uint8)
    native_array = native.numpy()
    # Native-grid overlays: three planes at three depths, physically scaled.
    sheet = Image.new("RGB", (960, 960), (14, 21, 32))
    draw = ImageDraw.Draw(sheet)
    for row, axis in enumerate([2, 1, 0]):
        for col, fraction in enumerate([0.32, 0.5, 0.68]):
            index = round((native_array.shape[axis] - 1) * fraction)
            gray = np.take(native_array, index, axis=axis).T
            lab = np.take(labels, index, axis=axis).T
            intensity = np.uint8(np.clip(gray / 176 * 255, 0, 255))
            rgb = np.repeat(intensity[..., None], 3, axis=2)
            active = lab > 0
            rgb[active] = (rgb[active] * 0.55 + palette[lab[active]] * 0.45).astype(np.uint8)
            image = Image.fromarray(rgb)
            remaining = [i for i in range(3) if i != axis]
            image = image.resize((round(image.width * spacing[remaining[0]]), round(image.height * spacing[remaining[1]])))
            image.thumbnail((310, 285))
            sheet.paste(image, (col * 320 + (320-image.width)//2, row * 320 + 30))
            draw.text((col*320+8,row*320+8), f"Native axis {axis}, slice {index}", fill="white")
    sheet.save(work / "native-overlay-qc.png")
    # Explicit before/after tissue-fill review, at the slice with most additions
    # in each orientation. This makes accidental CSF/edge filling easy to spot.
    fill_sheet = Image.new("RGB", (960, 960), (14, 21, 32))
    fill_draw = ImageDraw.Draw(fill_sheet)
    for row, axis in enumerate([2, 1, 0]):
        index = int(wm_additions.sum(axis=tuple(i for i in range(3) if i != axis)).argmax())
        gray = np.take(native_array, index, axis=axis).T
        intensity = np.uint8(np.clip(gray / 176 * 255, 0, 255))
        for col, (title, source) in enumerate([("Native MRI", None), ("1 mm registered atlas", atlas_labels), ("Atlas + native WM", labels)]):
            rgb = np.repeat(intensity[..., None], 3, axis=2)
            if source is not None:
                lab = np.take(source, index, axis=axis).T
                active = lab > 0
                rgb[active] = (rgb[active] * 0.55 + palette[lab[active]] * 0.45).astype(np.uint8)
            image = Image.fromarray(rgb)
            remaining = [i for i in range(3) if i != axis]
            image = image.resize((round(image.width * spacing[remaining[0]]), round(image.height * spacing[remaining[1]])))
            image.thumbnail((310, 285))
            fill_sheet.paste(image, (col * 320 + (320-image.width)//2, row * 320 + 30))
            fill_draw.text((col*320+8, row*320+8), f"{title}; axis {axis}, slice {index}", fill="white")
    fill_sheet.save(work / "wm-gap-fill-qc.png")
    args.output.mkdir(parents=True, exist_ok=True)
    # X-fast order matches Volume::values and both CPU/GPU samplers.
    raw = labels.transpose(2, 1, 0).tobytes(order="C")
    compressed = gzip.compress(raw, compresslevel=9, mtime=0)
    (args.output / "labels.bin.gz").write_bytes(compressed)
    # The same native anatomical support must constrain runtime brain geometry
    # and its cap texture. Otherwise the intensity-only extractor can include
    # dura/scalp well outside the labeled brain, creating large white patches.
    support = (mask.numpy() > 0) | (labels > 0)
    support_nifti = args.output / "brain-mask.nii.gz"
    ants.image_write(native.new_image_like(support.astype(np.float32)).clone("unsigned char"), str(support_nifti))
    packed_support = np.packbits(support.transpose(2,1,0).ravel(), bitorder="little").tobytes()
    (args.output / "brain-mask.bits.gz").write_bytes(gzip.compress(packed_support, compresslevel=9, mtime=0))
    counts = np.bincount(labels.ravel(), minlength=len(regions))
    for region in regions:
        region["voxels"] = int(counts[region["id"]])
    report = {
        "atlas": "Harvard-Oxford cortical + subcortical and Diedrichsen cerebellum MNI152 FNIRT, maximum probability threshold 25%, 1mm",
        "license": "CC-BY-SA-4.0", "license_url": "https://fsl.fmrib.ox.ac.uk/fsl/docs/license.html",
        "reference": "FSL MNI152_T1_1mm_brain (same FSL 5.0.1 distribution as atlas)",
        "registration": "Subject -> MNI152 affine + SyN CC, final 1mm level; inverse genericLabel to native grid",
        "tissue_segmentation": tissue_info,
        "dims": list(native.shape), "spacing": list(spacing), "origin": list(origin), "direction": direction.tolist(),
        "regions": regions, "inputs": key, "quality": quality,
        "laterality": "Follows source DICOM orientation; source laterality remains unverified",
        "labels_sha256": hashlib.sha256(raw).hexdigest(), "compressed_bytes": len(compressed),
        "brain_support": {"file": "brain-mask.bits.gz", "bit_order": "little", "voxel_order": "x-fast",
                          "sha256": hashlib.sha256(packed_support).hexdigest(),
                          "nifti": "brain-mask.nii.gz", "nifti_sha256": sha(support_nifti),
                          "source": "Native anatomical extraction mask + MRI-supported cortical rim"},
        "elapsed_seconds": time.monotonic() - started,
    }
    (args.output / "regions.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(f"Saved {len(regions)-1} regions, {len(compressed):,} compressed bytes; inspect {work/'native-overlay-qc.png'}", flush=True)


if __name__ == "__main__":
    main()
