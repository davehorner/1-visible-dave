"""Export the Android PAL fix against an unmodified crates.io 0.10.1 directory."""
import argparse
import difflib
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("baseline", type=Path, help="Unmodified iceoryx2-pal-posix 0.10.1 source")
args = parser.parse_args()
root = Path(__file__).resolve().parent.parent
vendor = root / "vendor/iceoryx2-pal-posix"
parts = []
for source, target in [
    ("src/android/mman.rs", "src/android/mman.rs"),
    ("Cargo.toml.orig", "Cargo.toml"),
    ("tests/android_shared_memory_tests.rs", "tests/android_shared_memory_tests.rs"),
]:
    old_file = args.baseline / source
    old = old_file.read_text(encoding="utf-8").splitlines(keepends=True) if old_file.exists() else []
    new = (vendor / source).read_text(encoding="utf-8").splitlines(keepends=True)
    prefix = "iceoryx2-pal/posix/" + target
    parts.extend(difflib.unified_diff(old, new, fromfile="a/" + prefix if old_file.exists() else "/dev/null", tofile="b/" + prefix))
destination = root / "patches/iceoryx2-android-shared-memory.patch"
destination.parent.mkdir(exist_ok=True)
destination.write_text("".join(parts), encoding="utf-8", newline="\n")
print(destination)
