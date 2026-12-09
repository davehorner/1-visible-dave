"""Checks that native WM filling cannot overwrite anatomy or paint uncertain tissue."""
import importlib.util
from pathlib import Path
import unittest
import gzip
import json
import hashlib
import numpy as np

spec = importlib.util.spec_from_file_location("register_atlas", Path(__file__).with_name("register-atlas.py"))
atlas = importlib.util.module_from_spec(spec)
spec.loader.exec_module(atlas)


class WhiteMatterFillTests(unittest.TestCase):
    def test_fills_confident_interior_gaps_preserving_existing_regions(self):
        labels = np.zeros((12, 12, 12), dtype=np.uint8)
        mask = np.zeros_like(labels, dtype=bool)
        mask[1:-1, 1:-1, 1:-1] = True
        probability = np.zeros_like(labels, dtype=np.float32)
        probability[4:8, 4:8, 4:8] = 0.95
        labels[5, 5, 5] = 42  # Existing cortical/nuclear label wins.
        probability[6, 6, 6] = 0.5  # Uncertain tissue remains unassigned.
        probability[2, 2, 2] = 0.99  # Isolated noise is removed.
        probability[1, 4:8, 4:8] = 0.99  # Mask-edge contamination is excluded.
        probability[0, :, :] = 1.0  # Nothing outside the mask may be filled.
        original = labels.copy()
        filled, additions = atlas.fill_white_matter(labels, probability, mask, (1., 1., 1.5), 146)
        self.assertEqual(filled[4, 4, 4], 146)
        self.assertEqual(filled[5, 5, 5], 42)
        self.assertEqual(filled[6, 6, 6], 0)
        self.assertEqual(filled[2, 2, 2], 0)
        self.assertFalse(additions[1].any())
        self.assertFalse(additions[~mask].any())
        np.testing.assert_array_equal(labels, original)
        np.testing.assert_array_equal(filled[~additions], original[~additions])
        self.assertTrue(np.all(filled[additions] == 146))

    def test_generated_native_fill_preserves_registered_labels(self):
        root = Path(__file__).resolve().parents[1]
        work = root / "inspection/atlas"
        if not (work / "native-atlas-regions.nii.gz").exists():
            self.skipTest("Run register-atlas.py to create native QC intermediates")
        import os
        os.environ.setdefault("ITK_GLOBAL_DEFAULT_NUMBER_OF_THREADS", "1")
        import ants
        before = ants.image_read(str(work / "native-regions-before-wm.nii.gz")).numpy().astype(np.uint8)
        probability = ants.image_read(str(work / "native-wm-probability.nii.gz")).numpy()
        mask = ants.image_read(str(root / "scripts/atlas-inputs/brain-mask.nii.gz"))
        expected, added = atlas.fill_white_matter(before, probability, mask.numpy() > 0, mask.spacing, 146)
        metadata = json.loads((root / "assets/atlas/regions.json").read_text())
        raw = gzip.decompress((root / "assets/atlas/labels.bin.gz").read_bytes())
        actual = np.frombuffer(raw, dtype=np.uint8).reshape(tuple(reversed(metadata["dims"]))).transpose(2, 1, 0)
        np.testing.assert_array_equal(actual, expected)
        np.testing.assert_array_equal(actual[before > 0], before[before > 0])
        self.assertGreater(int(added.sum()), 0)
        self.assertEqual(int(added.sum()), metadata["quality"]["native_wm_added_voxels"])
        self.assertEqual(hashlib.sha256(raw).hexdigest(), metadata["labels_sha256"])
        packed = gzip.decompress((root / "assets/atlas/brain-mask.bits.gz").read_bytes())
        support = np.unpackbits(np.frombuffer(packed,dtype=np.uint8),bitorder="little")[:actual.size].reshape(tuple(reversed(metadata["dims"]))).transpose(2,1,0)>0
        self.assertTrue(support[actual>0].all())
        self.assertTrue(support[mask.numpy()>0].all())
        self.assertEqual(hashlib.sha256(packed).hexdigest(),metadata["brain_support"]["sha256"])
        nifti=ants.image_read(str(root/"assets/atlas/brain-mask.nii.gz"))
        np.testing.assert_array_equal(nifti.numpy(),support.astype(np.uint8))
        np.testing.assert_allclose(nifti.spacing,mask.spacing)
        np.testing.assert_allclose(nifti.origin,mask.origin)
        np.testing.assert_allclose(nifti.direction,mask.direction)
        self.assertEqual(hashlib.sha256((root/"assets/atlas/brain-mask.nii.gz").read_bytes()).hexdigest(),metadata["brain_support"]["nifti_sha256"])

    def test_cortical_rim_requires_native_tissue_and_keeps_regional_names(self):
        raw = np.zeros((14,14,14), dtype=np.uint8)
        mask = np.zeros_like(raw, dtype=bool); mask[4:10,4:10,4:10] = True
        gm = np.zeros_like(raw, dtype=np.float32); wm = gm.copy()
        raw[4,6,6] = 42
        raw[3,6,6] = 42; gm[3,6,6] = .95  # Supported immediate cortical rim.
        raw[1,6,6] = 42; gm[1,6,6] = .99  # Too far outside extraction mask.
        raw[3,5,6] = 42; gm[3,5,6] = .3  # Uncertain outside tissue.
        gm[5,6,6] = .95  # Native gray matter, no parcel label.
        gm[2,6,6] = .99  # Generic filling cannot paint an outside halo.
        result, retained, added = atlas.cortical_rim_labels(raw,gm,wm,mask,(1.,1.,1.),147)
        self.assertEqual(result[3,6,6],42)
        self.assertEqual(result[4,6,6],42)
        self.assertEqual(result[5,6,6],147)
        self.assertEqual(result[1,6,6],0)
        self.assertEqual(result[3,5,6],0)
        self.assertEqual(result[2,6,6],0)
        self.assertFalse(added[~mask].any())
        self.assertTrue(retained[3,6,6])


if __name__ == "__main__":
    unittest.main()
