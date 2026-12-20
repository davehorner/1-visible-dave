# Measuring Pd control latency and speaker alignment

The Moto G 5G (2024) hosted a shared session and the Windows viewer joined over
Wi-Fi LAN or Bluetooth LE. A USB cable carried Android debug commands and logs.
Each test used two runs per link. Each run alternated eight discrete slider
changes with eight bangs. These measurements cover programmatic dispatch through
the editor control path. They exclude touch input and do not measure a continuous
high-rate drag.

## Method

* The host runs a local Pd tone patch at 1000 Hz. The follower runs it at
  2100 Hz. Each control starts a 95 ms tone. A single HK 5M CAM microphone
  captures both outputs in the same mono 48 kHz recording.
* The probe timestamps dispatch, receipt, and Pd rendering in estimated host
  milliseconds. Receipt includes software scheduling. Rendering is the audio
  callback that applies a control, before speaker output. Clock offset errors
  affect cross-device software differences.
* The analyzer measures each pitch's coherent amplitude in a 95 ms window at
  1 ms intervals, rejects ambiguous or clipped captures and matches the 16 peaks
  in sequence. Positive acoustic skew means Windows sounded later. The speaker
  difference includes propagation to the mic. It is independent of the estimated
  network clock. No absolute finger-to-speaker latency is inferred.
* The initial baseline used debug builds. The optimized tests used Rust release
  builds with the timing feature enabled. Android used a debuggable APK so that
  the diagnostic intents were available. The optimized build and synchronization
  changes were tested together, so the results cannot isolate each contribution.
* For the separate calibration test, the follower's trim was fixed in advance
  at the median signed offset from the untrimmed optimized runs on each link.
  Positive trim advances the follower's target playback position. This corrects
  repeatable offset, not variable packet delivery. No defaults are set for other devices.

## Repeating the test

Build Windows with `cargo build --release -p brain-viewer --features pd-timing --bin visible-dave`.
Build Android with `./scripts/build-android.ps1 -Features pd-editor,pd-timing`.
Keep test builds private. Use a fresh empty `VISIBLE_DAVE_PD_TEST_DIR` on Windows.
For a calibrated run set `GPUI_PD_OUTPUT_TRIM_MS` only on the follower before launch.
Use zero for an uncalibrated run.

Android accepts the integer extra `emidi-test` on the debug activity. Windows
reads a unique `token:action` from `request.txt` and returns `response.json` in
the test directory. Use action 227 to open Pd, wait for startup, then 230 to
load the probe on both devices. On the Moto use 1 for LAN hosting or 229 for
BLE hosting. Connect the desktop to the matching transport. For BLE, 236 scans
and 237 selects the only discovered test service. Confirm readiness and playhead
catch-up with 234 before setting the PC pitch with 233. Set both test gains to
25 percent with 223. Use 235 on the host to start one sequence.

Stream Android's `PD_TIMING` lines to a file during capture. Use the desktop
`timing.log` and a raw little-endian mono PCM recording. Keep the microphone
near both speakers, avoid clipping and minimize background noise.

```text
python scripts/measure-pd-timing.py host.log timing.log results.csv --pcm tones.pcm --first 1
```

Use `--first 17` for the second sequence in the same patch generation. Start
a fresh session before switching links. Recheck output levels and remove
microphone captures after verifying the measurements.

## Results on the Moto and Windows PC

The [event data](pd-timing-results.csv) covers 192 controls. Each row below
summarizes 32 events. Times are milliseconds. Receipt and rendering are medians
from control dispatch. Gap is the absolute difference between speaker onsets.

| Link | Build | Trim | Receipt | Moto render | PC render | Median gap | Worst gap | Gap ≤20 ms |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| LAN | Debug | 0 | 122.5 | 36.8 | 140.4 | 81 | 397 | 1/32 |
| LAN | Release | 0 | 14.0 | 53.5 | 121.8 | 31 | 37 | 0/32 |
| LAN | Calibrated release | 31 | 14.8 | 41.8 | 89.0 | 7 | 14 | 32/32 |
| BLE | Debug | 0 | 166.4 | 59.4 | 167.3 | 98.5 | 608 | 2/32 |
| BLE | Release | 0 | 39.3 | 86.7 | 154.5 | 53 | 189 | 0/32 |
| BLE | Calibrated release | 53 | 44.7 | 115.2 | 148.7 | 7 | 157 | 29/32 |

One debug BLE event lacked a host input timestamp. Its acoustic measurement
is included. Blank CSV cells represent unavailable measurements.

The follower used GPUI_PD_OUTPUT_TRIM_MS only in the calibrated sessions.
The default is zero. Recalibrate for the actual audio route and device pair.
Adaptive scheduling can delay local rendering to give the remote device time
to receive the event. In the calibrated BLE runs two sliders and one trigger
missed the 20 ms window. The slowest slider reached Windows after 293 ms.
A fixed trim cannot compensate for those delivery spikes.
