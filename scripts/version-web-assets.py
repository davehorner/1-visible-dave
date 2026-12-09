"""Give each generated module graph an immutable URL, preserving Trunk's SRI.

wasm-bindgen reuses snippet paths and can reorder inline module numbers between
builds. Trunk's entry filename alone does not distinguish those changes.
Keep root assets for runtime URLs and publish an identical versioned snapshot
for the HTML entry point and its relative module imports.
"""
import hashlib
import os
from pathlib import Path
import shutil


def version_assets(root: Path, public_url: str) -> str:
    files = sorted(p for p in root.rglob("*") if p.is_file())
    digest = hashlib.sha256()
    for path in files:
        digest.update(path.relative_to(root).as_posix().encode() + b"\0")
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        digest.update(b"\0")
    version = digest.hexdigest()[:24]
    prefix = public_url.rstrip("/") + "/"
    snapshot = root / "builds" / version
    for path in files:
        if path == root / "index.html":
            continue
        target = snapshot / path.relative_to(root)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
    index = root / "index.html"
    html = index.read_text(encoding="utf-8")
    # Match complete quoted URLs so a replacement cannot match another asset
    # name, an external URL, or the replacement's own prefix.
    for path in files:
        relative = path.relative_to(root).as_posix()
        if relative == "index.html":
            continue
        old = prefix + relative
        new = prefix + "builds/" + version + "/" + relative
        for quote in ('"', "'"):
            html = html.replace(quote + old + quote, quote + new + quote)
    index.write_text(html, encoding="utf-8")
    return version


if __name__ == "__main__":
    version = version_assets(Path(os.environ["TRUNK_STAGING_DIR"]), os.environ["TRUNK_PUBLIC_URL"])
    print(f"Versioned web module graph: {version}")
