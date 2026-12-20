"""Compare paired Pd probe logs and an optional 48 kHz mono signed 16-bit PCM recording."""
import argparse
import array
import cmath
import csv
import math
import statistics
from pathlib import Path

def log(path):
    result = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split("PD_TIMING ")[-1].split()
        if len(fields) != 5 or not fields[0].isdigit():
            continue
        seq, kind, stamp, due, rtt = fields
        event = result.setdefault(int(seq), {"due": int(due), "rtt": float(rtt)})
        if kind in event:
            raise ValueError("Repeated event. Supply logs from one patch generation.")
        event[kind] = float(stamp)
    return result

def onsets(samples, frequency):
    # Integrate the coherent component across the 95 ms tone, stepping by
    # 1 ms. A threshold on 10 ms peaks also detects short ambient sounds.
    kernel = [cmath.exp(2j * math.pi * frequency * i / 48000) for i in range(480)]
    blocks = [sum(s * k for s, k in zip(samples[i:i+48], kernel[i%480:i%480+48])) / 24
              for i in range(0, len(samples)-48, 48)]
    power = [abs(sum(blocks[i:i+95])) / 95 for i in range(len(blocks)-95)]
    # The host generates controls >=550 ms apart. A backed-up follower
    # can start two consecutive tones with only one tone duration between.
    spacing = 500 if frequency == 1000 else 100
    peaks = []
    for i in sorted(range(len(power)), key=power.__getitem__, reverse=True):
        if all(abs(i-j) >= spacing for j in peaks):
            peaks.append(i)
            if len(peaks) == 17:
                break
    if (len(peaks) < 17 or power[peaks[15]] <= 2 * power[peaks[16]]
            or power[peaks[15]] <= 6 * statistics.median(power)):
        raise ValueError(f"Cannot isolate 16 distinct {frequency} Hz tones")
    return sorted(peaks[:16])

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("host", "peer", "output"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--pcm", type=Path)
    parser.add_argument("--first", type=int, default=1)
    args = parser.parse_args()
    host, peer = log(args.host), log(args.peer)
    if args.pcm:
        samples = array.array("h", args.pcm.read_bytes())
        if max(map(abs, samples)) >= 32767:
            raise ValueError("Clipped recording. Lower patch gain and repeat.")
        a, b = onsets(samples, 1000), onsets(samples, 2100)
    rows = []
    for i in range(16):
        seq = args.first + i
        h, p = host[seq], peer[seq]
        if h["due"] != p["due"]:
            raise ValueError(f"Unmatched control {seq}")
        row = dict(seq=seq, kind="bang" if i % 2 else "slider", rtt_ms=h["rtt"], peer_rtt_ms=p["rtt"],
                   receive_ms=p["receive"]-h["input"], host_render_ms=h["render"]-h["input"],
                   peer_render_ms=p["render"]-h["input"], render_skew_ms=p["render"]-h["render"])
        if args.pcm:
            row.update(moto_onset_ms=a[i], pc_onset_ms=b[i], acoustic_skew_ms=b[i]-a[i])
        rows.append({k: round(v, 3) if isinstance(v, float) else v for k,v in row.items()})
    with args.output.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    for kind in ("slider", "bang"):
        for key in list(rows[0])[2:]:
            if key.endswith("onset_ms"):
                continue
            values = [r[key] for r in rows if r["kind"] == kind]
            print(kind, key, "median", round(statistics.median(values), 2), "range", min(values), max(values))

if __name__ == "__main__":
    main()
