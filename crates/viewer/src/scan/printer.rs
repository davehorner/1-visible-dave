#[path = "printer_atlas.rs"]
mod atlas_controls;
use super::{Arc, printing};
use gpui::{prelude::*, *};
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};

const LABELS: [&str; 8] = [
    "Bed width (mm)",
    "Bed depth (mm)",
    "Bed height (mm)",
    "Skin wall (mm)",
    "Scale (%)",
    "Part spacing (mm)",
    "Edge margin (mm)",
    "Nozzle (mm)",
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewMode {
    Layout,
    ThreeD,
    Both,
}
impl PreviewMode {
    const ALL: [Self; 3] = [Self::Layout, Self::ThreeD, Self::Both];
    fn label(self) -> &'static str {
        match self {
            Self::Layout => "Layout",
            Self::ThreeD => "3D",
            Self::Both => "Both",
        }
    }
}
type PreviewKey = (usize, usize, Option<String>, [u32; 3], [u32; 2]);
pub struct Printer {
    bounds_3d: [f32; 4],
    contacts: std::collections::HashMap<u64, [f32; 2]>,
    show_settings: bool,
    atlas_search: Entity<InputState>,
    show_atlas: bool,
    charm_tab: bool,
    atlas_dirty: bool,
    snapshot: Arc<printing::Snapshot>,
    settings: printing::Settings,
    fields: [Entity<InputState>; 8],
    plan: Option<Arc<printing::Plan>>,
    busy: bool,
    generation: u64,
    prepared_generation: u64,
    message: String,
    plate: usize,
    selected: Option<String>,
    preview: [f32; 4],
    scroll: ScrollHandle,
    views: std::collections::HashMap<usize, PreviewMode>,
    renderer: Option<super::printer_3d::Preview>,
    image_3d: Option<Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
    error_3d: Option<String>,
    camera: [f32; 3],
    orbit: Option<Point<Pixels>>,
    last_3d: Option<PreviewKey>,
    request_3d: u64,
    minimum_3d: u64,
}
impl Drop for Printer {
    fn drop(&mut self) {
        #[cfg(target_family="wasm")]
        super::print_web::cancelPrint();
    }
}
fn button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).small()
}
impl Printer {
    pub fn touch(&mut self, event: crate::touch::Contact, cx: &mut Context<Self>) -> bool {
        if event.phase == 0 {
            if super::slicing::uv(event.position, self.bounds_3d, false).is_none()
                || self.mode() == PreviewMode::Layout
            {
                return false;
            }
            self.contacts.insert(event.id, event.position);
            return true;
        }
        let Some(old) = self.contacts.get(&event.id).copied() else {
            return false;
        };
        if event.phase == 1 {
            if let Some(other) = self
                .contacts
                .iter()
                .find(|(id, _)| **id != event.id)
                .map(|(_, p)| *p)
            {
                let distance =
                    |p: [f32; 2]| ((p[0] - other[0]).powi(2) + (p[1] - other[1]).powi(2)).sqrt();
                let before = distance(old);
                if before > 5. {
                    self.camera[2] =
                        (self.camera[2] * distance(event.position) / before).clamp(0.35, 2.5);
                }
            } else {
                self.camera[0] += (event.position[0] - old[0]) * 0.008;
                self.camera[1] =
                    (self.camera[1] + (event.position[1] - old[1]) * 0.006).clamp(0.1, 1.5);
            }
            self.contacts.insert(event.id, event.position);
            cx.notify();
        } else {
            self.contacts.remove(&event.id);
        }
        true
    }
    pub fn new(snapshot: printing::Snapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_settings(snapshot, printing::Settings::default(), window, cx)
    }
    pub fn atlas(ids: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::regions(ids, vec![], window, cx)
    }
    pub fn charm(phase: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ids = match phase {
            0..=2 => vec![phase as u8 + 1],
            3 => vec![1, 2, 3],
            _ => vec![phase as u8],
        };
        Self::regions(vec![], ids, window, cx)
    }
    fn regions(ids: Vec<u8>, charm_regions: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let empty = || nightshade_render::data::geometry::Mesh::new(Vec::new(), Vec::new());
        let source = printing::Snapshot { fracture_count: super::fracture::DEFAULT_PIECES, skin_cache: Default::default(), center_mm: None, seed: 0, clip: None, skin: empty(), skull: empty(), brain: empty() };
        let mut settings = printing::Settings { atlas_regions: ids, charm_regions, skin: false, skull: false, brain: false, atlas_together: true, auto_orient: false, ..Default::default() };
        settings.h3c();
        Self::with_settings(source, settings, window, cx)
    }
    fn with_settings(snapshot: printing::Snapshot, settings: printing::Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields = [settings.bed[0].to_string(), settings.bed[1].to_string(), settings.bed[2].to_string(), "1.8".into(), "100".into(), "5".into(), "5".into(), "0.4".into()]
            .map(|value| cx.new(|cx| InputState::new(window, cx).default_value(value)));
        let mut this = Self {
            bounds_3d: [0.; 4],
            contacts: Default::default(),
            show_settings: false,
            atlas_search: cx.new(|cx| InputState::new(window, cx).placeholder("Find label by name or ID…")),
            charm_tab: settings.atlas_regions.is_empty(),
            show_atlas: !settings.atlas_regions.is_empty() || !settings.charm_regions.is_empty(),
            atlas_dirty: false,
            snapshot: Arc::new(snapshot),
            settings,
            fields,
            plan: None,
            busy: false,
            generation: 0,
            prepared_generation: 0,
            message: String::new(),
            plate: 0,
            selected: None,
            preview: [0.; 4],
            scroll: ScrollHandle::new(),
            views: Default::default(),
            renderer: None,
            image_3d: None,
            retired: Vec::new(),
            error_3d: None,
            camera: [0.6, 0.65, 1.],
            orbit: None,
            last_3d: None,
            request_3d: 0,
            minimum_3d: 0,
        };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(33))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if let Some((id, result)) = this.renderer.as_ref().and_then(|renderer| renderer.take()) {
                            if id < this.minimum_3d {
                                return;
                            }
                            match result {
                                Ok(frame) => {
                                    if let Some(old)=this.image_3d.replace(super::render_image(
                                        frame.width,
                                        frame.height,
                                        frame.rgba,
                                    )) {this.retired.push(old);}
                                    this.error_3d = None;
                                }
                                Err(error) => this.error_3d = Some(error),
                            }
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
        cx.subscribe(&this.atlas_search, |_, _, _: &gpui_kit::component::input::InputEvent, cx| cx.notify()).detach();
        this.arrange(cx);
        this
    }
    fn mode(&self) -> PreviewMode {
        self.views
            .get(&self.plate)
            .copied()
            .unwrap_or(if cfg!(any(target_family="wasm", target_os="android")) {PreviewMode::Layout} else {PreviewMode::Both})
    }
    fn preview_3d(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        if let Some(plan) = self.plan.clone().filter(|_| self.bounds_3d[2] > 0. && self.bounds_3d[3] > 0.) {
            let size = super::printer_3d::render_size(self.bounds_3d[2], self.bounds_3d[3]);
            let key = (
                Arc::as_ptr(&plan) as usize,
                self.plate,
                self.selected.clone(),
                self.camera.map(f32::to_bits),
                size,
            );
            if self.last_3d.as_ref() != Some(&key) {
                if self
                    .last_3d
                    .as_ref()
                    .is_none_or(|old| old.0 != key.0 || old.1 != key.1)
                {
                    if let Some(old)=self.image_3d.take(){self.retired.push(old);}
                }
                self.request_3d += 1;
                // Allow completed orbit frames while newer camera requests are queued,
                // but never show an image from a different plate, plan, or selection.
                if self
                    .last_3d
                    .as_ref()
                    .is_none_or(|old| old.0 != key.0 || old.1 != key.1 || old.2 != key.2 || old.4 != key.4)
                {
                    self.minimum_3d = self.request_3d;
                }
                self.renderer.get_or_insert_with(super::printer_3d::Preview::new).request(super::printer_3d::Request {
                    id: self.request_3d,
                    plan,
                    plate: self.plate,
                    selected: self.selected.clone(),
                    camera: self.camera,
                    size,
                });
                self.last_3d = Some(key);
                self.error_3d = None;
            }
        }
        let weak = cx.entity().downgrade();
        div()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            let bounds = [
                                b.origin.x.into(),
                                b.origin.y.into(),
                                b.size.width.into(),
                                b.size.height.into(),
                            ];
                            if this.bounds_3d != bounds { this.bounds_3d = bounds; cx.notify(); }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .id("printer-3d")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(0x080d11))
            .when_some(self.image_3d.clone(), |v, image| {
                v.child(img(image).size_full().object_fit(ObjectFit::Contain))
            })
            .when(self.image_3d.is_none(), |v| {
                v.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(self.error_3d.clone().unwrap_or_else(|| {
                            if self.plan.is_some() {
                                "Preparing 3D plate…".into()
                            } else if self.busy {
                                "Preparing print plates…".into()
                            } else {
                                "Arrange parts to preview this plate.".into()
                            }
                        })),
                )
            })
            .child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .text_color(rgb(0xaac0c7))
                    .child(format!(
                        "Plate {} / 3D · drag to orbit · wheel to zoom",
                        self.plate + 1
                    )),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.orbit = Some(e.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    if let Some(old) = this.orbit.replace(e.position) {
                        this.camera[0] += f32::from(e.position.x - old.x) * 0.008;
                        this.camera[1] = (this.camera[1] + f32::from(e.position.y - old.y) * 0.006)
                            .clamp(0.1, 1.5);
                        cx.notify();
                    }
                } else {
                    this.orbit = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.orbit = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.orbit = None),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                this.camera[2] = (this.camera[2]
                    * (1. + f32::from(e.delta.pixel_delta(px(20.)).y) * 0.002))
                    .clamp(0.35, 2.5);
                cx.notify();
            }))
    }
    fn read_settings(&self, cx: &App) -> Result<printing::Settings, String> {
        let values = self
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                field
                    .read(cx)
                    .value()
                    .parse::<f32>()
                    .map_err(|_| format!("Enter a number for {}.", LABELS[i]))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut s = self.settings.clone();
        s.bed = [values[0], values[1], values[2]];
        s.wall = values[3];
        s.scale = values[4] / 100.;
        s.gap = values[5];
        s.margin = values[6];
        s.nozzle = values[7];
        s.validate()?;
        Ok(s)
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.busy { return; }
        match self.read_settings(cx) {
            Ok(settings) => {
                self.settings = settings;
                self.arrange(cx);
            }
            Err(error) => {
                self.message = error;
                cx.notify();
            }
        }
    }
    fn arrange(&mut self, cx: &mut Context<Self>) {
        if self.busy { return; }
        self.renderer = None;
        self.last_3d = None;
        if let Some(old) = self.image_3d.take() { self.retired.push(old); }
        self.atlas_dirty=false;
        self.busy = true;
        self.generation += 1;
        let generation = self.generation;
        self.message = "Preparing closed surfaces and arranging plates…".into();
        let source = self.snapshot.clone();
        let settings = self.settings.clone();
        #[cfg(not(target_family = "wasm"))]
        let job = cx
            .background_executor()
            .spawn(async move { printing::prepare(&source, settings) });
        cx.spawn(async move |this, cx| {
            #[cfg(not(target_family = "wasm"))]
            let result = job.await;
            #[cfg(target_family = "wasm")]
            let result = super::print_web::prepare(&source, settings).await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(plan) => {
                        this.prepared_generation = generation;
                        this.plate = this.plate.min(plan.plates.saturating_sub(1));
                        this.message = format!(
                            "{} parts · {} plates · {} warnings{}",
                            plan.parts.len(),
                            plan.plates,
                            plan.warnings.len(),
                            if plan.shell_pitch.is_some() {
                                " · skin watertight"
                            } else {
                                ""
                            }
                        );
                        this.plan = Some(Arc::new(plan));
                    }
                    Err(error) => {
                        this.message = error;
                        // Keep the last completed plate visible if preparation fails.
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    fn export(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        self.busy = true;
        self.message = "Choose a destination folder…".into();
        cx.notify();
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for the print set".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = match chosen.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    let parent = paths[0].clone();
                    let _ = this.update(cx, |this, cx| {
                        this.busy = true;
                        this.message = "Writing plates, individual STLs and mesh report…".into();
                        cx.notify();
                    });
                    Some(
                        cx.background_executor()
                            .spawn(async move { printing::export(&plan, &parent) })
                            .await,
                    )
                }
                _ => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Some(result) = result {
                    this.message = match result {
                        Ok(path) => format!("Saved print set: {}", path.display()),
                        Err(error) => error,
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }
    #[cfg(any(target_family = "wasm", target_os = "android"))]
    fn export(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        self.busy = true;
        self.message = "Preparing ZIP with plates, parts and print report…".into();
        cx.notify();
        #[cfg(target_os = "android")]
        let job = cx.background_executor().spawn(async move {
            let bytes = printing::archive(&plan)?;
            let root = crate::EXPORT_DIR.get().ok_or("Export folder unavailable")?;
            let path = root.join(format!("dave-print-{:08X}.zip", plan.seed as u32));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Ok::<_, String>(path)
        });
        cx.spawn(async move |this, cx| {
            #[cfg(target_family = "wasm")]
            let result = super::print_web::archive(&plan).await.and_then(|bytes| {
                crate::export::download(&bytes, &format!("dave-print-{:08X}.zip", plan.seed as u32))
                    .map_err(|e| e.to_string())
            });
            #[cfg(target_os = "android")]
            let result = job
                .await
                .and_then(|path| crate::export::save_android(&path.to_string_lossy()));
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.message = match result {
                    Ok(()) => "Print set prepared. Save the ZIP to your device.".into(),
                    Err(e) => e,
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn rotate(&mut self, axis: usize, cx: &mut Context<Self>) {
        if self.busy { return; }
        if let Some(name) = self.selected.clone() {
            let turns = self.settings.rotations.entry(name).or_insert([0; 3]);
            turns[axis] = (turns[axis] + 1) % 4;
            self.arrange(cx);
        }
    }
}

impl Render for Printer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in std::mem::take(&mut self.retired) {window.on_next_frame(move |window,_|{let _=window.drop_image(old);});}
        let width = f32::from(window.viewport_size().width) - 8.;
        let compact = f32::from(window.viewport_size().width) < 760.;
        if compact && self.show_settings {self.bounds_3d=[0.;4];}
        let dirty = self.atlas_dirty || self.read_settings(cx).map_or(true, |s| s != self.settings);
        let can_export = !self.busy
            && self.prepared_generation == self.generation
            && !dirty
            && self
                .plan
                .as_ref()
                .is_some_and(|p| p.parts.iter().all(|part| part.fits));
        let mut settings = div().id("printer-settings-scroll").overflow_y_scroll()
            .w(px(if compact {
                f32::from(window.viewport_size().width) - 16.
            } else {
                260.
            }))
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(rgb(0x10171b));
        for row in 0..4 {
            settings = settings.child(div().flex().gap_2().children((row * 2..row * 2 + 2).map(
                |i| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_color(rgb(0x92a5ad)).child(LABELS[i]))
                        .child(Input::new(&self.fields[i]).small())
                },
            )));
        }
        settings = settings
            .child(
                button("printer-apply", "Apply & arrange")
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
            )
            .child(
                div().flex().flex_wrap().gap_1().children(
                    [
                        (0, "Skin shards", self.settings.skin),
                        (1, "Skull halves", self.settings.skull),
                        (2, "Brain", self.settings.brain),
                        (3, "Split brain", self.settings.split_brain),
                        (4, "Auto orient", self.settings.auto_orient),
                    ]
                    .map(|(i, label, active)| {
                        Button::new(ElementId::Name(format!("printer-group-{i}").into()))
                            .label(format!("{} {label}", if active { "✓" } else { "○" }))
                            .small()
                            .ghost()
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                match i {
                                    0 => this.settings.skin = !this.settings.skin,
                                    1 => this.settings.skull = !this.settings.skull,
                                    2 => this.settings.brain = !this.settings.brain,
                                    3 => this.settings.split_brain = !this.settings.split_brain,
                                    _ => this.settings.auto_orient = !this.settings.auto_orient,
                                };
                                this.apply(cx);
                            }))
                    }),
                ),
            )
            .child(
                div()
                    .mt_1()
                    .text_color(rgb(0x9cb0ba))
                    .child(format!("PLATE {} PARTS / select to rotate", self.plate + 1)),
            );
        settings = settings.child(self.atlas_controls(cx));
        if self.settings.atlas_together && self.settings.atlas_regions.is_empty()
            && !self.settings.charm_regions.is_empty()
        {
            use printing::CharmSplit;
            settings = settings.child(div().flex().flex_wrap().gap_1().children([
                ("charm-halves", "Split in half", CharmSplit::Halves),
                ("charm-cap", "Split at cranium", CharmSplit::Cranium),
            ].map(|(id, label, mode)| {
                let checked = self.settings.charm_split == Some(mode);
                button(id, format!("{} {label}", if checked { "✓" } else { "○" }))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.charm_split = (!checked).then_some(mode);
                        this.apply(cx);
                    }))
            })));
        }
        let mut list = div()
            .id("printer-parts")
            .h(px(140.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if let Some(plan) = &self.plan {
            for part in plan.parts.iter().filter(|p| p.plate == self.plate) {
                let name = part.name.clone();
                let selected = self.selected.as_ref() == Some(&name);
                let plate = part.plate;
                list = list.child(
                    div()
                        .id(ElementId::Name(format!("printer-select-{name}").into()))
                        .p_1()
                        .cursor_pointer()
                        .bg(rgb(if selected { 0x24423e } else { 0x10171b }))
                        .text_color(rgb(if part.bad_edges > 0 || !part.fits {
                            0xffaa77
                        } else {
                            0xc5d5d8
                        }))
                        .child(format!(
                            "{} · H{} · {}",
                            part.regions.first().filter(|_|part.regions.len()==1).map_or(part.name.as_str(),|r|r.name.as_str()),
                            part.head,
                            if part.fits {
                                format!("plate {}", part.plate + 1)
                            } else {
                                "NO FIT".into()
                            }
                        ))
                        .child(div().text_color(rgb(0x7f949d)).child(format!(
                            "{:.1} × {:.1} × {:.1} mm · {:.1}%",
                            part.size[0],
                            part.size[1],
                            part.size[2],
                            part.scale * 100.
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = Some(name.clone());
                            this.plate = plate;
                            cx.notify();
                        })),
                );
            }
        }
        settings = settings
            .child(list)
            .child(
                div()
                    .text_color(rgb(0x9cb0ba))
                    .child("ASSIGN SELECTED PART / HEAD"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children((1u8..=9).map(|head| {
                        Button::new(ElementId::Name(format!("printer-head-{head}").into()))
                            .label(head.to_string())
                            .small()
                            .disabled(self.selected.is_none() || self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(name) = this.selected.clone() {
                                    if name == "atlas-assembly" || name.starts_with("charm-assembly") {
                                        this.settings.heads.remove(&name);
                                        for &id in &this.settings.charm_regions {this.settings.heads.insert(format!("charm-{id:03}"),head);}
                                        for &id in &this.settings.atlas_regions {this.settings.heads.insert(format!("atlas-{id:03}"),head);}
                                    } else {this.settings.heads.insert(name, head);}
                                    this.arrange(cx);
                                }
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        button("printer-rx", "Rotate X")
                            .disabled(self.selected.is_none() || self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.rotate(0, cx))),
                    )
                    .child(
                        button("printer-ry", "Rotate Y")
                            .disabled(self.selected.is_none() || self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.rotate(1, cx))),
                    )
                    .child(
                        button("printer-rz", "Rotate Z")
                            .disabled(self.selected.is_none() || self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.rotate(2, cx))),
                    ),
            )
            .child(
                button("printer-exclude", "Exclude selected")
                    .disabled(self.selected.is_none() || self.busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(name) = this.selected.take() {
                            this.settings.excluded.insert(name);
                            this.arrange(cx);
                        }
                    })),
            )
            .child(
                button("printer-restore", "Restore all parts")
                    .ghost()
                    .disabled(self.settings.excluded.is_empty() || self.busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.excluded.clear();
                        this.arrange(cx);
                    })),
            );
        let weak = cx.entity().downgrade();
        let mut preview = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(0x080d11))
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            let next = [
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                            ];
                            if this.preview != next {
                                this.preview = next;
                                cx.notify();
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        {
            let b = self.plan.as_ref().map_or(self.settings.bed, |plan| plan.settings.bed);
            let rect = super::slicing::image_rect(
                [0., 0., self.preview[2], self.preview[3]],
                [(b[0] * 10.) as u32, (b[1] * 10.) as u32],
            );
            let mut bed = div()
                .absolute()
                .left(px(rect[0]))
                .top(px(rect[1]))
                .w(px(rect[2]))
                .h(px(rect[3]))
                .bg(rgb(0x14252b))
                .border_1()
                .border_color(rgb(0x6f9299));
            for i in 1..10 {
                bed = bed
                    .child(
                        div()
                            .absolute()
                            .left(px(rect[2] * i as f32 / 10.))
                            .top_0()
                            .w(px(1.))
                            .h_full()
                            .bg(rgb(0x233c44)),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(rect[3] * i as f32 / 10.))
                            .left_0()
                            .h(px(1.))
                            .w_full()
                            .bg(rgb(0x233c44)),
                    );
            }
            for part in self.plan.iter().flat_map(|plan| plan.parts.iter())
                .filter(|p| p.plate == self.plate && p.fits)
            {
                let name = part.name.clone();
                let selected = self.selected.as_ref() == Some(&name);
                bed = bed.child(
                    div()
                        .id(ElementId::Name(format!("printer-footprint-{name}").into()))
                        .absolute()
                        .overflow_hidden()
                        .cursor_pointer()
                        .left(px(part.position[0] / b[0] * rect[2]))
                        .top(px((b[1] - part.position[1] - part.size[1]) / b[1] * rect[3]))
                        .w(px(part.size[0] / b[0] * rect[2]))
                        .h(px(part.size[1] / b[1] * rect[3]))
                        .bg(rgba(if selected { 0xff8b4290 } else { 0x5db5ab90 }))
                        .border_1()
                        .border_color(rgb(if selected { 0xffaa66 } else { 0x82d5c7 }))
                        .child(name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = Some(name.clone());
                            cx.notify();
                        })),
                );
            }
            preview = preview.child(bed).child(
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .text_color(rgb(0xaac0c7))
                    .child(format!(
                        "{:.0} × {:.0} mm · top view / footprint bounds",
                        b[0], b[1]
                    )),
            );
        }
        let mode = if self.busy { PreviewMode::Layout } else { self.mode() };
        if mode == PreviewMode::Layout { self.renderer = None; self.bounds_3d = [0.;4]; }
        let mut previews = div()
            .flex()
            .when(compact, |v| v.flex_col())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2();
        if mode != PreviewMode::ThreeD {
            previews = previews.child(preview);
        }
        if mode != PreviewMode::Layout {
            previews = previews.child(self.preview_3d(cx));
        }
        let weak = cx.entity().downgrade();
        let view_menu = button("printer-view", format!("View: {} ▾", mode.label())).dropdown_menu(
            move |mut menu, _, _| {
                for value in PreviewMode::ALL {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(value.label())
                            .checked(value == mode)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.views.insert(this.plate, value);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            },
        );
        let warnings=self.plan.as_ref().map(|plan| {
            let mut warnings=Vec::new();let oversized=plan.parts.iter().filter(|p|!p.fits).map(|p|p.name.clone()).collect::<Vec<_>>();
            if !oversized.is_empty() {warnings.push(format!("Does not fit this bed: {}. Reduce scale, rotate, or change bed dimensions.",oversized.join(", ")));}
            warnings.extend(plan.warnings.iter().filter(|w|!w.contains("exceeds bed dimensions")).take(3).cloned());warnings.join("\n")
        }).unwrap_or_default();
        let plate_count = self.plan.as_ref().map_or(0, |p| p.plates);
        let current_bed = self.settings.bed;
        let preset = match current_bed {
            [330., 320., 325.] => "H3C",
            [300., 320., 325.] => "H2D dual nozzle",
            [325., 320., 325.] => "H2D single nozzle",
            _ => "Custom",
        };
        let weak = cx.entity().downgrade();
        let preset_menu = button("printer-preset", format!("Printer: {preset} ▾"))
            .disabled(self.busy).dropdown_menu(move |mut menu, _, _| {
                for (label, bed) in [("H3C · 330 × 320 × 325 mm", [330.,320.,325.]), ("H2D dual nozzle · 300 × 320 × 325 mm", [300.,320.,325.]), ("H2D single nozzle · 325 × 320 × 325 mm", [325.,320.,325.])] {
                    let weak = weak.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(current_bed == bed)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.settings.bed = bed;
                                for i in 0..3 { this.fields[i].update(cx, |field,cx| field.set_value(bed[i].to_string(),window,cx)); }
                                this.apply(cx);
                            });
                        }));
                }
                menu
            });
        div().flex().flex_col().size_full().w(px(width)).min_w_0().min_h_0().overflow_hidden().gap_1().p_2().font_family("Fira Mono").text_size(px(11.)).text_color(rgb(0xd7e2e5)).bg(rgb(0x080d11))
            .child(div().flex().flex_wrap().gap_1().items_center().justify_between().child(div().text_size(px(16.)).child(if compact {"PRINTER"} else {"PRINTER / 9-HEAD BED PREPARATION"}))
                .when(compact,|v|v.child(button("printer-settings",if self.show_settings {"Preview"} else {"Settings"}).on_click(cx.listener(|this,_,_,cx|{this.show_settings=!this.show_settings;cx.notify();}))))
                .child(button("printer-3mf",if compact {"3MF…"} else {"3MF plate…"}).disabled(!can_export).on_click(cx.listener(|this,_,_,cx|this.export_3mf(cx))))
                .child(button("printer-export",if compact {"ZIP…"} else {"Export set…"}).disabled(!can_export).on_click(cx.listener(|this,_,_,cx|this.export(cx)))))
            .child(preset_menu)
            .child(div().flex().when(compact, |v|v.flex_col()).flex_1().min_w_0().min_h_0().gap_2().when(!compact || self.show_settings,|v|v.child(settings.when(compact, |v|v.h(px(f32::from(window.viewport_size().height)*0.4)).flex_shrink_0())))
                .child(div().flex().flex_col().flex_1().min_w_0().min_h_0().gap_1().child(previews)
                    .child(div().flex().flex_wrap().gap_2().items_center()
                        .child(button("printer-prev","← Plate").disabled(self.plate==0).on_click(cx.listener(|this,_,_,cx|{this.plate=this.plate.saturating_sub(1);this.selected=None;cx.notify();})))
                        .child(format!("{} / {}",if plate_count==0 {0}else{self.plate+1},plate_count))
                        .child(button("printer-next","Plate →").disabled(self.plate+1>=plate_count).on_click(cx.listener(move |this,_,_,cx|{this.plate=(this.plate+1).min(plate_count.saturating_sub(1));this.selected=None;cx.notify();})))
                        .child(view_menu)
                        .when(mode!=PreviewMode::Layout,|v|v.child(button("printer-reset-3d","Reset 3D").on_click(cx.listener(|this,_,_,cx|{this.camera=[0.6,0.65,1.];cx.notify();})))))
                    .when(!warnings.is_empty(),|view|view.child(div().min_w_0().overflow_hidden().text_color(rgb(0xffad78)).child(warnings)))
                    .child(div().text_color(rgb(0x81959f)).child("Supports, infill and adhesion are configured in your slicer. STL units: mm."))))
            .child(div().text_color(rgb(if dirty {0xffbb88}else{0xaac3cc})).child(if dirty {"Apply settings to update the layout.".to_owned()}else{self.message.clone()}))
    }
}
