# Playing a shared PD patch

On the host, open Pure Data, expand the connection panel, and click **Watch** to enable **Play**. Click **Play ✓** to return to Watch. Viewers should use Run mode. The host and viewers need versions that support Play.

A viewer can click a message box such as `all bang`, fire a bang, set a toggle (including Gate), choose a waveform or other radio option, drag a slider or knob, change a number box or float atom, or draw on a waveform array in the shared patch. The host assigns a color on the viewer's first accepted gesture. The control briefly shows that viewer's outline and fill. Rejoining with a new network identity can change the color.

The host checks the active document generation, layout, control type and value. Toggle values must be zero or the patch's configured on value. The JavaScript creation button and message boxes containing semicolon-addressed sends stay host-only. A message-box tap sends only the object slot and a bang. The shared patch supplies the message text. Watch prevents viewer input from changing shared playback. Local monitoring remains independent.

Continuous control traffic is limited to roughly 15 updates per second per viewer during a continuous drag. The sender retains the latest pending position and sends it after the interval. Discrete bangs, toggles and radio selections stay ordered. The host schedules accepted gestures on the same playback timeline as local controls. No viewer sends arbitrary PD receiver names.

## Waveform drawing

The viewer sends the most recent sample values in contiguous runs of up to 16 samples. Windows checks the document generation, layout, array slot, index bounds and vertical range. The host sends edited sections of 64 samples in rotation, prioritizing freshly changed sections. Waveform data updates independently of the slider and trigger event history.

The host retains up to 128 edited sections per active document. Very large tables can exceed that recovery window. Drawing works for arrays present in the shared patch layout. Changes generated continuously by a patch, such as oscilloscope traces, are not streamed.

## Test

1. Start a Windows host, select Editor demo and join from a viewer over BLE or a browser over LAN.
2. Verify Watch blocks viewer changes on Windows. Enable Play.
3. Tap Gate twice, allowing time to hear silence and sound. Check both devices. Fire the trigger and drag frequency back and forth.
4. Release the slider, then change frequency and Gate from Windows. Verify the viewer follows and the clock stays ready.
5. When testing two viewers, operate the same control from each and check the color changes with the sender.

## Android test intent

With a debuggable APK installed and Nearby devices permission granted, start or resume the activity and join a named BLE music host in one command.

```sh
adb shell am start -n org.visibledave.brain/.MainActivity --es ble-join "<host-name>"
```

Replace `<host-name>` with the advertised device name. The intent starts a fresh scan, including when already connected. It uses an exact case-insensitive name match, rejects multiple matches seen at selection time, and stops searching after 15 seconds. A name is not proof of identity. Use this only with known test hosts. The intent does not unlock Android or grant permissions. Release APKs ignore this extra.
