"""Exercise two running debug viewers. Use a Windows Bonjour build launched
with VISIBLE_DAVE_PD_TEST_DIR set to a fresh directory and an Android debug
build with pd-timing. Run on an isolated LAN with only the test BLE advertiser.
The script switches sessions, plays editor-demo and leaves both disconnected.
"""
import argparse
import json
import subprocess
import time
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("serial")
    parser.add_argument("windows_ble_name")
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--cycles", type=int, default=3)
    args = parser.parse_args()
    root = args.directory

    def adb(*command):
        return subprocess.check_output(
            [args.adb, "-s", args.serial, *command], timeout=15, encoding="utf8", errors="replace"
        ).strip()

    def phone(action):
        extra = ["--ei", "emidi-test", str(action)] if isinstance(action, int) else [
            "--es", "ble-join", action
        ]
        adb("shell", "am", "start", "-n", "org.visibledave.brain/.MainActivity", *extra)
        time.sleep(0.9)

    def windows(action):
        token = str(time.time_ns())
        tmp = root / "request.tmp"
        tmp.write_text(f"{token}:{action}")
        tmp.replace(root / "request.txt")
        for _ in range(100):
            time.sleep(0.1)
            try:
                response = json.loads((root / "response.json").read_text(encoding="utf8"))
            except (OSError, json.JSONDecodeError):
                continue
            if response.get("token") == token:
                if response.get("error"):
                    raise RuntimeError(response["error"])
                return response
        raise TimeoutError(f"No Windows response for {action}")

    if args.cycles < 1:
        parser.error("--cycles must be positive")
    pid = adb("shell", "pidof", "org.visibledave.brain")
    previous = ""

    def check(label, windows_host):
        nonlocal previous
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            phone(234)
            response = windows(234)
            local = (root / "timing.log").read_text(encoding="utf8").splitlines()[-1]
            if adb("shell", "pidof", "org.visibledave.brain") != pid:
                raise RuntimeError("Android process changed")
            logs = adb("logcat", "-d", "--pid=" + pid, "-t", "1500")
            remote = next((line for line in reversed(logs.splitlines()) if "PD_TIMING status" in line), "")
            fresh = remote and remote != previous
            previous = remote

            def ready(line, host):
                return (f"host={str(host).lower()} " in line and "ready=1 " in line
                        and "clock=Some" in line and '"editor-demo"' in line and ", true))" in line)

            if fresh and ready(local, windows_host) and ready(remote, not windows_host):
                if max(response["rms"]) > -95:
                    print(label, local, remote, response["rms"], flush=True)
                    return
        raise TimeoutError(f"{label}: {local} / {remote} / {response}")

    def burst():
        windows(259)
        time.sleep(1)
        status = windows(252)
        event = status["rendered"]
        if not event or event["value"] != 599 or event["seq"] != status["document"]["last"]["seq"]:
            raise AssertionError(status)

    def disconnect():
        try:
            windows(238)
        finally:
            phone(238)
            phone(5)

    try:
        disconnect()
        for cycle in range(args.cycles):
            windows(246)
            time.sleep(3)
            phone(2)
            windows(227)
            # Opening the demo asynchronously resets playback on a cold start.
            deadline = time.monotonic() + 15
            while windows(234)["id"] != "editor-demo":
                if time.monotonic() >= deadline:
                    raise TimeoutError("Windows Pd demo did not load")
                time.sleep(0.25)
            time.sleep(2)
            windows(228)
            check(f"{cycle} LAN Windows", True)
            burst()
            phone(5)
            windows(229)
            time.sleep(2)
            phone(args.windows_ble_name)
            check(f"{cycle} BLE Windows", True)
            burst()
            disconnect()
            phone(229)
            time.sleep(2)
            windows(236)
            time.sleep(5)
            windows(237)
            check(f"{cycle} BLE Android", False)
            disconnect()
            phone(1)
            time.sleep(3)
            windows(247)
            check(f"{cycle} LAN Android", False)
            disconnect()
    finally:
        disconnect()


if __name__ == "__main__":
    main()
