"""Capture isolated enumeration allocation, CPU, private memory and handle counts."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import time

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "inspection/benchmark-python"))
import psutil

exe = root / "tools/iceoryx-tunnel-probe/target/release/discovery-profile.exe"
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("iterations", nargs="?", default=80000, type=int)
parser.add_argument("--output", type=Path, default=root / "inspection/discovery-profile.json")
args = parser.parse_args()
proc = subprocess.Popen([str(exe), str(args.iterations)], stdout=subprocess.PIPE,
                        text=True, creationflags=subprocess.CREATE_NO_WINDOW)
sampled = psutil.Process(proc.pid)
rows = []
for line in proc.stdout:
    if not line.startswith(("READY", "scans=")):
        continue
    try:
        memory = sampled.memory_info()
        cpu = sampled.cpu_times()
        row = {"at": time.monotonic(), "line": line.strip(),
               "private_bytes": memory.private, "rss_bytes": memory.rss,
               "cpu_s": cpu.user + cpu.system, "handles": sampled.num_handles()}
        rows.append(row)
        print(json.dumps(row), flush=True)
    except psutil.NoSuchProcess:
        pass
proc.wait()
args.output.write_text(json.dumps(rows, indent=2))
raise SystemExit(proc.returncode)
