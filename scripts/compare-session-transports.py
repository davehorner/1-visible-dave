"""Controlled A-B-B-A application benchmark; requires a connected debug phone.

Both runtime modes use one APK/EXE; separately built feature-disabled/enabled
APKs quantify packaging. Results contain process metrics, not acoustic capture.
Install psutil under inspection/benchmark-python before running.
"""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import threading
import time
import zipfile

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "inspection/benchmark-python"))
import psutil

APP = "org.visibledave.brain"
ADB = Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk/platform-tools/adb.exe"
EXE = ROOT / "target/x86_64-pc-windows-msvc/release/visible-dave-tunnel.exe"
NO_WINDOW = subprocess.CREATE_NO_WINDOW

def command(args, timeout=30, check=True):
    result = subprocess.run([str(a) for a in args], capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=timeout,
                            creationflags=NO_WINDOW)
    if check and result.returncode:
        raise RuntimeError(f"command failed ({result.returncode}): {args[:3]}: {result.stderr} {result.stdout}")
    return result.stdout

def adb(*args, **kwargs):
    return command([ADB, *args], **kwargs)

def action(number):
    adb("shell", "am", "start", "-n", APP + "/.MainActivity", "--ei", "emidi-test", str(number))

def sha(path):
    return hashlib.file_digest(path.open("rb"), "sha256").hexdigest()

class Log:
    def __init__(self, path):
        self.file = path.open("w", encoding="utf-8")
        self.records = []
        self.latest = None
        self.lines = []
        self.lock = threading.Lock()

    def consume(self, stream):
        for line in stream:
            at = time.monotonic()
            with self.lock:
                self.file.write(line)
                self.file.flush()
                self.lines.append((at, line.rstrip()))
                if "e_midi telemetry " in line:
                    try:
                        value = json.loads(line.split("e_midi telemetry ", 1)[1])
                    except ValueError:
                        continue
                    self.latest = value
                    self.records.append({"at": at, **value})

    def attach(self, stream):
        thread = threading.Thread(target=self.consume, args=(stream,), daemon=True)
        thread.start()

    def snapshot(self):
        with self.lock:
            return dict(self.latest) if self.latest else None

class Trial:
    def __init__(self, folder, mode, ip):
        self.folder, self.mode, self.ip = folder, mode, ip
        folder.mkdir()
        self.phone_log = Log(folder / "phone.log")
        self.desktop_logs = []
        self.samples = []
        self.events = []
        self.phone_pid = None
        self.desktop = None
        self.logger = None
        self.prev = None
        self.last_status = {}

    def event(self, phase, **values):
        item = {"at": time.monotonic(), "phase": phase, **values}
        self.events.append(item)
        print(json.dumps({"run": self.folder.name, **item}), flush=True)

    def launch_desktop(self):
        env = dict(os.environ)
        for key in list(env):
            if key.startswith("VISIBLE_DAVE_") or key == "EMIDI_BROWSER_ENDPOINT_FILE":
                env.pop(key)
        env.update(VISIBLE_DAVE_BENCH=self.mode, RUST_LOG="info",
                   VISIBLE_DAVE_IPC_ROOT="C:\\Temp\\visible-dave-benchmark-v1",
                   VISIBLE_DAVE_BENCH_DIRECT_ENDPOINT=f"tcp/{self.ip}:7477")
        if self.mode == "tunnel":
            env.update(VISIBLE_DAVE_TUNNEL="join", VISIBLE_DAVE_TUNNEL_ENDPOINT=f"tcp/{self.ip}:7457")
        log = Log(self.folder / f"desktop-{len(self.desktop_logs)}.log")
        self.desktop = subprocess.Popen([str(EXE)], cwd=ROOT, env=env,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                                        text=True, encoding="utf-8", errors="replace",
                                        creationflags=NO_WINDOW)
        log.attach(self.desktop.stderr)
        self.desktop_logs.append(log)
        self.process = psutil.Process(self.desktop.pid)
        self.prev = None
        return time.monotonic()

    def start(self):
        adb("shell", "am", "force-stop", APP)
        self.logger = subprocess.Popen([str(ADB), "logcat", "-v", "threadtime", "-T", "1",
                                        "BrainViewer:I", "AndroidRuntime:E", "*:S"],
                                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                       text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        self.phone_log.attach(self.logger.stdout)
        launch = ["shell", "am", "start", "-W", "-n", APP + "/.MainActivity",
                  "--es", "emidi-benchmark", self.mode]
        if self.mode == "tunnel":
            launch += ["--ez", "emidi-tunnel", "true"]
        adb(*launch)
        self.phone_pid = int(adb("shell", "pidof", APP).strip())
        began = self.launch_desktop()
        self.event("warmup", phone_pid=self.phone_pid, desktop_pid=self.desktop.pid)
        deadline = began + 65
        while time.monotonic() < deadline:
            state = self.desktop_logs[-1].snapshot()
            if state and state["ready"] > 0 and state["active"]:
                break
            if self.desktop.poll() is not None:
                raise RuntimeError("desktop exited during startup")
            time.sleep(.25)
        else:
            raise RuntimeError("session failed to become clock-ready")
        clock_ready_after = time.monotonic() - began
        time.sleep(max(0, began + 35 - time.monotonic()))
        self.event("ready", clock_ready_after_s=clock_ready_after, warmup_elapsed_s=time.monotonic() - began)

    def audio_state(self, label):
        text = adb("shell", "dumpsys", "media.audio_flinger")
        rows = [line for line in text.splitlines()
                if re.search(rf"\b(?:yes|no)\s+{self.phone_pid}\b", line)
                and "AT::" not in line and not re.match(r"\s*\d\d-\d\d ", line)]
        service = adb("shell", "dumpsys", "activity", "services", APP)
        (self.folder / f"{label}-audio.txt").write_text("\n".join(rows), encoding="utf-8")
        (self.folder / f"{label}-service.txt").write_text(service, encoding="utf-8")
        return {"audio_track_active": any(re.search(rf"\byes\s+{self.phone_pid}\b", line) for line in rows),
                "foreground_service": "isForeground=true" in service, "track_rows": rows}

    def sample(self, phase):
        at = time.monotonic()
        if int(adb("shell", "pidof", APP).strip()) != self.phone_pid:
            raise RuntimeError("phone process died or restarted")
        output = adb("shell", f"run-as {APP} sh -c 'cat /proc/{self.phone_pid}/stat; cat /proc/{self.phone_pid}/smaps_rollup; cat /proc/meminfo'")
        lines = output.splitlines()
        fields = lines[0].rsplit(")", 1)[1].split()
        ticks = int(fields[11]) + int(fields[12])
        rollup = {match[1]: int(match[2]) for line in lines[1:]
                  if (match := re.match(r"([A-Za-z_]+):\s+(\d+) kB", line))}
        cpu = self.process.cpu_times()
        desktop_cpu = cpu.user + cpu.system
        memory = self.process.memory_info()
        row = {"at": at, "phase": phase, "phone_pid": self.phone_pid,
               "desktop_pid": self.desktop.pid, "phone_pss_kb": rollup["Pss"],
               "phone_swap_pss_kb": rollup["SwapPss"], "phone_rss_kb": rollup["Rss"],
               "phone_shmem_pss_kb": rollup.get("Pss_Shmem"),
               "phone_system_mem_available_kb": rollup.get("MemAvailable"),
               "desktop_rss_bytes": memory.rss, "desktop_private_bytes": memory.private,
               "desktop_system_cpu_percent": psutil.cpu_percent(),
               "desktop_status": self.desktop_logs[-1].snapshot(), "phone_status": self.phone_log.snapshot()}
        if self.prev:
            interval = at - self.prev[0]
            row.update(phone_cpu_one_core_pct=(ticks - self.prev[1]) / 100 / interval * 100,
                       desktop_cpu_one_core_pct=(desktop_cpu - self.prev[2]) / interval * 100,
                       interval_s=interval, phone_cpu_seconds=(ticks-self.prev[1])/100,
                       desktop_cpu_seconds=desktop_cpu-self.prev[2])
        self.prev = (at, ticks, desktop_cpu)
        self.samples.append(row)
        return row

    def phase(self, name, seconds):
        self.event(name)
        self.prev = None
        self.sample(name)
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            time.sleep(min(5, max(0, end - time.monotonic())))
            self.sample(name)
        battery = adb("shell", "dumpsys", "battery")
        (self.folder / f"{name}-battery.txt").write_text(battery, encoding="utf-8")
        meminfo = adb("shell", "dumpsys", "meminfo", "-s", str(self.phone_pid))
        (self.folder / f"{name}-meminfo.txt").write_text(meminfo, encoding="utf-8")
        graphics = re.search(r"Graphics:\s+(\d+)", meminfo)
        self.event(name + "-done", samples=sum(s["phase"] == name for s in self.samples),
                   android_graphics_kb=int(graphics[1]) if graphics else None)

    def reconnect(self, attempt):
        self.event("reconnect", attempt=attempt)
        original_sequence = self.phone_log.snapshot()["sequence"]
        self.desktop.terminate()
        self.desktop.wait(timeout=10)
        time.sleep(1)
        began = self.launch_desktop()
        deadline = began + 50
        ready_at = None
        started_at = None
        while time.monotonic() < deadline:
            log = self.desktop_logs[-1]
            with log.lock:
                for at, line in log.lines:
                    if ready_at is None and "Clock ready" in line:
                        ready_at = at
                    if "e_midi started role=follower" in line and f"seq={original_sequence} " in line:
                        started_at = at
            if started_at is not None:
                break
            if self.desktop.poll() is not None:
                break
            time.sleep(.2)
        result = {"attempt": attempt, "success": started_at is not None,
                  "ready_s": ready_at - began if ready_at else None,
                  "catchup_audio_s": started_at - began if started_at else None,
                  "host_sequence_before": original_sequence,
                  "host_sequence_after": self.phone_log.snapshot()["sequence"],
                  "phone_pid_unchanged": int(adb("shell", "pidof", APP).strip()) == self.phone_pid}
        self.event("reconnect-result", **result)
        return result

    def save(self, **extra):
        result = {"mode": self.mode, "events": self.events, "samples": self.samples,
                  "desktop_telemetry": [r for log in self.desktop_logs for r in log.records],
                  "phone_telemetry": self.phone_log.records, **extra}
        (self.folder / "result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
        return result

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default="inspection/transport-comparison")
    parser.add_argument("--ip", default="192.168.254.136")
    args = parser.parse_args()
    folder = ROOT / args.output
    folder.mkdir(exist_ok=False)
    apks = {}
    for mode in ("direct", "tunnel"):
        path = ROOT / f"inspection/benchmark-{mode}.apk"
        with zipfile.ZipFile(path) as archive:
            native = archive.getinfo("lib/arm64-v8a/libbrain_viewer.so")
            apks[mode] = {"bytes": path.stat().st_size, "sha256": sha(path),
                          "native_uncompressed_bytes": native.file_size, "native_zip_bytes": native.compress_size}
    assert adb("shell", "getconf", "CLK_TCK").strip() == "100", "update CPU tick conversion for this phone"
    metadata = {"apk_sizes": apks, "runtime_apk": apks["tunnel"], "exe_sha256": sha(EXE),
                "sampler_sha256": sha(Path(__file__)),
                "order": ["direct", "tunnel", "tunnel", "direct"], "foreground_s": 40,
                "groups_s": 40, "background_s": 60, "warmup_min_s": 35,
                "sample_interval_s": 5, "cpu_unit": "100% = one fully occupied CPU core",
                "phone_memory": "kernel smaps_rollup: resident PSS and SwapPss recorded separately",
                "phone_host_both_modes": True, "wlan_route": adb("shell", "ip", "route"),
                "build_profiles": "optimized Rust release on both devices; same Android debug package/signing configuration for both APK size builds",
                "rendering": "same static brain views; camera animation disabled only in explicit benchmark mode",
                "device": adb("shell", "getprop", "ro.product.model").strip(),
                "android": adb("shell", "getprop", "ro.build.version.release").strip(),
                "phone_start_battery": adb("shell", "dumpsys", "battery"),
                "stay_awake_while_charging": adb("shell", "settings", "get", "global", "stay_on_while_plugged_in").strip(),
                "display_size": adb("shell", "wm", "size").strip(),
                "desktop_logical_cpus": psutil.cpu_count(), "source_commit": command(["git", "rev-parse", "HEAD"]).strip()}
    (folder / "metadata.json").write_text(json.dumps(metadata, indent=2), encoding="utf-8")
    adb("install", "-r", str(ROOT / "inspection/benchmark-tunnel.apk"), timeout=90)
    results = []
    for number, mode in enumerate(metadata["order"], 1):
        trial = Trial(folder / f"{number}-{mode}", mode, args.ip)
        failed = False
        try:
            trial.start()
            action(3)
            time.sleep(3)
            trial.phase("foreground", 40)
            action(7)
            time.sleep(3)
            trial.phase("groups", 40)
            trial.event("background-before", **trial.audio_state("foreground-end"))
            adb("shell", "input", "keyevent", "KEYCODE_HOME")
            time.sleep(3)
            trial.phase("background", 60)
            background = trial.audio_state("background-end")
            trial.event("background-result", **background)
            reconnects = [trial.reconnect(1), trial.reconnect(2)]
            # Returning to the activity must not recreate its native player.
            pid_before = trial.phone_pid
            adb("shell", "am", "start", "-n", APP + "/.MainActivity")
            pid_after = int(adb("shell", "pidof", APP).strip())
            action(4)
            time.sleep(3)
            trial.sample("paused")
            results.append(trial.save(background=background, reconnects=reconnects,
                                      foreground_return_same_pid=pid_before == pid_after))
            trial.event("complete")
        except Exception as error:
            failed = True
            trial.event("failure", error=str(error))
            results.append(trial.save(error=str(error)))
        finally:
            if trial.logger:
                trial.logger.terminate()
                trial.logger.wait(timeout=10)
            if (number < 4 or failed) and trial.desktop and trial.desktop.poll() is None:
                trial.desktop.terminate()
                trial.desktop.wait(timeout=10)
    (folder / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print("COMPARISON COMPLETE " + str(folder), flush=True)

if __name__ == "__main__":
    main()
