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
    show_controls: bool,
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
        let initial_model = Model::All;
        let mut viewer = Self {
            model: initial_model,
            camera: Camera {
                zoom: if matches!(initial_model, Model::All | Model::Skin | Model::Skull) {
                    1.55
                } else {
                    1.05
                },
                ..Camera::default()
            },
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
            show_controls: false,
        };
        viewer.load(initial_model, cx);
        viewer
    }
    fn load(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        if self.model != model {
            self.camera.zoom = if matches!(model, Model::All | Model::Skin | Model::Skull) {
                1.55
            } else {
                1.05
            };
        }
        self.model = model;
        self.error = None;
        self.renderer = None;
        if let Some(image) = self.image.take() {
            self.retired_images.push(image);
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
        let reconstruction = cx.background_spawn(async move { model.reconstruct(threshold) });
        cx.spawn(async move |this, cx| {
            let result = async {
                let mesh = Arc::new(reconstruction.await?);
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
                let renderer = Renderer::new(&mesh).await?;
                Ok::<_, anyhow::Error>((renderer, info, mesh))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((renderer, info, mesh)) => {
                        this.mesh = Some(mesh);
                        this.details = info;
                        this.renderer = Some(renderer);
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
            let cut = self.camera.cutaway_percent;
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
        #[cfg(target_family = "wasm")]
        {
            self.export_status = Some(
                match crate::export::download(&mesh.stl_bytes(), &filename) {
                    Ok(()) => format!("Downloading {filename} (millimeters, life size)"),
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
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_xl().child("Visible Dave"))
                    .child(
                        self.button("mobile-github", "GitHub", false)
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.open_url("https://github.com/davehorner/1-visible-dave")
                            })),
                    ),
            )
            .child(div().text_xs().text_color(rgb(0xa9bbcf)).child(details))
            .child(
                div().flex().flex_wrap().gap_2().children(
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
                        .gap_2()
                        .child(self.button("mobile-cut-less", "Cut −", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.camera.cutaway_percent =
                                        (this.camera.cutaway_percent - 5.).max(0.);
                                    this.change(cx);
                                }
                            }),
                        ))
                        .child(
                            div()
                                .py_2()
                                .text_sm()
                                .child(format!("{:.0}%", self.camera.cutaway_percent)),
                        )
                        .child(self.button("mobile-cut-more", "Cut +", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.camera.cutaway_percent =
                                        (this.camera.cutaway_percent + 5.).min(100.);
                                    this.change(cx);
                                }
                            }),
                        ))
                        .child(self.button("mobile-cut-reset", "Reset", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.camera.cutaway_percent = 50.;
                                    this.change(cx);
                                }
                            }),
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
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
                                this.camera.zoom = (this.camera.zoom * 0.85).max(0.25);
                                this.change(cx);
                            })),
                    )
                    .child(
                        self.button("mobile-zoom-out", "Zoom −", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.camera.zoom = (this.camera.zoom / 0.85).min(3.);
                                this.change(cx);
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
                    div().flex().flex_wrap().gap_2().children(
                        [
                            ("mobile-side", "Side", 1.5708, 0.),
                            ("mobile-front", "Front", 0., 0.),
                            ("mobile-top", "Top", 0., 1.5707),
                            ("mobile-bottom", "Bottom", 0., -1.5707),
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
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(self.button("mobile-light", "Move light", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.camera.light += std::f32::consts::FRAC_PI_4;
                                this.change(cx);
                            }),
                        ))
                        .child(
                            self.button("mobile-facets", "Facets", self.camera.facets)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.camera.facets = !this.camera.facets;
                                    this.change(cx);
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
                        div().flex().flex_wrap().gap_2().children(
                            [
                                ("mobile-cut-none", "No cutaway", 0.),
                                ("mobile-cut-hide", "Hide outer layers", 100.),
                            ]
                            .map(|(id, label, value)| {
                                self.button(id, label, false).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if !this.busy {
                                            this.camera.cutaway_percent = value;
                                            this.change(cx);
                                        }
                                    },
                                ))
                            }),
                        ),
                    )
                })
                .when(self.model != Model::Skull, |view| {
                    view.child(
                        div().flex().flex_wrap().gap_2().children(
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
        let header =
            header.when(self.model == Model::All, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(self.button("cutaway-less", "Cutaway −", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.camera.cutaway_percent =
                                        (this.camera.cutaway_percent - 5.).max(0.);
                                    this.change(cx);
                                }
                            }),
                        ))
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .text_sm()
                                .child(format!("Cutaway: {:.0}%", self.camera.cutaway_percent)),
                        )
                        .child(self.button("cutaway-more", "Cutaway +", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.busy {
                                    this.camera.cutaway_percent =
                                        (this.camera.cutaway_percent + 5.).min(100.);
                                    this.change(cx);
                                }
                            }),
                        ))
                        .children(
                            [
                                ("cutaway-full", "No cutaway", 0.),
                                ("cutaway-reset", "Reset cutaway", 50.),
                                ("cutaway-brain", "Hide outer layers", 100.),
                            ]
                            .map(|(id, label, amount)| {
                                self.button(id, label, false).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if !this.busy {
                                            this.camera.cutaway_percent = amount;
                                            this.change(cx);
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
                .gap_2()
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
        let header = header.child(div().text_sm().text_color(rgb(0xa9bbcf)).child(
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
            .when(compact,|view|view.pb_8())
            .child(header).child(viewport)
            .when_some(self.error.clone(),|view,error|view.child(div().p_3().text_color(rgb(0xffb6ab)).child(error)))
            .when_some(self.export_status.clone(),|view,status|view.child(div().p_3().text_sm().child(status)))
            .child(div().p_3().text_sm().text_color(rgb(0xa9bbcf)).child(if compact {"Drag to orbit · Left/right unverified"} else {"Drag / touch to orbit · Scroll or use zoom buttons · Life-size dimensions in mm · Anatomical left/right unverified"}))
    }
}
