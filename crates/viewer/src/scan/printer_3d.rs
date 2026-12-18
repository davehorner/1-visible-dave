async fn pause() {
    #[cfg(target_family = "wasm")]
    super::browser_tick().await;
    #[cfg(not(target_family = "wasm"))]
    std::thread::sleep(std::time::Duration::from_millis(8));
}
// On-demand plate rendering.
use super::{printing, scene};
use gpui_nightshade::{
    host::{SceneHost, SingleViewHost},
    presentation::{AlphaMode, CpuFrame, readback::ReadbackRing},
    wgpu,
};
use nalgebra_glm as glm;
use nightshade_render::{
    components::render_world::*,
    data::{
        config::*,
        geometry::{Mesh, Vertex},
        material::Material,
    },
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

pub struct Request {
    pub id: u64,
    pub plan: Arc<printing::Plan>,
    pub plate: usize,
    pub selected: Option<String>,
    pub camera: [f32; 3],
    pub size: [u32; 2],
}
pub struct Preview {
    pending: Arc<Mutex<Option<Request>>>,
    result: Arc<Mutex<Option<(u64, Result<CpuFrame, String>)>>>,
    stop: Arc<AtomicBool>,
}
impl Preview {
    pub fn new() -> Self {
        let pending = Arc::new(Mutex::new(None));
        let result = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (p, r, s) = (pending.clone(), result.clone(), stop.clone());
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(worker(p, r, s));
        #[cfg(not(target_family = "wasm"))]
        std::thread::Builder::new()
            .name("printer-3d".into())
            .spawn(move || pollster::block_on(worker(p, r, s)))
            .expect("printer preview worker");
        Self {
            pending,
            result,
            stop,
        }
    }
    pub fn request(&self, request: Request) {
        *self.pending.lock().unwrap() = Some(request);
    }
    pub fn take(&self) -> Option<(u64, Result<CpuFrame, String>)> {
        self.result.lock().unwrap().take()
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

async fn worker(
    pending: Arc<Mutex<Option<Request>>>,
    result: Arc<Mutex<Option<(u64, Result<CpuFrame, String>)>>>,
    stop: Arc<AtomicBool>,
) {
    let mut host: Option<SceneHost> = None;
    let mut last: Option<(Arc<printing::Plan>, usize, Option<String>)> = None;
    while !stop.load(Ordering::Acquire) {
        let Some(request) = pending.lock().unwrap().take() else {
            pause().await;
            continue;
        };
        let [width, height] = request.size;
        let rendered: Result<CpuFrame, Box<dyn std::error::Error>> = async {
            let changed = last.as_ref().is_none_or(|(plan, plate, selected)| {
                !Arc::ptr_eq(plan, &request.plan)
                    || *plate != request.plate
                    || *selected != request.selected
            });
            if changed {
                let scene = plate_scene(&request.plan, request.plate, request.selected.as_deref());
                if let Some(host) = host.as_mut() {
                    host.scene = scene;
                } else {
                    host = Some(
                        SceneHost::from_single_view(
                            scene,
                            width,
                            height,
                            if cfg!(target_family = "wasm") {
                                wgpu::Backends::BROWSER_WEBGPU
                            } else {
                                gpui_nightshade::default_backends()
                            },
                        )
                        .await?,
                    );
                }
                last = Some((
                    request.plan.clone(),
                    request.plate,
                    request.selected.clone(),
                ));
            }
            let host = host.as_mut().ok_or("Missing plate renderer")?;
            host.yaw = request.camera[0];
            host.pitch = request.camera[1];
            if host.renderer.surface_config.width != width || host.renderer.surface_config.height != height {
                host.renderer.set_owned_output(width, height)?;
            }
            let unit = 2. / request.plan.settings.bed[0].max(request.plan.settings.bed[1]);
            let height_mm = request.plan.parts.iter().filter(|p| p.plate == request.plate && p.fits)
                .map(|p| p.size[2]).fold(0f32, f32::max);
            let bed = request.plan.settings.bed;
            let (target, distance) = frame_camera([bed[0]*unit, height_mm*unit, bed[1]*unit], request.size, request.camera);
            host.target = target;
            host.distance = distance;
            host.render()?;
            let mut ring = ReadbackRing::new(
                &host.renderer.device,
                width,
                height,
                request.id,
                host.renderer.surface_format,
                AlphaMode::Opaque,
                2,
            )?;
            ring.enqueue(
                &host.renderer.device,
                &host.renderer.queue,
                host.renderer
                    .external_output
                    .as_ref()
                    .ok_or("Missing plate output")?,
                request.id,
            )?;
            let deadline = web_time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                host.renderer.device.poll(wgpu::PollType::Poll)?;
                if let Some(frame) = ring.take_latest() {
                    return Ok(frame);
                }
                if stop.load(Ordering::Acquire) || web_time::Instant::now() > deadline {
                    return Err("Plate preview readback timed out".into());
                }
                pause().await;
            }
        }
        .await;
        *result.lock().unwrap() = Some((request.id, rendered.map_err(|e| e.to_string())));
    }
}

pub fn render_size(width: f32, height: f32) -> [u32; 2] {
    let limit = if cfg!(any(target_family="wasm", target_os="android")) {640.} else {960.};
    let scale = (limit / width.max(height).max(1.)).min(1.);
    [(width*scale).round().max(1.) as u32, (height*scale).round().max(1.) as u32]
}
fn frame_camera(size: [f32;3], viewport: [u32;2], camera: [f32;3]) -> (glm::Vec3, f32) {
    let center = glm::vec3(0., (size[1]-0.04)*0.5, 0.);
    let mut target = center;
    let half = glm::vec3(size[0]*0.5, (size[1]+0.04)*0.5, size[2]*0.5);
    let eye = glm::vec3(camera[0].sin()*camera[1].cos(), camera[1].sin(), camera[0].cos()*camera[1].cos());
    let right = glm::normalize(&glm::cross(&glm::vec3(0.,1.,0.), &eye));
    let up = glm::cross(&eye, &right);
    let tan_y = (std::f32::consts::FRAC_PI_4*0.5).tan();
    let tan_x = tan_y * viewport[0] as f32 / viewport[1].max(1) as f32;
    let mut distance = 0.2f32;
    for x in [-half.x,half.x] {for y in [-half.y,half.y] {for z in [-half.z,half.z] {
        let p = glm::vec3(x,y,z);
        let depth = glm::dot(&p,&eye);
        distance = distance.max(depth + 1.1*(glm::dot(&p,&right).abs()/tan_x).max(glm::dot(&p,&up).abs()/tan_y));
    }}}
    // Perspective makes nearer corners occupy more of the view. Center their
    // projected bounds as well as the physical bounds, without changing orbit.
    for _ in 0..8 {
        let mut low = [f32::INFINITY;2];
        let mut high = [f32::NEG_INFINITY;2];
        for x in [-half.x,half.x] {for y in [-half.y,half.y] {for z in [-half.z,half.z] {
            let p = center + glm::vec3(x,y,z) - target;
            let depth = distance - glm::dot(&p,&eye);
            let projected = [glm::dot(&p,&right)/depth, glm::dot(&p,&up)/depth];
            for i in 0..2 {low[i]=low[i].min(projected[i]);high[i]=high[i].max(projected[i]);}
        }}}
        target += right*((low[0]+high[0])*0.5*distance) + up*((low[1]+high[1])*0.5*distance);
    }
    (target, distance/camera[2].max(0.01))
}

fn material(scene: &mut SingleViewHost, color: [f32; 3]) -> u32 {
    scene.state.render_materials.add(Material {
        base_color: [color[0], color[1], color[2], 1.],
        roughness: 0.7,
        double_sided: true,
        ..Default::default()
    })
}
fn box_mesh(scene: &mut SingleViewHost, name: &str, mat: u32, position: [f32; 3], size: [f32; 3]) {
    scene::insert(
        scene,
        name,
        nightshade_render::data::procedural_meshes::create_cube_mesh(),
        mat,
        glm::translation(&glm::Vec3::from(position)) * glm::scaling(&glm::Vec3::from(size)),
    );
}
fn plate_scene(plan: &printing::Plan, plate: usize, selected: Option<&str>) -> SingleViewHost {
    let mut scene = SingleViewHost {
        scene_world: Default::default(),
        state: Default::default(),
        mesh_cache: Default::default(),
        texture_cache: Default::default(),
        settings: Default::default(),
        vsync: false,
        debug_draw: Default::default(),
    };
    scene.scene_world.spawn((Transform::default(),));
    scene.settings.atmosphere = Atmosphere::None;
    scene.settings.show_sky = false;
    scene.settings.clear_color = [0.015, 0.022, 0.03, 1.];
    scene.settings.bloom_enabled = false;
    scene.settings.ssao_enabled = false;
    scene.settings.anti_aliasing = AntiAliasing::Fxaa;
    scene.state.occlusion_culling_enabled = false;
    for (p, intensity) in [([2., 5., 3.], 160.), ([-3., 3., -2.], 100.)] {
        scene.scene_world.spawn((
            nightshade_render::components::light::RenderLightData {
                light_type: RenderLightType::Point,
                color: glm::vec3(0.85, 0.93, 1.),
                intensity,
                range: 20.,
                ..Default::default()
            },
            Transform(glm::translation(&glm::Vec3::from(p))),
        ));
    }
    let bed = plan.settings.bed;
    let unit = 2. / bed[0].max(bed[1]);
    let w = bed[0] * unit;
    let d = bed[1] * unit;
    let bed_material = material(&mut scene, [0.07, 0.13, 0.16]);
    let grid = material(&mut scene, [0.19, 0.31, 0.35]);
    box_mesh(
        &mut scene,
        "plate-bed",
        bed_material,
        [0., -0.02, 0.],
        [w, 0.04, d],
    );
    for i in 0..=10 {
        box_mesh(
            &mut scene,
            &format!("grid-x-{i}"),
            grid,
            [-w / 2. + w * i as f32 / 10., 0.002, 0.],
            [0.002, 0.003, d],
        );
        box_mesh(
            &mut scene,
            &format!("grid-y-{i}"),
            grid,
            [0., 0.002, -d / 2. + d * i as f32 / 10.],
            [w, 0.003, 0.002],
        );
    }
    let palette = [
        [0.24, 0.7, 0.65],
        [0.38, 0.55, 0.91],
        [0.79, 0.48, 0.72],
        [0.83, 0.7, 0.27],
        [0.55, 0.75, 0.32],
        [0.82, 0.4, 0.33],
        [0.36, 0.73, 0.85],
        [0.7, 0.61, 0.88],
        [0.77, 0.68, 0.55],
    ];
    for part in plan.parts.iter().filter(|p| p.plate == plate && p.fits) {
        let groups = if part.regions.is_empty() {vec![(part.name.clone(),part.head,0,part.mesh.indices.len())]} else {
            part.regions.iter().map(|r|(r.name.clone(),plan.settings.heads.get(&part.name).copied().unwrap_or(r.head),r.start,r.count)).collect()
        };
        for (index,(name,head,start,count)) in groups.into_iter().enumerate() {
        let Ok(mesh)=part.component_mesh(start,count) else {continue};
        let positions = mesh
            .vertices
            .iter()
            .map(|p| {
                glm::vec3(
                    (p[0] + part.position[0] - bed[0] / 2.) * unit,
                    p[2] * unit,
                    (bed[1] / 2. - p[1] - part.position[1]) * unit,
                )
            })
            .collect::<Vec<_>>();
        let mut normals = vec![glm::Vec3::zeros(); positions.len()];
        for face in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [face[0] as usize, face[1] as usize, face[2] as usize];
            let n = glm::cross(
                &(positions[b] - positions[a]),
                &(positions[c] - positions[a]),
            );
            for i in [a, b, c] {
                normals[i] += n;
            }
        }
        let vertices = positions
            .into_iter()
            .zip(normals)
            .map(|(p, n)| {
                Vertex::new(
                    p,
                    if n.norm_squared() > 1e-12 {
                        glm::normalize(&n)
                    } else {
                        glm::vec3(0., 1., 0.)
                    },
                )
            })
            .collect();
        let color = if selected == Some(part.name.as_str()) {
            [1., 0.48, 0.19]
        } else {
            palette[head.saturating_sub(1).min(8) as usize]
        };
        let mat = material(&mut scene, color);
        scene::insert(
            &mut scene,
            &format!("{}-{index}-{name}",part.name),
            Mesh::new(vertices, mesh.indices),
            mat,
            glm::Mat4::identity(),
        );
    }
        }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_fits_portrait_and_landscape_views_at_multiple_orbits() {
        for viewport in [[320,700],[1200,300],[600,600]] {
            let size = render_size(viewport[0] as f32, viewport[1] as f32);
            assert!((size[0] as f32/size[1] as f32 - viewport[0] as f32/viewport[1] as f32).abs() < 0.01);
            for camera in [[0.6,0.65,1.],[1.8,0.2,1.],[3.,1.4,1.]] {
                let (target,distance)=frame_camera([2.,1.8,1.94],size,camera);
                let eye=glm::vec3(camera[0].sin()*camera[1].cos(),camera[1].sin(),camera[0].cos()*camera[1].cos());
                let right=glm::normalize(&glm::cross(&glm::vec3(0.,1.,0.),&eye));
                let up=glm::cross(&eye,&right);
                for x in [-1.,1.] {for y in [-0.92,0.92] {for z in [-0.97,0.97] {
                    let p=glm::vec3(x,y+0.88,z)-target;
                    let depth=distance-glm::dot(&p,&eye);
                    let tan=(std::f32::consts::FRAC_PI_4*0.5).tan();
                    assert!(glm::dot(&p,&right).abs() < depth*tan*size[0] as f32/size[1] as f32);
                    assert!(glm::dot(&p,&up).abs() < depth*tan);
                }}}
            }
        }
    }

    #[test]
    #[ignore = "Requires a graphics adapter"]
    fn plate_preview_changes_plate_and_camera() {
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let mesh = printing::Mesh {
            vertices: cube
                .vertices
                .iter()
                .map(|v| v.position.map(|p| (p + 0.5) * 40.))
                .collect(),
            indices: cube.indices,
        };
        let parts = (0..2)
            .map(|plate| printing::Part {
                regions: Vec::new(),
                scale: 1.,
                name: format!("test-{plate}"),
                head: plate as u8 + 1,
                mesh: mesh.clone(),
                size: [40.; 3],
                plate,
                position: [10. + plate as f32 * 130.; 2],
                bad_edges: 0,
                fits: true,
            })
            .collect();
        let plan = Arc::new(printing::Plan {
            fracture_count: super::super::fracture::DEFAULT_PIECES,
            requested_scale: 1.,
            shell_pitch: None,
            removed_specks: 0,
            parts,
            plates: 2,
            warnings: vec![],
            settings: Default::default(),
            seed: 1,
        });
        let preview = Preview::new();
        let render = |id, plate, camera, size| {
            preview.request(Request {
                id,
                plan: plan.clone(),
                plate,
                selected: None,
                camera,
                size,
            });
            let deadline = web_time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                if let Some((actual, result)) = preview.take() {
                    assert_eq!(actual, id);
                    break result.unwrap();
                }
                assert!(
                    web_time::Instant::now() < deadline,
                    "plate preview did not finish"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        let first = render(1, 0, [0.6, 0.65, 1.], [960,720]);
        let second = render(2, 1, [0.6, 0.65, 1.], [960,720]);
        let orbit = render(3, 1, [1.2, 0.8, 1.], [960,720]);
        let portrait = render(4, 1, [0.6, 0.65, 1.], [320,640]);
        assert_eq!([portrait.width,portrait.height],[320,640]);
        let changed = |a: &CpuFrame, b: &CpuFrame| {
            a.rgba
                .chunks_exact(4)
                .zip(b.rgba.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        };
        assert!(
            changed(&first, &second) > 1000,
            "changing plate must replace its rendered parts"
        );
        assert!(
            changed(&second, &orbit) > 1000,
            "camera orbit must change the rendered plate"
        );
        let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection");
        std::fs::create_dir_all(&output).unwrap();
        for (name, frame) in [
            ("printer-plate-1", first),
            ("printer-plate-2", second),
            ("printer-plate-orbit", orbit),
            ("printer-plate-portrait", portrait),
        ] {
            image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba)
                .unwrap()
                .save(output.join(format!("{name}.png")))
                .unwrap();
        }
    }
}
