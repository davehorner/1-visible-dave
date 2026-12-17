use super::*;
use brain_viewer_core::atlas::{
    ALL_NO_BROAD_TISSUE, ALL_TOUR_STRUCTURES, Atlas, TOUR_REGIONS, is_combined_tour,
    tour_selection_count,
};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
#[derive(Clone)]
pub(super) struct StructureChoice {
    id: u8,
    name: SharedString,
}
impl SelectItem for StructureChoice {
    type Value = u8;
    fn title(&self) -> SharedString {
        self.name.clone()
    }
    fn value(&self) -> &u8 {
        &self.id
    }
}
pub(super) type StructurePicker = SelectState<SearchableVec<StructureChoice>>;
pub(super) struct TourMri {
    show: bool,
    loading: bool,
    task: Option<Task<()>>,
    volume: Option<Arc<brain_viewer_core::cutaway::SliceVolume>>,
    bounds: [[f32; 3]; 2],
    axis: usize,
    show_lines: bool,
    previous_image: Option<Arc<RenderImage>>,
    transition_started: Option<web_time::Instant>,
    auto_phase: Option<(u8, u8)>,
    cut: Cutaway,
    image: Option<Arc<RenderImage>>,
    region: u8,
    error: Option<String>,
}
impl Default for TourMri {
    fn default() -> Self {
        Self {
            show: true,
            loading: false,
            task: None,
            volume: None,
            bounds: [[0.; 3]; 2],
            axis: 1,
            show_lines: false,
            previous_image: None,
            transition_started: None,
            auto_phase: None,
            cut: Cutaway {
                height: Some(0.),
                ..Default::default()
            },
            image: None,
            region: 0,
            error: None,
        }
    }
}
impl Viewer {
    fn toggle_tour_dicom(&mut self, cx: &mut Context<Self>) {
        self.tour_mri.show = !self.tour_mri.show;
        if self.tour_mri.show {
            self.tour_mri.error = None;
        }
        self.ensure_tour_dicom(cx);
        cx.notify();
    }
    fn ensure_tour_dicom(&mut self, cx: &mut Context<Self>) {
        if self.tour_mri.show
            && self.tour_mri.volume.is_none()
            && !self.tour_mri.loading
            && self.tour_mri.error.is_none()
        {
            self.tour_mri.loading = true;
            self.tour_mri.error = None;
            self.tour_mri.task = Some(cx.spawn(async move |this, cx| {
                #[cfg(target_family = "wasm")]
                let result = crate::web_worker::dicom_preview().await;
                #[cfg(not(target_family = "wasm"))]
                let result = cx
                    .background_spawn(async { brain_viewer_core::reconstruction::dicom_preview() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.tour_mri.loading = false;
                    match result {
                        Ok((volume, bounds)) => {
                            this.tour_mri.volume = Some(Arc::new(volume));
                            this.tour_mri.bounds = bounds;
                            this.tour_mri.region = 0;
                        }
                        Err(error) => this.tour_mri.error = Some(format!("DICOM: {error:#}")),
                    }
                    cx.notify();
                });
            }));
        }
    }
    fn refresh_tour_dicom(&mut self, id: u8) {
        if !self.tour_mri.show || self.busy {
            return;
        }
        if self.tour_mri.region != id {
            let Some(region) = self
                .mesh
                .as_ref()
                .and_then(|m| m.extract_model(Model::Tissue))
            else {
                return;
            };
            let p = [
                region.center_mm[0] / 100.,
                region.center_mm[2] / 100.,
                -region.center_mm[1] / 100.,
            ];
            let b = self.tour_mri.bounds;
            let q = std::array::from_fn::<_, 3, _>(|i| {
                ((p[i] - b[0][i]) / (b[1][i] - b[0][i]).max(0.001) * 2. - 1.).clamp(-0.98, 0.98)
            });
            self.tour_mri.cut = Cutaway {
                offset: [q[0], q[2]],
                height: Some(q[1]),
                ..Default::default()
            };
            self.tour_mri.region = id;
            self.tour_mri.auto_phase = None;
            self.clear_tour_slice_transition();
            if let Some(old) = self.tour_mri.image.take() {
                self.retired_images.push(old);
            }
        }
        if self.tour_mri.image.is_some() {
            return;
        }
        let Some(volume) = &self.tour_mri.volume else {
            return;
        };
        let Ok(atlas) = Atlas::embedded() else {
            return;
        };
        let mut slice = brain_viewer_core::dicom_view::reslice_selected_with_lines(
            volume,
            self.tour_mri.bounds,
            self.tour_mri.axis,
            self.tour_mri.cut,
            atlas,
            id,
            self.tour_mri.show_lines,
        );
        for pixel in slice.rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let pixels = image::RgbaImage::from_raw(slice.width, slice.height, slice.rgba).unwrap();
        self.tour_mri.image = Some(Arc::new(RenderImage::new(smallvec::smallvec![
            image::Frame::new(pixels)
        ])));
    }
    fn clear_tour_slice_transition(&mut self) {
        if let Some(old) = self.tour_mri.previous_image.take() {
            self.retired_images.push(old);
        }
        self.tour_mri.transition_started = None;
    }
    fn transition_tour_slice(&mut self) {
        self.clear_tour_slice_transition();
        self.tour_mri.previous_image = self.tour_mri.image.take();
        if self.tour_mri.previous_image.is_some() {
            self.tour_mri.transition_started = Some(web_time::Instant::now());
        }
    }
    fn tour_slice_opacity(&self) -> f32 {
        let t = self.tour_mri.transition_started.map_or(1., |start| {
            (start.elapsed().as_secs_f32() / 0.45).clamp(0., 1.)
        });
        t * t * (3. - 2. * t)
    }
    fn tour_mri_change(&mut self, axis: usize, delta: f32, cx: &mut Context<Self>) {
        if axis != self.tour_mri.axis || delta != 0. {
            self.transition_tour_slice();
        }
        if let Model::AtlasRegion(id) = self.model {
            self.tour_mri.auto_phase = Some((id, (self.tour_elapsed / 4.).min(2.) as u8));
        }
        self.tour_mri.axis = axis;
        let mut p = brain_viewer_core::dicom_view::positions(self.tour_mri.cut);
        p[axis] = (p[axis] + delta).clamp(-0.98, 0.98);
        self.tour_mri.cut.offset = [p[0], p[2]];
        self.tour_mri.cut.height = Some(p[1]);
        if let Some(old) = self.tour_mri.image.take() {
            self.retired_images.push(old);
        }
        cx.notify();
    }
    fn tour_dicom_panel(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(rgb(0x080e18))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .p_1()
                    .children([(0, "Sagittal"), (1, "Axial"), (2, "Coronal")].map(
                        |(axis, name)| {
                            self.button(
                                SharedString::from(format!("tour-axis-{axis}")),
                                name,
                                self.tour_mri.axis == axis,
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.tour_mri_change(axis, 0., cx)
                                }),
                            )
                        },
                    ))
                    .child(
                        self.button(
                            "tour-lines",
                            if self.tour_mri.show_lines {
                                "Hide lines"
                            } else {
                                "Show lines"
                            },
                            !self.tour_mri.show_lines,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tour_mri.show_lines = !this.tour_mri.show_lines;
                            this.clear_tour_slice_transition();
                            if let Some(old) = this.tour_mri.image.take() {
                                this.retired_images.push(old);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        self.button("tour-slice-prev", "− slice", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tour_mri_change(this.tour_mri.axis, -0.015, cx)
                            })),
                    )
                    .child(
                        self.button("tour-slice-next", "+ slice", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tour_mri_change(this.tour_mri.axis, 0.015, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .when_some(self.tour_mri.previous_image.clone(), |panel, image| {
                        panel.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when_some(self.tour_mri.image.clone(), |panel, image| {
                        panel.child(
                            div()
                                .absolute()
                                .size_full()
                                .bg(rgb(0x080e18))
                                .opacity(self.tour_slice_opacity())
                                .child(
                                    img(image)
                                        .absolute()
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                    })
                    .when(self.tour_mri.loading, |panel| {
                        panel.child(div().p_2().text_xs().child("Loading DICOM..."))
                    })
                    .when_some(self.tour_mri.error.clone(), |panel, error| {
                        panel.child(div().p_2().text_xs().child(error))
                    }),
            )
    }
    fn tour_structure_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Select<SearchableVec<StructureChoice>> {
        if self.tour_picker.is_none() {
            let mut regions = TOUR_REGIONS
                .iter()
                .filter_map(|&id| {
                    Atlas::embedded()
                        .ok()
                        .and_then(|a| a.region(id))
                        .map(|r| StructureChoice {
                            id,
                            name: r.name.clone().into(),
                        })
                })
                .collect::<Vec<_>>();
            regions.sort_by(|a, b| a.name.cmp(&b.name));
            regions.insert(
                0,
                StructureChoice {
                    id: ALL_NO_BROAD_TISSUE,
                    name: "All (No broad tissue)".into(),
                },
            );
            regions.insert(
                0,
                StructureChoice {
                    id: ALL_TOUR_STRUCTURES,
                    name: "All".into(),
                },
            );
            let picker = cx.new(|cx| {
                SelectState::new(SearchableVec::new(regions), None, window, cx).searchable(true)
            });
            cx.subscribe(&picker, |this, _, event, cx| {
                if let SelectEvent::Confirm(Some(id)) = event {
                    this.tour_playing = false;
                    this.animate = [false; 3];
                    this.animation_enabled = [false; 3];
                    this.tour_select(*id, cx);
                }
            })
            .detach();
            self.tour_picker = Some(picker);
        }
        let picker = self.tour_picker.as_ref().unwrap();
        if let Model::AtlasRegion(id) = self.model {
            if picker.read(cx).selected_value() != Some(&id) {
                picker.update(cx, |state, cx| state.set_selected_value(&id, window, cx));
            }
        }
        let width = f32::from(window.viewport_size().width);
        Select::new(picker)
            .id("tour-structure")
            .small()
            .w(px(if width < 650. { 150. } else { 310. }))
            .menu_width(px((width - 20.).min(500.)))
            .menu_max_h(px(
                (f32::from(window.viewport_size().height) * 0.55).min(450.)
            ))
            .accessibility_label("Atlas structure")
            .search_placeholder("Find a region by name...")
            .highlight_matches(true)
    }
    fn tour_step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Model::AtlasRegion(id) = self.model else {
            return;
        };
        if is_combined_tour(id) {
            self.tour_select(
                if delta < 0 {
                    *TOUR_REGIONS.last().unwrap()
                } else {
                    TOUR_REGIONS[0]
                },
                cx,
            );
            return;
        }
        let index = TOUR_REGIONS.iter().position(|v| *v == id).unwrap_or(0);
        let next = (index as isize + delta).rem_euclid(TOUR_REGIONS.len() as isize) as usize;
        self.tour_select(TOUR_REGIONS[next], cx);
    }
    fn tour_select(&mut self, id: u8, cx: &mut Context<Self>) {
        self.tour_elapsed = 0.;
        self.tour_clock = web_time::Instant::now();
        self.request_view(RequestedView::Model(Model::AtlasRegion(id), false), cx);
        self.cameras = [Camera {
            auto_fit: true,
            zoom: 0.25,
            ..Default::default()
        }; 3];
        self.animation_bases = self.cameras;
        self.animation_started = [web_time::Instant::now(); 3];
        self.animate = [self.tour_playing; 3];
        self.dirty = true;
    }
    pub(super) fn tick_atlas_tour(&mut self, cx: &mut Context<Self>) {
        let now = web_time::Instant::now();
        let dt = (now - self.tour_clock).as_secs_f32().min(0.1);
        self.tour_clock = now;
        if self.tour_mri.transition_started.is_some() {
            if self.tour_slice_opacity() >= 1. {
                self.clear_tour_slice_transition();
            }
            cx.notify();
        }
        if self.editor_mode || !matches!(self.model, Model::AtlasRegion(_)) {
            self.tour_elapsed = 0.;
            return;
        }
        if gpui_kit::base::GlobalState::is_in_deferred_context(cx) {
            return;
        }
        if self.tour_playing && !self.busy && self.renderer.is_some() && self.error.is_none() {
            self.tour_elapsed += dt;
            if self.tour_mri.show && self.tour_mri.image.is_some() {
                if let Model::AtlasRegion(id) = self.model {
                    let phase = (self.tour_elapsed / 4.).min(2.) as u8;
                    if self.tour_mri.auto_phase != Some((id, phase)) {
                        let axis = [1, 2, 0][phase as usize];
                        if axis != self.tour_mri.axis {
                            self.transition_tour_slice();
                            self.tour_mri.axis = axis;
                            cx.notify();
                        }
                        self.tour_mri.auto_phase = Some((id, phase));
                    }
                }
            }
            if self.tour_elapsed >= 12. {
                if matches!(self.model,Model::AtlasRegion(id) if is_combined_tour(id)) {
                    self.tour_elapsed = 0.;
                } else {
                    self.tour_step(1, cx);
                }
            }
        }
    }
    pub(super) fn atlas_tour_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.ensure_tour_dicom(cx);
        crate::touch::set_scene_input_enabled(true);
        let width = f32::from(window.viewport_size().width).max(64.);
        let height = f32::from(window.viewport_size().height);
        self.view_count = 1;
        self.vertical_views = false;
        self.controls_visible = false;
        let stacked = width < 650.;
        self.panel_extent = ((height - 185.)
            / if self.tour_mri.show && stacked {
                2.
            } else {
                1.
            })
        .max(120.);
        let panel_width = if self.tour_mri.show && !stacked {
            width * 0.5
        } else {
            width
        };
        let scale = (self.render_budget().max_edge / panel_width.max(self.panel_extent))
            .min(window.scale_factor());
        let size = [
            (panel_width * scale).max(64.) as u32,
            (self.panel_extent * scale).max(64.) as u32,
        ];
        if self.render_size != size {
            self.render_size = size;
            self.dirty = true;
        }
        self.paint(cx);
        let id = if let Model::AtlasRegion(id) = self.model {
            id
        } else {
            0
        };
        let name = Atlas::embedded()
            .ok()
            .and_then(|a| a.region(id))
            .map(|r| r.name.clone())
            .unwrap_or_default();
        self.refresh_tour_dicom(id);
        let index = TOUR_REGIONS.iter().position(|v| *v == id).unwrap_or(0);
        let title = if is_combined_tour(id) {
            format!(
                "{} - {} structures",
                if id == ALL_NO_BROAD_TISSUE {
                    "All (No broad tissue)"
                } else {
                    "All"
                },
                tour_selection_count(id)
            )
        } else {
            format!("{} / {} - {}", index + 1, TOUR_REGIONS.len(), name)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0d1522))
            .text_color(rgb(0xe5edf7))
            .child(self.view_navigation(cx))
            .child(div().p_2().text_sm().child(title))
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8fa4bf))
                    .child("Atlas-derived estimate · native MRI space"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .p_2()
                    .child(
                        self.button("tour-prev", "Previous", false)
                            .on_click(cx.listener(|this, _, _, cx| this.tour_step(-1, cx))),
                    )
                    .child(
                        self.button(
                            "tour-play",
                            if self.tour_playing { "Pause" } else { "Play" },
                            self.tour_playing,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tour_playing = !this.tour_playing;
                            this.animate = [this.tour_playing; 3];
                            this.animation_enabled = [this.tour_playing; 3];
                            cx.notify();
                        })),
                    )
                    .child(
                        self.button("tour-next", "Next", false)
                            .on_click(cx.listener(|this, _, _, cx| this.tour_step(1, cx))),
                    )
                    .when(cfg!(feature="scan"), |row| {
                        #[cfg(feature="scan")]
                        {return row.child(self.button("tour-print","Print atlas…",false).disabled(self.busy)
                            .on_click(cx.listener(move |this,_,window,cx|this.open_atlas_printer(id,window,cx))));}
                        #[cfg(not(feature="scan"))]
                        row
                    })
                    .child(
                        self.button(
                            "tour-stl",
                            if is_combined_tour(id) {
                                "Download all STL"
                            } else {
                                "Download STL"
                            },
                            false,
                        )
                        .disabled(self.busy || self.mesh.is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .px_2()
                    .pb_1()
                    .child(self.tour_structure_picker(window, cx))
                    .child(
                        self.button("tour-all", "Show all", self.tour_show_all)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tour_show_all = !this.tour_show_all;
                                this.dirty = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        self.button("tour-dicom", "DICOM", self.tour_mri.show)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_tour_dicom(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .when(stacked, |body| body.flex_col())
                    .child(self.scene_panel(0, cx).min_h_0())
                    .when(self.tour_mri.show, |body| {
                        body.child(self.tour_dicom_panel(cx))
                    }),
            )
            .child(self.status_bar(true))
    }
}
