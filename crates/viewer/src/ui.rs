use brain_viewer_core::{Camera, Mesh, Model, Renderer};
use gpui::{img, prelude::*, *};
use std::sync::Arc;

pub struct Viewer {
    model: Model,
    camera: Camera,
    renderer: Option<Renderer>,
    image: Option<Arc<RenderImage>>,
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
}
impl Viewer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut viewer = Self {
            model: Model::Tissue,
            camera: Camera::default(),
            renderer: None,
            image: None,
            retired_images: Vec::new(),
            busy: false,
            dirty: true,
            error: None,
            details: "Loading the MRI tissue export…".into(),
            last_pointer: None,
            mesh: None,
            threshold_percent: 28.,
            export_status: None,
            export_after_load: false,
        };
        viewer.load(Model::Tissue, cx);
        viewer
    }
    fn load(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.model = model;
        self.error = None;
        self.renderer = None;
        if let Some(image) = self.image.take() {
            self.retired_images.push(image);
        }
        self.mesh = None;
        self.details = format!(
            "Calculating {} locally from 124 DICOM slices…",
            model.title()
        );
        let threshold = self.threshold_percent;
        let reconstruction = cx.background_spawn(async move { model.reconstruct(threshold) });
        cx.spawn(async move |this, cx| {
            let result = async {
                let mesh = Arc::new(reconstruction.await?);
                let info = format!(
                    "{} triangles · {:0.1} × {:0.1} × {:0.1} mm · Calculated locally · Threshold {}%",
                    mesh.indices.len() / 3,
                    mesh.dimensions_mm[0],
                    mesh.dimensions_mm[1],
                    mesh.dimensions_mm[2],threshold
                );
                let renderer = Renderer::new(&mesh).await?;
                Ok::<_, anyhow::Error>((renderer, info,mesh))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((renderer, info,mesh)) => {
                        this.mesh=Some(mesh);
                        this.details = info;
                        this.renderer = Some(renderer);
                        this.dirty = true;
                        if this.export_after_load {
                            this.export_after_load = false;
                            this.export(cx);
                        }
                    }
                    Err(error) => { this.export_after_load = false; this.error = Some(format!("{error:#}")); }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn paint(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.dirty {
            return;
        }
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        self.busy = true;
        self.dirty = false;
        let camera = self.camera;
        cx.spawn(async move |this, cx| {
            let result = renderer.render(camera, 1000, 720).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.renderer = Some(renderer);
                match result {
                    Ok(mut rgba) => {
                        for pixel in rgba.chunks_exact_mut(4) {
                            pixel.swap(0, 2);
                        }
                        let buffer =
                            image::RgbaImage::from_raw(1000, 720, rgba).expect("RGBA size");
                        if let Some(image) = this.image.take() {
                            this.retired_images.push(image);
                        }
                        this.image = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                            image::Frame::new(buffer)
                        ])));
                    }
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn change(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }
    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.model != Model::Tissue {
            self.export_after_load = true;
            self.export_status =
                Some("Preparing detailed intensity surface for download...".into());
            self.load(Model::Tissue, cx);
            return;
        }
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        let filename = format!(
            "brain-intensity-derived-threshold-{:02.0}-life-size-mm.stl",
            self.threshold_percent
        );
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
        #[cfg(target_family = "wasm")]
        {
            self.export_status = Some(
                match crate::export::download(&mesh.stl_bytes(), &filename) {
                    Ok(()) => format!(
                        "Downloading {filename} (full-resolution intensity surface, millimeters)"
                    ),
                    Err(e) => format!("Export failed: {e:#}"),
                },
            );
            cx.notify();
        }
        #[cfg(target_os = "android")]
        {
            self.export_status = Some(match crate::EXPORT_DIR.get() {
                Some(dir) => {
                    let path = dir.join(&filename);
                    match std::fs::write(&path, mesh.stl_bytes()) {
                        Ok(()) => format!("Saved STL: {}", path.display()),
                        Err(e) => format!("Export failed: {e}"),
                    }
                }
                None => "App export directory is unavailable".into(),
            });
            cx.notify();
        }
    }
    fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .px_3()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .bg(rgb(if active { 0x2d637b } else { 0x202c40 }))
            .text_color(rgb(0xe5edf7))
            .hover(|s| s.bg(rgb(0x35516b)))
            .child(label.into())
    }
}
impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired_images.drain(..) {
            let _ = window.drop_image(image);
        }
        self.paint(cx);
        let header = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(div().text_xl().child("Visible Dave / Brain viewer"))
                    .child(self.button("github", "GitHub repository", false).on_click(
                        cx.listener(|_, _, _, cx| {
                            cx.open_url("https://github.com/davehorner/1-visible-dave")
                        }),
                    )),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0xa9bbcf))
                    .child(self.details.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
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
                            if self.camera.facets {
                                "Facets: on"
                            } else {
                                "Facets: off"
                            },
                            self.camera.facets,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.camera.facets = !this.camera.facets;
                            this.change(cx);
                        })),
                    )
                    .child(
                        self.button("light", "Move light", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.camera.light += std::f32::consts::FRAC_PI_4;
                                this.change(cx);
                            })),
                    )
                    .child(
                        self.button("zoom-in", "Zoom +", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.camera.zoom = (this.camera.zoom * 0.85).max(0.25);
                                this.change(cx);
                            })),
                    )
                    .child(
                        self.button("zoom-out", "Zoom −", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.camera.zoom = (this.camera.zoom / 0.85).min(3.);
                                this.change(cx);
                            })),
                    ),
            )
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        ("side", "Side", 1.5708, 0.),
                        ("front", "Front", 0., 0.),
                        ("top", "Top", 0., 1.5707),
                        ("bottom", "Bottom", 0., -1.5707),
                    ]
                    .map(|(id, label, yaw, pitch)| {
                        self.button(id, label, false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.camera.yaw = yaw;
                                this.camera.pitch = pitch;
                                this.change(cx);
                            },
                        ))
                    }),
                ),
            );
        let header = header.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    self.button("threshold-minus", "Threshold −", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy {
                                this.threshold_percent = (this.threshold_percent - 2.).max(6.);
                                this.load(this.model, cx);
                            }
                        })),
                )
                .child(
                    self.button("threshold-plus", "Threshold +", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy {
                                this.threshold_percent = (this.threshold_percent + 2.).min(80.);
                                this.load(this.model, cx);
                            }
                        })),
                )
                .child(
                    self.button("recalculate", "Recalculate", false)
                        .on_click(cx.listener(|this, _, _, cx| this.load(this.model, cx))),
                )
                .child(
                    self.button("export", "Download detailed STL (mm)", true)
                        .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                ),
        );
        let header = header.child(div().text_sm().text_color(rgb(0xa9bbcf)).child(
            if self.model == Model::BrainMask {
                "Coarse mask preview: voxel-shaped extraction boundary. Download switches to the detailed intensity surface."
            } else {
                "Recommended STL: intensity-derived folds at native MRI resolution (1 x 1 x 1.5 mm). Exports all displayed triangles at life size, without decimation."
            }));
        let viewport = div()
            .id("viewport")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .flex()
            .justify_center()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.last_pointer = Some(event.position);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.last_pointer = None),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.dragging() {
                    if let Some(last) = this.last_pointer {
                        this.camera.yaw -= f32::from(event.position.x - last.x) * 0.008;
                        this.camera.pitch = (this.camera.pitch
                            + f32::from(event.position.y - last.y) * 0.008)
                            .clamp(-1.56, 1.56);
                        this.change(cx);
                    }
                    this.last_pointer = Some(event.position);
                } else {
                    this.last_pointer = None;
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = f32::from(event.delta.pixel_delta(px(16.)).y);
                this.camera.zoom = (this.camera.zoom * (-delta * 0.002).exp()).clamp(0.25, 3.);
                this.change(cx);
            }))
            .when_some(self.image.clone(), |view, image| {
                view.child(img(image).size_full().object_fit(ObjectFit::Contain))
            })
            .when(self.image.is_none(), |view| {
                view.child(if self.error.is_some() {
                    "Reconstruction or GPU initialization failed"
                } else {
                    "Calculating surface from embedded DICOMs…"
                })
            });
        div().flex().flex_col().size_full().font_family("Inter").bg(rgb(0x101827)).text_color(rgb(0xe5edf7))
            .child(header).child(viewport)
            .when_some(self.error.clone(),|view,error|view.child(div().p_3().text_color(rgb(0xffb6ab)).child(error)))
            .when_some(self.export_status.clone(),|view,status|view.child(div().p_3().text_sm().child(status)))
            .child(div().p_3().text_sm().text_color(rgb(0xa9bbcf)).child("Drag / touch to orbit · Scroll or use zoom buttons · Life-size dimensions in mm · Anatomical left/right unverified"))
    }
}
