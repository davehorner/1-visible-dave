#![cfg_attr(
    target_os = "windows",
    windows_subsystem = "windows"
)]

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
fn main() -> anyhow::Result<()> {
    use brain_viewer_core::{Camera, Mesh, Model, Renderer};
    let args: Vec<String> = std::env::args().collect();
    #[cfg(feature="scan")]
    if let Some(i)=args.iter().position(|a|a=="--scan-render") {
        let path=args.get(i+1).ok_or_else(||anyhow::anyhow!("Expected --scan-render OUTPUT.png [--scan-time SECONDS]"))?;
        let time=args.iter().position(|a|a=="--scan-time").and_then(|i|args.get(i+1)).map(|v|v.parse::<f32>()).transpose()?.unwrap_or(7.);
        return brain_viewer::scan::render_preview(path,time);
    }
    #[cfg(not(feature="scan"))]
    anyhow::ensure!(!brain_viewer::scan_requested(&args),"Desktop scan requires a build with --features scan");
    if let Some(i) = args.iter().position(|arg| arg == "--script") {
        anyhow::ensure!(cfg!(feature = "scripting"), "Build with --features scripting to run GPUI Shell scripts");
        anyhow::ensure!(args.get(i+1).is_some(), "Expected --script PATH.js");
    }
    let interactive_cutaway = args.iter().any(|a|a=="--cutaway-view");
    let mut slice = brain_viewer_core::cutaway::Cutaway::default();
    if let Some(i) = args.iter().position(|v| v == "--slice-surface") {
        slice.surface = match args.get(i + 1).map(String::as_str) {
            Some("model") => brain_viewer_core::cutaway::Surface::Model,
            Some("dicom") => brain_viewer_core::cutaway::Surface::Dicom,
            Some("both") => brain_viewer_core::cutaway::Surface::Both,
            _ => anyhow::bail!("Expected --slice-surface model, dicom, or both"),
        };
    }
    let model = if interactive_cutaway { Model::All } else if args.iter().any(|a| a == "--experimental-skull") {
        Model::Skull
    } else if args.iter().any(|a| a == "--all") {
        Model::All
    } else if args.iter().any(|a| a == "--skin") {
        Model::Skin
    } else if args.iter().any(|a| a == "--skull") {
        Model::Skull
    } else if args.iter().any(|a| a == "--mask") {
        Model::BrainMask
    } else {
        Model::Tissue
    };
    let threshold = args
        .iter()
        .position(|a| a == "--threshold")
        .map(|i| {
            args.get(i + 1)
                .ok_or_else(|| anyhow::anyhow!("Missing threshold"))?
                .parse::<f32>()
                .map_err(anyhow::Error::from)
        })
        .transpose()?
        .unwrap_or(28.);
    let cutaway = args
        .iter()
        .position(|a| a == "--cutaway")
        .map(|i| {
            args.get(i + 1)
                .ok_or_else(|| anyhow::anyhow!("Missing cutaway percent"))?
                .parse::<f32>()
                .map_err(anyhow::Error::from)
        })
        .transpose()?
        .unwrap_or(Camera::default().cutaway_percent);
    anyhow::ensure!(
        (0. ..=100.).contains(&cutaway),
        "Cutaway must be between 0 and 100 percent"
    );
    if args.get(1).map(String::as_str) == Some("--inspect") {
        let path = args
            .get(2)
            .ok_or_else(|| anyhow::anyhow!("Usage: brain-viewer --inspect FILE.stl"))?;
        let mesh = Mesh::from_stl(&std::fs::read(path)?)?;
        println!(
            "{} vertices; {} triangles; dimensions {:?} mm",
            mesh.vertices.len(),
            mesh.indices.len() / 3,
            mesh.dimensions_mm
        );
    } else if args.get(1).map(String::as_str) == Some("--export") {
        let path = args.get(2).ok_or_else(|| {
            anyhow::anyhow!("Usage: visible-dave --export FILE.stl [--threshold 28] [--mask]")
        })?;
        let start = std::time::Instant::now();
        let mesh = model.reconstruct(threshold)?;
        let mesh = if model == Model::All {
            brain_viewer_core::reconstruction::reconstruct_scene(&mesh, threshold, cutaway)?
        } else {
            mesh
        };
        std::fs::write(path, mesh.stl_bytes())?;
        println!(
            "Reconstructed from embedded DICOMs on this machine in {:.2}s: {} triangles; {:?} mm; saved {}",
            start.elapsed().as_secs_f64(),
            mesh.indices.len() / 3,
            mesh.dimensions_mm,
            path
        );
    } else if args.get(1).map(String::as_str) == Some("--webp") {
        let output = args.get(2).ok_or_else(|| {
            anyhow::anyhow!("Usage: visible-dave --webp OUTPUT.webp [--all] [--cutaway 50]")
        })?;
        let mesh = model.reconstruct(threshold)?;
        let slice_volume = if interactive_cutaway {
            Some(brain_viewer_core::reconstruction::slice_volume(&mesh,threshold,false)?)
        } else {None};
        pollster::block_on(async {
            let mut renderer = Renderer::new_with_slices(&mesh,slice_volume.as_ref()).await?;
            let base = Camera {
                slice: interactive_cutaway.then_some(slice),
                cutaway_percent: cutaway,
                zoom: if matches!(model, Model::All | Model::Skin | Model::Skull) {
                    1.55
                } else {
                    1.05
                },
                ..Camera::default()
            };
            let (width, height) = (brain_viewer::animation::WEBP_WIDTH, brain_viewer::animation::WEBP_HEIGHT);
            let mut encoder = brain_viewer::animation::AnimatedWebp::new(width, height)?;
            for frame in 0..120 {
                let camera = brain_viewer::animation::tour(base, frame as f32 / 120., 0);
                let rgba = renderer.render(camera, width, height).await?;
                encoder.push(&rgba, 100)?;
                if frame % 20 == 0 {
                    println!("WebP frame {}/120", frame + 1);
                }
            }
            std::fs::write(output, encoder.finish()?)?;
            Ok::<_, anyhow::Error>(())
        })?;
        println!("Saved 120-frame, 12-second animated WebP to {output}");
    } else if args.get(1).map(String::as_str) == Some("--render") {
        let output = args.get(2).ok_or_else(|| {
            anyhow::anyhow!("Usage: visible-dave --render OUTPUT.png [--mask] [--threshold 28]")
        })?;
        let mesh = model.reconstruct(threshold)?;
        let slice_volume = if interactive_cutaway {
            Some(brain_viewer_core::reconstruction::slice_volume(&mesh,threshold,false)?)
        } else {None};
        pollster::block_on(async {
            let mut renderer = Renderer::new_with_slices(&mesh,slice_volume.as_ref()).await?;
            let camera = Camera {
                slice: interactive_cutaway.then_some(slice),
                cutaway_percent: cutaway,
                zoom: if matches!(model, Model::All | Model::Skin | Model::Skull) {
                    1.55
                } else {
                    1.05
                },
                ..Camera::default()
            };
            let rgba = renderer.render(camera, 1000, 760).await?;
            image::save_buffer(output, &rgba, 1000, 760, image::ColorType::Rgba8)?;
            println!(
                "Rendered {} triangles with {} to {}",
                mesh.indices.len() / 3,
                renderer.adapter_name,
                output
            );
            Ok::<_, anyhow::Error>(())
        })?;
    } else {
        brain_viewer::run();
    }
    Ok(())
}

#[cfg(any(target_family = "wasm", target_os = "android"))]
fn main() {}
