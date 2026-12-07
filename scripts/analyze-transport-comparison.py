"""Analyze controlled native application transport benchmark results."""
import argparse
import json
import math
from pathlib import Path
import statistics

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("folder", type=Path)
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
    cohort = [r for r in runs if r["mode"] == mode]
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
        }
    reconnects = [c for r in cohort for c in r.get("reconnects", [])]
    summary["modes"][mode] = {
        "trials": len(cohort), "failed_trials": [r["error"] for r in cohort if r.get("error")],
        "phases": phases, "reconnect_attempts": len(reconnects),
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
        summary["runs"].append({"mode": mode, "error": run.get("error"),
                                "background_bars_advanced": background[-1]["bar"] - background[0]["bar"] if background else None,
                                "reconnects": run.get("reconnects", []),
                                "temperature_deci_c": temperatures})

(args.folder / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
print(json.dumps(summary["modes"], indent=2))
