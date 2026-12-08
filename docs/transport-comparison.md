# Direct Zenoh versus the iceoryx2 Zenoh tunnel

This is the initial measurement, before the CPU/memory fixes. See the
[investigation and fixed rerun](transport-comparison-fixed.md) for current results.

Measured December 7, 2026 on the actual Windows desktop and Moto G 5G (2024),
Android 15, over the local Wi-Fi network. **Keep direct Zenoh as the default.**
The current tunnel works, but costs substantially more CPU, adds APK size,
and exhibits repeatable desktop private-memory growth that needs investigation.

## Controlled method

Four trials ran in **direct, tunnel, tunnel, direct** order. The phone hosted
every session; desktop followed. Both modes used the same optimized desktop
executable and the same installed APK, selecting the backend at runtime. Rust
was built in release mode on both devices; the Android wrapper used debug
signing to allow automated test controls. Source revision:
`268de376424417434f58c9b9af3479ce0725913d`.

Each trial restarted the apps, warmed up for at least 35 seconds and waited
for clock readiness, then played The Entertainer for 40 seconds together,
40 seconds in groups, and 60 seconds with the phone on its Home screen.
The desktop was then abruptly stopped and restarted twice to test joining
the ongoing song. Finally the phone returned to the app and playback paused.
The host song sequence and phone process had to survive each reconnect.

The same static brain views rendered in both modes. Camera animation was
disabled only in explicit benchmark mode. There were two native participants,
no browser participant, and no compilation during sampling. Startup logs
verified the selected backend for each trial. The tunnel carried the actual
e_midi session protocol through `e_midi_sync_v1`; it was not a separate demo.

Sampling was every five seconds. CPU is CPU-time delta divided by elapsed
time: **100% means one fully occupied core**, on either device. CPU results
are weighted across measured intervals. Memory values are medians of samples.
Phone footprint includes kernel PSS **plus SwapPss**, avoiding a misleading
comparison when Android swaps the direct process more aggressively.
Graphics allocations are reported separately, not added again to that total.

## Results

| Metric | Direct Zenoh | Tunnel |
| --- | ---: | ---: |
| Phone CPU, together / groups / background | 26.6 / 26.0 / 28.1% | 87.8 / 91.9 / 88.0% |
| Desktop CPU, together / groups / background | 4.2 / 3.7 / 4.2% | 43.8 / 41.6 / 42.1% |
| Phone PSS + SwapPss, together / groups / background | 257.2 / 263.0 / 256.2 MiB | 283.3 / 288.0 / 273.6 MiB |
| Phone resident PSS, together / background | 201.7 / 124.8 MiB | 274.1 / 210.2 MiB |
| Phone SwapPss, together / background | 52.1 / 136.9 MiB | 10.7 / 63.4 MiB |
| Desktop working set, together / background | 463.2 / 460.6 MiB | 447.6 / 482.2 MiB |
| Desktop private commit, together / background | 601.7 / 599.0 MiB | 622.4 / 657.1 MiB |
| APK with only required transport features | 54.13 MiB | 58.91 MiB |
| Absolute drift, median / p95 / worst | 3.15 / 14.69 / 16.24 ms | 2.06 / 5.82 / 8.80 ms |
| Eligible steady audible drift samples | 46 | 41 |
| Median measured clock round-trip time | 10.57 ms | 30.47 ms |
| Rejoins without restarting host/song | 4 / 4 | 4 / 4 |
| Median clock-ready time after restart | 2.09 s | 4.24 s |
| Median / worst catch-up playback time after restart | 4.03 / 4.09 s | 5.88 / 5.97 s |
| Background playback checks passed | 2 / 2 | 2 / 2 |
| Return to app with same phone process | 2 / 2 | 2 / 2 |

PSS and SwapPss columns are independently calculated medians, so their sum
need not equal the median of per-sample totals. Phone graphics PSS was identical:
70.38 MiB foreground and 46.57 MiB background. The APK comparison used separate
matched builds; runtime trials deliberately used the same tunnel-capable APK
to isolate backend behavior. The APK increase is **5,016,026 bytes, 4.78 MiB,
8.84%**; uncompressed native libraries were 36,096,752 versus 47,201,360 bytes.

### Repeatability and memory growth

| Trial | Mode | Phone CPU together / background | Desktop CPU together / background | Desktop private growth during 60-second background phase |
| --- | --- | ---: | ---: | ---: |
| 1 | Direct | 27.0 / 26.3% | 3.8 / 3.0% | +0.03 MiB |
| 2 | Tunnel | 86.1 / 89.6% | 43.3 / 42.3% | +21.70 MiB |
| 3 | Tunnel | 89.6 / 86.3% | 44.2 / 42.0% | +20.94 MiB |
| 4 | Direct | 26.2 / 30.0% | 4.6 / 5.4% | -0.09 MiB |

Both tunnel trials also gained about 14 MiB of desktop private commit in
each 40-second foreground phase; direct reclaimed memory in those phases.
This is repeatable **observed allocation growth**, not yet a diagnosed leak.
Working-set snapshots alone would obscure it. Phone PSS plus swap did not
show corresponding positive growth in the measured phases.

All four background intervals retained the Android playback foreground
service and active AudioFlinger track. Frame counters advanced by approximately
64.2–64.6 seconds over the approximately 64-second observation windows, and
song telemetry advanced 33 bars per trial. No steady-phase telemetry sample
reported disconnection. Reconnect tests restarted the desktop application;
they did not simulate a Wi-Fi outage or network handover.

## Interpretation and limits

The tunnel used about **3.3 times the phone CPU and 10.4 times the desktop CPU**
in foreground together playback. Its lower drift in these trials is useful,
but does not outweigh the CPU and memory costs for this MIDI-control workload.
Retain it as an experimental option for the unified local IPC/network API;
keep direct Zenoh for normal playback. WASM continues through the gateway.
This experiment did not benchmark browser playback or a multi-process local
workload that could benefit more from shared memory.

Polling and discovery/propagation work in the current tunnel are candidates
for profiling, not established explanations for the measured overhead.
Investigate the private-memory growth and CPU profile before changing defaults,
then repeat this protocol after optimization.

These are two trials per mode, not a long-duration soak or a statistical claim.
The phone was charging with its screen awake; Home-screen background playback
was tested, **not screen-off Doze or battery consumption**. Battery temperature
stayed between 25.6 and 26.2 C during measured phases. Desktop system CPU had
other activity (phase medians roughly 23–27%); the app's own CPU deltas are
measured separately. Software drift is the follower's estimated playback
position relative to the host, not a microphone measurement of acoustic onset.
Drift uses connected, clock-ready, audible, non-catch-up samples and excludes
the deliberate restarts. Rejoin time includes application startup and the
scheduled catch-up start, rather than measuring only socket establishment.

## Reproduction and evidence

Use `scripts/compare-session-transports.py` with the benchmark builds described
in its arguments/source, then run:

```powershell
python scripts/analyze-transport-comparison.py inspection/transport-comparison
```

The local `inspection/transport-comparison` folder contains metadata, artifact
hashes, raw five-second samples, per-trial logs, AudioFlinger/service snapshots,
and `summary.json`. Raw device logs and APKs remain untracked. The adjacent
`transport-comparison-results.json` preserves aggregate metrics and per-trial
checks without pairing credentials or raw device/network information.

The final direct session was left connected and paused after testing.
