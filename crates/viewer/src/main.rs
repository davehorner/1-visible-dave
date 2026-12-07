#![cfg_attr(
    target_os = "windows",
    windows_subsystem = "windows"
)]

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
fn main() -> anyhow::Result<()> {
    use brain_viewer_core::{Camera, Mesh, Model, Renderer};
    let args: Vec<String> = std::env::args().collect();
    let model = if args.iter().any(|a| a == "--experimental-skull") {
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
        pollster::block_on(async {
            let mut renderer = Renderer::new(&mesh).await?;
            let base = Camera {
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
        pollster::block_on(async {
            let mut renderer = Renderer::new(&mesh).await?;
            let camera = Camera {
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
