# Tunnel CPU and memory investigation

December 7, 2026. Work is isolated on
[`experiment/iceoryx2-zenoh-comparison`](https://github.com/davehorner/1-visible-dave/tree/experiment/iceoryx2-zenoh-comparison).
The [original comparison](transport-comparison.md) measured high tunnel CPU
and approximately 21 MiB/minute of desktop private-memory growth.

## Causes and fixes

Two separate problems were addressed in source revision `0bea4b3`:

1. **Expensive discovery in the packet loop.** The viewer called
   `Link::discover()` on every iteration of its 2 ms forwarding loop. Discovery
   enumerates service files and reads permissions, shared-memory configuration,
   and node state. The viewer now discovers services every 250 ms, independently
   of the unchanged 2 ms packet-forwarding interval. Newly created or removed
   services can take one discovery interval to be reconciled. Missed discovery
   intervals are not replayed in a burst.
2. **Unreleased native Windows permission buffers.** The vendored
   `iceoryx2-pal-posix` backend allocated security descriptors for file operations
   and converted SDDL strings when reading permissions without releasing them.
   An owning descriptor wrapper and scoped `LocalFree` guards now release those
   allocations after use, including early-return paths. A related owner-SID
   helper now copies its string before freeing it. The backport preserves
   0.10.1's existing permission rules.

The Windows fix is submitted separately in
[upstream draft PR #2322](https://github.com/eclipse-iceoryx/iceoryx2/pull/2322),
tracking [issue #2321](https://github.com/eclipse-iceoryx/iceoryx2/issues/2321).
Its port onto upstream main preserves newer owner-DELETE ACL behavior and tests.
It does not include Android changes from PR #2320 or the viewer's discovery
schedule. Contributor ECA/email verification remains outstanding.

### Isolated reproduction

`tools/iceoryx-tunnel-probe/src/bin/discovery-profile.rs` creates one IPC service
and repeatedly calls `Service::list`, without audio, graphics or networking.
It counts Rust live allocations; `scripts/profile-tunnel-discovery.py` samples
Windows private memory, working set, CPU time and handles.

| 80,000 scans | Original backend | Fixed backend |
| --- | ---: | ---: |
| Private memory at start | 1.20 MiB | 1.19 MiB |
| Private memory at end | 81.00 MiB | 1.99 MiB |
| Private growth from scan 10,000 to 80,000 | +68.52 MiB | -0.03 MiB |
| Rust live allocation delta after initialization | 1,024 bytes, flat | 1,024 bytes, flat |

This reproduced the growth outside the application and distinguished native
allocations from Rust queues. Applying the ownership fix without reducing scan
count removed sustained growth. Both scan runs consumed roughly one CPU core
while running unrestricted; freeing allocations alone is not the CPU fix.
The discovery schedule removes unnecessary scans in the viewer.
See [machine-readable profiler results](tunnel-discovery-profile-results.json).

Validation passed:

- Vendored Windows permission round trips and the new warmed 30,000-conversion
  private-memory regression (two tests).
- The same two tests on upstream main with the ownership port, plus both
  existing owner-DELETE unit tests (four tests total).
- Optimized Windows desktop and Android application builds. Direct-only and
  tunnel-capable APKs used the same Android wrapper and signing configuration.

## Controlled application rerun

The rerun uses the original sampler unchanged, including its SHA-256 recorded
in metadata. Order is direct, tunnel, tunnel, direct on the same desktop and
physical Moto G 5G (2024), Android 15, over the same Wi-Fi. The phone hosts both
backends, with one desktop follower. All four trials use one fixed optimized
desktop executable and one installed tunnel-capable APK, selected at runtime.
Direct-only APK size is measured separately.

Each trial includes at least 35 seconds of warm-up, 40 seconds together,
40 seconds in groups, 60 seconds with the phone on Home, two abrupt desktop
application restarts and catch-up joins, then returning to the phone activity.
The static brain views, score, roles and five-second sampling are unchanged.
No compilation runs during measurement. CPU is weighted CPU-time/elapsed-time,
with **100% equal to one fully occupied core**. Phone footprint is PSS plus
SwapPss; desktop private commit is tracked separately from working set.

All four trials completed, with transport selection verified in both devices'
startup logs. There were no observed steady-phase disconnections. Relative to
the initial tunnel runs, foreground CPU fell **54.5% on the phone and 85.0%
on desktop**. Both fixed tunnel background runs had declining private commit,
rather than the previous repeatable positive growth.

| Metric | Original tunnel | Fixed tunnel | Direct in rerun |
| --- | ---: | ---: | ---: |
| Phone CPU, together / groups / background | 87.8 / 91.9 / 88.0% | 40.0 / 38.4 / 41.6% | 28.1 / 30.0 / 27.6% |
| Desktop CPU, together / groups / background | 43.8 / 41.6 / 42.1% | 6.6 / 7.3 / 7.2% | 5.3 / 4.1 / 4.0% |
| Phone PSS + SwapPss, together / background | 283.3 / 273.6 MiB | 281.8 / 277.0 MiB | 268.2 / 266.6 MiB |
| Desktop private commit, together / background | 622.4 / 657.1 MiB | 597.8 / 597.3 MiB | 588.8 / 588.4 MiB |
| Desktop working set, together / background | 447.6 / 482.2 MiB | 425.9 / 423.6 MiB | 412.8 / 412.5 MiB |
| APK size | 58.91 MiB | 58.91 MiB | 54.13 MiB |
| Absolute estimated drift, median / p95 / worst | 2.06 / 5.82 / 8.80 ms | 1.56 / 5.53 / 9.10 ms | 3.03 / 12.72 / 15.02 ms |
| Eligible steady audible drift samples | 41 | 46 | 46 |
| Median measured clock round-trip time | 30.47 ms | 20.70 ms | 20.52 ms |
| Successful ongoing-song rejoins | 4 / 4 | 4 / 4 | 4 / 4 |
| Median / worst restart-to-catch-up time | 5.88 / 5.97 s | 4.34 / 5.83 s | 3.91 / 3.94 s |
| Median restart-to-clock-ready time | 4.24 s | 2.52 s | 2.06 s |
| Background audio/service and same-process return | 2 / 2 | 2 / 2 | 2 / 2 |

The phone's resident PSS / SwapPss medians in foreground were 280.3 / 1.5 MiB
for the fixed tunnel and 243.2 / 25.0 MiB for direct. In background they were
212.5 / 64.5 MiB versus 201.7 / 54.4 MiB. Each column is an independent median,
so the component medians need not sum to the median total. Graphics PSS was
approximately 70.39 MiB foreground and 46.58 MiB background for both modes.
The Windows ownership fix does not reduce Android's baseline allocation; the
phone CPU gain comes from the discovery scheduling change.

The new tunnel APK is 61,772,167 bytes, only 46 bytes larger than the original
tunnel APK. The direct-only APK is byte-identical to the original, at
56,756,095 bytes. Tunnel support still adds **4.78 MiB, 8.84%**. Both runtime
modes used the fixed tunnel-capable APK; separate APKs measure packaging cost.

### Repeat variability

| Trial | Mode | Phone CPU together / background | Desktop CPU together / background | Desktop private growth during 60-second background phase |
| --- | --- | ---: | ---: | ---: |
| 1 | Direct | 27.2 / 28.6% | 4.3 / 3.6% | +0.21 MiB |
| 2 | Fixed tunnel | 39.4 / 40.4% | 6.1 / 7.0% | -0.93 MiB |
| 3 | Fixed tunnel | 40.5 / 42.9% | 7.0 / 7.5% | -0.25 MiB |
| 4 | Direct | 29.1 / 26.6% | 6.2 / 4.5% | -0.24 MiB |

The original tunnel gained +21.70 and +20.94 MiB in these background phases.
The fixed tunnel's two foreground phases changed private commit by +0.18 and
-3.96 MiB, and groups by -0.52 and -0.81 MiB. Phone PSS plus swap also showed
no repeated positive growth in the fixed tunnel phases.

AudioFlinger counters advanced by approximately 64 seconds during each
approximately 64-second background observation window. Each trial advanced
33 bars, kept its active track and foreground playback service, preserved the
phone PID on return, and preserved host sequence 2 during both desktop rejoins.

### Decision

The identified native Windows leak is fixed, and the repeated integrated
growth no longer appears. Discovery no longer dominates CPU as it did before.
The tunnel is now much more practical, but retains overhead: foreground phone
CPU is about 42% higher than direct in this rerun, with roughly 14 MiB extra
phone footprint and 9 MiB extra desktop private commit. The APK cost remains.
Its measured drift stayed low and its reconnect/background checks passed.

**Keep direct Zenoh as the default and retain the fixed tunnel as an opt-in
experimental transport.** Its unified local/network IPC interface can justify
the remaining cost when needed, but this test does not establish a performance
advantage for the MIDI session workload or multi-process shared-memory workloads.
Further reductions should be driven by profiling the remaining transport work,
not by attributing all residual CPU to discovery without measurement.

See [complete aggregate and per-trial results](transport-comparison-fixed-results.json).

## Limits and evidence

Two trials per mode do not establish long-term stability or energy consumption.
The phone is charging, screen awake: background means Home-screen playback,
not screen-off Doze. Reconnect means desktop process restart, not network
handover or Wi-Fi interruption. Drift is estimated software playback position
for connected, ready, audible, non-catch-up samples, not acoustic onset measured
with microphones. A lower discovery rate can delay discovery of new services;
the rerun exercises service creation during the desktop restarts.

Raw logs, per-process samples, artifact hashes, temperatures, service snapshots
and AudioFlinger counters are retained locally under
`inspection/transport-comparison-fixed`. The original evidence remains in
`inspection/transport-comparison`. Raw device logs and pairing details are not
published.

Measured phone battery temperatures were 23.3–23.8 C, lower than the original
25.6–26.2 C runs. Desktop system CPU phase medians were approximately 23.5–27.4%.
Other system activity, thermal/DVFS state and allocator paging can affect
before/after absolute values. The original/fixed columns are separate ABBA
experiments; the direct/fixed columns are the matched comparison in this rerun.
The repeated isolated 80,000-scan test gives separate evidence for the leak fix.
These results do not guarantee the absence of all leaks over long durations.

The last direct session was left connected and paused on desktop and phone.

Reproduce analysis with:

```powershell
python scripts/analyze-transport-comparison.py inspection/transport-comparison-fixed --export docs/transport-comparison-fixed-results.json
```
