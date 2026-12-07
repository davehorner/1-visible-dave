"""Summarize and validate the recorded Visible Dave tunnel session."""
import json
import statistics
from collections import Counter
from pathlib import Path

root = Path(__file__).resolve().parent.parent

def read(name):
    records = []
    for line in (root / "inspection" / name).read_text(encoding="utf-8", errors="replace").splitlines():
        marker = "e_midi telemetry "
        if marker in line:
            records.append(json.loads(line.split(marker, 1)[1]))
    return records

host = read("tunnel-sync2-desktop.err")
phone = read("tunnel-sync2-phone.log")
phone = [r for r in phone if r["sequence"] > 0 and r["ready"] > 0]
result = {"transport": "iceoryx2 e_midi_sync_v1 over Zenoh tunnel", "group_gates": {}, "trade_bars": {}}
for name, rows in [("desktop", host), ("phone", phone)]:
    groups = [r for r in rows if r["sequence"] == 2 and r["group_performance"] and r["bar"] > 0]
    observed = Counter((r["turn"], r["audible"]) for r in groups)
    expected = {"A call": name == "desktop", "B response": name == "phone", "A + B unison": True}
    mismatches = [r for r in groups if r["audible"] != expected[r["turn"]]]
    assert not mismatches, (name, "incorrect group gate", mismatches)
    assert set(expected) <= {r["turn"] for r in groups}, (name, "missing group phases")
    result["group_gates"][name] = {f"{turn}: audible={audible}": n for (turn, audible), n in observed.items()}
    traded = [r for r in rows if r["sequence"] == 3 and r["alternating"] and r["bar"] > 0]
    assert traded and all(r["audible"] == ((r["bar"] % 2 == 0) == (name == "desktop")) for r in traded), (name, "incorrect alternating gate")
    assert {r["turn"] for r in traded} == {"Host", "Guest"}, (name, "missing alternating turn")
    result["trade_bars"][name] = len(traded)
    paused = [r for r in rows if r["sequence"] == 4]
    assert paused and not any(r["audible"] for r in paused), (name, "shared pause not silent")

drift = [r["drift_ms"] for r in phone if r["sequence"] in (1, 2, 3) and r["audible"] and r["drift_ms"] is not None]
result["phone_audible_drift_ms"] = {"samples": len(drift), "min": min(drift), "max": max(drift), "median": statistics.median(drift)}
memberships = []
for row in host:
    if row["sequence"] == 2:
        value = (row["peers"], row["ready"])
        if not memberships or memberships[-1] != value:
            memberships.append(value)
assert (2, 2) in memberships and (1, 1) in memberships, "browser membership did not change"
result["group_sequence_2_membership_transitions"] = memberships
result["shared_pause_sequence"] = 4
result["scope"] = "actual desktop and Android applications; real WASM viewer through WebSocket gateway; software timing estimates, not acoustic calibration"
destination = root / "inspection/tunnel-sync-summary.json"
destination.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
print(json.dumps(result, indent=2))
