# Scan video synchronization

The host and followers decode the selected videos independently. Session messages carry the selection, playback cursor and fade phase. Each viewer projects the cursor using its estimate of host time.

## Follower unmute check

Host commitment starts the transition. Each follower keeps the incoming player muted at zero gain until its local decoder is playing at normal speed and within 35 ms of a fresh projected host cursor for 150 ms. The check runs every 50 ms. A missing or expired cursor, buffering, a rate change or excessive drift restarts the stability interval. The fade deadline cannot force unmute. A late follower ramps into the current fade phase. In a two-player handoff, the outgoing player waits for replacement readiness. A missing source or clock can therefore delay the handoff beyond the host fade.

The debug Android viewer logs the signed difference between the projected host cursor and the reported playhead when it requests unmute. Use `adb logcat -s ScanVideo:I` to inspect the decisions without restarting the activity. A positive value means the follower was behind. This measures a software decision, not the first sample at the speaker.

## Uninterrupted Android sampling

For a debuggable Android build with `pd-timing`, join the host, enter Scan, then start one 45-second observation window before pressing Play on the host.

```sh
adb shell am start -n org.visibledave.brain/.MainActivity --ei emidi-test 249
```

This requests up to 90 local samples at 500 ms intervals. Read `SCAN_TEST` lines from the viewer process in logcat. Leave the phone foregrounded and switch tracks from the host. Repeated activity launches for individual status reads can invoke `onPause` and pause the players. The sampler stops on pause.

Pair each phone reading with the nearest Windows reading by session `host_ms`. During playback subtract the timestamp difference from the active playhead difference. Compare the same track and chamber, report missing readings separately, and keep the first seconds of loading separate from steady playback. These readings measure the player timeline. They do not measure speaker or display latency.
