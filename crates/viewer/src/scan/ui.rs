use super::*;
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    combobox::{Combobox, ComboboxState},
    searchable_list::SearchableVec,
    popover::Popover,
};

fn button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).small()
}
fn point(p: Point<Pixels>) -> [f32; 2] {
    [p.x.into(), p.y.into()]
}
fn bounds(b: Bounds<Pixels>) -> [f32; 4] {
    [
        b.origin.x.into(),
        b.origin.y.into(),
        b.size.width.into(),
        b.size.height.into(),
    ]
}

fn slice_layout(width: f32, height: f32, video: bool) -> (bool,bool) {
    let two_columns = width >= 408.;
    (two_columns, two_columns && height >= if video {448.} else {240.})
}
fn select_axis(axis: usize, shared: &mut usize, ct: &mut usize) {
    if axis < 3 {
        *shared=axis;
        if axis != 0 {*ct=axis;}
    }
}
fn reveal_layout_video(previous: &mut Option<(bool,bool)>, layout: (bool,bool), target: Option<usize>, shared: &mut usize, ct: &mut usize) {
    if *previous != Some(layout) {
        *previous=Some(layout);
        if let Some(axis)=target {select_axis(axis,shared,ct);}
    }
}

impl Chamber {
    fn change_chamber(&mut self,cx:&mut Context<Self>) {
        self.controls.lock().unwrap().switch_chamber();self.dragging=None;self.touch_id=None;self.viewport_touches=Default::default();self.pinching=false;cx.notify();
    }
    pub(crate) fn touch(&mut self, event: crate::touch::Contact, cx: &mut Context<Self>) -> bool {
        if let Some(printer)=self.printer.clone() { return printer.update(cx,|printer,cx|printer.touch(event,cx)); }
        let position = gpui::point(px(event.position[0]), px(event.position[1]));
        if event.phase == 0 {
            if self.viewport_touches.is_active() {
                if slicing::uv(event.position,self.viewport_bounds,false).is_none() {return false;}
                self.viewport_touches.apply(event);self.pinching=true;self.dragging=None;
                self.controls.lock().unwrap().interaction(Instant::now());
                #[cfg(target_os="android")] log::info!("Scan pinch started");
                cx.notify();return true;
            }
            if self.touch_id.is_some() { return false; }
            if slicing::uv(event.position,self.chamber_label_bounds,false).is_some() {
                self.change_chamber(cx);self.touch_id=Some(event.id);return true;
            }
            if slicing::uv(event.position, self.viewport_bounds, false).is_some() {
                self.touch_id = Some(event.id);
                self.viewport_touches.apply(event);
                self.viewport_down(position, false, cx);
                return true;
            }
            for axis in 0..3 {
                if self.mri_down(axis, position, cx) {
                    self.touch_id = Some(event.id);
                    return true;
                }
            }
            return false;
        }
        if self.viewport_touches.contains(event.id) {
            let motion=self.viewport_touches.apply(event);
            if self.pinching {
                if let Some(crate::touch::Motion::Transform{ratio,..})=motion {
                    self.controls.lock().unwrap().pinch_zoom(ratio,Instant::now());cx.notify();
                }
            }else if event.phase==1 {self.move_pointer(position,cx);}
            if !self.viewport_touches.is_active() {
                #[cfg(target_os="android")] if self.pinching {log::info!("Scan pinch complete zoom={:.3}",self.controls.lock().unwrap().zoom);}
                self.touch_id=None;self.dragging=None;self.pinching=false;
            }
            return true;
        }
        if self.touch_id != Some(event.id) { return false; }
        if event.phase == 1 { self.move_pointer(position, cx); }
        else { self.touch_id = None; self.dragging = None; }
        true
    }

    fn step_slice(&mut self, axis: usize, delta: f32, cx: &mut Context<Self>) {
        let mut c = self.controls.lock().unwrap();
        let mut slices = c.slices.unwrap_or(self.slices);
        slices.set(axis, slices.positions[axis] + delta);
        slices.active = axis;
        c.interaction(Instant::now());
        c.slices = Some(slices);
        c.paused = true;
        c.cloud = false;
        cx.notify();
    }
    fn pick_mri(
        &mut self,
        axis: usize,
        p: Point<Pixels>,
        dragging: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let rect = slicing::image_rect(self.mri_bounds[axis], self.mri_sizes[axis]);
        let Some(uv) = slicing::uv(point(p), rect, dragging) else {
            return false;
        };
        let mut c = self.controls.lock().unwrap();
        let mut slices = c.slices.unwrap_or(self.slices);
        slicing::pick(&mut slices, axis, uv);
        c.interaction(Instant::now());
        c.slices = Some(slices);
        c.paused = true;
        c.cloud = false;
        cx.notify();
        true
    }
    fn mri_down(&mut self,view:usize,p:Point<Pixels>,cx:&mut Context<Self>)->bool {
        let rect=slicing::image_rect(self.mri_bounds[view],self.mri_sizes[view]);
        let Some(start)=slicing::uv(point(p),rect,false) else{return false;};
        let (chamber,slices)={let c=self.controls.lock().unwrap();(c.chamber,c.slices.unwrap_or(self.slices))};
        let (gesture,slices)=slicing::begin_gesture(chamber,view,slices,start,[rect[2],rect[3]]);
        {
            let axis=match gesture {slicing::SliceGesture::Head(axis)|slicing::SliceGesture::Stack(axis)=>axis,_=>view};
            let mut c=self.controls.lock().unwrap();
            let mut next=slices;next.active=axis;
            c.interaction(Instant::now());c.slices=Some(next);c.paused=true;c.cloud=false;
        }
        if let slicing::SliceGesture::Head(axis)|slicing::SliceGesture::Stack(axis)=gesture {
            select_axis(axis,&mut self.shared_axis,&mut self.ct_axis);
        }
        self.dragging=Some(Drag::Dicom{view,gesture,rect,start,slices});
        cx.notify();true
    }
    fn viewport_down(&mut self, p: Point<Pixels>, orbit: bool, cx: &mut Context<Self>) {
        let rect = slicing::image_rect(self.viewport_bounds, self.image_size);
        if !orbit {
            if let (Some(presentation), Some(uv)) =
                (self.presentation, slicing::uv(point(p), rect, false))
            {
                if presentation.geometry.visible {
                    let hit = (0..3)
                        .filter_map(|axis| {
                            let center = presentation
                                .geometry
                                .project(presentation.geometry.heads[axis])?;
                            let distance = ((center[0] - uv[0]) * rect[2]).powi(2)
                                + ((center[1] - uv[1]) * rect[3]).powi(2);
                            (distance < 28f32.powi(2)).then_some((axis, distance))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((axis, _)) = hit {
                        select_axis(axis,&mut self.shared_axis,&mut self.ct_axis);
                        let mut slices = presentation.slices;
                        slices.active = axis;
                        let mut c = self.controls.lock().unwrap();
                        c.interaction(Instant::now());
                        c.slices = Some(slices);
                        c.paused = true;
                        c.cloud = false;
                        self.dragging = Some(Drag::Scanner {
                            geometry: presentation.geometry,
                            axis,
                            start: uv,
                            slices,
                        });
                        cx.notify();
                        return;
                    }
                }
            }
        }
        self.dragging = Some(Drag::Orbit(p));
    }
    fn move_pointer(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        if self.dragging.is_some(){self.controls.lock().unwrap().interaction(Instant::now());}
        match self.dragging {
            Some(Drag::Orbit(old)) => {
                let mut c = self.controls.lock().unwrap();
                c.yaw += f32::from(p.x - old.x) * 0.006;
                c.pitch = (c.pitch + f32::from(p.y - old.y) * 0.004).clamp(-0.5, 0.8);
                self.dragging = Some(Drag::Orbit(p));
                cx.notify();
            }
            Some(Drag::Scanner {
                geometry,
                axis,
                start,
                slices,
            }) => {
                let rect = slicing::image_rect(self.viewport_bounds, self.image_size);
                if let Some(uv) = slicing::uv(point(p), rect, true) {
                    let mut next = slices;
                    next.set(axis, geometry.drag(axis, start, uv, slices.positions[axis]));
                    self.controls.lock().unwrap().slices = Some(next);
                    cx.notify();
                }
            }
            Some(Drag::Dicom{view,gesture,rect,start,slices}) => {
                if gesture==slicing::SliceGesture::Crosshair {self.pick_mri(view,p,true,cx);}
                else {
                    if let Some(uv)=slicing::uv(point(p),rect,true) {
                        let next=match gesture {
                            slicing::SliceGesture::Head(axis)=>slicing::drag_dicom_axis(view,axis,slices,start,uv,[rect[2],rect[3]]),
                            slicing::SliceGesture::Stack(axis)=>slicing::drag_slice_stack(axis,slices,start,uv),
                            slicing::SliceGesture::Crosshair=>unreachable!(),
                        };
                        self.controls.lock().unwrap().slices=Some(next);cx.notify();
                    }
                }
            }
            None => {}
        }
    }
    fn dicom_panel(&self, axis: usize, choices: &[usize], panel_bounds:[f32;4], cx: &mut Context<Self>) -> Div {
        let weak = cx.entity().downgrade();
        let active = self.controls.lock().unwrap().slices.is_some() && self.slices.active == axis;
        let video = self.reference.read(cx).at(axis, cx);
        let chamber = self.presentation.map_or_else(|| self.controls.lock().unwrap().chamber, |p| p.chamber);
        let name = self.mri_region.and_then(|id| {
            self.colored_rows[axis]?;
            Some(brain_viewer_core::atlas::Atlas::embedded().ok()?.region(id)?.name.clone())
        });
        let height = panel_bounds[3];
        let space = self.colored_rows[axis].and_then(|rows| {
            let rect = slicing::image_rect([0., 0., panel_bounds[2], height], self.mri_sizes[axis]);
            tour::label_space(rows, rect, height)
        });
        let atlas_label = name.clone().zip(space).map(|(text, (above, available))| {
            let offset = px(height - available);
            div().absolute().left_1().right_1()
                .when(above, |label| label.bottom(offset))
                .when(!above, |label| label.top(offset))
                .max_h(px(available)).overflow_hidden().px_1().rounded_sm()
                .bg(rgba(0x080d12de)).text_size(px(11.)).text_color(rgb(slicing::COLORS[1]))
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h(px(65.))
            .border_1()
            .border_color(rgb(if active {
                slicing::COLORS[axis]
            } else {
                0x29323a
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(22.))
                    .px_1()
                    .gap_1()
                    .children(choices.iter().copied().map(|choice| {
                        div().id(ElementId::Name(format!("scan-axis-{axis}-{choice}").into()))
                            .px_1().cursor_pointer()
                            .text_color(rgb(if choice == axis {slicing::COLORS[choice]} else {0x81959f}))
                            .child(slicing::SHORT[choice])
                            .on_mouse_down(MouseButton::Left,cx.listener(move |this,_,_,cx| {
                                select_axis(choice,&mut this.shared_axis,&mut this.ct_axis);
                                cx.notify();
                            }))
                    }))
                    .when_some(name.filter(|_| space.is_none()), |row, text| {
                        row.child(div().min_w_0().truncate().text_size(px(11.))
                            .text_color(rgb(slicing::COLORS[1])).child(text))
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new(ElementId::Name(format!("scan-slice-minus-{axis}").into()))
                            .label("−")
                            .small()
                            .ghost()
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.step_slice(axis, -0.025, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("scan-slice-plus-{axis}").into()))
                            .label("+")
                            .small()
                            .ghost()
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.step_slice(axis, 0.025, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(rgb(0x000000))
                    .overflow_hidden()
                    .when(!matches!(chamber, classic::ATLAS | classic::CHARM),
                        |pane| pane.cursor_crosshair())
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |b, _, _, cx| {
                                let _ =
                                    weak.update(cx, |this, _| this.mri_bounds[axis] = bounds(b));
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .when_some(self.mri[axis].clone(), |view, image| {
                        view.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when_some(video, |view, video| {
                        view.child(div().absolute().size_full().child(video))
                    })
                    .when_some(atlas_label, |view, label| view.child(label))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.mri_down(axis, e.position, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button.is_some() {
                            this.move_pointer(e.position, cx);
                        } else {
                            this.dragging = None;
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.dragging = None),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.dragging = None),
                    )
                    .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                        let delta = f32::from(e.delta.pixel_delta(px(16.)).y);
                        if delta != 0. {
                            this.step_slice(axis, -delta.signum() * 0.025, cx);
                        }
                        cx.stop_propagation();
                    })),
            )
    }
}

impl Render for Chamber {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fracture_count_input.is_none() {
            self.fracture_count_input = Some(cx.new(|cx| {
                let items = SearchableVec::new((1..=fracture::MAX_PIECES).map(|n| n.to_string()).collect::<Vec<_>>());
                let mut state = ComboboxState::new(items, vec![], window, cx).searchable(true);
                state.set_selected_values(&[fracture::DEFAULT_PIECES.to_string()], window, cx);
                state
            }));
        }
        let fracture_count_input = self.fracture_count_input.as_ref().unwrap().clone();
        if self.fragments>0 && self.fracture_input_count!=self.fragments {
            let count=self.fragments;
            fracture_count_input.update(cx,|state,cx| {
                state.set_items(SearchableVec::new((1..=fracture::MAX_PIECES.max(count)).map(|n|n.to_string()).collect::<Vec<_>>()),window,cx);
                state.set_selected_values(&[count.to_string()],window,cx);
            });
            self.fracture_input_count=count;
        }
        let fracture_chamber = cx.entity().downgrade();

            if let Some(snapshot) = self.pending_print.take() {
            self.printer = Some(cx.new(|cx| super::printer::Printer::new(snapshot, window, cx)));
        }
            if let Some(printer) = self.printer.clone() {
            self.reference.update(cx, |r, cx| r.hide(cx));
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(0x080b0d))
                .child(
                    button("close-printer", "← Scanning chamber").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.printer = None;
                            cx.notify();
                        },
                    )),
                )
                .child(div().flex_1().min_h_0().child(printer))
                .into_any_element();
        }
        let c = self.controls.lock().unwrap().clone();
        if self.presentation.is_some_and(|p|p.chamber!=c.chamber) {
            self.presentation=None;
            self.ready=false;
            self.fragments=0;
            self.points=0;
            self.mri_region=None;
            self.retired.extend(self.image.take());
            for image in &mut self.mri {self.retired.extend(image.take());}
        }
        if self.presentation.is_none() {self.time=c.timeline();}
        for old in std::mem::take(&mut self.retired) {
            window.on_next_frame(move |window, _| {
                let _ = window.drop_image(old);
            });
        }
        let narrow = f32::from(window.viewport_size().width) < 780.;
        let censored=self.reference.read(cx).is_censored();
        self.controls.lock().unwrap().censored=censored;
        let presented_chamber=self.presentation.map_or(c.chamber,|p|p.chamber);
        let cue = scene::chamber_cue(presented_chamber,self.time);
        let accent = rgb(0xff613b);
        let weak = cx.entity().downgrade();
        let mut viewport = div()
            .id("scan-viewport")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(0x080d12))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, _, cx| {
                        let _ = weak.update(cx, |this, _| {
                            this.viewport_bounds = bounds(b);
                            let w = f32::from(b.size.width).max(1.);
                            let h = f32::from(b.size.height).max(1.);
                            let scale = (if cfg!(target_os="android"){640.}else{1440.} / w).min(1.);
                            this.controls.lock().unwrap().size =
                                [(w * scale).round() as u32, (h * scale).round() as u32];
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.viewport_down(e.position, false, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.viewport_down(e.position, true, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button.is_some() {
                    this.move_pointer(e.position, cx);
                } else {
                    this.dragging = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let mut c = this.controls.lock().unwrap();
                c.interaction(Instant::now());
                c.zoom = (c.zoom * (1. - f32::from(e.delta.pixel_delta(px(20.)).y) * 0.001))
                    .clamp(0.6, 1.6);
                cx.notify();
            }));
        if let Some(image) = &self.image {
            viewport = viewport.child(
                img(image.clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            viewport = viewport.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("Preparing Dave’s anatomy and scanning chamber…"),
            );
        }
        if let Some(presentation) = self.presentation.filter(|p| p.geometry.visible) {
            let rect = slicing::image_rect(self.viewport_bounds, self.image_size);
            for axis in 0..3 {
                if let Some(p) = presentation
                    .geometry
                    .project(presentation.geometry.heads[axis])
                    .filter(|p| p.iter().all(|v| (0. ..=1.).contains(v)))
                {
                    viewport = viewport.child(
                        div()
                            .absolute()
                            .left(px(rect[0] - self.viewport_bounds[0] + p[0] * rect[2] - 10.))
                            .top(px(rect[1] - self.viewport_bounds[1] + p[1] * rect[3] - 10.))
                            .w(px(20.))
                            .h(px(20.))
                            .border_1()
                            .border_color(rgb(slicing::COLORS[axis]))
                            .bg(rgba(0x080d12d0))
                            .rounded_sm()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(slicing::COLORS[axis]))
                            .child(slicing::SHORT[axis]),
                    );
                }
            }
        }
        let atlas_id = if presented_chamber == classic::ATLAS && c.slices.is_none() {
            tour::step(self.time).and_then(|(i, _)| tour::ids().nth(i))
        } else { None };
        let object = name_picture::object_name(presented_chamber, cue.phase, atlas_id.or(self.mri_region));
        let tour_caption=if presented_chamber == classic::CHARM {
            if cue.phase == 3 {
                Some("Eyes  /  Skin  /  Subcutaneous fat".to_string())
            } else {
                let index = if cue.phase < 3 { cue.phase } else { cue.phase - 1 };
                brain_viewer_core::atlas::charm_labels().get(index)
                    .map(|item| format!("{} · {} · {} voxels", item.name, item.id.map_or_else(|| "within 6 mm of skin".into(), |id| format!("CHARM {id}")), item.voxels))
            }
        } else if presented_chamber==1 {tour::step(self.time).and_then(|(index,_)| {
            let id=tour::ids().nth(index)?;let region=brain_viewer_core::atlas::Atlas::embedded().ok()?.region(id)?;
            Some(format!("{} / {} · {}",index+1,tour::COUNT,region.name))
        })}else{None};
        let label_weak=cx.entity().downgrade();
        viewport = viewport
            .child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .text_color(accent)
                    .id("scan-chamber-label")
                    .cursor_pointer().px_2().py_1().bg(rgba(0x080d12dd))
                    .on_mouse_down(MouseButton::Left,|_,_,cx|cx.stop_propagation())
                    .on_click(cx.listener(|this,_,_,cx|{cx.stop_propagation();this.change_chamber(cx);}))
                    .child(classic::label(presented_chamber))
                    .child(canvas(|_,_,_|(),move |b,_,_,cx|{let _=label_weak.update(cx,|this,_|this.chamber_label_bounds=bounds(b));}).absolute().top_0().left_0().size_full()),
            )
            .child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .text_color(rgb(0xaac2cf))
                    .child(if presented_chamber == classic::CHARM {
                        format!("{:06.2} / {:.0} · {} labels", self.time, tour::duration(presented_chamber), brain_viewer_core::atlas::charm_labels().len())
                    } else {
                        format!("{:06.2} / {:.0} · {} pieces", self.time,tour::duration(presented_chamber),self.presentation.map_or(self.fragments,|p|p.physical_pieces))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_2()
                    .text_color(rgb(0x91a4ae))
                    .right_2()
                    .when_some(object.and_then(name_picture::description), |view, text| {
                        view.child(div().text_size(px(13.)).text_color(rgb(0xe8f3ef))
                            .child(text)).bg(rgba(0x080d12dc)).px_2().py_1()
                    })
                    .child(tour_caption.unwrap_or_else(|| if presented_chamber == classic::ATLAS {"Drag to explore MRI slices".into()} else {"Regions: C / T / S · Drag: slices · Lines: heads".into()})),
            );
        let picture = std::array::from_fn(|i| self.presentation.and_then(|p| p.geometry.wall_picture(i)));
        self.reference.update(cx, |r,cx| r.wall_picture(picture,self.image_size,self.presentation.map(|p|p.geometry.occlusion_svg()).unwrap_or_default(),cx));
        for video in self.reference.read(cx).wall_players(cx) {
            viewport = viewport.child(div().absolute().size_full().child(video));
        }
        let reference_visible = self.reference.read(cx).video(cx);
        let inspecting=self.controls.lock().unwrap().slices.is_some() || self.dragging.is_some();
        let focus = self.reference.read(cx).active_view(cx);
        if self.last_video_focus != focus {
            self.last_video_focus = focus;
            if let Some((_,axis)) = focus.filter(|(_,axis)| *axis < 3 && !inspecting) {
                select_axis(axis,&mut self.shared_axis,&mut self.ct_axis);
            }
        }
        let (revision,target)=self.reference.read(cx).shuffle_focus(cx);
        if self.last_shuffle_revision != Some(revision) {
            self.last_shuffle_revision=Some(revision);
            if let Some(axis)=target.filter(|_|!inspecting) {select_axis(axis,&mut self.shared_axis,&mut self.ct_axis);}
        }
        let previous_mri_bounds=self.mri_bounds;
        self.mri_bounds = [[0.;4];3];
        let mut side = div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_1()
            .p_1()
            .bg(rgb(0x0d1216))
            .border_color(rgb(0x273139))
            .child(self.reference.clone());
        if narrow {
            side = side
                .w_full()
                .h_full()
                .border_t_1();
        } else {
            side = side
                .w(px(if reference_visible { 424. } else { 252. }))
                .h_full()
                .flex_shrink_0()
                .border_l_1();
            if reference_visible {
                side = side.min_h(px(550.));
            }
        }
        let available_width = if self.slice_space[0] > 0. {self.slice_space[0]} else if narrow {f32::from(window.viewport_size().width)-24.} else if reference_visible {416.} else {244.};
        let (two_columns, split_ct) = slice_layout(available_width,self.slice_space[1],reference_visible);
        let layout=(two_columns,split_ct);
        let video_target=if inspecting {None}else{self.reference.read(cx).slice_video_target(cx)};
        reveal_layout_video(&mut self.last_slice_layout,layout,video_target,&mut self.shared_axis,&mut self.ct_axis);
        if self.controls.lock().unwrap().slices.is_none() && ((presented_chamber != classic::CHARM && cue.phase == 1) || cue.cutaway || (presented_chamber==1 && tour::step(self.time).is_some())) {
            select_axis(self.slices.active,&mut self.shared_axis,&mut self.ct_axis);
        }
        let visible = if !two_columns {
            std::array::from_fn(|axis| axis == self.shared_axis)
        } else if split_ct {[true;3]} else {
            std::array::from_fn(|axis| axis == 0 || axis == self.ct_axis)
        };
        self.reference.update(cx, |reference,cx| reference.visible_axes(visible,cx));
        let weak = cx.entity().downgrade();
        let mut dicoms = div().relative().flex().flex_1().min_h_0().min_w_0().gap_1()
            .child(canvas(|_,_,_|(),move |bounds,_,_,cx| {
                let _=weak.update(cx,|this,cx| {
                    let size=[f32::from(bounds.size.width),f32::from(bounds.size.height)];
                    if this.slice_space != size {this.slice_space=size;cx.notify();}
                });
            }).absolute().size_full());
        if two_columns {
            dicoms = dicoms.child(self.dicom_panel(0,&[0],previous_mri_bounds[0],cx));
            let mut ct = div().flex().flex_col().flex_1().min_w_0().min_h_0().gap_1();
            if split_ct {
                ct=ct.child(self.dicom_panel(2,&[2],previous_mri_bounds[2],cx)).child(self.dicom_panel(1,&[1],previous_mri_bounds[1],cx));
            } else {
                ct=ct.child(self.dicom_panel(self.ct_axis,&[2,1],previous_mri_bounds[self.ct_axis],cx));
            }
            dicoms=dicoms.child(ct);
        } else {
            dicoms=dicoms.child(self.dicom_panel(self.shared_axis,&[0,2,1],previous_mri_bounds[self.shared_axis],cx));
        }
        side=side.child(dicoms);
        // Keep reference/video minimum sizes inside their own scroll area so
        // they cannot push the chamber controls below the window.
        let mut references = div()
            .id("scan-reference-panels")
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .min_h_0();
        if narrow {
            references = references.w_full().flex_1();
        } else {
            references = references
                .w(px(if reference_visible { 424. } else { 252. }))
                .h_full()
                .flex_shrink_0();
        }
        let mut body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(rgb(0x273139));
        if narrow {
            body = body.flex_col();
        }
        body = body.child(viewport).child(references.child(side));
        div()
            .id("scan-page")
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .px_2()
            .pb_2()
            .gap_1()
            .font_family("Fira Mono")
            .text_size(px(10.))
            .text_color(rgb(0xd6e0e3))
            .bg(rgb(0x080b0d))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .h(px(24.))
                    .flex_shrink_0()
                    .child(div().text_size(px(14.)).min_w_0().truncate().child(if presented_chamber==classic::CHARM {object.unwrap_or("CHARM / TISSUE LAYERS")}else if presented_chamber==classic::SUPERNOVA {"SUPERNOVA / CONTAINMENT CHAMBER"}else if presented_chamber==1 {"ATLAS / SCANNING CHAMBER"}else{"DAVE / SCANNING CHAMBER"}))
                    .child(div().text_color(accent).child(if self.error.is_some() {
                        "RENDER ERROR"
                    } else if !self.ready {
                        "PREPARING"
                    } else if c.paused {
                        "PAUSED"
                    } else {
                        "LIVE"
                    })),
            )
            .when_some(self.error.clone(), |view, error| {
                view.child(div().p_1().text_color(rgb(0xff9478)).child(error))
            })
            .child(body)
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .flex_shrink_0()
                    .child(
                        button(
                            "scan-play",
                            if c.slices.is_some() || c.paused {
                                "Resume"
                            } else {
                                "Pause"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let resuming={
                                let mut c=this.controls.lock().unwrap();
                                c.toggle_playback(Instant::now())
                            };
                            if resuming==Some(true) {this.dragging=None;this.touch_id=None;this.viewport_touches=Default::default();this.pinching=false;}
                            cx.notify();
                        })),
                    )
                    .child(
                        button("scan-restart", "Restart")
                            .on_click(cx.listener(|this, _, _, cx| this.seek(0., cx))),
                    )
                    .child(
                        button("scan-center-slices", "Center slices").on_click(cx.listener(
                            |this, _, _, cx| {
                                let mut c = this.controls.lock().unwrap();
                                c.interaction(Instant::now());
                                c.slices = Some(Default::default());
                                c.paused = true;
                                c.cloud = false;
                                cx.notify();
                            },
                        )),
                    )
                    .when(presented_chamber == classic::CHARM, |view| {
                        let owner = fracture_chamber.clone();
                        let labels = brain_viewer_core::atlas::charm_labels();
                        view.child(Popover::new("charm-labels")
                            .trigger(button("charm-menu", format!("All labels ({}) ▾", labels.len())))
                            .content(move |_, _, cx| {
                                div().id("charm-scroll").w(px(340.)).max_h(px(320.)).overflow_y_scroll()
                                    .children(labels.iter().enumerate().map(|(i, item)| {
                                        let owner = owner.clone();
                                        div().id(("charm-label", i)).cursor_pointer().px_2().py_1()
                                            .hover(|v| v.bg(rgb(0x33434e)))
                                            .child(format!("{}  {} · {} vox", item.id.map_or_else(|| "~".into(), |id| id.to_string()), item.name, item.voxels))
                                            .on_click(cx.listener(move |menu, _, window, cx| {
                                                let _ = owner.update(cx, |this, cx| {
                                                    let phase = if i < 3 { i } else { i + 1 };
                                                    this.seek(tour::phase_start(classic::CHARM, phase), cx);
                                                    this.controls.lock().unwrap().paused = false;
                                                });
                                                menu.dismiss(window, cx);
                                            }))
                                    }))
                            }))
                    })
                    .when(presented_chamber != classic::CHARM, |view| view.child(
                        Popover::new("scan-fracture-menu")
                            .trigger(button("scan-new-fracture", "New fracture ▾"))
                            .content(move |_, _, cx| {
                                let input = fracture_count_input.clone();
                                let chamber = fracture_chamber.clone();
                                div().flex().flex_col().gap_2().w(px(210.))
                                    .child("Number of pieces")
                                    .child(Combobox::new(&input).small().w_full()
                                        .search_placeholder("Type a number (1–128)")
                                        .menu_width(px(210.)).menu_max_h(px(220.)))
                                    .child(button("scan-apply-fracture", "Fracture").on_click(cx.listener(move |menu, _, window, cx| {
                                        let count = input.read(cx).selected_value()
                                            .and_then(|v| v.parse::<usize>().ok())
                                            .unwrap_or(fracture::DEFAULT_PIECES);
                                        let _ = chamber.update(cx, |this, cx| {
                                            let mut controls = this.controls.lock().unwrap();
                                            controls.fracture_count = count.max(1);
                                            controls.fracture_revision += 1;
                                            cx.notify();
                                        });
                                        menu.dismiss(window, cx);
                                    })))
                            }),
                    ))
                    .when(presented_chamber != classic::CHARM, |view| view.child(
                        button(
                            "scan-cloud",
                            if c.cloud { "Solid view" } else { "Point cloud" },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let mut c = this.controls.lock().unwrap();
                            c.interaction(Instant::now());
                            c.cloud = !c.cloud;
                            if c.cloud {
                                c.slices = None;
                            }
                            cx.notify();
                        })),
                    ))
                    .when(presented_chamber == classic::CHARM, |view| {
                        let phase = cue.phase;
                        view.child(button("charm-printer", "Printer").disabled(!self.ready)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.controls.lock().unwrap().paused = true;
                                this.printer = Some(cx.new(|cx| super::printer::Printer::charm(phase, window, cx)));
                                cx.notify();
                            })))
                    })
                    .when(
                        presented_chamber != classic::CHARM,
                        |view| {
                            view.child(
                                button(
                                    "scan-printer",
                                    if self.print_loading {
                                        "Preparing printer…"
                                    } else {
                                        "Printer"
                                    },
                                )
                                .disabled(self.print_loading || !self.ready)
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        let mut c = this.controls.lock().unwrap();
                                        c.resume_at=None;
                                        c.print_requested = true;
                                        c.paused = true;
                                        this.print_loading = true;
                                        cx.notify();
                                    },
                                )),
                            )
                        },
                    )
                    .child(
                        button("scan-reset", "Reset camera")
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut c = this.controls.lock().unwrap();
                                c.yaw = 0.;
                                c.pitch = 0.;
                                c.zoom = 1.;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_shrink_0()
                    .children((if presented_chamber==classic::CHARM {classic::CHARM_PHASES.as_slice()}else if presented_chamber==classic::SUPERNOVA {supernova::PHASES.as_slice()}else if presented_chamber==classic::ORIGINAL {classic::PHASES.as_slice()}else{scene::PHASES.as_slice()}).iter().enumerate().map(|(i, name)| {
                        div()
                            .id(ElementId::Name(format!("scan-phase-{i}").into()))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .border_t_2()
                            .border_color(if c.slices.is_none() && cue.phase == i {
                                accent
                            } else {
                                rgb(0x28343a)
                            })
                            .pt_1()
                            .text_color(rgb(0x899aa2))
                            .child(format!("{:02} {}", i + 1, if presented_chamber==1 && i==2 {"Atlas tour"}else{name}))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let chamber=this.controls.lock().unwrap().chamber;
                                this.seek(tour::phase_start(chamber,i), cx)
                            }))
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod responsive_slice_tests {
    #[test]
    fn collapsing_columns_reveals_existing_s_video_without_reassigning_it() {
        let mut previous=Some((true,false));
        let (mut shared,mut ct)=(2,2);
        super::reveal_layout_video(&mut previous,(false,false),Some(0),&mut shared,&mut ct);
        assert_eq!((shared,ct),(0,2));
        shared=1;
        super::reveal_layout_video(&mut previous,(false,false),Some(0),&mut shared,&mut ct);
        assert_eq!(shared,1,"manual selection survives ordinary redraws");
    }
    #[test]
    fn selecting_video_target_reveals_its_axis_without_replacing_sagittal_column() {
        let (mut shared,mut ct)=(0,2);
        super::select_axis(1,&mut shared,&mut ct);
        assert_eq!((shared,ct),(1,1));
        super::select_axis(0,&mut shared,&mut ct);
        assert_eq!((shared,ct),(0,1));
        super::select_axis(2,&mut shared,&mut ct);
        assert_eq!((shared,ct),(2,2));
        super::select_axis(3,&mut shared,&mut ct);
        assert_eq!((shared,ct),(2,2));
    }
    #[test]
    fn slice_columns_follow_the_measured_available_space() {
        assert_eq!(super::slice_layout(360.,700.,true),(false,false));
        assert_eq!(super::slice_layout(420.,300.,true),(true,false));
        assert_eq!(super::slice_layout(420.,500.,true),(true,true));
        assert_eq!(super::slice_layout(420.,260.,false),(true,true));
    }
}
