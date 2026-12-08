"""Analyze controlled native application transport benchmark results."""
import argparse
import json
import math
from pathlib import Path
import re
import statistics

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("folder", type=Path)
parser.add_argument("--export", type=Path, help="Write aggregate evidence without raw device/network metadata")
args = parser.parse_args()
meta = json.loads((args.folder / "metadata.json").read_text(encoding="utf-8"))
runs = json.loads((args.folder / "results.json").read_text(encoding="utf-8"))

def median(values):
    return statistics.median(values) if values else None

def percentile(values, fraction):
    return sorted(values)[max(0, math.ceil(len(values) * fraction) - 1)] if values else None

def phase_telemetry(run, phase, key="desktop_telemetry"):
    begin = next((e["at"] for e in run["events"] if e["phase"] == phase), None)
    end = next((e["at"] for e in run["events"] if e["phase"] == phase + "-done"), None)
    if begin is None or end is None:
        return []
    return [r for r in run[key] if begin <= r["at"] <= end]

summary = {"metadata": meta, "modes": {}, "runs": []}
for mode in ("direct", "tunnel"):
    all_cohort = [r for r in runs if r["mode"] == mode]
    cohort = [r for r in all_cohort if not r.get("error")]
    phases = {}
    for phase in ("foreground", "groups", "background"):
        samples = [s for r in cohort for s in r["samples"] if s["phase"] == phase]
        cpu = [s for s in samples if "interval_s" in s]
        interval = sum(s["interval_s"] for s in cpu)
        telemetry = [s for r in cohort for s in phase_telemetry(r, phase)]
        eligible = [s for s in telemetry if s["active"] and s["ready"] > 0 and s["peers"] > 0
                    and s["audible"] and not s["catching_up"] and s["drift_ms"] is not None]
        drift = [abs(s["drift_ms"]) for s in eligible]
        graphics = [e["android_graphics_kb"] / 1024 for r in cohort for e in r["events"]
                    if e["phase"] == phase + "-done" and e.get("android_graphics_kb") is not None]
        phases[phase] = {
            "samples": len(samples), "measured_cpu_interval_s": interval,
            "phone_cpu_one_core_pct": sum(s["phone_cpu_seconds"] for s in cpu) / interval * 100 if interval else None,
            "desktop_cpu_one_core_pct": sum(s["desktop_cpu_seconds"] for s in cpu) / interval * 100 if interval else None,
            "phone_resident_pss_mib": median([s["phone_pss_kb"] / 1024 for s in samples]),
            "phone_swap_pss_mib": median([s["phone_swap_pss_kb"] / 1024 for s in samples]),
            "phone_pss_plus_swap_mib": median([(s["phone_pss_kb"] + s["phone_swap_pss_kb"]) / 1024 for s in samples]),
            "phone_shared_pss_mib": median([s["phone_shmem_pss_kb"] / 1024 for s in samples if s["phone_shmem_pss_kb"] is not None]),
            "phone_system_available_mib": median([s["phone_system_mem_available_kb"] / 1024 for s in samples if s.get("phone_system_mem_available_kb") is not None]),
            "phone_graphics_pss_mib": median(graphics),
            "desktop_working_set_mib": median([s["desktop_rss_bytes"] / 1048576 for s in samples]),
            "desktop_private_commit_mib": median([s["desktop_private_bytes"] / 1048576 for s in samples]),
            "desktop_system_cpu_pct": median([s["desktop_system_cpu_percent"] for s in samples]),
            "audible_drift_samples": len(drift), "median_absolute_drift_ms": median(drift),
            "p95_absolute_drift_ms": percentile(drift, .95), "max_absolute_drift_ms": max(drift) if drift else None,
            "median_rtt_ms": median([s["rtt_ms"] for s in eligible if s["rtt_ms"] is not None]),
            "steady_disconnected_telemetry_samples": sum(not s["active"] or s["ready"] == 0 or s["peers"] == 0 for s in telemetry),
            "desktop_private_growth_mib_per_trial": [
                (subset[-1]["desktop_private_bytes"] - subset[0]["desktop_private_bytes"]) / 1048576
                for run in cohort if (subset := [s for s in run["samples"] if s["phase"] == phase])],
            "phone_pss_swap_growth_mib_per_trial": [
                ((subset[-1]["phone_pss_kb"] + subset[-1]["phone_swap_pss_kb"]) -
                 (subset[0]["phone_pss_kb"] + subset[0]["phone_swap_pss_kb"])) / 1024
                for run in cohort if (subset := [s for s in run["samples"] if s["phase"] == phase])],
        }
    steady = [s for run in cohort for phase in ("foreground", "groups", "background")
              for s in phase_telemetry(run, phase) if s["active"] and s["ready"] > 0 and s["peers"] > 0
              and s["audible"] and not s["catching_up"] and s["drift_ms"] is not None]
    absolute_drift = [abs(s["drift_ms"]) for s in steady]
    reconnects = [c for r in all_cohort for c in r["events"] if c["phase"] == "reconnect-result"]
    summary["modes"][mode] = {
        "trials": len(all_cohort), "completed_trials": len(cohort), "failed_trials": [r["error"] for r in all_cohort if r.get("error")],
        "phases": phases, "reconnect_attempts": sum(e["phase"] == "reconnect" for r in all_cohort for e in r["events"]),
        "steady_drift": {"samples": len(steady), "median_absolute_ms": median(absolute_drift),
                         "p95_absolute_ms": percentile(absolute_drift, .95),
                         "max_absolute_ms": max(absolute_drift) if absolute_drift else None,
                         "median_rtt_ms": median([s["rtt_ms"] for s in steady])},
        "reconnect_successes": sum(c["success"] and c["phone_pid_unchanged"]
                                   and c["host_sequence_before"] == c["host_sequence_after"] for c in reconnects),
        "median_reconnect_ready_s": median([c["ready_s"] for c in reconnects if c["ready_s"] is not None]),
        "median_reconnect_catchup_s": median([c["catchup_audio_s"] for c in reconnects if c["catchup_audio_s"] is not None]),
        "max_reconnect_catchup_s": max((c["catchup_audio_s"] for c in reconnects if c["catchup_audio_s"] is not None), default=None),
        "background_active_track_trials": sum(r.get("background", {}).get("audio_track_active", False) for r in cohort),
        "background_foreground_service_trials": sum(r.get("background", {}).get("foreground_service", False) for r in cohort),
        "foreground_return_same_pid_trials": sum(r.get("foreground_return_same_pid", False) for r in cohort),
    }
    for index, run in enumerate(runs, 1):
        if run["mode"] != mode:
            continue
        temperatures = {}
        for file in (args.folder / f"{index}-{mode}").glob("*-battery.txt"):
            temperatures[file.stem] = next((int(line.split(":", 1)[1]) for line in file.read_text().splitlines() if line.strip().startswith("temperature:")), None)
        background = phase_telemetry(run, "background", "phone_telemetry")
        before = next((e for e in run["events"] if e["phase"] == "background-before"), None)
        after = next((e for e in run["events"] if e["phase"] == "background-result"), None)
        audio = {}
        if before and after and before.get("track_rows") and after.get("track_rows"):
            first, last = before["track_rows"][0], after["track_rows"][0]
            start_frame = re.findall(r"\b[0-9a-fA-F]{8}\b", first)[-1]
            end_frame = re.findall(r"\b[0-9a-fA-F]{8}\b", last)[-1]
            rate = int(re.search(r"\b[0-9a-fA-F]{8}\s+(\d{4,6})\s+\d+\s+", first)[1])
            audio = {"stream_frame_seconds": ((int(end_frame, 16)-int(start_frame, 16)) % 2**32) / rate,
                     "observed_seconds": after["at"] - before["at"], "sample_rate": rate}
        phone_pid = next(e["phone_pid"] for e in run["events"] if e["phase"] == "warmup")
        phone_text = "\n".join(line for line in (args.folder / f"{index}-{mode}/phone.log").read_text(encoding="utf-8", errors="replace").splitlines()
                               if re.search(rf"\s{phone_pid}\s+\d+\s+[A-Z]\s+BrainViewer:", line))
        desktop_text = (args.folder / f"{index}-{mode}/desktop-0.log").read_text(encoding="utf-8", errors="replace")
        transport_valid = all(text and ("session transport=iceoryx2" in text) == (mode == "tunnel")
                              for text in (phone_text, desktop_text))
        assert transport_valid, f"transport mode mismatch in run {index}"
        summary["runs"].append({"mode": mode, "error": run.get("error"),
                                "index": index, "transport_verified": transport_valid,
                                "background_bars_advanced": background[-1]["bar"] - background[0]["bar"] if background else None,
                                "background_audio_frames": audio,
                                "reconnects": run.get("reconnects", []),
                                "temperature_deci_c": temperatures})

(args.folder / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
if args.export:
    evidence = {"source_commit": meta["source_commit"], "cpu_unit": meta["cpu_unit"],
                "apk_sizes": meta["apk_sizes"], "modes": summary["modes"], "runs": summary["runs"]}
    evidence["per_trial_cpu"] = []
    for index, run in enumerate(runs, 1):
        phases = {}
        for phase in ("foreground", "groups", "background"):
            samples = [s for s in run["samples"] if s["phase"] == phase and "interval_s" in s]
            interval = sum(s["interval_s"] for s in samples)
            phases[phase] = {who: 100 * sum(s[who + "_cpu_seconds"] for s in samples) / interval
                             if interval else None for who in ("phone", "desktop")}
        evidence["per_trial_cpu"].append({"trial": index, "mode": run["mode"], "cpu": phases})
    args.export.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
print(json.dumps(summary["modes"], indent=2))
