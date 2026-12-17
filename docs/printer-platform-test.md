# Printer platform verification — December 17, 2026

## Web

- Scan captured real anatomy and irregular skin geometry; worker prepared 60 parts.
- Layout, Both, changing plates, and separate per-plate mode choices were observed.
- WebGPU rendered actual printable meshes on the bed, including brain, skull and shards.
- Changing the bed from 220 to 300 mm rearranged the full set into seven plates.
- A downloaded ZIP contained 60 parts, seven plates, the nine-head manifest and README; every ZIP entry passed CRC verification.
- ZIP output now uses lossless deflate and assembles one plate at a time to reduce memory.
- The final WASM worker passed a fixture that forces automatic fitting and exports a compressed ZIP.
- At a 600 × 700 viewport, scrolling down and up over the official YouTube iframe moved the Scan page. Player controls remain uncovered.

## Android

- Moto g 5G 2024 / Android 15 / Adreno 619: real print layouts and 3D brain/shard plates rendered in portrait.
- Both stacks vertically; Settings/Preview switches between controls and plates.
- Layout-only mode and a second plate with its own Both choice were verified.
- Subsequent builds add compressed export, automatic fitting, and video swipe forwarding; final APK build and runtime packaging verification passed.
- The final APK installation, Android save dialog and video swipe forwarding were not verified on-device: the follow-up phone-control request was declined.

## Geometry and native checks

- Six printing tests passed, including capped hollow cuts, placement/margins/head assignments, snapshot/plan transfer, ZIP contents and invalid-solid export rejection.
- Automatic fitting uses one common anatomical scale so mating pieces remain proportional; skin geometry is regenerated with the requested wall thickness.
- The fitting test checked all parts against bed margins/height, shared scales, and watertight skin after fitting to a small bed.
- The GPU regression test passed: changing plates and orbiting each changed more than 1,000 rendered pixels.
- Full MRI multi-seed stress testing remains an explicit ignored test; it was not rerun for this port.

## Reference video restriction

Both requested music clips returned YouTube error 150 on a plain browser page using the official player, with either standard or privacy-enhanced hosts. Google's M7lc1UVf-VE control video played and progressed in the same browser. The UI now explains the per-video embedding rejection; it does not claim WASM playback succeeded for the blocked clips.
