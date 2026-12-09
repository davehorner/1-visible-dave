use super::*;
use brain_viewer_core::dicom_view;
impl Viewer {
    pub(super) fn leave_dicom(&mut self) {
        self.dicom_mode = false;
        self.slice_volume = None;
        self.dicom_drag = None;
        self.dicom_last_cut = None;
        for image in &mut self.dicom_images {
            if let Some(old) = image.take() {
                self.retired_images.push(old);
            }
        }
    }
    pub(super) fn open_dicom(&mut self, cx: &mut Context<Self>) {
        if self.busy || (self.preparing && !self.view_is_cached(RequestedView::Dicom)) {
            return;
        }
        self.dicom_mode = true;
        self.exploded_view=false;
        self.exploded_player=None;
        for camera in &mut self.cameras {camera.models=[Default::default();3];}
        self.cutaway_view = true;
        self.active_view = 0;
        self.animate = [false; 3];
        self.animation_enabled = [false; 3];
        if self.cinema.is_some() {
            self.cameras[0].slice = Some(Cutaway {
                height: Some(0.),
                ..Default::default()
            });
            self.cameras[0].auto_fit = false;
        } else {
            self.cameras[0] = Camera {
                zoom: 1.55,
                auto_fit: true,
                slice: Some(Cutaway {
                    height: Some(0.),
                    ..Default::default()
                }),
                ..Default::default()
            };
        }
        self.load(Model::All, cx);
    }
    fn set_dicom_axis(&mut self, axis: usize, value: f32, cx: &mut Context<Self>) {
        let cut = self.cameras[0].slice.get_or_insert_with(Default::default);
        let value = value.clamp(-0.98, 0.98);
        match axis {
            0 => cut.offset[0] = value,
            1 => cut.height = Some(value),
            _ => cut.offset[1] = value,
        }
        self.active_view = 0;
        self.manual_change(cx);
    }
    fn step_dicom(&mut self, axis: usize, delta: f32, cx: &mut Context<Self>) {
        let position = dicom_view::positions(self.cameras[0].slice.unwrap_or_default())[axis];
        self.set_dicom_axis(axis, position + delta, cx);
    }
    fn pick_dicom(&mut self, axis: usize, point: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.dicom_bounds[axis];
        let size = self.dicom_image_sizes[axis];
        let aspect = size[0] as f32 / size[1] as f32;
        let width = b[2].min(b[3] * aspect).max(1.);
        let height = width / aspect;
        let u = ((f32::from(point.x) - b[0] - (b[2] - width) * 0.5) / width).clamp(0., 1.);
        let v = (1. - (f32::from(point.y) - b[1] - (b[3] - height) * 0.5) / height).clamp(0., 1.);
        let axes = match axis {
            0 => [2, 1],
            1 => [0, 2],
            _ => [0, 1],
        };
        self.set_dicom_axis(axes[0], u * 2. - 1., cx);
        self.set_dicom_axis(axes[1], v * 2. - 1., cx);
        if self.atlas_enabled {
            if let (Some(volume),Ok(atlas))=(&self.slice_volume,brain_viewer_core::atlas::Atlas::embedded()) {
                let id=atlas.label_at_cut_intersection(volume,self.dicom_world_bounds,self.cameras[0].slice.unwrap_or_default());
                self.select_region(id,cx);
            }
        }
    }
    pub(super) fn refresh_dicom(&mut self) {
        if !self.dicom_mode {
            return;
        }
        let Some(volume) = &self.slice_volume else {
            return;
        };
        let cut = self.cameras[0].slice.unwrap_or_default();
        let key = dicom_view::positions(cut).map(f32::to_bits);
        if self.dicom_last_cut == Some(key) {
            return;
        }
        for axis in 0..3 {
            let atlas=if self.atlas_enabled {brain_viewer_core::atlas::Atlas::embedded().ok()} else {None};
            let mut slice = dicom_view::reslice_with_atlas(volume, self.dicom_world_bounds, axis, cut,atlas,self.atlas_selection.unwrap_or(0));
            for pixel in slice.rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            self.dicom_image_sizes[axis] = [slice.width, slice.height];
            let pixels = image::RgbaImage::from_raw(slice.width, slice.height, slice.rgba)
                .expect("DICOM slice size");
            if let Some(old) = self.dicom_images[axis].take() {
                self.retired_images.push(old);
            }
            self.dicom_images[axis] = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                image::Frame::new(pixels)
            ])));
        }
        self.dicom_last_cut = Some(key);
    }
    pub(super) fn dicom_controls(&self, cx: &mut Context<Self>) -> GroupBox {
        self.controls_group("controls-dicom","DICOM slices",div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().items_center().gap_1()
                .child(self.cutaway_actions(cx))
                .child(self.button("dicom-reset","Center slices",false).on_click(
                    cx.listener(|this,_,_,cx| {
                        this.cameras[0].slice=Some(Cutaway {
                            height:Some(0.),
                            quarter:this.cameras[0].slice.unwrap_or_default().quarter,
                            ..Default::default()
                        });
                        this.manual_change(cx);
                    }))))
            .child(div().text_xs().text_color(rgb(0xa8bbcf)).child(
                "Scroll: slice · Drag: crosshair · 3D: left-drag slice, right-drag rotate, both pan")))
    }
    pub(super) fn dicom_panel(&self, axis: usize, cx: &mut Context<Self>) -> Div {
        let title = ["Sagittal", "Axial", "Coronal"][axis];
        let position = dicom_view::positions(self.cameras[0].slice.unwrap_or_default())[axis];
        let weak = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .border_1()
            .border_color(rgb(0x26364c))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(px(28.))
                    .px_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .child(format!("{title} - {:.0}%", (position + 1.) * 50.)),
                    )
                    .child(
                        self.button(
                            SharedString::from(format!("dicom-minus-{axis}")),
                            "-",
                            false,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.step_dicom(axis, -0.03, cx)),
                        ),
                    )
                    .child(
                        self.button(SharedString::from(format!("dicom-plus-{axis}")), "+", false)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.step_dicom(axis, 0.03, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .bg(rgb(0x000000))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, _, cx| {
                                let _ = weak.update(cx, |this, _| {
                                    this.dicom_bounds[axis] = [
                                        bounds.origin.x.into(),
                                        bounds.origin.y.into(),
                                        bounds.size.width.into(),
                                        bounds.size.height.into(),
                                    ]
                                });
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .when_some(self.dicom_images[axis].clone(), |view, image| {
                        view.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.dicom_drag = Some(axis);
                            this.pick_dicom(axis, e.position, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        if e.dragging() && this.dicom_drag == Some(axis) {
                            this.pick_dicom(axis, e.position, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.dicom_drag = None),
                    )
                    .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                        if this.controls_visible && !e.modifiers.control {return;}
                        cx.stop_propagation();
                        let delta = f32::from(e.delta.pixel_delta(px(16.)).y);
                        if delta.abs() > 0. {
                            this.step_dicom(axis, -delta.signum() * 0.03, cx);
                        }
                    })),
            )
    }
}
