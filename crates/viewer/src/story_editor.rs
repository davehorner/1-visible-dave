use super::*;
use brain_viewer_core::storyboard::{Motion, Section, Shot, Storyboard, View};
use gpui_kit::base::input::{Editor, EditorState};
use gpui_kit::component::dock::{
    BasePanel, DockArea, DockLayout, DockSkin, Panel, PanelControl, PanelEvent, panel_handle,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tab::{Tab,TabBar};
use gpui_kit::component::{
    list::ListItem,
    tree::{TreeItem, TreeState, tree},
};

pub(super) struct Workspace {
    dock: Entity<DockArea>,
    panels: [Entity<EditorPanel>; 4],
    layout_mode: u8,
    preview_active: bool,
    zoomed_panel: Option<Kind>,
    doc: Storyboard,
    section: usize,
    selected: Option<usize>,
    name: Entity<InputState>,
    section_name: Entity<InputState>,
    duration: Entity<InputState>,
    hold: Entity<InputState>,
    motion: Motion,
    strength: f32,
    script: Entity<EditorState>,
    message: String,
    sync_fields: bool,
    tree: Entity<TreeState>,
    tree_dirty: bool,
    playback_map: Vec<(usize, usize)>,
    followed_frame: Option<(u64, usize)>,
    follow_script: bool,
    app_layout: (usize,bool,bool),
    active_panel: Kind,
    pending_script_edit: bool,
    auto_preview_started: bool,
    #[cfg(target_family="wasm")]
    viewport_height: f32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Preview,
    Timeline,
    Properties,
    Script,
}
impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Preview => "Preview",
            Self::Timeline => "Sections & Keyframes",
            Self::Properties => "Shot Properties",
            Self::Script => "Generated Script",
        }
    }
}
struct EditorPanel {
    owner: WeakEntity<Viewer>,
    kind: Kind,
    focus: FocusHandle,
    _subscription: Subscription,
}
impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        self.kind.title()
    }
    fn closable(&self, _: &App) -> bool {
        false
    }
    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        let kind=self.kind;
        if active {let _=self.owner.update(cx,|v,_|{if let Some(e)=&mut v.editor {if kind!=Kind::Preview || e.layout_mode==2 {e.active_panel=kind;}}});}
        if self.kind == Kind::Preview {
            let _ = self.owner.update(cx, |v, cx| {
                if let Some(e) = &mut v.editor {
                    e.preview_active = active;
                }
                cx.notify();
            });
        }
    }
    fn set_zoomed(&mut self, zoomed: bool, _: &mut Window, cx: &mut Context<Self>) {
        let kind = self.kind;
        let _ = self.owner.update(cx, |v, cx| {
            if let Some(e) = &mut v.editor {
                if zoomed {
                    e.zoomed_panel = Some(kind);
                } else if e.zoomed_panel == Some(kind) {
                    e.zoomed_panel = None;
                }
            }
            cx.notify();
        });
    }
}
impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.kind.title()
    }
    fn zoom_control(&self, _: &App) -> Option<PanelControl> {
        Some(PanelControl::Toolbar)
    }
}
impl Focusable for EditorPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl EventEmitter<PanelEvent> for EditorPanel {}
impl Render for EditorPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner
            .update(cx, |viewer, cx| {
                if let Some(e)=&mut viewer.editor {
                    if self.kind!=Kind::Preview || e.layout_mode==2 {e.active_panel=self.kind;}
                }
                match self.kind {
                Kind::Preview => viewer.story_preview(cx),
                Kind::Timeline => viewer.story_timeline(cx),
                Kind::Properties => viewer.story_properties(cx),
                Kind::Script => viewer.story_script(cx),
                }
            })
            .unwrap_or_else(|_| div().child("Editor closed"))
            .id(self.kind.title())
            .track_focus(&self.focus)
            .when(matches!(self.kind, Kind::Script), |v| {
                v.font_family("Fira Mono")
            })
    }
}
fn panel(owner: Entity<Viewer>, kind: Kind, cx: &mut App) -> Entity<EditorPanel> {
    cx.new(|cx| EditorPanel {
        owner: owner.downgrade(),
        kind,
        focus: cx.focus_handle(),
        _subscription: cx.observe(&owner, |_, _, cx| cx.notify()),
    })
}
fn layout_mode(width: f32, height: f32) -> u8 {
    if height < 500. {
        2
    } else if width < 850. {
        1
    } else {
        0
    }
}
fn editor_layout(
    panels: &[Entity<EditorPanel>; 4],
    mode: u8,
    height: f32,
    active: Kind,
    cx: &mut App,
) -> DockLayout {
    let [preview, timeline, properties, script] = panels.clone();
    if mode == 2 {
        DockLayout::tabs()
            .active_index(match active {Kind::Preview=>0,Kind::Timeline=>1,Kind::Properties=>2,Kind::Script=>3})
            .panel_view(panel_handle(preview), cx)
            .panel_view(panel_handle(timeline), cx)
            .panel_view(panel_handle(properties), cx)
            .panel_view(panel_handle(script), cx)
    } else if mode == 1 {
        DockLayout::v_split()
            .child(
                DockLayout::tabs().panel_view(panel_handle(preview), cx),
                None,
            )
            .child(
                DockLayout::tabs()
                    .active_index(match active {Kind::Script=>2,Kind::Properties=>1,_=>0})
                    .panel_view(panel_handle(timeline), cx)
                    .panel_view(panel_handle(properties), cx)
                    .panel_view(panel_handle(script), cx),
                Some(px((height * 0.42).clamp(160., 300.))),
            )
    } else {
        DockLayout::h_split()
            .child(
                DockLayout::tabs().panel_view(panel_handle(timeline), cx),
                Some(px(245.)),
            )
            .child(
                DockLayout::v_split()
                    .child(
                        DockLayout::tabs().panel_view(panel_handle(preview), cx),
                        None,
                    )
                    .child(
                        DockLayout::tabs().panel_view(panel_handle(script), cx),
                        Some(px(240.)),
                    ),
                None,
            )
            .child(
                DockLayout::tabs().panel_view(panel_handle(properties), cx),
                Some(px(290.)),
            )
    }
}
impl Viewer {
    pub(super) fn story_prime_view(&mut self, initial:Option<brain_viewer_core::cinema::Cue>, cx:&mut Context<Self>) {
        use brain_viewer_core::cinema::Cue;
        let requested=match initial {
            Some(Cue::View(model,cutaway))=>RequestedView::Model(model,cutaway),
            Some(Cue::Dicom)=>RequestedView::Dicom,
            _=>RequestedView::Model(Model::Skin,false),
        };
        self.cancel_view_calculation();
        self.requested_view=Some(requested);
        self.follow_requested_view(cx);
        // Selecting an already displayed view does not call load(), so start
        // its one-view lookahead here as well.
        self.prepare_views(cx);
    }
    #[cfg(target_family="wasm")]
    pub(super) fn story_poll_viewport(&mut self, cx: &mut Context<Self>) {
        if !self.editor_mode {return;}
        if let Some(e)=self.editor.as_mut() {
            let height=crate::web_recovery::editor_viewport_height();
            if (e.viewport_height-height).abs()>1. {e.viewport_height=height;cx.notify();}
        }
    }
    pub(super) fn story_set_editor(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if enabled==self.editor_mode {return;}
        if enabled {
            if self.editor.is_none() {self.init_story(window,cx);}
            self.editor.as_mut().unwrap().app_layout=(self.view_count,self.vertical_views,self.controls_visible);
            self.animate=[false;3];self.animation_enabled=[false;3];
            self.editor.as_mut().unwrap().followed_frame=None;
        } else if let Some(e)=&self.editor {
            (self.view_count,self.vertical_views,self.controls_visible)=e.app_layout;
            crate::touch::set_scene_input_enabled(true);
        }
        self.editor_mode=enabled;
        #[cfg(target_family="wasm")]
        crate::web_recovery::set_view_url(if enabled {"editor"} else if self.cinema.is_some() {"demo"} else if self.dicom_mode {"dicom"} else if self.cutaway_view {"cutaway"} else {match self.model {Model::Skin=>"skin",Model::Skull=>"skull",Model::Tissue|Model::BrainMask=>"brain",_=>"scene"}});
        self.dirty=true;cx.notify();
    }
    fn story_reveal_source(&mut self, section: usize, shot: Option<usize>, activate: bool, window: &mut Window, cx: &mut Context<Self>) {
        let e=self.editor.as_mut().unwrap();
        let source=e.script.read(cx).value().to_string();
        let names=script_names(&source);
        let section_name=&e.doc.sections[section].name;
        let Some((_,section_range))=names.iter().find(|(name,_)|name==section_name) else {
            e.message="This section has no matching name in the current script. Generate script to synchronize it.".into();
            return;
        };
        let end=e.doc.sections.get(section+1).and_then(|next|names.iter().find(|(name,range)|name==&next.name&&range.start>section_range.start)).map_or(source.len(),|(_,r)|r.start);
        let mut target=section_range.clone();
        if let Some(i)=shot {
            let name=&e.doc.sections[section].shots[i].name;
            let candidates=names.iter().filter(|(_,r)|r.start>section_range.start&&r.start<end).collect::<Vec<_>>();
            let duplicate=e.doc.sections[section].shots[..i].iter().filter(|s|s.name==*name).count();
            if let Some((_,r))=candidates.iter().filter(|(n,_)|n==name).nth(duplicate) {
                target=r.clone();
            } else if let Some((_,r))=candidates.iter().filter(|(n,_)|!n.is_empty()&&name.starts_with(n.as_str())).max_by_key(|(n,_)|n.len()) {
                // Helper-generated frames share their generating call (e.g. sliceSweep).
                target=r.clone();
            }
        }
        let panel=panel_handle(e.panels[3].clone()).panel_id(cx);
        let passive_focus=e.panels[3].read(cx).focus.clone();
        let dock=e.dock.clone();let script=e.script.clone();
        window.defer(cx,move |window,cx| {
            if activate {dock.update(cx,|dock,cx|dock.select_panel(panel,window,cx));}
            // Following must not focus a text input and summon the phone keyboard.
            if !activate && window.focused(cx).is_none() {passive_focus.focus(window,cx);}
            let selection_focus=if activate {None} else {window.focused(cx)};
            script.update(cx,|editor,cx| {
                editor.set_selection_focus(selection_focus,cx);
                editor.set_selected_range(target,cx);
                if activate {editor.focus(window,cx);}
            });
        });
        cx.notify();
    }
    fn story_set_motion(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) {
        let e = self.editor.as_mut().unwrap();
        e.motion = motion;
        if motion != Motion::Static && e.hold.read(cx).value().parse::<f64>().unwrap_or(0.) < 3. {
            e.hold
                .update(cx, |input, cx| input.set_value("8", window, cx));
        }
        self.story_preview_motion(cx);
    }
    fn story_preview_motion(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.captured_shot(cx).and_then(|mut shot| {
            shot.duration = 0.;
            brain_viewer_core::cinema::Player::new(vec![brain_viewer_core::cinema::Cue::Frame(
                shot,
            )])
        }) {
            Ok(player) => {
                self.stop_cinema();
                self.error = None;
                self.cinema = Some(player);
                self.cinema_clock = web_time::Instant::now();
                self.editor.as_mut().unwrap().message="Previewing camera direction. Add a keyframe to capture it, or apply it to the section.".into();
                self.editor.as_mut().unwrap().playback_map.clear();
            }
            Err(error) => self.editor.as_mut().unwrap().message = error.to_string(),
        }
        cx.notify();
    }
    fn story_direct_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_cinema();
        let e = self.editor.as_mut().unwrap();
        let result = e
            .hold
            .read(cx)
            .value()
            .parse::<f64>()
            .map_err(anyhow::Error::from)
            .and_then(|seconds| {
                brain_viewer_core::cinema::Cue::Wait(seconds).validate()?;
                Ok(seconds)
            });
        match result {
            Ok(seconds) => {
                for shot in &mut e.doc.sections[e.section].shots {
                    shot.movement.motion = e.motion;
                    shot.movement.strength = e.strength;
                    shot.hold = seconds;
                }
                e.message="Camera direction applied to this section. Captured framing and appearance were preserved.".into();
                self.story_generate(window, cx);
            }
            Err(error) => e.message = error.to_string(),
        };
        cx.notify();
    }
    fn story_paste_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clipboard = cx.read_from_clipboard_async();
        cx.spawn_in(window, async move |this, cx| {
            let result = clipboard
                .await
                .map_err(|e| anyhow::anyhow!(e.to_string()))
                .and_then(|item| {
                    item.and_then(|item| item.text())
                        .ok_or_else(|| anyhow::anyhow!("Copy project JSON first"))
                })
                .and_then(|text| Storyboard::from_json(&text));
            let _ = this.update_in(cx, |v, w, cx| {
                match result {
                    Ok(doc) => {
                        v.stop_cinema();
                        let e = v.editor.as_mut().unwrap();
                        e.doc = doc;
                        e.section = 0;
                        e.selected = None;
                        e.message = "Project restored.".into();
                        let name = e.doc.sections[0].name.clone();
                        e.section_name.update(cx, |i, cx| i.set_value(name, w, cx));
                        v.story_generate(w, cx);
                    }
                    Err(err) => {
                        v.editor.as_mut().unwrap().message = format!("Cannot restore: {err}")
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn story_follow_playback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.cinema.as_ref() else {
            return;
        };
        let Some(frame) = player.active_frame else {
            return;
        };
        let key = (player.cycle, frame);
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        if e.followed_frame == Some(key) {
            return;
        }
        let Some(&(s, i)) = e.playback_map.get(frame) else {
            return;
        };
        let Some(shot) = e.doc.sections.get(s).and_then(|section| section.shots.get(i)) else {
            e.playback_map.clear();
            return;
        };
        e.followed_frame = Some(key);
        e.section = s;
        e.selected = Some(i);
        e.section_name.update(cx, |f, cx| {
            f.set_value(e.doc.sections[s].name.clone(), window, cx)
        });
        e.name
            .update(cx, |f, cx| f.set_value(shot.name.clone(), window, cx));
        e.duration.update(cx, |f, cx| {
            f.set_value(shot.duration.to_string(), window, cx)
        });
        e.hold
            .update(cx, |f, cx| f.set_value(shot.hold.to_string(), window, cx));
        e.motion = shot.movement.motion;
        e.strength = shot.movement.strength;
        let id: SharedString = format!("shot:{s}:{i}").into();
        e.tree.update(cx, |t, cx| {
            t.reveal_item(&id, gpui::ScrollStrategy::Center, cx);
            if let Some(ix) = t.index_of(&id) {
                t.set_selected_index(Some(ix), cx);
            }
        });
        if e.follow_script {self.story_reveal_source(s,Some(i),false,window,cx);}
    }
    fn init_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (dock, _) = DockSkin::dock_area("story-editor", Some(1), window, cx);
        let owner = cx.entity();
        let preview = panel(owner.clone(), Kind::Preview, cx);
        let timeline = panel(owner.clone(), Kind::Timeline, cx);
        let properties = panel(owner.clone(), Kind::Properties, cx);
        let script = panel(owner, Kind::Script, cx);
        let panels = [preview, timeline, properties, script];
        let mode = layout_mode(
            f32::from(window.viewport_size().width),
            f32::from(window.viewport_size().height),
        );
        let layout = editor_layout(&panels, mode, f32::from(window.viewport_size().height), Kind::Preview, cx);
        dock.update(cx, |dock, cx| dock.set_center(layout, window, cx));
        let field = |value: &str, window: &mut Window, cx: &mut App| {
            cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()))
        };
        let mut doc = draft::load()
            .and_then(|text| Storyboard::from_json(&text).ok())
            .unwrap_or_default();
        if prefer_skin_opening(&mut doc) {
            let _=draft::save(&serde_json::to_string(&doc).unwrap());
        }
        self.editor=Some(Workspace {dock,panels,layout_mode:mode,preview_active:true,zoomed_panel:None,doc:doc.clone(),section:0,selected:None,
            name:field("Shot 1",window,cx),section_name:field(&doc.sections[0].name,window,cx),
            duration:field("4",window,cx),hold:field("8",window,cx),motion:Motion::Orbit,strength:0.55,
            script:cx.new(|cx|EditorState::new(window,cx).language("javascript").line_number(true).soft_wrap(true).default_value(include_str!("../../../scripts/cinema-demo/director.js"))),
            tree:cx.new(|cx|TreeState::new(cx)),tree_dirty:true,playback_map:vec![],followed_frame:None,follow_script:true,app_layout:(self.view_count,self.vertical_views,self.controls_visible),
            #[cfg(target_family="wasm")] viewport_height:crate::web_recovery::editor_viewport_height(),
            auto_preview_started:false,pending_script_edit:false,active_panel:Kind::Preview,sync_fields:false,message:"Frame a view, then Add keyframe. Drag tabs to dock; drag dividers to resize.".into()});
    }
    pub(super) fn story_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        #[cfg(target_family="wasm")]
        let height=f32::from(window.viewport_size().height).min(crate::web_recovery::editor_viewport_height());
        #[cfg(not(target_family="wasm"))]
        let height=f32::from(window.viewport_size().height);
        if self.editor.is_none() {
            self.init_story(window, cx);
        }
        if !self.editor.as_ref().unwrap().auto_preview_started {
            self.editor.as_mut().unwrap().auto_preview_started=true;
            let owner=cx.entity();
            window.defer(cx,move |w,cx|owner.update(cx,|v,cx| {
                if !v.editor_mode {v.editor.as_mut().unwrap().auto_preview_started=false;return;}
                if v.editor.as_ref().unwrap().doc.sections.iter().any(|s|!s.shots.is_empty()) {
                    v.story_play(false,cx);
                } else {
                    v.story_run_script(w,cx);
                }
            }));
        }
        let e = self.editor.as_mut().unwrap();
        if e.tree_dirty {
            let items = e
                .doc
                .sections
                .iter()
                .enumerate()
                .map(|(s, section)| {
                    TreeItem::new(format!("section:{s}"), section.name.clone())
                        .expanded(true)
                        .children(section.shots.iter().enumerate().map(|(i, shot)| {
                            TreeItem::new(
                                format!("shot:{s}:{i}"),
                                format!("{} · {}s + {}s", shot.name, shot.duration, shot.hold),
                            )
                        }))
                })
                .collect::<Vec<_>>();
            e.tree.update(cx, |t, cx| t.set_items(items, cx));
            e.tree_dirty = false;
        }
        if e.sync_fields {
            e.sync_fields = false;
            e.section_name.update(cx, |i, cx| {
                i.set_value(e.doc.sections[0].name.clone(), window, cx)
            });
            if let Some(shot) = e.doc.sections[0].shots.first() {
                e.name
                    .update(cx, |i, cx| i.set_value(shot.name.clone(), window, cx));
                e.duration.update(cx, |i, cx| {
                    i.set_value(shot.duration.to_string(), window, cx)
                });
                e.hold
                    .update(cx, |i, cx| i.set_value(shot.hold.to_string(), window, cx));
                e.motion = shot.movement.motion;
                e.strength = shot.movement.strength;
            }
        }
        let mode = layout_mode(
            f32::from(window.viewport_size().width),
            height,
        );
        let e = self.editor.as_mut().unwrap();
        if mode != e.layout_mode {
            let editing_script=e.pending_script_edit || e.script.read(cx).focus_handle(cx).is_focused(window)
                || (e.active_panel==Kind::Script && height+80.<f32::from(window.viewport_size().height));
            e.pending_script_edit=false;
            let active=if editing_script {Kind::Script} else {e.active_panel};
            let layout = editor_layout(
                &e.panels,
                mode,
                height,
                active,
                cx,
            );
            let ix=match active {Kind::Preview=>0,Kind::Timeline=>1,Kind::Properties=>2,Kind::Script=>3};
            let panel=panel_handle(e.panels[ix].clone()).panel_id(cx);
            let dock=e.dock.clone();
            let script=e.script.clone();
            e.dock
                .update(cx, |dock, cx| dock.set_center(layout, window, cx));
            e.layout_mode = mode;
            e.preview_active = active==Kind::Preview;
            e.zoomed_panel = None;
            window.defer(cx,move |w,cx| {
                dock.update(cx,|d,cx|d.select_panel(panel,w,cx));
                if editing_script {script.update(cx,|s,cx|s.focus(w,cx));}
            });
        }
        self.view_count = 1;
        self.active_view = 0;
        self.vertical_views = false;
        self.controls_visible = false;
        let e = self.editor.as_ref().unwrap();
        crate::touch::set_scene_input_enabled(
            e.preview_active && e.zoomed_panel.is_none_or(|kind| kind == Kind::Preview),
        );
        self.story_follow_playback(window, cx);
        self.refresh_dicom();
        self.paint(cx);
        div()
            .w_full().h(px(height))
            .flex()
            .flex_col()
            .font_family("Inter")
            .bg(rgb(0x0c1422))
            .text_color(rgb(0xe5edf7))
            .child(self.story_toolbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.editor.as_ref().unwrap().dock.clone()),
            )
            .child(div().px_2().py_1().text_xs().child(if self.busy {
                "Preparing preview…".into()
            } else if self.preparing {
                self.preparation_status.clone()
            } else {
                self.error
                    .clone()
                    .unwrap_or_else(|| self.editor.as_ref().unwrap().message.clone())
            }))
    }
    fn story_toolbar(&self,cx:&mut Context<Self>)->Div {
        let transport=if self.cinema.as_ref().is_some_and(|p|p.complete) {"Replay"} else if self.cinema.as_ref().is_some_and(|p|!p.paused) {"Pause"} else {"Resume"};
        div().min_w_0().w_full().p_1().child(TabBar::new("editor-actions").pill().small().menu(true)
            .prefix(div().flex().items_center().gap_1().pr_1()
                .child(self.button("story-back-app","Back to app",false)
                    .custom(ButtonCustomVariant::new(cx).color(rgb(0x1e4f91).into())
                        .foreground(rgb(0xe5f0ff).into()).hover(rgb(0x2867b5).into()).active(rgb(0x173e73).into()))
                    .on_click(cx.listener(|v,_,w,cx|v.story_set_editor(false,w,cx))))
                .child(self.button("story-add-keyframe","Add keyframe",true)
                    .on_click(cx.listener(|v,_,w,cx|v.story_capture(true,w,cx)))))
            .child(Tab::new().label("Preview all").on_click(cx.listener(|v,_,_,cx|v.story_play(false,cx))))
            .child(Tab::new().label(transport).disabled(self.cinema.is_none()).on_click(cx.listener(|v,_,_,cx| {
                if let Some(p)=&mut v.cinema {if p.complete {p.restart();} else {p.paused=!p.paused;}}cx.notify();
            })))
            .child(Tab::new().label("Stop").on_click(cx.listener(|v,_,_,cx|{v.stop_cinema();cx.notify();}))))
    }
    fn current_story_view(&self) -> View {
        if self.dicom_mode {
            View::Dicom
        } else if self.cutaway_view {
            View::Cutaway
        } else {
            match self.model {
                Model::Skin => View::Skin,
                Model::Skull => View::Skull,
                Model::Tissue | Model::BrainMask => View::Brain,
                _ => View::Scene,
            }
        }
    }
    fn captured_shot(&self, cx: &App) -> anyhow::Result<Shot> {
        let editor = self.editor.as_ref().unwrap();
        let mut camera = self.cameras[0];
        camera.atlas = self.atlas_enabled;
        // Capture the fitted camera actually shown, rather than an auto-fit flag
        // whose framing would change in a different dock layout or window size.
        if camera.auto_fit {
            if let Some(fit) = self.camera_fit {
                camera = fit.fit(
                    camera,
                    self.render_size[0] as f32 / self.render_size[1] as f32,
                );
            }
        }
        let mut shot = Shot::capture(
            editor.name.read(cx).value().to_string(),
            self.current_story_view(),
            camera,
        );
        shot.duration = editor.duration.read(cx).value().parse()?;
        shot.hold = editor.hold.read(cx).value().parse()?;
        shot.movement.motion = editor.motion;
        shot.movement.strength = editor.strength;
        shot.validate()?;
        Ok(shot)
    }
    fn story_capture(&mut self, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        if add
            && self
                .editor
                .as_ref()
                .unwrap()
                .doc
                .sections
                .iter()
                .map(|s| s.shots.len())
                .sum::<usize>()
                >= 512
        {
            self.editor.as_mut().unwrap().message =
                "A project supports up to 512 keyframes.".into();
            cx.notify();
            return;
        }
        if self.busy || self.mesh.is_none() {
            self.editor.as_mut().unwrap().message =
                "Wait for the preview to finish loading.".into();
            cx.notify();
            return;
        }
        match self.captured_shot(cx) {
            Ok(shot) => {
                self.stop_cinema();
                if add {
                    let e = self.editor.as_mut().unwrap();
                    let section = &mut e.doc.sections[e.section];
                    section.shots.push(shot);
                    e.selected = Some(section.shots.len() - 1);
                    e.message="Keyframe added. Its duration controls the transition from the previous shot.".into();
                    self.story_generate(window, cx);
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(shot.script()));
                    self.editor.as_mut().unwrap().message =
                        "Copied keyframe with separate movement and appearance parameters.".into();
                }
            }
            Err(e) => self.editor.as_mut().unwrap().message = format!("Cannot capture: {e:#}"),
        }
        cx.notify();
    }
    fn story_generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let e = self.editor.as_mut().unwrap();
        e.tree_dirty = true;
        let source = e.doc.script();
        e.script
            .update(cx, |input, cx| input.set_value(source, window, cx));
        if let Err(error) = draft::save(&serde_json::to_string(&e.doc).unwrap()) {
            e.message = format!("Draft could not be saved: {error}. Copy project JSON to keep it.");
        }
    }
    fn story_play(&mut self, section: bool, cx: &mut Context<Self>) {
        let e = self.editor.as_ref().unwrap();
        let result = e
            .doc
            .cues(section.then_some(e.section))
            .and_then(brain_viewer_core::cinema::Player::new);
        match result {
            Ok(player) => {
                self.stop_cinema();
                self.error = None;
                let initial=player.initial_view();
                self.cinema = Some(player);
                let e = self.editor.as_mut().unwrap();
                e.playback_map = e
                    .doc
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(s, _)| !section || *s == e.section)
                    .flat_map(|(s, sec)| (0..sec.shots.len()).map(move |i| (s, i)))
                    .collect();
                e.followed_frame = None;

                self.cinema_clock = web_time::Instant::now();
                self.animate = [false; 3];
                self.animation_enabled = [false; 3];
                self.editor.as_mut().unwrap().message =
                    "Previewing captured keyframes. Dragging pauses playback.".into();
                self.story_prime_view(initial,cx);
            }
            Err(error) => self.editor.as_mut().unwrap().message = error.to_string(),
        }
        cx.notify();
    }
    fn story_select(
        &mut self,
        section: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_cinema();
        let e = self.editor.as_mut().unwrap();
        e.section = section;
        e.selected = Some(index);
        e.playback_map = vec![(section, index)];
        e.followed_frame = None;
        let shot = e.doc.sections[section].shots[index].clone();
        e.motion = shot.movement.motion;
        e.strength = shot.movement.strength;
        for (field, value) in [
            (e.name.clone(), shot.name.clone()),
            (e.duration.clone(), shot.duration.to_string()),
            (e.hold.clone(), shot.hold.to_string()),
            (e.section_name.clone(), e.doc.sections[section].name.clone()),
        ] {
            field.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.cinema = Some(
            brain_viewer_core::cinema::Player::new(vec![brain_viewer_core::cinema::Cue::Frame(
                shot,
            )])
            .unwrap(),
        );
        self.cinema_clock = web_time::Instant::now();
        let initial=self.cinema.as_ref().and_then(|p|p.initial_view());
        self.story_prime_view(initial,cx);
        self.story_reveal_source(section,Some(index),true,window,cx);
        cx.notify();
    }
    fn story_preview(&mut self, cx: &mut Context<Self>) -> Div {
        let weak = cx.entity().downgrade();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child({
                let views=[
                    ("Scene",RequestedView::Model(Model::All,false),View::Scene),
                    ("Cutaway",RequestedView::Model(Model::All,true),View::Cutaway),
                    ("DICOM",RequestedView::Dicom,View::Dicom),
                    ("Brain",RequestedView::Model(Model::Tissue,false),View::Brain),
                    ("Skin",RequestedView::Model(Model::Skin,false),View::Skin),
                    ("Skull",RequestedView::Model(Model::Skull,false),View::Skull),
                ];
                let selected=views.iter().position(|(_,target,view)|self.requested_view.map_or(self.current_story_view()==*view,|pending|pending==*target)).unwrap_or(0);
                div().min_w_0().w_full().child(TabBar::new("editor-preview-views").pill().small().menu(true).selected_index(selected)
                    .children(views.map(|(label,view,_)|Tab::new().label(label).on_click(cx.listener(move |v,_,_,cx| {
                        v.request_view(view,cx);v.animate=[false;3];v.animation_enabled=[false;3];v.script_appearance=true;cx.notify();
                    })))))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                let _ = weak.update(cx, |v, cx| {
                                    let factor = if v.dicom_mode { 0.5 } else { 1. };
                                    let width = f32::from(bounds.size.width) * factor;
                                    let height = (f32::from(bounds.size.height) * factor
                                        - if v.dicom_mode { 24. } else { 0. })
                                    .max(64.);
                                    let scale = (v.render_budget().max_edge / width.max(height))
                                        .min(window.scale_factor());
                                    let size = [
                                        (width * scale).max(64.) as u32,
                                        (height * scale).max(64.) as u32,
                                    ];
                                    if v.render_size != size {
                                        v.render_size = size;
                                        v.dirty = true;
                                        cx.notify();
                                    }
                                });
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(if self.dicom_mode {
                        div()
                            .size_full()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .child(self.dicom_panel(0, cx))
                                    .child(self.dicom_panel(2, cx)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .child(self.dicom_panel(1, cx))
                                    .child(self.scene_panel(0, cx)),
                            )
                    } else {
                        div().size_full().flex().child(self.scene_panel(0, cx))
                    }),
            )
    }
    fn story_timeline(&self, cx: &mut Context<Self>) -> Div {
        let e = self.editor.as_ref().unwrap();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .child(
                self.button("story-add-section", "Add section", false)
                    .on_click(cx.listener(|v, _, w, cx| {
                        let e = v.editor.as_mut().unwrap();
                        e.doc.sections.push(Section {
                            name: format!("Section {}", e.doc.sections.len() + 1),
                            shots: vec![],
                        });
                        e.section = e.doc.sections.len() - 1;
                        e.selected = None;
                        let name = e.doc.sections[e.section].name.clone();
                        e.section_name.update(cx, |i, cx| i.set_value(name, w, cx));
                        v.story_generate(w, cx);
                        cx.notify();
                    })),
            )
            .child(
                self.button("story-preview-section", "Preview section", false)
                    .on_click(cx.listener(|v, _, _, cx| v.story_play(true, cx))),
            )
            .child(div().flex_1().min_h_0().child(tree(&e.tree, {
                let owner = cx.entity();
                let active_section = e.section;
                move |ix, entry, selected, _, _| {
                    let id = entry.item().id.to_string();
                    let parts = id.split(':').collect::<Vec<_>>();
                    let section = parts
                        .get(1)
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    let shot = parts.get(2).and_then(|v| v.parse::<usize>().ok());
                    let owner = owner.clone();
                    ListItem::new(ix)
                        .selected(selected)
                        .h(px(28.))
                        .pl(px(12. + entry.depth() as f32 * 16.))
                        .when(shot.is_none() && section == active_section, |row| {
                            row.bg(rgb(0x19483f))
                        })
                        .child(
                            div()
                                .text_sm()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(format!(
                                    "{}{}",
                                    if entry.is_folder() {
                                        if entry.is_expanded() { "\u{25be} " } else { "\u{25b8} " }
                                    } else {
                                        ""
                                    },
                                    entry.item().label
                                )),
                        )
                        .on_click(move |_, w, cx| {
                            owner.update(cx, |v, cx| {
                                if let Some(i) = shot {
                                    v.story_select(section, i, w, cx);
                                } else {
                                    let e = v.editor.as_mut().unwrap();
                                    e.section = section;
                                    e.selected = None;
                                    e.section_name.update(cx, |f, cx| {
                                        f.set_value(e.doc.sections[section].name.clone(), w, cx)
                                    });
                                    v.story_reveal_source(section,None,true,w,cx);
                                    cx.notify();
                                }
                            })
                        })
                }
            })))
            .child(
                div().flex().gap_1().children(
                    [
                        ("story-up", "↑", -1),
                        ("story-down", "↓", 1),
                        ("story-delete", "Delete", 0),
                    ]
                    .map(|(id, label, delta)| {
                        self.button(id, label, false)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                let e = v.editor.as_mut().unwrap();
                                if let Some(i) = e.selected {
                                    let shots = &mut e.doc.sections[e.section].shots;
                                    if delta == 0 {
                                        shots.remove(i);
                                        e.selected = None;
                                    } else {
                                        let to = (i as isize + delta)
                                            .clamp(0, shots.len() as isize - 1)
                                            as usize;
                                        shots.swap(i, to);
                                        e.selected = Some(to);
                                    }
                                    v.story_generate(w, cx);
                                    cx.notify();
                                }
                            }))
                    }),
                ),
            )
    }
    fn story_properties(&self, cx: &mut Context<Self>) -> Div {
        let e = self.editor.as_ref().unwrap();
        let fields = [
            ("Section", e.section_name.clone()),
            ("Shot name", e.name.clone()),
            ("Transition duration (seconds)", e.duration.clone()),
            ("Shot length (seconds)", e.hold.clone()),
        ];
        div().size_full().child(div().id("story-property-scroll").size_full().overflow_y_scroll().flex().flex_col().gap_2().p_2()
            .children(fields.into_iter().map(|(label,input)|div().flex().flex_col().gap_1().child(label).child(Input::new(&input))))
            .child(self.button("story-apply","Apply names & timing",true).on_click(cx.listener(|v,_,w,cx|{
                let result=v.captured_shot(cx);
                match result {Ok(shot)=>{
                    let e=v.editor.as_mut().unwrap();let name=e.section_name.read(cx).value().to_string();
                    if name.trim().is_empty() {e.message="Section name cannot be empty".into();} else {
                        e.doc.sections[e.section].name=name;
                        if let Some(i)=e.selected {let stored=&mut e.doc.sections[e.section].shots[i];stored.name=shot.name;stored.duration=shot.duration;stored.hold=shot.hold;}
                        v.story_generate(w,cx);
                    }
                },Err(err)=>v.editor.as_mut().unwrap().message=err.to_string()};cx.notify();
            })))
            .child(div().mt_2().child("Movement"))
            .child(div().text_xs().child("Camera direction continues moving during the shot, even when captured angles match."))
            .child(div().flex().flex_wrap().gap_1()
.children(Motion::ALL.into_iter().enumerate().map(|(i,motion)|self.button(("story-motion",i),motion.label(),e.motion==motion).on_click(cx.listener(move |v,_,w,cx|v.story_set_motion(motion,w,cx))))))
            .child(div().flex().items_center().gap_1()
                .child(self.button("story-motion-less","−",false).on_click(cx.listener(|v,_,_,cx|{let e=v.editor.as_mut().unwrap();e.strength=(e.strength-0.1).max(0.05);cx.notify();})))
                .child(format!("Strength {:.0}%",e.strength*100.))
                .child(self.button("story-motion-more","+",false).on_click(cx.listener(|v,_,_,cx|{let e=v.editor.as_mut().unwrap();e.strength=(e.strength+0.1).min(1.);cx.notify();}))))
            .child(self.button("story-preview-motion","Preview camera motion",false).on_click(cx.listener(|v,_,_,cx|v.story_preview_motion(cx))))
            .child(self.button("story-direct-section","Apply camera direction to section",false).on_click(cx.listener(|v,_,w,cx|v.story_direct_section(w,cx))))
            .when(self.model==Model::All && !self.cutaway_view,|view|view.child(div().flex().items_center().gap_1()
                .child(self.button("story-peel-less","Cut −",false).on_click(cx.listener(|v,_,_,cx|{v.cameras[0].cutaway_percent=(v.cameras[0].cutaway_percent-5.).max(0.);v.manual_change(cx);})))
                .child(format!("{:.0}%",self.cameras[0].cutaway_percent))
                .child(self.button("story-peel-more","Cut +",false).on_click(cx.listener(|v,_,_,cx|{v.cameras[0].cutaway_percent=(v.cameras[0].cutaway_percent+5.).min(100.);v.manual_change(cx);})))
            ))
            .child(div().text_xs().child("Drag to orbit; shift-drag to pan; scroll to zoom. In Cutaway, left-drag slices and right-drag rotates."))
            .when(self.cutaway_view,|view|view.child(div().flex().flex_wrap().gap_1().children(Quarter::ALL.into_iter().enumerate().map(|(i,quarter)|self.button(("story-quarter",i),quarter.label(),self.cameras[0].slice.is_some_and(|c|c.quarter==quarter)).on_click(cx.listener(move |v,_,_,cx|{
                if let Some(cut)=&mut v.cameras[0].slice {cut.quarter=quarter;}v.manual_change(cx);
            }))))))
            .when(self.cutaway_view,|view|view.child(self.button("story-slice-tool",if self.slice_tool {"Drag: slice"} else {"Drag: rotate"},false).on_click(cx.listener(|v,_,_,cx|{v.slice_tool=!v.slice_tool;cx.notify();}))))
            .child(self.button("story-update-move","Update selected movement",false).on_click(cx.listener(|v,_,w,cx|v.story_update_part(true,w,cx))))
            .child(div().mt_2().child("Appearance"))
            .child(div().flex().flex_wrap().gap_1().children([("story-model","Model",Surface::Model),("story-mri","DICOM",Surface::Dicom),("story-both","Both",Surface::Both)].map(|(id,label,surface)|self.button(id,label,self.cameras[0].slice.is_some_and(|s|s.surface==surface)).on_click(cx.listener(move |v,_,_,cx|{
                if let Some(cut)=&mut v.cameras[0].slice {cut.surface=surface;}v.manual_change(cx);
            })))))
            .child(self.button("story-atlas",if self.atlas_enabled {"Atlas colors: on"} else {"Atlas colors: off"},self.atlas_enabled).on_click(cx.listener(|v,_,_,cx|{v.atlas_enabled=!v.atlas_enabled;v.dicom_last_cut=None;v.manual_change(cx);})))
            .child(self.button("story-opacity",if self.cameras[0].models[1].ghost>0. {"Skin opacity: 50%"} else {"Skin opacity: 100%"},false).on_click(cx.listener(|v,_,_,cx|{let ghost=&mut v.cameras[0].models[1].ghost;*ghost=if *ghost>0. {0.} else {1.};v.manual_change(cx);})))
            .child(self.button("story-update-look","Update selected appearance",false).on_click(cx.listener(|v,_,w,cx|v.story_update_part(false,w,cx)))))
    }
    fn story_update_part(&mut self, movement: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.captured_shot(cx) {
            Ok(shot) => {
                let e = self.editor.as_mut().unwrap();
                if let Some(i) = e.selected {
                    let stored = &mut e.doc.sections[e.section].shots[i];
                    if movement {
                        stored.movement = shot.movement;
                    } else {
                        stored.appearance = shot.appearance;
                    }
                    self.story_generate(window, cx);
                }
            }
            Err(error) => self.editor.as_mut().unwrap().message = error.to_string(),
        };
        cx.notify();
    }
    fn story_script(&self, cx: &mut Context<Self>) -> Div {
        let e = self.editor.as_ref().unwrap();
        div().size_full().flex().flex_col().gap_1().p_1()
            .child(div().flex().flex_wrap().gap_1()
                .child(self.button("story-follow-script",if e.follow_script {"Follow: on"} else {"Follow: off"},e.follow_script).on_click(cx.listener(|v,_,_,cx|{
                    let e=v.editor.as_mut().unwrap();e.follow_script=!e.follow_script;e.followed_frame=None;cx.notify();
                })))
                .child(self.button("story-director-demo","Director demo",false).on_click(cx.listener(|v,_,w,cx|{
                    let e=v.editor.as_mut().unwrap();
                    e.script.update(cx,|s,cx|s.set_value(include_str!("../../../scripts/cinema-demo/director.js"),w,cx));
                    e.message="Loading director demo sections and keyframes.".into();
                    v.story_run_script(w,cx);
                })))
                .child(self.button("story-generate","Generate script",false).on_click(cx.listener(|v,_,w,cx|{v.story_generate(w,cx);cx.notify();})))
                .child(self.button("story-copy-script","Copy script",false).on_click(cx.listener(|v,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(v.editor.as_ref().unwrap().script.read(cx).value().to_string()));v.editor.as_mut().unwrap().message="Copied executable sequence(api) script.".into();cx.notify();})))
                .when(cfg!(target_family="wasm") || cfg!(all(feature="scripting",not(target_os="android"))),|row|row.child(self.button("story-run-script","Run script",false).on_click(cx.listener(|v,_,w,cx|v.story_run_script(w,cx)))))
                .child(self.button("story-copy-project","Copy project JSON",false).on_click(cx.listener(|v,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(serde_json::to_string_pretty(&v.editor.as_ref().unwrap().doc).unwrap()));v.editor.as_mut().unwrap().message="Copied editable project JSON. Use Paste project to restore it.".into();cx.notify();})))
                .child(self.button("story-paste-project","Paste project",false).on_click(cx.listener(|v,_,w,cx|v.story_paste_project(w,cx)))))
            .child(div().flex_1().min_h_0().overflow_hidden()
                .capture_any_mouse_down(cx.listener(|v,_,_,_| {
                    let e=v.editor.as_mut().unwrap();e.active_panel=Kind::Script;e.pending_script_edit=true;
                }))
                .child(Editor::new(&e.script)))
    }
    fn story_run_script(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let source = self
            .editor
            .as_ref()
            .unwrap()
            .script
            .read(cx)
            .value()
            .to_string();
        self.error = None;
        #[cfg(target_family = "wasm")]
        self.start_browser_demo(Some(source.clone()), cx);
        #[cfg(all(
            feature = "scripting",
            not(any(target_family = "wasm", target_os = "android"))
        ))]
        {
            let run = (|| -> anyhow::Result<std::path::PathBuf> {
                let root = std::env::temp_dir()
                    .join("visible-dave-editor")
                    .join(std::process::id().to_string());
                std::fs::create_dir_all(&root)?;
                std::fs::write(root.join("timeline.js"), &source)?;
                std::fs::write(
                    root.join("main.js"),
                    include_str!("../../../scripts/cinema-demo/main.js"),
                )?;
                Ok(root.join("main.js"))
            })();
            match run {
                Ok(path) => self.start_script(&path, _window, cx),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        let _ = source;
        cx.notify();
    }
    pub(super) fn story_sync_script(
        &mut self,
        player: &brain_viewer_core::cinema::Player,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        let Some(doc) = player.storyboard() else {
            e.message =
                "Script is playing. Positional commands cannot be imported as captured keyframes."
                    .into();
            return;
        };
        let count = doc.sections.iter().map(|s| s.shots.len()).sum::<usize>();
        e.message = format!(
            "Script loaded: {} sections, {count} keyframes.",
            doc.sections.len()
        );
        e.doc = doc;
        e.tree_dirty = true;
        e.playback_map = e
            .doc
            .sections
            .iter()
            .enumerate()
            .flat_map(|(s, sec)| (0..sec.shots.len()).map(move |i| (s, i)))
            .collect();
        e.followed_frame = None;
        e.section = 0;
        e.selected = Some(0);
        e.sync_fields = true;
        if let Err(error) = draft::save(&serde_json::to_string(&e.doc).unwrap()) {
            e.message = format!("Keyframes loaded; draft could not be saved: {error}");
        }
        cx.notify();
    }
}

// Locate named options in the current text, so edits do not invalidate stored lines.
// Dynamic helpers can produce several frames from one named call.
fn prefer_skin_opening(doc:&mut Storyboard)->bool {
    if doc.sections.len()!=7 {return false;}
    let section=&mut doc.sections[0];
    if section.name!="01 / Establish the head" || section.shots.len()!=2 {return false;}
    let expected=[("Quiet approach",Motion::PushIn),("Rising orbit",Motion::Crane)];
    if !section.shots.iter().zip(expected).all(|(shot,(name,motion))|
        shot.name==name && shot.view==View::Scene && shot.movement.cutaway==0. && shot.movement.motion==motion) {return false;}
    for shot in &mut section.shots {shot.view=View::Skin;}
    true
}

fn script_names(source: &str) -> Vec<(String,std::ops::Range<usize>)> {
    let mut names=vec![];
    for (start,_) in source.match_indices("name") {
        if start>0 && source.as_bytes()[start-1].is_ascii_alphanumeric() {continue;}
        let mut pos=start+4;
        if matches!(source.as_bytes().get(pos),Some(b'"'|b'\'')) {pos+=1;}
        while source.as_bytes().get(pos).is_some_and(u8::is_ascii_whitespace) {pos+=1;}
        if source.as_bytes().get(pos)!=Some(&b':') {continue;}
        pos+=1;
        while source.as_bytes().get(pos).is_some_and(u8::is_ascii_whitespace) {pos+=1;}
        let Some(&quote)=source.as_bytes().get(pos) else {continue;};
        if quote!=b'"' && quote!=b'\'' {continue;}
        let begin=pos;pos+=1;
        let mut value=String::new();let mut escaped=false;
        for (delta,ch) in source[pos..].char_indices() {
            if escaped {value.push(match ch {'n'=>'\n','r'=>'\r','t'=>'\t',other=>other});escaped=false;}
            else if ch=='\\' {escaped=true;}
            else if ch as u32==quote as u32 {
                let end=pos+delta+1;
                if quote==b'"' {if let Ok(decoded)=serde_json::from_str::<String>(&source[begin..end]) {value=decoded;}}
                names.push((value,begin..end));break;
            } else {value.push(ch);}
        }
    }
    names
}

#[cfg(test)]
mod source_tests {
    #[test]
    fn upgrades_only_the_old_director_opening_to_skin() {
        use super::*;
        let mut doc=Storyboard::default();
        doc.sections=(0..7).map(|i|Section{name:format!("Section {i}"),shots:vec![]}).collect();
        doc.sections[0].name="01 / Establish the head".into();
        for (name,motion) in [("Quiet approach",Motion::PushIn),("Rising orbit",Motion::Crane)] {
            let mut shot=Shot::capture(name.into(),View::Scene,Camera::default());
            shot.movement.cutaway=0.;shot.movement.motion=motion;
            doc.sections[0].shots.push(shot);
        }
        let mut custom=doc.clone();custom.sections[0].shots[0].movement.cutaway=30.;
        assert!(!prefer_skin_opening(&mut custom));
        assert!(prefer_skin_opening(&mut doc));
        assert!(doc.sections[0].shots.iter().all(|s|s.view==View::Skin));
        assert!(!prefer_skin_opening(&mut doc));
    }
    use super::script_names;
    #[test]
    fn locates_named_options_with_both_quote_styles_and_utf8_byte_ranges() {
        let source="// heading\nsection({ name: 'Opening' }, () => {shot({\"name\": \"Brain 🧠\"}); orbit({name:'It\\'s a reveal'});});";
        let names=script_names(source);
        assert_eq!(names.iter().map(|(n,_)|n.as_str()).collect::<Vec<_>>(),vec!["Opening","Brain 🧠","It's a reveal"]);
        assert_eq!(&source[names[1].1.clone()],"\"Brain 🧠\"");
        assert!(script_names("const filename='ignored'; shot({name: dynamic});").is_empty());
    }
}

#[cfg(target_family = "wasm")]
mod draft {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(
        inline_js = "export function readStoryDraft(){try{return localStorage.getItem('visible-dave-storyboard-v1')}catch{return null}} export function writeStoryDraft(text){localStorage.setItem('visible-dave-storyboard-v1',text)}"
    )]
    extern "C" {
        #[wasm_bindgen(js_name=readStoryDraft)]
        pub fn load() -> Option<String>;
        #[wasm_bindgen(catch,js_name=writeStoryDraft)]
        fn write(text: &str) -> Result<(), JsValue>;
    }
    pub fn save(text: &str) -> anyhow::Result<()> {
        write(text).map_err(|e| anyhow::anyhow!(format!("{e:?}")))
    }
}
#[cfg(not(target_family = "wasm"))]
mod draft {
    fn path() -> std::path::PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".local/share"))
            })
            .unwrap_or_else(std::env::temp_dir)
            .join("VisibleDave")
            .join("storyboard-v1.json")
    }
    pub fn load() -> Option<String> {
        std::fs::read_to_string(path()).ok()
    }
    pub fn save(text: &str) -> anyhow::Result<()> {
        let path = path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, text)?;
        Ok(())
    }
}
