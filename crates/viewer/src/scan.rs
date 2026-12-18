#[cfg(target_family = "wasm")]
mod print_web;
// Desktop scanning chamber. Nightshade stays on one dedicated worker; GPUI
// receives only completed images through a single coalesced mailbox.
mod fracture;
pub(crate) mod printer;
mod printer_3d;
mod printing;
mod scene;
mod picture_mask;
mod slicing;
mod ui;
use gpui::{prelude::*, *};
use gpui_nightshade::presentation::CpuFrame;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use web_time::Instant;

#[derive(Clone)]
struct Controls {
    print_requested: bool,
    slices: Option<slicing::Slices>,
    fracture_revision: u64,
    fracture_count: usize,
    size: [u32; 2],
    paused: bool,
    seek: Option<f32>,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    cloud: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            print_requested: false,
            slices: None,
            fracture_revision: 0,
            fracture_count: fracture::DEFAULT_PIECES,
            size: if cfg!(target_os="android") {[320,180]}else{[1120,740]},
            paused: false,
            seek: None,
            yaw: 0.,
            pitch: 0.,
            zoom: 1.,
            cloud: false,
        }
    }
}
fn advance_chamber(time: f32, delta: f32, paused: bool, seek: Option<f32>, full_cycle: &mut bool, completed: &mut bool) -> f32 {
    if let Some(seek)=seek {
        *full_cycle=seek==0.;
        return seek;
    }
    if paused {return time;}
    let next=time+delta;
    if next>=scene::DURATION {
        *completed |= *full_cycle;
        *full_cycle=true;
    }
    next%scene::DURATION
}
struct MriUpdate {
    images: [brain_viewer_core::dicom_view::SliceImage; 3],
    slices: slicing::Slices,
}
#[derive(Clone, Copy)]
struct Presentation {
    chamber_loop_complete: bool,
    geometry: slicing::Geometry,
    slices: slicing::Slices,
    time: f32,
    seed: u64,
    fragments: usize,
}
#[derive(Default)]
struct Mailbox {
    print_result: Option<Result<printing::Snapshot, String>>,
    frame: Option<CpuFrame>,
    mri: Option<MriUpdate>,
    presentation: Option<Presentation>,
    points: usize,
    error: Option<String>,
}
#[derive(Clone, Copy)]
enum Drag {
    Orbit(Point<Pixels>),
    Scanner {
        geometry: slicing::Geometry,
        axis: usize,
        start: [f32; 2],
        slices: slicing::Slices,
    },
    Dicom(usize),
}
pub struct Chamber {
    fracture_count_input: Option<Entity<gpui_kit::component::combobox::ComboboxState<gpui_kit::component::searchable_list::SearchableVec<String>>>>,
    page_scroll: ScrollHandle,
    shared_axis: usize,
    ct_axis: usize,
    slice_space: [f32;2],
    last_video_focus: Option<(usize,usize)>,
    last_shuffle_revision: Option<u64>,
    last_slice_layout: Option<(bool,bool)>,
    reference: Entity<crate::reference_video::ReferenceVideo>,
    printer: Option<Entity<printer::Printer>>,
    pending_print: Option<printing::Snapshot>,
    print_loading: bool,
    seed: u64,
    fragments: usize,
    controls: Arc<Mutex<Controls>>,
    mailbox: Arc<Mutex<Mailbox>>,
    stop: Arc<AtomicBool>,
    image: Option<Arc<RenderImage>>,
    mri: [Option<Arc<RenderImage>>; 3],
    mri_sizes: [[u32; 2]; 3],
    viewport_bounds: [f32; 4],
    mri_bounds: [[f32; 4]; 3],
    image_size: [u32; 2],
    presentation: Option<Presentation>,
    slices: slicing::Slices,
    retired: Vec<Arc<RenderImage>>,
    time: f32,
    points: usize,
    error: Option<String>,
    ready: bool,
    dragging: Option<Drag>,
    touch_id: Option<u64>,
}
impl Drop for Chamber {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn render_image(width: u32, height: u32, mut rgba: Vec<u8>) -> Arc<RenderImage> {
    // GPUI's RenderImage uses BGRA byte order.
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
        image::RgbaImage::from_raw(width, height, rgba).expect("validated frame dimensions")
    )]))
}
#[cfg(not(target_family = "wasm"))]
fn worker(
    controls: Arc<Mutex<Controls>>,
    mailbox: Arc<Mutex<Mailbox>>,
    stop: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    pollster::block_on(worker_async(controls, mailbox, stop))
}
async fn worker_async(
    controls: Arc<Mutex<Controls>>,
    mailbox: Arc<Mutex<Mailbox>>,
    stop: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let size = controls.lock().unwrap().size;
    let mut chamber = scene::ChamberScene::new_async(size[0], size[1]).await?;
    let (volume, bounds) = brain_viewer_core::reconstruction::dicom_preview()?;
    chamber.set_slice_bounds(bounds);
    mailbox.lock().unwrap().points = chamber.points;
    let mut time = 0f32;
    let mut full_cycle = true;
    let mut chamber_loop_complete = false;
    let mut previous = Instant::now();
    let mut mri_key = None;
    let mut last_rendered = None;
    let mut fracture_revision = 0;
    let mut presentations = std::collections::VecDeque::new();
    while !stop.load(Ordering::Acquire) {
        let tick = Instant::now();
        let c = {
            let mut c = controls.lock().unwrap();
            let result = c.clone();
            c.seek = None;
            c.print_requested = false;
            result
        };
        let delta = tick.duration_since(previous).as_secs_f32().min(0.1);
        previous = tick;
        time=advance_chamber(time,delta,c.paused,c.seek,&mut full_cycle,&mut chamber_loop_complete);
        if c.fracture_revision != fracture_revision {
            chamber.fracture_count = c.fracture_count;
            chamber.reroll();
            fracture_revision = c.fracture_revision;
        }
        let mut slices = c.slices.unwrap_or(slicing::Slices {
            positions: [0., 0.8 - 1.6 * scene::cue(time).scan, 0.],
            active: 1,
        });
        slices.positions = slices.positions.map(|p| (p * 256.).round() / 256.);
        chamber.inspection = c.slices.map(|_| slices);
        let key = (slices.key(), c.slices.is_some());
        if mri_key != Some(key) {
            let images = std::array::from_fn(|axis| {
                brain_viewer_core::dicom_view::reslice(&volume, bounds, axis, slices.cut())
            });
            if c.slices.is_some() {
                chamber.update_cap(&images[slices.active], slices);
            }
            mailbox.lock().unwrap().mri = Some(MriUpdate { images, slices });
            mri_key = Some(key);
        }
        let state = (
            fracture_revision,
            time.to_bits(),
            c.size,
            c.yaw.to_bits(),
            c.pitch.to_bits(),
            c.zoom.to_bits(),
            c.cloud,
            key,
        );
        // Slow GPUs must finish a readback before accepting more render work.
        // Otherwise submissions grow without bound, and presentation metadata
        // expires before its matching frame reaches the UI.
        if last_rendered != Some(state)
            && chamber.ring.in_flight() < scene::READBACK_CAPACITY
        {
            chamber.resize(c.size[0], c.size[1])?;
            chamber.render(time, c.yaw, c.pitch, c.zoom, c.cloud)?;
            let presentation = Presentation {
                chamber_loop_complete,
                geometry: chamber.geometry(
                    slices,
                    c.slices.is_some() || !(scene::cue(time).cloud || c.cloud),
                ),
                slices,
                time,
                seed: chamber.seed,
                fragments: chamber.fragments.len(),
            };
            presentations.push_back((chamber.last_sequence(), presentation));
            while presentations.len() > 6 {
                presentations.pop_front();
            }
            last_rendered = Some(state);
        }
        chamber
            .host
            .renderer
            .device
            .poll(gpui_nightshade::wgpu::PollType::Poll)?;
            if c.print_requested {
            mailbox.lock().unwrap().print_result = Some(chamber.print_snapshot());
        }
        if let Some(frame) = chamber.ring.take_latest() {
            if let Some((_, presentation)) = presentations
                .iter()
                .find(|(sequence, _)| *sequence == frame.id.sequence)
            {
                let mut out = mailbox.lock().unwrap();
                let sequence=frame.id.sequence;
                out.frame = Some(frame);
                let mut presentation=*presentation;
                presentation.geometry.occlusion=chamber.take_picture_mask(sequence).unwrap_or([u64::MAX;576]);
                out.presentation = Some(presentation);
            }
        }
        let elapsed = tick.elapsed();
        if elapsed < Duration::from_millis(33) {
            #[cfg(not(target_family = "wasm"))]
            std::thread::sleep(Duration::from_millis(33) - elapsed);
        }
        #[cfg(target_family = "wasm")]
        browser_tick().await;
    }
    Ok(())
}

impl Chamber {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let controls = Arc::new(Mutex::new(Controls::default()));
        let mailbox = Arc::new(Mutex::new(Mailbox::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (c, m, s) = (controls.clone(), mailbox.clone(), stop.clone());
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = worker_async(c, m.clone(), s).await {
                m.lock().unwrap().error = Some(error.to_string());
            }
        });
        #[cfg(not(target_family = "wasm"))]
        std::thread::Builder::new()
            .name("dave-scan-nightshade".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker(c, m.clone(), s).map_err(|e| e.to_string())
                }));
                let error = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e),
                    Err(payload) => Some(
                        payload
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_else(|| "Nightshade worker stopped unexpectedly".into()),
                    ),
                };
                if let Some(error) = error {
                    log::error!("Scanning chamber: {error}");
                    m.lock().unwrap().error = Some(error);
                }
            })
            .expect("start Nightshade worker");
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let scroll=crate::reference_video::take_scroll();
                        if scroll!=0. && this.printer.is_none() {
                            let y=(f32::from(this.page_scroll.offset().y)-scroll).clamp(-f32::from(this.page_scroll.max_offset().y),0.);
                            this.page_scroll.set_offset(point(px(0.),px(y)));cx.notify();
                        }
                        let mut out = this.mailbox.lock().unwrap();
                        let mut changed = false;
                                            if let Some(result) = out.print_result.take() {
                            this.print_loading = false;
                            changed = true;
                            match result {
                                Ok(snapshot) => this.pending_print = Some(snapshot),
                                Err(error) => this.error = Some(error),
                            }
                        }
                        if let Some(frame) = out.frame.take() {
                            changed = true;
                            this.image_size = [frame.width, frame.height];
                            if let Some(old) = this.image.replace(render_image(
                                frame.width,
                                frame.height,
                                frame.rgba,
                            )) {
                                this.retired.push(old);
                            }
                            this.ready = true;
                            this.points = out.points;
                            if let Some(presentation) = out.presentation {
                                this.time = presentation.time;
                                this.reference.update(cx,|reference,_|reference.allow_chamber(presentation.chamber_loop_complete));
                                this.seed = presentation.seed;
                                this.fragments = presentation.fragments;
                                this.presentation = Some(presentation);
                            }
                        }
                        if let Some(update) = out.mri.take() {
                            changed = true;
                            this.slices = update.slices;
                            for (axis, image) in update.images.into_iter().enumerate() {
                                this.mri_sizes[axis] = [image.width, image.height];
                                if let Some(old) = this.mri[axis].replace(render_image(
                                    image.width,
                                    image.height,
                                    image.rgba,
                                )) {
                                    this.retired.push(old);
                                }
                            }
                        }
                        if this.error != out.error {
                            this.error = out.error.clone();
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let reference = cx.new(crate::reference_video::ReferenceVideo::new);
        cx.observe(&reference, |_, _, cx| cx.notify()).detach();
        Self {
            fracture_count_input: None,
            reference,
                    page_scroll: ScrollHandle::new(),
                    printer: None,
                    pending_print: None,
            print_loading: false,
            seed: 0,
            fragments: 0,
            controls,
            mailbox,
            stop,
            image: None,
            mri: std::array::from_fn(|_| None),
            mri_sizes: [[0; 2]; 3],
            viewport_bounds: [0.; 4],
            mri_bounds: [[0.; 4]; 3],
            image_size: [0; 2],
            presentation: None,
            slices: Default::default(),
            retired: Vec::new(),
            time: 0.,
            points: 0,
            error: None,
            ready: false,
            dragging: None,
            touch_id: None,
            shared_axis: 1,
            ct_axis: 2,
            slice_space: [0.;2],
            last_video_focus: None,
            last_shuffle_revision: None,
            last_slice_layout: None,
        }
    }
    fn seek(&mut self, time: f32, cx: &mut Context<Self>) {
        let mut controls = self.controls.lock().unwrap();
        controls.seek = Some(time);
        controls.slices = None;
        controls.cloud = false;
        cx.notify();
    }
}

/// Real Nightshade headless output for reproducible lighting/framing checks.
pub fn render_preview(path: &str, time: f32) -> anyhow::Result<()> {
    anyhow::ensure!(
        time.is_finite(),
        "Scan time must be a finite number of seconds"
    );
    let mut scene =
        scene::ChamberScene::new(1280, 800).map_err(|e| anyhow::anyhow!(e.to_string()))?;
    scene
        .render(time, 0., 0., 1., false)
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        scene
            .host
            .renderer
            .device
            .poll(gpui_nightshade::wgpu::PollType::Poll)
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        if let Some(frame) = scene.ring.take_latest() {
            image::save_buffer(
                path,
                &frame.rgba,
                frame.width,
                frame.height,
                image::ColorType::Rgba8,
            )?;
            println!(
                "Nightshade scan: {} samples, {} triangles, saved {path}",
                scene.points, scene.triangles
            );
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "Nightshade readback timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(test)]
mod gpu_tests {
    use super::{CpuFrame, Duration, Instant, scene};
    #[test]
    fn chamber_first_loop_excludes_pauses_and_partial_seeked_cycles() {
        let (mut full,mut completed)=(true,false);
        let t=super::advance_chamber(0.,27.,false,None,&mut full,&mut completed);
        assert!(!completed);
        assert_eq!(super::advance_chamber(t,60.,true,None,&mut full,&mut completed),t);
        assert!(!completed);
        assert_eq!(super::advance_chamber(t,1.,false,None,&mut full,&mut completed),0.);
        assert!(completed);
        completed=false;
        let t=super::advance_chamber(0.,0.,false,Some(20.),&mut full,&mut completed);
        let t=super::advance_chamber(t,8.,false,None,&mut full,&mut completed);
        assert!(!completed,"seeking near the end does not count as viewing the full chamber");
        super::advance_chamber(t,28.,false,None,&mut full,&mut completed);
        assert!(completed);
    }
    fn frame(scene: &mut scene::ChamberScene) -> CpuFrame {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            scene
                .host
                .renderer
                .device
                .poll(gpui_nightshade::wgpu::PollType::Poll)
                .unwrap();
            if let Some(frame) = scene.ring.take_latest() {
                return frame;
            }
            assert!(Instant::now() < deadline, "scan GPU readback timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies room surfaces disappear from behind"]
    fn scan_room_surfaces_cull_their_backs() {
        use nightshade_render::components::render_world::{MeshName, Visible};
        let mut scene = scene::ChamberScene::new(320, 240).unwrap();
        scene.host.scene.settings.unlit_mode = true;
        scene.host.scene.settings.bloom_enabled = false;
        let entities = scene.host.scene.scene_world.query_ref::<&MeshName>().iter()
            .map(|(entity, name)| (entity, name.0.clone())).collect::<Vec<_>>();
        let mut sequence = 0;
        for floor in [true, false] {
            scene.host.target = if floor {
                nalgebra_glm::vec3(0., -0.02, 0.)
            } else {
                nalgebra_glm::vec3(0., 3., -3.925)
            };
            scene.host.distance = 8.;
            for front in [true, false] {
                scene.host.yaw = if floor || front { 0. } else { std::f32::consts::PI };
                scene.host.pitch = if floor { if front { 0.7 } else { -0.7 } } else { 0. };
                let mut images = Vec::new();
                for show in [false, true] {
                    for (entity, name) in &entities {
                        let belongs = if floor { name == "floor" || name.starts_with("grid-") }
                            else { name == "back-wall" || name.starts_with("wall-rib-") };
                        // Keep another draw installed so the empty-room reference
                        // still executes the geometry pass and clears its targets.
                        scene.host.scene.scene_world.set(*entity, Visible(name == "pedestal" || show && belongs));
                    }
                    scene.host.render().unwrap();
                    scene.ring.enqueue(&scene.host.renderer.device, &scene.host.renderer.queue,
                        scene.host.renderer.external_output.as_ref().unwrap(), sequence).unwrap();
                    sequence += 1;
                    images.push(frame(&mut scene).rgba);
                }
                if front {
                    assert!(images[0] != images[1], "room surface must remain visible from the front (floor={floor})");
                } else {
                    assert!(images[0] == images[1], "room surface must not obscure the view from behind (floor={floor}); differing bytes={}", images[0].iter().zip(&images[1]).filter(|(a,b)|a!=b).count());
                }
            }
        }
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies live Nightshade mesh replacement"]
    fn scan_rerolls_fracture_meshes_in_the_same_scene() {
        let mut scene = scene::ChamberScene::new(960, 640).unwrap();
        scene.render(14., 0., 0., 1., false).unwrap();
        let a = frame(&mut scene);
        let seed = scene.seed;
        scene.reroll();
        assert_ne!(seed, scene.seed);
        scene.render(14., 0., 0., 1., false).unwrap();
        let b = frame(&mut scene);
        assert_ne!(
            a.rgba, b.rgba,
            "replacing cached meshes must change the rendered fracture"
        );
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection");
        for (name, frame) in [("scan-fracture-a.png", a), ("scan-fracture-b.png", b)] {
            image::save_buffer(
                directory.join(name),
                &frame.rgba,
                frame.width,
                frame.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        // Crossing the loop boundary must create another pattern automatically.
        let seed = scene.seed;
        scene.render(0., 0., 0., 1., false).unwrap();
        assert_ne!(seed, scene.seed);
    }
    #[test]
    #[ignore = "requires a GPU adapter; exercises linked caps and print export from actual MRI"]
    fn scan_linked_slices_and_print_export() {
        let mut scene = scene::ChamberScene::new(960, 640).unwrap();
        let (volume, bounds) = brain_viewer_core::reconstruction::dicom_preview().unwrap();
        scene.set_slice_bounds(bounds);
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection");
        for axis in 0..3 {
            let slices = super::slicing::Slices {
                positions: [0.; 3],
                active: axis,
            };
            let image = brain_viewer_core::dicom_view::reslice(&volume, bounds, axis, slices.cut());
            scene.inspection = Some(slices);
            scene.update_cap(&image, slices);
            scene.render(7., 0., 0., 1., false).unwrap();
            let shot = frame(&mut scene);
            image::save_buffer(
                directory.join(format!("scan-slice-{axis}.png")),
                &shot.rgba,
                shot.width,
                shot.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
            let geometry = scene.geometry(slices, true);
            assert!(
                geometry
                    .heads
                    .iter()
                    .all(|&p| geometry.project(p).is_some())
            );
        }
        let snapshot = scene.print_snapshot().unwrap();
        assert!(snapshot.clip.is_some());
        let mut settings = super::printing::Settings::default();
        settings.bed = [300.; 3];
        settings.heads.insert("brain".into(), 9);
        let plan = super::printing::prepare(&snapshot, settings).unwrap();
        assert!(plan.parts.iter().all(|p| p.fits));
        assert!(
            plan.parts.iter().all(|p| p.bad_edges == 0),
            "All printable parts must remain closed"
        );
        let output = super::printing::export(&plan, &directory).unwrap();
        assert!(output.join("manifest.json").is_file());
        assert!(output.join("plate-01-mm.stl").is_file());
        println!(
            "Actual MRI print set: {} parts, {} plates, {} warnings; {}",
            plan.parts.len(),
            plan.plates,
            plan.warnings.len(),
            output.display()
        );
    }
}

#[cfg(target_family = "wasm")]
async fn browser_tick() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 33)
            .unwrap();
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

pub(crate) use slicing::image_rect as picture_image_rect;
