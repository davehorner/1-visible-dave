"""Convert Visible Dave DICOM or pack a SimNIBS 4.6 CHARM segmentation."""
import argparse
import gzip
import json
from pathlib import Path

import nibabel as nib
import numpy as np
import pydicom

ROOT = Path(__file__).resolve().parents[1]


def native_volume():
    slices = []
    for path in (ROOT / "data/visibledave-SAGITTAL_wrapped_spaced_fixed").glob("*.dcm"):
        ds = pydicom.dcmread(path)
        c, r = np.array(ds.ImageOrientationPatient, dtype=float).reshape(2, 3)
        n = np.cross(c, r)
        origin = np.array(ds.ImagePositionPatient, dtype=float)
        array = ds.pixel_array.T.astype(np.float32)
        array *= float(getattr(ds, "RescaleSlope", 1))
        array += float(getattr(ds, "RescaleIntercept", 0))
        slices.append((float(origin @ n), origin, array))
    slices.sort(key=lambda item: item[0])
    if len(slices) != 124 or not np.allclose(np.diff([s[0] for s in slices]), 1.5):
        raise ValueError("Unexpected Visible Dave slice stack")
    affine = np.eye(4)
    affine[:3, :3] = np.column_stack([c, r, n]) * [ds.PixelSpacing[1], ds.PixelSpacing[0], 1.5]
    affine[:3, 3] = slices[0][1]
    ras = np.diag([-1, -1, 1, 1]) @ affine
    img = nib.Nifti1Image(np.stack([s[2] for s in slices], axis=2), ras)
    img.set_qform(ras, 1)
    return img


def pack(path, native):
    from nibabel.processing import resample_from_to
    import simnibs
    from scipy.ndimage import distance_transform_edt

    image = resample_from_to(nib.load(path), native, order=0)
    labels = np.asarray(image.dataobj)
    table = Path(simnibs.__file__).parent / "segmentation/atlases/charm_atlas_mni_v1-1/compressionLookupTable.txt"
    lookup = {}
    for line in table.read_text().splitlines():
        code, _, name, r, g, b, _ = line.split()
        lookup[int(code)] = (name.replace("-", " "), [int(r), int(g), int(b)])
    ids = set(map(int, np.unique(labels))) - {0, 517}  # outside scan, background
    shortcuts = [506, 511, 525]
    if not set(shortcuts) <= ids:
        raise ValueError(f"Missing CHARM labels {set(shortcuts) - ids}")
    order = shortcuts + sorted(ids - set(shortcuts), key=lambda i: lookup[i][0])
    result = np.zeros(native.shape, dtype=np.uint8)
    catalog = []
    for index, source in enumerate(order, start=1):
        mask = labels == source
        # Reserve byte 3 for a superficial subset. The raw Fat mask is bytes 3 + 4.
        result[mask] = index if index < 3 else index + 1
        name, color = lookup[source]
        catalog.append(dict(id=source, name=name, color=color, voxels=int(mask.sum())))
    distance = distance_transform_edt(labels != 511, sampling=native.header.get_zooms())
    superficial = (labels == 525) & (distance <= 6.0)
    result[superficial] = 3
    catalog.insert(2, dict(id=None, name="Subcutaneous fat estimate", color=[255, 171, 31],
                           voxels=int(superficial.sum())))
    payload = gzip.compress(result.tobytes(order="F"), mtime=0)
    (ROOT / "assets/charm.bin.gz").write_bytes(payload)
    (ROOT / "assets/charm.json").write_text(json.dumps(catalog, indent=2) + "\n")
    print(len(catalog), "labels", catalog[:3])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", type=Path, help="m2m_dave5/segmentation/labeling.nii.gz")
    args = parser.parse_args()
    volume = native_volume()
    if args.pack:
        pack(args.pack, volume)
    else:
        nib.save(volume, "native.nii.gz")
