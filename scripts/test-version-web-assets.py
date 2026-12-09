import base64
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("version_assets", Path(__file__).with_name("version-web-assets.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class WebAssets(unittest.TestCase):
    def build(self, root, prefix, snippet):
        (root / "snippets/pkg").mkdir(parents=True)
        (root / "snippets/pkg/inline0.js").write_text(snippet)
        entry = b"import './snippets/pkg/inline0.js';"
        (root / "viewer.js").write_bytes(entry)
        integrity = "sha384-" + base64.b64encode(hashlib.sha384(entry).digest()).decode()
        (root / "index.html").write_text(f'<link href="{prefix}viewer.js" integrity="{integrity}"><script>import "{prefix}viewer.js";</script>')
        return integrity

    def test_snippet_change_changes_url_without_invalidating_integrity(self):
        for prefix in ("/", "/1-visible-dave/", "https://example.com/app/"):
            with tempfile.TemporaryDirectory() as tmp:
                roots = [Path(tmp) / name for name in ("old", "new")]
                versions = []
                for root, snippet in zip(roots, ("old module", "new module")):
                    integrity = self.build(root, prefix, snippet)
                    version = module.version_assets(root, prefix)
                    versions.append(version)
                    html = (root / "index.html").read_text()
                    self.assertIn(f'{prefix}builds/{version}/viewer.js', html)
                    self.assertIn(integrity, html)
                    self.assertEqual((root / "viewer.js").read_bytes(), (root / "builds" / version / "viewer.js").read_bytes())
                    self.assertEqual((root / "builds" / version / "snippets/pkg/inline0.js").read_text(), snippet)
                self.assertNotEqual(*versions)


if __name__ == "__main__":
    unittest.main()
