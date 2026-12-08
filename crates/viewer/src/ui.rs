use brain_viewer_core::{Camera, Mesh, Model, Renderer};
use gpui::{img, prelude::*, *};
use std::sync::Arc;

pub struct Viewer {
    model: Model,
    cameras: [Camera; 3],
    active_view: usize,
    view_count: usize,
    vertical_views: bool,
    panel_extent: f32,
    render_size: [u32; 2],
    animate: [bool; 3],
    animation_enabled: [bool; 3],
    last_interaction: [Option<web_time::Instant>; 3],
    resuming: [bool; 3],
    animation_bases: [Camera; 3],
    animation_started: [web_time::Instant; 3],
    rendering: bool,
    generation: u64,
    touches: [crate::touch::Tracker; 3],
    pan_drag: bool,
    renderer: Option<Renderer>,
    camera_fit: Option<brain_viewer_core::renderer::CameraFit>,
    last_animation_tick: web_time::Instant,
    render_mode: crate::render_mode::RenderMode,
    render_menu: bool,
    phone_preview: bool,
    images: [Option<Arc<RenderImage>>; 3],
    retired_images: Vec<Arc<RenderImage>>,
    busy: bool,
    dirty: bool,
    error: Option<String>,
    details: String,
    last_pointer: Option<Point<Pixels>>,
    mesh: Option<Arc<Mesh>>,
    threshold_percent: f32,
    export_status: Option<String>,
    export_after_load: bool,
    show_controls: bool,
    controls_visible: bool,
    music: crate::music::Player,
    music_menu: bool,
    header_bottom: f32,
    #[cfg(target_family = "wasm")]
    last_snapshot: web_time::Instant,
    #[cfg(target_os = "android")]
    last_export: Option<String>,
    webp_size: usize,
    #[cfg(target_family = "wasm")]
    clipboard_export: Option<(Arc<Vec<u8>>, Arc<Vec<u8>>)>,
}
impl Viewer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(target_family = "wasm")]
        let initial_model = Model::from_query(
            &web_sys::window()
                .and_then(|w| w.location().search().ok())
                .unwrap_or_default(),
        );
        #[cfg(not(target_family = "wasm"))]
        let initial_model = crate::native_mesh::selection().0;
        let base = Camera {
            zoom: if matches!(initial_model, Model::All | Model::Skin | Model::Skull) {
                1.55
            } else {
                1.05
            },
            ..Camera::default()
        };
        let cameras = [
            base,
            Camera {
                yaw: -0.8,
                pitch: 0.45,
                ..base
            },
            Camera {
                yaw: 2.3,
                pitch: -0.15,
                ..base
            },
        ];
        let mut viewer = Self {
            model: initial_model,
            cameras,
            active_view: 0,
            view_count: 1,
            vertical_views: false,
            panel_extent: 120.,
            render_size: [1000, 720],
            animate: [true; 3],
            animation_enabled: [true; 3],
            last_interaction: [None; 3],
            resuming: [false; 3],
            animation_bases: cameras,
            animation_started: [web_time::Instant::now(); 3],
            rendering: false,
            generation: 0,
            touches: std::array::from_fn(|_| crate::touch::Tracker::default()),
            pan_drag: false,
            renderer: None,
            camera_fit: None,
            last_animation_tick: web_time::Instant::now(),
            render_mode: crate::render_mode::RenderMode::load(),
            render_menu: false,
            phone_preview: {
                #[cfg(target_family = "wasm")]
                { crate::web_worker::phone_preview() }
                #[cfg(not(target_family = "wasm"))]
                { false }
            },
            images: std::array::from_fn(|_| None),
            retired_images: Vec::new(),
            busy: false,
            dirty: true,
            error: None,
            details: "Loading the MRI tissue export…".into(),
            last_pointer: None,
            mesh: None,
            threshold_percent: {
                #[cfg(target_family = "wasm")] {28.}
                #[cfg(not(target_family = "wasm"))] {crate::native_mesh::selection().1}
            },
            export_status: None,
            export_after_load: false,
            show_controls: false,
            controls_visible: false,
            music: crate::music::player(),
            music_menu: false,
            header_bottom: 200.,
            #[cfg(target_family = "wasm")]
            last_snapshot: web_time::Instant::now(),
            #[cfg(target_os = "android")]
            last_export: crate::export::latest_android_export(),
            webp_size: 3,
            #[cfg(target_family = "wasm")]
            clipboard_export: None,
        };
        #[cfg(target_family = "wasm")]
        if let Some((model, cameras, enabled, active, controls, threshold, webp_size)) = crate::web_recovery::restore() {
            viewer.model = model;
            viewer.cameras = cameras;
            viewer.animation_bases = cameras;
            viewer.animate = enabled;
            viewer.animation_enabled = enabled;
            viewer.active_view = active.min(2);
            viewer.controls_visible = controls;
            viewer.threshold_percent = threshold.clamp(5., 80.);
            viewer.webp_size = webp_size.min(3);
        }
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(poll_ms) = this.update(cx, |this, _| this.render_budget().frame_ms.min(50)) else { break; };
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(poll_ms))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if this.music.poll() { cx.notify(); }
                        let frame_ms = u128::from(this.render_budget().frame_ms);
                        if !this.busy && this.camera_fit.is_some()
                            && this.last_animation_tick.elapsed().as_millis() >= frame_ms
                        {
                            // Advance camera time even while a frame is in flight. One
                            // shared render batch remains the limit; dirty state coalesces.
                            this.last_animation_tick = web_time::Instant::now();
                            for i in 0..this.view_count {
                                if !this.animate[i] && this.animation_enabled[i]
                                    && this.last_interaction[i].is_some_and(|t| t.elapsed().as_secs_f32() >= 8.)
                                    && !(this.active_view == i && this.last_pointer.is_some())
                                    && !this.touches[i].is_active()
                                {
                                    this.animation_bases[i] = this.cameras[i];
                                    this.animation_started[i] = web_time::Instant::now();
                                    this.animate[i] = true;
                                    this.resuming[i] = true;
                                    this.last_interaction[i] = None;
                                }
                                if this.animate[i] {
                                    let elapsed = this.animation_started[i].elapsed().as_secs_f32();
                                    let phase = elapsed
                                        / (crate::animation::TOUR_SECONDS * (1. + i as f32 * 0.17));
                                    let mut camera = crate::animation::tour(this.animation_bases[i], phase, i);
                                    if this.resuming[i] && elapsed < 2. {
                                        camera = this.camera_fit.unwrap().fit(camera,
                                            this.render_size[0] as f32 / this.render_size[1] as f32);
                                        camera = crate::animation::resume_camera(this.animation_bases[i], camera, elapsed);
                                    } else {
                                        this.resuming[i] = false;
                                    }
                                    this.cameras[i] = camera;
                                    this.dirty = true;
                                }
                            }
                            if this.dirty {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        viewer.load(viewer.model, cx);
        viewer
    }
    fn load(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.generation += 1;
        self.rendering = false;
        if self.model != model {
            for camera in &mut self.cameras {
                camera.zoom = if matches!(model, Model::All | Model::Skin | Model::Skull) {
                    1.55
                } else {
                    1.05
                };
                camera.pan = [0.; 2];
            }
        }
        self.model = model;
        self.error = None;
        self.renderer = None;
        self.camera_fit = None;
        for image in &mut self.images {
            if let Some(image) = image.take() {
                self.retired_images.push(image);
            }
        }
        self.mesh = None;
        self.details = if model == Model::Skull {
            "Segmenting the skull locally in Rust from the embedded MRI...".into()
        } else {
            format!(
                "Calculating {} locally from 124 DICOM slices…",
                model.title()
            )
        };
        let threshold = self.threshold_percent;
        #[cfg(not(target_family = "wasm"))]
        let reconstruction = cx.background_spawn(async move { crate::native_mesh::reconstruct(model,threshold) });
        cx.spawn(async move |this, cx| {
            let result = async {
                #[cfg(target_family = "wasm")]
                let mesh = Arc::new(crate::web_worker::reconstruct(model, threshold).await?);
                #[cfg(not(target_family = "wasm"))]
                let mesh = reconstruction.await?;
                let info = format!(
                    "{} triangles · {:0.1} × {:0.1} × {:0.1} mm · {}",
                    mesh.indices.len() / 3,
                    mesh.dimensions_mm[0],
                    mesh.dimensions_mm[1],
                    mesh.dimensions_mm[2],
                    if model == Model::Skull {
                        "Calculated locally in Rust · MRI skull".into()
                    } else {
                        format!("Calculated locally · Threshold {threshold}%")
                    }
                );
                #[cfg(target_family = "wasm")]
                let info = if crate::web_worker::phone_preview() {
                    format!("{info} · Phone preview; STL downloads use full resolution")
                } else { info };
                let renderer = Renderer::new(&mesh).await?;
                #[cfg(target_family = "wasm")]
                crate::web_worker::report_memory();
                Ok::<_, anyhow::Error>((renderer, info, mesh))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((renderer, info, mesh)) => {
                        this.mesh = Some(mesh);
                        this.details = info;
                        this.camera_fit = Some(renderer.camera_fit());
                        this.renderer = Some(renderer);
                        this.animation_bases = this.cameras;
                        this.animation_started = [web_time::Instant::now(); 3];
                        this.dirty = true;
                        if this.export_after_load {
                            this.export_after_load = false;
                            this.export(cx);
                        }
                    }
                    Err(error) => {
                        this.export_after_load = false;
                        this.error = Some(format!("{error:#}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn paint(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.rendering || !self.dirty {
            return;
        }
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        self.rendering = true;
        self.dirty = false;
        let [width, height] = self.render_size;
        for i in 0..self.view_count {
            if self.cameras[i].auto_fit {
                self.cameras[i] =
                    renderer.fit_camera(self.cameras[i], width as f32 / height as f32);
            }
        }
        let cameras = self.cameras;
        let count = self.view_count;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = async {
                let mut frames = Vec::new();
                for camera in cameras.into_iter().take(count) {
                    frames.push(renderer.render(camera, width, height).await?);
                }
                Ok::<_, anyhow::Error>(frames)
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.rendering = false;
                this.renderer = Some(renderer);
                match result {
                    Ok(frames) => {
                        for (i, mut rgba) in frames.into_iter().enumerate() {
                            for p in rgba.chunks_exact_mut(4) {
                                p.swap(0, 2);
                            }
                            let buffer =
                                image::RgbaImage::from_raw(width, height, rgba).expect("RGBA size");
                            if let Some(old) = this.images[i].take() {
                                this.retired_images.push(old);
                            }
                            this.images[i] = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                                image::Frame::new(buffer)
                            ])));
                        }
                    }
                    Err(error) => {
                        this.error = Some(format!("{error:#}"));
                        this.animate = [false; 3];
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn manual_change(&mut self, cx: &mut Context<Self>) {
        self.animate[self.active_view] = false;
        self.last_interaction[self.active_view] = Some(web_time::Instant::now());
        self.cameras[self.active_view].auto_fit = false;
        self.change(cx);
    }
    fn toggle_animation(&mut self, cx: &mut Context<Self>) {
        let i = self.active_view;
        self.animation_enabled[i] = !self.animation_enabled[i];
        self.animate[i] = self.animation_enabled[i];
        self.last_interaction[i] = None;
        self.resuming[i] = self.animate[i];
        self.animation_bases[i] = self.cameras[i];
        self.animation_started[i] = web_time::Instant::now();
        cx.notify();
    }
    pub(crate) fn touch(&mut self, event: crate::touch::Contact, cx: &mut Context<Self>) {
        let Some(i) = event.view else {
            return;
        };
        if i >= self.view_count {
            return;
        }
        self.active_view = i;
        self.animate[i] = false;
        self.last_interaction[i] = Some(web_time::Instant::now());
        self.cameras[i].auto_fit = false;
        if let Some(motion) = self.touches[i].apply(event) {
            match motion {
                crate::touch::Motion::Orbit(d) => {
                    self.cameras[i].yaw -= d[0] * 0.008;
                    self.cameras[i].pitch =
                        (self.cameras[i].pitch + d[1] * 0.008).clamp(-1.56, 1.56);
                }
                crate::touch::Motion::Transform { ratio, pan } => {
                    self.cameras[i].zoom = (self.cameras[i].zoom * ratio).clamp(0.25, 3.);
                    let k = 2. * self.cameras[i].zoom / crate::touch::height(i);
                    self.cameras[i].pan[0] += pan[0] * k;
                    self.cameras[i].pan[1] -= pan[1] * k;
                }
            }
            self.change(cx);
        } else {
            cx.notify();
        }
    }
    fn change(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }
    #[cfg(target_family = "wasm")]
    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy { return; }
        let model = self.model.export_model();
        let threshold = self.threshold_percent;
        let cut = self.cameras[self.active_view].cutaway_percent;
        let filename = if model == Model::All {
            format!("scene-cutaway-{cut:03.0}pct-threshold-{threshold:02.0}-life-size-mm.stl")
        } else { model.export_filename(threshold) };
        self.busy = true;
        self.export_status = Some("Calculating STL in a temporary worker…".into());
        cx.spawn(async move |this, cx| {
            let result = crate::web_worker::export_stl(model, threshold, cut, &filename).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.export_status = Some(match result { Ok(status) => status, Err(e) => format!("Export failed: {e:#}") });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    #[cfg(not(target_family = "wasm"))]
    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let export_model = self.model.export_model();
        if self.model != export_model {
            self.export_after_load = true;
            self.export_status =
                Some("Preparing detailed intensity surface for download...".into());
            self.load(export_model, cx);
            return;
        }
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        if self.model == Model::All {
            self.busy = true;
            let threshold = self.threshold_percent;
            let cut = self.cameras[self.active_view].cutaway_percent;
            let filename =
                format!("scene-cutaway-{cut:03.0}pct-threshold-{threshold:02.0}-life-size-mm.stl");
            self.export_status =
                Some("Preparing capped scene STL at the current cutaway...".into());
            let task = cx.background_spawn(async move {
                brain_viewer_core::reconstruction::reconstruct_scene(&mesh, threshold, cut)
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(mesh) => this.save_mesh(Arc::new(mesh), filename, cx),
                        Err(error) => {
                            this.export_status = Some(format!("Scene export failed: {error:#}"))
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        let filename = self.model.export_filename(self.threshold_percent);
        self.save_mesh(mesh, filename, cx);
    }
    #[cfg(not(target_family = "wasm"))]
    fn save_mesh(&mut self, mesh: Arc<Mesh>, filename: String, cx: &mut Context<Self>) {
        #[cfg(not(any(target_family = "wasm", target_os = "android")))]
        {
            let selected = cx.prompt_for_new_path(std::path::Path::new("."), Some(&filename));
            cx.spawn(async move |this, cx| {
                let result = async {
                    if let Some(path) = selected.await?? {
                        std::fs::write(&path, mesh.stl_bytes())?;
                        Ok(Some(format!("Saved STL: {}", path.display())))
                    } else {
                        Ok::<_, anyhow::Error>(None)
                    }
                }
                .await;
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(status) => this.export_status = status,
                        Err(e) => this.export_status = Some(format!("Export failed: {e:#}")),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        #[cfg(target_os = "android")]
        {
            self.export_status = Some(match crate::EXPORT_DIR.get() {
                Some(dir) => {
                    let path = dir.join(&filename);
                    match std::fs::write(&path, mesh.stl_bytes()) {
                        Ok(()) => {
                            self.last_export = Some(path.to_string_lossy().into_owned());
                            format!("Saved STL: {}", path.display())
                        }
                        Err(e) => format!("Export failed: {e}"),
                    }
                }
                None => "App export directory is unavailable".into(),
            });
            cx.notify();
        }
    }
    fn scene_panel(&self, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("view-{i}")))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(self.vertical_views, |view| {
                view.flex_none().h(px(self.panel_extent)).w_full()
            })
            .border_1()
            .border_color(rgb(if self.active_view == i {
                0x3b8daf
            } else {
                0x202c40
            }))
            .when(self.controls_visible, |view| {
                view.child(
                    self.button(
                        if i == 0 {
                            "view-select-0"
                        } else if i == 1 {
                            "view-select-1"
                        } else {
                            "view-select-2"
                        },
                        format!(
                            "View {} · {}",
                            i + 1,
                            if self.animate[i] {
                                "Animating"
                            } else {
                                "Manual"
                            }
                        ),
                        self.active_view == i,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_view = i;
                        cx.notify();
                    })),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                crate::touch::bounds(i, bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.active_view = i;
                            this.animate[i] = false;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                            this.last_pointer = Some(e.position);
                            this.pan_drag = e.modifiers.shift;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.active_view = i;
                            this.animate[i] = false;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                            this.last_pointer = Some(e.position);
                            this.pan_drag = true;
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, _| {
                            this.last_pointer = None;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, _| {
                            this.last_pointer = None;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        if e.dragging() {
                            if let Some(last) = this.last_pointer {
                                this.active_view = i;
                                let dx = f32::from(e.position.x - last.x);
                                let dy = f32::from(e.position.y - last.y);
                                if this.pan_drag {
                                    let k = 2. * this.cameras[i].zoom / crate::touch::height(i);
                                    this.cameras[i].pan[0] += dx * k;
                                    this.cameras[i].pan[1] -= dy * k;
                                } else {
                                    this.cameras[i].yaw -= dx * 0.008;
                                    this.cameras[i].pitch =
                                        (this.cameras[i].pitch + dy * 0.008).clamp(-1.56, 1.56);
                                }
                                this.manual_change(cx);
                            }
                            this.last_pointer = Some(e.position);
                        } else {
                            this.last_pointer = None;
                        }
                    }))
                    .on_pinch(cx.listener(move |this, e: &PinchEvent, _, cx| {
                        this.active_view = i;
                        this.cameras[i].zoom =
                            (this.cameras[i].zoom / (1. + e.delta).max(0.1)).clamp(0.25, 3.);
                        this.manual_change(cx);
                    }))
                    .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                        this.active_view = i;
                        let d = e.delta.pixel_delta(px(16.));
                        if e.modifiers.shift {
                            let k = 2. * this.cameras[i].zoom / crate::touch::height(i);
                            this.cameras[i].pan[0] += f32::from(d.x) * k;
                            this.cameras[i].pan[1] -= f32::from(d.y) * k;
                        } else {
                            // Browsers report mouse wheels as pixel deltas too. Precision
                            // does not identify a pan gesture; wheel always zooms unless Shift is held.
                            let anchor = crate::touch::zoom_anchor(
                                i, [e.position.x.into(), e.position.y.into()],
                            );
                            let old = this.cameras[i].zoom;
                            let new = (old * (-f32::from(d.y) * 0.002).exp()).clamp(0.25, 3.);
                            this.cameras[i].pan[0] += anchor[0] * (new - old);
                            this.cameras[i].pan[1] += anchor[1] * (new - old);
                            this.cameras[i].zoom = new;
                        }
                        this.manual_change(cx);
                    }))
                    .when_some(self.images[i].clone(), |view, image| {
                        view.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when(self.images[i].is_none(), |view| {
                        view.child("Calculating scene from embedded DICOMs…")
                    }),
            )
    }
    fn export_webp(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.mesh.is_none() {
            return;
        }
        self.busy = true;
        let i = self.active_view;
        let (width, height) = match self.webp_size {
            0 => (1080, 1350),
            1 => (1080, 1080),
            2 => (640, 480),
            _ => (320, 240),
        };
        let base = self.cameras[i];
        let elapsed = self.animation_started.map(|t| t.elapsed());
        let mut renderer = self.renderer.take();
        self.export_status = Some("Rendering animated WebP: 0/120 frames...".into());
        cx.spawn(async move |this, cx| {
            let result = async {
                // A live frame may still own the renderer. Wait for it instead of
                // allocating a second GPU device and another full copy of the mesh.
                while renderer.is_none() {
                    let pending = this.update(cx, |this, _| {
                        (this.renderer.take(), this.rendering)
                    })?;
                    renderer = pending.0;
                    anyhow::ensure!(renderer.is_some() || pending.1, "Scene renderer is unavailable");
                    if renderer.is_none() {
                        cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                    }
                }
                let renderer = renderer.as_mut().unwrap();
                let mut encoder = crate::animation::AnimatedWebp::new(width, height)?;
                let mut first_png = Vec::new();
                let mut rgba = Vec::new();
                for frame in 0..crate::animation::WEBP_FRAMES {
                    let camera = crate::animation::tour(
                        base,
                        frame as f32 / crate::animation::WEBP_FRAMES as f32,
                        i,
                    );
                    renderer.render_into(camera, width, height, &mut rgba).await?;
                    if frame == 0 && cfg!(target_family = "wasm") {
                        use image::ImageEncoder;
                        image::codecs::png::PngEncoder::new(&mut first_png).write_image(
                            &rgba,
                            width,
                            height,
                            image::ExtendedColorType::Rgba8,
                        )?;
                    }
                    (encoder, rgba) = cx
                        .background_executor()
                        .spawn(async move {
                            encoder.push(&rgba, 100)?;
                            Ok::<_, anyhow::Error>((encoder, rgba))
                        })
                        .await?;
                    let _ = this.update(cx, |this, cx| {
                        this.export_status = Some(format!(
                            "Rendering animated WebP: {}/120 frames...",
                            frame + 1
                        ));
                        cx.notify();
                    });
                }
                Ok::<_, anyhow::Error>((encoder.finish()?, first_png))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                if renderer.is_some() {
                    this.renderer = renderer;
                }
                this.busy = false;
                this.dirty = true;
                for j in 0..3 {
                    this.animation_started[j] = web_time::Instant::now() - elapsed[j];
                }
                match result {
                    Ok((bytes, png)) => {
                        #[cfg(target_family = "wasm")]
                        {
                            this.clipboard_export = Some((Arc::new(bytes.clone()), Arc::new(png)));
                        }
                        #[cfg(not(target_family = "wasm"))]
                        let _ = png;
                        this.save_data(
                            bytes,
                            format!("visible-dave-view-{}-12s-{width}x{height}.webp", i + 1),
                            cx,
                        );
                    }
                    Err(error) => {
                        this.export_status = Some(format!("WebP export failed: {error:#}"))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    #[cfg(target_family = "wasm")]
    fn copy_export(&mut self, animation: bool, cx: &mut Context<Self>) {
        let Some((webp, png)) = self.clipboard_export.as_ref() else {
            self.export_status =
                Some("Export animated WebP first, then copy the completed export.".into());
            cx.notify();
            return;
        };
        let promise = crate::export::copy_viewer_export(
            &js_sys::Uint8Array::from(webp.as_slice()),
            &js_sys::Uint8Array::from(png.as_slice()),
            animation,
        );
        cx.spawn(async move |this, cx| {
            let result = wasm_bindgen_futures::JsFuture::from(promise).await;
            let _ = this.update(cx, |this, cx| {
                this.export_status = Some(match result {
                    Ok(value) => value.as_string().unwrap_or_else(|| "Copied export".into()),
                    Err(error) => {
                        format!("Clipboard unavailable: {error:?}. Download is still available.")
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }
    fn save_data(&mut self, bytes: Vec<u8>, filename: String, cx: &mut Context<Self>) {
        #[cfg(not(any(target_family = "wasm", target_os = "android")))]
        {
            let selected = cx.prompt_for_new_path(std::path::Path::new("."), Some(&filename));
            cx.spawn(async move |this, cx| {
                let result = async {
                    if let Some(path) = selected.await?? {
                        std::fs::write(&path, bytes)?;
                        Ok(Some(format!("Saved WebP: {}", path.display())))
                    } else {
                        Ok::<_, anyhow::Error>(None)
                    }
                }
                .await;
                let _ = this.update(cx, |this, cx| {
                    this.export_status = match result {
                        Ok(s) => s,
                        Err(e) => Some(format!("Save failed: {e:#}")),
                    };
                    cx.notify();
                });
            })
            .detach();
        }
        #[cfg(target_family = "wasm")]
        {
            self.export_status = Some(match crate::export::download(&bytes, &filename) {
                Ok(()) => format!("Downloading {filename}"),
                Err(e) => format!("Save failed: {e:#}"),
            });
            cx.notify();
        }
        #[cfg(target_os = "android")]
        {
            self.export_status = Some(match crate::EXPORT_DIR.get() {
                Some(dir) => {
                    let path = dir.join(filename);
                    match std::fs::write(&path, bytes) {
                        Ok(()) => {
                            self.last_export = Some(path.to_string_lossy().into_owned());
                            format!("Saved WebP: {}", path.display())
                        }
                        Err(e) => format!("Save failed: {e}"),
                    }
                }
                None => "App export directory is unavailable".into(),
            });
            cx.notify();
        }
    }
    fn render_budget(&self) -> crate::render_mode::Budget {
        self.render_mode.budget(self.phone_preview, self.view_count)
    }
    fn render_controls(&self, cx: &mut Context<Self>) -> Div {
        let budget = self.render_budget();
        div().flex().flex_col().gap_1()
            .child(self.button("render-mode-toggle", format!("Rendering: {}…", self.render_mode.label()), self.render_menu)
                .on_click(cx.listener(|this, _, _, cx| { this.render_menu = !this.render_menu; cx.notify(); })))
            .when(self.render_menu, |menu| menu.child(
                div().flex().flex_col().gap_1().p_1().rounded_md().bg(rgb(0x182333))
                    .children(crate::render_mode::RenderMode::ALL.into_iter().enumerate().map(|(i, mode)| {
                        self.button(("render-mode-choice", i), mode.label(), mode == self.render_mode)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.render_mode = mode;
                                mode.save();
                                this.render_menu = false;
                                this.dirty = true;
                                cx.notify();
                            }))
                    }))
                    .child(div().text_xs().child("Preview pixels/FPS only. STL resolution is unchanged."))
            ))
            .child(div().text_xs().child(format!("{}px · up to {} FPS{}", budget.max_edge as u32, 1000 / budget.frame_ms,
                if self.render_mode == crate::render_mode::RenderMode::Automatic && self.phone_preview { " · phone-safe auto" } else { "" })))
    }
    fn top_bar(&self, cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(div().text_sm().child("Visible Dave"))
            .child(
                self.button("github", "GitHub", false)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.open_url("https://github.com/davehorner/1-visible-dave")
                    })),
            )
            .child(
                self.button(
                    "toggle-controls",
                    if self.controls_visible {
                        "Hide controls"
                    } else {
                        "Show controls"
                    },
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.controls_visible = !this.controls_visible;
                    this.render_menu = false;
                    cx.notify();
                })),
            );
        let bar = bar.child(self.music_badge()).when(self.controls_visible, |bar| bar.child(self.render_controls(cx)).child(self.music_controls(cx)));
        bar
    }
    fn music_badge(&self) -> Div {
        let session = self.music.network_status();
        let sounding = self.music.playing && !self.music.muted && self.music.volume > 0 && (!session.active || session.audible);
        let color = if sounding { 0x59dc9b } else { 0xa9bbcf };
        let state = if self.music.muted || self.music.volume == 0 { "Muted" } else if session.catching_up { "Scheduled start / catching up…" } else if !self.music.playing && session.active { "Not playing · clock readiness is separate" } else if !self.music.playing { "Stopped" } else if sounding { "Playing" } else { "Waiting for turn" };
        let identity = if session.active { format!("Group {} · Bar {} · {}", (b'A'+session.playback_group.unwrap_or(session.my_group)) as char, session.bar+1, session.turn) } else { "Local playback".into() };
        div().flex().flex_wrap().items_center().gap_1().text_xs()
                .child(div().w(px(9.)).h(px(9.)).rounded_full().bg(rgb(color)))
                .child(format!("This device: {state} · {identity} · {} · Pitch {:+} semitones", if session.active { session.part.as_str() } else { "Full score" }, self.music.transpose()))
    }
    fn music_controls(&self, cx: &mut Context<Self>) -> Div {
        let songs = e_midi::portable::embedded_songs();
        let joined = self.music.network_status().active;
        div().w_full().flex().flex_col().gap_1().text_xs()
            .child(div().flex().flex_wrap().gap_1().items_center()
                .child(self.button("music-song", format!("Song: {}...", songs[self.music.selected].title), self.music_menu)
                    .on_click(cx.listener(|this, _, _, cx| { this.music_menu = !this.music_menu; cx.notify(); })))
                .child(self.button("music-play", if joined { if self.music.playing { "Pause together" } else { "Restart together" } } else if self.music.playing { "Pause" } else { "Play" }, self.music.playing)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.toggle(); cx.notify(); })))
                .child(self.button("music-mute", if self.music.muted { "Unmute" } else { "Mute" }, self.music.muted)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.mute(); cx.notify(); })))
                .child(self.button("music-quieter", "Vol −", false)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.change_volume(-10); cx.notify(); })))
                .child(format!("{}%", self.music.volume))
                .child(self.button("music-louder", "Vol +", false)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.change_volume(10); cx.notify(); })))
                .child(self.button("music-pitch", format!("This device pitch: {}", match self.music.transpose() {12 => "+1 octave", -12 => "−1 octave", _ => "Original"}), false)
                    .on_click(cx.listener(|this,_,_,cx|{this.music.cycle_transpose();cx.notify();})))
                .child(self.music.status.clone()))
            .when(self.music_menu, |view| view.child(div().id("music-song-list").max_h(px(150.)).overflow_y_scroll().flex().flex_col().gap_1()
                .children(songs.iter().enumerate().map(|(i, song)| {
                    self.button(("music-choice", i), song.title, self.music.selected == i)
                        .on_click(cx.listener(move |this, _, _, cx| { this.music.select(i); this.music_menu = false; cx.notify(); }))
                }))))
            .child(self.network_controls(cx))
    }
    #[cfg(target_family="wasm")]
    fn network_controls(&self,cx:&mut Context<Self>)->Div {
        let s=self.music.network_status();
        let (bars,parts)=self.music.group_settings();
        div().flex().flex_wrap().gap_1().items_center()
            .child(self.button("music-browser-join","Join groups",s.ready).on_click(cx.listener(|this,_,_,cx|{this.music.join_groups();cx.notify();})))
            .child(self.button("music-browser-connection","Connection…",false).on_click(cx.listener(|this,_,_,cx|{this.music.change_connection();cx.notify();})))
            .child(self.button("music-browser-group",format!("Next group: {}",(b'A'+s.my_group) as char),false).on_click(cx.listener(|this,_,_,cx|{let g=this.music.network_status().my_group;this.music.set_group((g+1)%2);cx.notify();})))
            .when(s.active,|v|v.child(self.button("music-browser-leave","Leave groups",false).on_click(cx.listener(|this,_,_,cx|{this.music.leave_network();cx.notify();}))))
            .when(s.ready, |v| v
                .child(self.button("music-browser-together","Play together",false).on_click(cx.listener(|this,_,_,cx|{this.music.play_together();cx.notify();})))
                .child(self.button("music-browser-trade","Trade bars",false).on_click(cx.listener(|this,_,_,cx|{this.music.trade_bars();cx.notify();})))
                .child(self.button("music-browser-perform","Perform groups",false).on_click(cx.listener(|this,_,_,cx|{this.music.play_groups();cx.notify();})))
                .child(self.button("music-browser-bars",format!("{bars} bars/cue"),false).on_click(cx.listener(|this,_,_,cx|{this.music.cycle_group_bars();cx.notify();})))
                .child(self.button("music-browser-part-a",format!("A: {}",parts[0]),false).on_click(cx.listener(|this,_,_,cx|{this.music.cycle_group_part(0);cx.notify();})))
                .child(self.button("music-browser-part-b",format!("B: {}",parts[1]),false).on_click(cx.listener(|this,_,_,cx|{this.music.cycle_group_part(1);cx.notify();})))
                .child(self.button("music-browser-pause","Pause together",false).on_click(cx.listener(|this,_,_,cx|{this.music.pause_together();cx.notify();})))
                .child("Requests go to the host · Group/part changes apply on next start"))
            .child(s.request_message)
            .when_some(s.drift_ms,|v,d|v.child(format!("Estimated drift {d:+.1} ms")))
    }
    #[cfg(not(target_family = "wasm"))]
    fn network_controls(&self, cx: &mut Context<Self>) -> Div {
        let s = self.music.network_status();
        let (bars, parts) = self.music.group_settings();
        let discovery = !cfg!(target_os = "windows") || cfg!(feature = "bonjour");
        div().flex().flex_wrap().items_center().gap_1()
            .child(self.button("music-host", "Host LAN", s.active && s.host).on_click(cx.listener(|this, _, _, cx| {this.music.start_network(e_midi::network::Options::host());cx.notify();})))
            .child(self.button("music-join", if discovery { "Join LAN" } else { "Join copied address" }, s.active && !s.host).on_click(cx.listener(move |this, _, _, cx| {
                let endpoint = if discovery { None } else {
                    let address = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                    let address = address.trim();
                    if !address.starts_with("tcp/") || address.chars().any(char::is_whitespace) {
                        this.music.status = "Copy a tcp/HOST:7447 address before joining".into();
                        cx.notify();
                        return;
                    }
                    Some(address.to_owned())
                };
                this.music.start_network(e_midi::network::Options::join(endpoint));
                cx.notify();
            })))
            .when(!discovery, |v| v.child("No Bonjour needed · Copy tcp/HOST:7447 to join"))
            .when(s.active, |v| v.child(self.button("music-leave", "Leave LAN", false).on_click(cx.listener(|this, _, _, cx| {this.music.leave_network();cx.notify();}))))
            .when(!s.browser_endpoint.is_empty(), |v| v.child(self.button("music-browser-link","Copy browser join link",false).on_click(cx.listener(|this,_,_,cx|{let endpoint=this.music.network_status().browser_endpoint;let base=std::env::var("VISIBLE_DAVE_WEB_URL").unwrap_or_else(|_|"https://dave.thehorners.com/1-visible-dave/".into());let url=format!("{}#music={}",base,endpoint.replace(":","%3A").replace("/","%2F").replace("?","%3F").replace("=","%3D").replace("&","%26"));cx.write_to_clipboard(ClipboardItem::new_string(url));cx.notify();}))))
            .when(s.active, |v| v.child(self.button("music-my-group", format!("Next group: {}", (b'A'+s.my_group) as char),false).on_click(cx.listener(|this, _, _, cx| {let group=this.music.network_status().my_group;this.music.set_group((group+1)%2);cx.notify();}))))
            .when(s.active && s.host, |v| v
                .child(self.button("music-together", "Play together", false).on_click(cx.listener(|this, _, _, cx| {this.music.play_together();cx.notify();})))
                .child(self.button("music-trade-bars", "Trade bars", s.alternating).on_click(cx.listener(|this, _, _, cx| {this.music.trade_bars();cx.notify();})))
                .child(self.button("music-group-start", "Perform groups", s.group_performance).on_click(cx.listener(|this, _, _, cx| {this.music.play_groups();cx.notify();})))
                .child(self.button("music-group-bars", format!("{} bars/cue",bars), false).on_click(cx.listener(|this, _, _, cx| {this.music.cycle_group_bars();cx.notify();})))
                .child(self.button("music-group-a-part", format!("A: {}",parts[0]),false).on_click(cx.listener(|this, _, _, cx| {this.music.cycle_group_part(0);cx.notify();})))
                .child(self.button("music-group-b-part", format!("B: {}",parts[1]),false).on_click(cx.listener(|this, _, _, cx| {this.music.cycle_group_part(1);cx.notify();})))
                .child(format!("Ready: A={} B={} · A → B → All",s.group_counts[0],s.group_counts[1]))
                .child(self.button("music-pause-together", "Pause together", false).on_click(cx.listener(|this, _, _, cx| {this.music.pause_together();cx.notify();}))))
            .child(s.message)
            .child(s.discovery)
            .when(s.active && (s.alternating || s.group_performance), |v| v.child(format!("Bar {} · {}", s.bar + 1, s.turn)))
            .when_some(s.drift_ms, |v, drift| v.child(format!("Estimated drift {drift:+.1} ms")))
    }
    fn compact_header(&self, cx: &mut Context<Self>) -> Div {
        let details = self
            .mesh
            .as_ref()
            .map(|m| {
                format!(
                    "{} triangles · {:.0} × {:.0} × {:.0} mm",
                    m.indices.len() / 3,
                    m.dimensions_mm[0],
                    m.dimensions_mm[1],
                    m.dimensions_mm[2]
                )
            })
            .unwrap_or_else(|| self.details.clone());
        div()
            .flex()
            .flex_col()
            .p_3()
            .gap_1()
            .child(self.top_bar(cx))
            .child(div().text_xs().text_color(rgb(0xa9bbcf)).child(details))
            .child(
                div().flex().flex_wrap().gap_1().children(
                    [
                        ("mobile-all", "All layers", Model::All),
                        ("mobile-skin", "Skin", Model::Skin),
                        ("mobile-skull", "Skull", Model::Skull),
                        ("mobile-brain", "Brain", Model::Tissue),
                    ]
                    .map(|(id, label, model)| {
                        self.button(id, label, self.model == model)
                            .on_click(cx.listener(move |this, _, _, cx| this.load(model, cx)))
                    }),
                ),
            )
            .when(self.model == Model::All, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(self.button("mobile-cut-less", "Cut −", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.cameras[this.active_view].cutaway_percent =
                                        (this.cameras[this.active_view].cutaway_percent - 5.)
                                            .max(0.);
                                    this.manual_change(cx);
                                }
                            }),
                        ))
                        .child(div().py_1().text_xs().child(format!(
                            "{:.0}%",
                            self.cameras[self.active_view].cutaway_percent
                        )))
                        .child(self.button("mobile-cut-more", "Cut +", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.cameras[this.active_view].cutaway_percent =
                                        (this.cameras[this.active_view].cutaway_percent + 5.)
                                            .min(100.);
                                    this.manual_change(cx);
                                }
                            }),
                        ))
                        .child(self.button("mobile-cut-reset", "Reset", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.cameras[this.active_view].cutaway_percent = Camera::default().cutaway_percent;
                                    this.manual_change(cx);
                                }
                            }),
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        self.button(
                            "mobile-export",
                            match self.model {
                                Model::All => "Scene STL (mm)",
                                Model::Skin => "Skin STL (mm)",
                                Model::Skull => "Skull STL (mm)",
                                _ => "Brain STL (mm)",
                            },
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                    )
                    .child(
                        self.button("mobile-zoom-in", "Zoom +", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].zoom =
                                    (this.cameras[this.active_view].zoom * 0.85).max(0.25);
                                this.manual_change(cx);
                            })),
                    )
                    .child(
                        self.button("mobile-zoom-out", "Zoom −", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].zoom =
                                    (this.cameras[this.active_view].zoom / 0.85).min(3.);
                                this.manual_change(cx);
                            })),
                    )
                    .child(
                        self.button(
                            "mobile-controls",
                            if self.show_controls { "Less" } else { "More" },
                            self.show_controls,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_controls = !this.show_controls;
                            cx.notify();
                        })),
                    ),
            )
            .when(self.show_controls, |view| {
                view.child(
                    div().flex().flex_wrap().gap_1().children(
                        [
                            ("mobile-side", "Side", 1.5708, 0.),
                            ("mobile-front", "Front", 0., 0.),
                            ("mobile-top", "Top", 0., 1.5707),
                            ("mobile-bottom", "Bottom", 0., -1.5707),
                        ]
                        .map(|(id, label, yaw, pitch)| {
                            self.button(id, label, false).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.cameras[this.active_view].yaw = yaw;
                                    this.cameras[this.active_view].pitch = pitch;
                                    this.manual_change(cx);
                                },
                            ))
                        }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(self.button("mobile-light", "Move light", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].light += std::f32::consts::FRAC_PI_4;
                                this.manual_change(cx);
                            }),
                        ))
                        .child(
                            self.button(
                                "mobile-facets",
                                "Facets",
                                self.cameras[self.active_view].facets,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].facets =
                                    !this.cameras[this.active_view].facets;
                                this.manual_change(cx);
                            })),
                        )
                        .child(
                            self.button(
                                "mobile-mask",
                                "Brain mask",
                                self.model == Model::BrainMask,
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.load(Model::BrainMask, cx)),
                            ),
                        ),
                )
                .when(self.model == Model::All, |view| {
                    view.child(
                        div().flex().flex_wrap().gap_1().children(
                            [
                                ("mobile-cut-none", "No cutaway", 0.),
                                ("mobile-cut-hide", "Hide outer layers", 100.),
                            ]
                            .map(|(id, label, value)| {
                                self.button(id, label, false).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if !this.busy {
                                            this.cameras[this.active_view].cutaway_percent = value;
                                            this.manual_change(cx);
                                        }
                                    },
                                ))
                            }),
                        ),
                    )
                })
                .when(self.model != Model::Skull, |view| {
                    view.child(
                        div().flex().flex_wrap().gap_1().children(
                            [
                                ("mobile-threshold-less", "Threshold −", -2.),
                                ("mobile-threshold-more", "Threshold +", 2.),
                            ]
                            .map(|(id, label, delta)| {
                                self.button(id, label, false).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if !this.busy {
                                            this.threshold_percent =
                                                (this.threshold_percent + delta).clamp(6., 80.);
                                            this.load(this.model, cx);
                                        }
                                    },
                                ))
                            }),
                        ),
                    )
                })
            })
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0xa9bbcf))
                    .child(if self.model == Model::All {
                        "Brown: skin · Gold: skull · White: brain. Skull unvalidated."
                    } else if self.model == Model::Skull {
                        "MRI skull segmentation is unvalidated."
                    } else {
                        "Life-size STL in millimeters."
                    }),
            )
    }
    fn button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .bg(rgb(if active { 0x2d637b } else { 0x202c40 }))
            .text_color(rgb(0xe5edf7))
            .hover(|s| s.bg(rgb(0x35516b)))
            .child(label.into())
    }
}
impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "android")]
        let safe = gpui_mobile::android::jni::platform()
            .and_then(|platform| platform.primary_window())
            .map(|win| { let s=win.safe_area_insets_logical(); (s.top,s.right,s.bottom,s.left) })
            .unwrap_or((0.,0.,0.,0.));
        #[cfg(not(target_os = "android"))]
        let safe = (0.,0.,0.,0.);
        #[cfg(target_family = "wasm")]
        crate::web_recovery::viewer_started();
        #[cfg(target_family = "wasm")]
        if self.last_snapshot.elapsed().as_secs_f32() >= 1. {
            crate::web_recovery::save(&(self.model, self.cameras, self.animation_enabled,
                self.active_view, self.controls_visible, self.threshold_percent, self.webp_size));
            self.last_snapshot = web_time::Instant::now();
        }
        if !self.retired_images.is_empty() {
            let retired = std::mem::take(&mut self.retired_images);
            // Upload the replacement images before removing the previous ones.
            // Otherwise the last tile frees its atlas texture, recreating that
            // large texture on every animation frame in the browser.
            window.on_next_frame(move |window, _| {
                for image in retired {
                    let _ = window.drop_image(image);
                }
            });
        }
        let width = f32::from(window.viewport_size().width) - safe.1 - safe.3;
        let height = f32::from(window.viewport_size().height) - safe.0 - safe.2;
        let vertical = height >= 650. && height > width * 1.25;
        let count = if vertical || width >= 1700. {
            3
        } else if width >= 1050. {
            2
        } else {
            1
        };
        if vertical != self.vertical_views {
            self.vertical_views = vertical;
            self.dirty = true;
        }
        if count != self.view_count {
            self.view_count = count;
            self.active_view = self.active_view.min(count - 1);
            self.dirty = true;
            crate::touch::clear_hidden(count);
        }
        let compact_now = f32::from(window.viewport_size().width) < 600.;
        let reserve_now = if self.controls_visible {
            if compact_now { 76. } else { 32. }
        } else if compact_now {
            32.
        } else {
            0.
        } + if self.controls_visible && self.export_status.is_some() {
            38.
        } else {
            0.
        } + if self.error.is_some() { 38. } else { 0. };
        let content_height = (height - self.header_bottom - reserve_now).max(120.);
        self.panel_extent = if vertical {
            (content_height - 4. * (count - 1) as f32) / count as f32
        } else {
            content_height
        };
        let panel_width = if vertical {
            width
        } else {
            (width - 4. * (count - 1) as f32) / count as f32
        };
        let panel_height =
            (self.panel_extent - if self.controls_visible { 26. } else { 0. }).max(64.);
        let max_size = self.render_budget().max_edge;
        let scale = (max_size / panel_width.max(panel_height)).min(window.scale_factor());
        let size = [
            (panel_width * scale).round().max(64.) as u32,
            (panel_height * scale).round().max(64.) as u32,
        ];
        if self.render_size != size {
            self.render_size = size;
            self.dirty = true;
        }
        self.paint(cx);
        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .child(self.top_bar(cx))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0xa9bbcf))
                    .child(self.details.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(
                        [
                            ("all", "All layers (cutaway)", Model::All),
                            ("skin", "Skin", Model::Skin),
                            ("skull", "Skull", Model::Skull),
                        ]
                        .map(|(id, label, model)| {
                            self.button(id, label, self.model == model)
                                .on_click(cx.listener(move |this, _, _, cx| this.load(model, cx)))
                        }),
                    )
                    .child(
                        self.button(
                            "tissue",
                            "Detailed intensity surface",
                            self.model == Model::Tissue,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.load(Model::Tissue, cx))),
                    )
                    .child(
                        self.button(
                            "mask",
                            "Coarse extraction mask",
                            self.model == Model::BrainMask,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.load(Model::BrainMask, cx))),
                    )
                    .child(
                        self.button(
                            "facets",
                            if self.cameras[self.active_view].facets {
                                "Facets: on"
                            } else {
                                "Facets: off"
                            },
                            self.cameras[self.active_view].facets,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cameras[this.active_view].facets =
                                !this.cameras[this.active_view].facets;
                            this.manual_change(cx);
                        })),
                    )
                    .child(
                        self.button("light", "Move light", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].light += std::f32::consts::FRAC_PI_4;
                                this.manual_change(cx);
                            })),
                    )
                    .child(
                        self.button("zoom-in", "Zoom +", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].zoom =
                                    (this.cameras[this.active_view].zoom * 0.85).max(0.25);
                                this.manual_change(cx);
                            })),
                    )
                    .child(
                        self.button("zoom-out", "Zoom −", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cameras[this.active_view].zoom =
                                    (this.cameras[this.active_view].zoom / 0.85).min(3.);
                                this.manual_change(cx);
                            })),
                    ),
            )
            .child(
                div().flex().flex_wrap().gap_1().children(
                    [
                        ("side", "Side", 1.5708, 0.),
                        ("front", "Front", 0., 0.),
                        ("top", "Top", 0., 1.5707),
                        ("bottom", "Bottom", 0., -1.5707),
                    ]
                    .map(|(id, label, yaw, pitch)| {
                        self.button(id, label, false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.cameras[this.active_view].yaw = yaw;
                                this.cameras[this.active_view].pitch = pitch;
                                this.manual_change(cx);
                            },
                        ))
                    }),
                ),
            );
        let header =
            header.when(self.model == Model::All, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(self.button("cutaway-less", "Cutaway −", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.cameras[this.active_view].cutaway_percent =
                                        (this.cameras[this.active_view].cutaway_percent - 5.)
                                            .max(0.);
                                    this.manual_change(cx);
                                }
                            }),
                        ))
                        .child(div().px_2().py_1().text_xs().child(format!(
                            "Cutaway: {:.0}%",
                            self.cameras[self.active_view].cutaway_percent
                        )))
                        .child(self.button("cutaway-more", "Cutaway +", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.cameras[this.active_view].cutaway_percent =
                                        (this.cameras[this.active_view].cutaway_percent + 5.)
                                            .min(100.);
                                    this.manual_change(cx);
                                }
                            }),
                        ))
                        .children(
                            [
                                ("cutaway-full", "No cutaway", 0.),
                                ("cutaway-reset", "Reset cutaway", Camera::default().cutaway_percent),
                                ("cutaway-brain", "Hide outer layers", 100.),
                            ]
                            .map(|(id, label, amount)| {
                                self.button(id, label, false).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if !this.busy {
                                            this.cameras[this.active_view].cutaway_percent = amount;
                                            this.manual_change(cx);
                                        }
                                    },
                                ))
                            }),
                        ),
                )
            });
        let header = header.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    self.button("threshold-minus", "Threshold −", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy && this.model != Model::Skull {
                                this.threshold_percent = (this.threshold_percent - 2.).max(6.);
                                this.load(this.model, cx);
                            }
                        })),
                )
                .child(
                    self.button("threshold-plus", "Threshold +", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy && this.model != Model::Skull {
                                this.threshold_percent = (this.threshold_percent + 2.).min(80.);
                                this.load(this.model, cx);
                            }
                        })),
                )
                .child(
                    self.button(
                        "recalculate",
                        if self.model == Model::Skull {
                            "Recalculate skull"
                        } else {
                            "Recalculate"
                        },
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.load(this.model, cx))),
                )
                .child(
                    self.button(
                        "export",
                        match self.model {
                            Model::All => "Download scene STL (mm)",
                            Model::Skin => "Download skin STL (mm)",
                            Model::Skull => "Download skull STL (mm)",
                            _ => "Download detailed brain STL (mm)",
                        },
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                ),
        );
        let header = header.when(self.model == Model::All, |view| {
            view.child(
                self.button("export-brain", "Download detailed brain STL (mm)", false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.busy {
                            this.export_after_load = true;
                            this.load(Model::Tissue, cx);
                        }
                    })),
            )
        });
        let header = header.child(div().text_xs().text_color(rgb(0xa9bbcf)).child(
            match self.model {
                Model::Skull => "MRI SKULL SEGMENTATION (UNVALIDATED): intensity and morphology, calculated on this machine. Skull base, sinuses and thin bone remain uncertain. Full native-resolution surface, no decimation.",
                Model::All => "Brown = skin, gold = skull, white = brain. Scene STL follows the cutaway with closed cut surfaces (millimeters, geometry only). MRI skull segmentation is unvalidated.",
                Model::Skin => "Outer head surface estimated from MRI intensities. Full surface export in millimeters at life size.",
                Model::BrainMask => "Coarse mask preview: voxel-shaped extraction boundary. Download switches to the detailed intensity surface.",
                Model::Tissue => "Recommended brain STL: intensity-derived folds at native MRI resolution (1 x 1 x 1.5 mm). Life size, without decimation.",
            }));
        let compact = f32::from(window.viewport_size().width) < 600.;
        let header = if compact {
            self.compact_header(cx)
        } else {
            header
        };
        let header = header.child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    self.button(
                        "animate",
                        if self.animation_enabled[self.active_view] {
                            "Animate: on"
                        } else {
                            "Animate: off"
                        },
                        self.animation_enabled[self.active_view],
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_animation(cx))),
                )
                .child(
                    self.button("export-webp", "Export animated WebP", false)
                        .on_click(cx.listener(|this, _, _, cx| this.export_webp(cx))),
                )
                .child(
                    self.button(
                        "webp-size",
                        match self.webp_size {
                            0 => "WebP: 1080×1350",
                            1 => "WebP: 1080×1080",
                            2 => "WebP: 640×480",
                            _ => "WebP: 320×240",
                        },
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.webp_size = (this.webp_size + 1) % 4;
                        cx.notify();
                    })),
                )
                .child(
                    self.button("reset-camera", "Reset view", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let i = this.active_view;
                            let cut = this.cameras[i].cutaway_percent;
                            this.cameras[i] = Camera {
                                cutaway_percent: cut,
                                zoom: if matches!(
                                    this.model,
                                    Model::All | Model::Skin | Model::Skull
                                ) {
                                    1.55
                                } else {
                                    1.05
                                },
                                ..Camera::default()
                            };
                            this.manual_change(cx);
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .py_1()
                        .child(format!("View {} selected", self.active_view + 1)),
                ),
        );
        #[cfg(target_family = "wasm")]
        let header = header.child(
            div()
                .flex()
                .gap_1()
                .child(
                    self.button("copy-webp", "Copy WebP", false)
                        .on_click(cx.listener(|this, _, _, cx| this.copy_export(true, cx))),
                )
                .when(self.clipboard_export.is_some(), |view| {
                    view.child(
                        self.button("copy-png", "Copy still PNG", false)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_export(false, cx))),
                    )
                }),
        );
        #[cfg(target_os = "android")]
        let header = header.when_some(self.last_export.clone(), |view, path| {
            view.child(
                div().flex().gap_1().children(
                    [
                        (false, "open-export", "Open export"),
                        (true, "share-export", "Share export"),
                    ]
                    .map(|(share, id, label)| {
                        let path = path.clone();
                        self.button(id, label, false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Err(error) = crate::export::open_android(&path, share) {
                                    this.export_status = Some(error);
                                    cx.notify();
                                }
                            },
                        ))
                    }),
                ),
            )
        });
        let header = if self.controls_visible {
            header
        } else {
            div().p_2().child(self.top_bar(cx))
        };
        let weak = cx.entity().downgrade();
        let header = header.flex_shrink_0().relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, _, cx| {
                    let bottom = f32::from(bounds.origin.y + bounds.size.height);
                    let _ = weak.update(cx, |this, cx| {
                        if (this.header_bottom - bottom).abs() > 0.5 {
                            this.header_bottom = bottom;
                            cx.notify();
                        }
                    });
                },
            )
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(1.)),
        );
        let reserve = if self.controls_visible {
            if compact { 76. } else { 32. }
        } else if compact {
            32.
        } else {
            0.
        } + if self.controls_visible && self.export_status.is_some() {
            38.
        } else {
            0.
        } + if self.error.is_some() { 38. } else { 0. };
        let view_height =
            (f32::from(window.viewport_size().height) - self.header_bottom - reserve - safe.2).max(120.);
        let viewport = div()
            .flex()
            .when(self.vertical_views, |view| view.flex_col())
            .gap_1()
            .h(px(view_height))
            .flex_shrink_0()
            .min_h_0()
            .w_full()
            .children((0..self.view_count).map(|i| self.scene_panel(i, cx)));
        div().flex().flex_col().size_full().font_family("Inter").bg(rgb(0x101827)).text_color(rgb(0xe5edf7))
            .pt(px(safe.0)).pr(px(safe.1)).pb(px(safe.2)).pl(px(safe.3))
            .child(header).child(viewport)
            .when_some(self.error.clone(),|view,error|view.child(div().p_3().text_color(rgb(0xffb6ab)).child(error)))
            .when_some(self.export_status.clone().filter(|_|self.controls_visible),|view,status|view.child(div().p_3().text_xs().child(status)))
            .when(self.controls_visible,|view|view.child(div().p_3().text_xs().text_color(rgb(0xa9bbcf)).child(if compact {"One finger: orbit · Two fingers: pinch / pan"} else {"Drag to orbit · Shift/right-drag or two fingers to pan · Pinch / wheel to zoom · Gestures pause the selected tour"})))
    }
}
