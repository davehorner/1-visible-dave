"""Run browser audio tests from the MIDI crate selected by Cargo.lock."""
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
    "--filter-platform", "wasm32-unknown-unknown",
], cwd=root, text=True, encoding="utf-8"))
packages = [p for p in metadata["packages"] if p["name"] == "e_midi"]
if len(packages) != 1:
    raise SystemExit("Expected exactly one resolved e_midi package")
package = packages[0]
test = Path(package["manifest_path"]).parent / "tests" / "browser-audio.test.mjs"
if not test.is_file():
    raise SystemExit(f"e_midi {package['version']} does not include browser audio tests")
print(f"Testing resolved e_midi {package['version']}", flush=True)
subprocess.run(["node", "--test", str(test)], cwd=root, check=True)
