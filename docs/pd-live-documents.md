# Live PD documents

In a Windows hosting session, open Pure Data and choose File → New. Viewers on BLE and LAN receive the active new patch in a Session.pd tab. Editing happens on the host. A viewer who edits the session copy keeps those changes in a separate tab when the next host revision arrives.

The host shares new tabs while PD is visible. A newly created tab can include comments, messages and saved control values. Treat those contents as visible to everyone in the session. Files opened from disk are outside this feature. Bundled examples continue to use their installed identifiers.

## Supported patches

The first implementation supports flat patches with basic arithmetic, oscillators, filters, simple messages and controls, and dac~. Custom JavaScript, abstractions, subpatches, input devices, feedback loops, external libraries and file or network objects are excluded. The connection monitor shows the host's sharing status. If an edit is unsupported, the last accepted revision can remain on viewers until the host changes the patch again.

Each patch can contain up to 256 objects, 512 wires and 64 KiB of serialized data. Both ends validate the structured document. The host checks for edits every 80 ms. Short changes use a revision-based splice. Complete compressed checkpoints repeat in chunks at the normal 400 ms interval so a late join or missing update can recover. Each application snapshot stays within 3,000 bytes. Control events retain their independent delivery path.

## Local regression checks

Run from the Visible Dave workspace. Stage the browser assets from the locked crates before running the JavaScript tests.

```
cargo test --locked -p brain-viewer --lib -- session_views:: live_pd:: connection_monitor::
cargo check --locked -p brain-viewer --lib --target wasm32-unknown-unknown --features pd,pd-editor
python scripts/stage-emidi-web.py
node --test scripts/test-pd-help.mjs scripts/test-pd-audio.mjs
```

For a device check, create a new document with a comment, then add osc~ 330, *~ 0.015 and dac~. Connect the oscillator through the gain to both stereo inlets. Check the four nodes, three connections, the local output meters and the sound at each device. Switch to a bundled example and repeat on a fresh tab. A moving meter alone does not verify audible output.
