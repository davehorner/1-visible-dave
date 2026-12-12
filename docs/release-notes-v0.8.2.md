# Visible Dave v0.8.2

- Update the Pd editor to gpui-pd 0.1.1: examples open in Run mode with DSP enabled, and native waveform plots receive live array samples.
- Add a playable waveform demo with sine, saw, square, triangle, and pulse selection, gain and gate controls.
- Update to published e_midi 0.4.0. Relay a native BLE music session to LAN/browser guests without restarting playback. QR dialogs identify the BLE upstream connection and LAN relay separately.
- Add bounded IPC startup recovery and structured diagnostics for investigating creation hangs. The separate iceoryx2 fixes remain under upstream review.

Validation: all 17 upstream examples passed playback, stereo meters, volume, mute, and view switching on physical Android. Native and WASM DSP tests cover waveform cycling and gate/gain. WASM retains the browser requirement for a user gesture when autoplay is blocked.
