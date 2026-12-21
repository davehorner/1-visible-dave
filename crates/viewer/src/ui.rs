#[path = "script_editor.rs"]
mod script_editor;
#[path="music_page.rs"]
mod music_page;
#[path="session_views.rs"]
mod session_views;
#[cfg(feature="pd-editor")]
#[path="live_pd.rs"]
mod live_pd;
#[cfg(feature="pd-editor")]
#[path="pd_play.rs"]
mod pd_play;
#[path="connection_monitor.rs"]
mod connection_monitor;
use session_views::Page;
#[cfg(feature="pd-editor")]
#[path="music_dock.rs"]
mod music_dock;
#[cfg(feature="pd-editor")]
#[path="vu_monitor.rs"]
mod vu_monitor;
#[cfg(all(feature="pd-editor",not(target_family="wasm")))]
#[path="pd_audit.rs"]
pub(crate) mod pd_audit;
#[path = "dicom_ui.rs"]
mod dicom_ui;
#[path = "atlas_ui.rs"]
mod atlas_ui;
#[path="story_editor.rs"]
mod story_editor;
#[path="atlas_tour.rs"]
mod atlas_tour;
use brain_viewer_core::cutaway::{Cutaway, Quarter, Surface};
use brain_viewer_core::{Camera, Mesh, Model, Renderer};
use gpui::{img, prelude::*, *};
use gpui_kit::component::{button::{Button, ButtonVariants, ButtonCustomVariant}, Sizable, Selectable, Disableable};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RequestedView { Model(Model, bool), Dicom, Exploded }
impl RequestedView {
    fn label(self) -> &'static str {match self {
        Self::Exploded=>"Exploded",Self::Dicom=>"DICOM",Self::Model(_,true)=>"Cutaway",Self::Model(model,false)=>match model {
            Model::All=>"Scene",Model::Skin=>"Skin",Model::Skull=>"Skull",Model::Tissue=>"Brain",Model::BrainMask=>"Mask",Model::AtlasRegion(_)=>"Tour",
        }
    }}
    #[cfg(target_family="wasm")]
    fn query(self) -> &'static str {match self {
        Self::Exploded=>"exploded",Self::Dicom=>"dicom",Self::Model(_,true)=>"cutaway",Self::Model(model,false)=>match model {
            Model::All=>"scene",Model::Skin=>"skin",Model::Skull=>"skull",Model::Tissue=>"brain",Model::BrainMask=>"mask",Model::AtlasRegion(_)=>"tour",
        }
    }}
}

pub struct Viewer {
    #[cfg(feature="pd-editor")]
    pd_cue: Option<e_midi::session::ApplicationCue>,
    #[cfg(feature="pd-editor")]
    pd_pending: Option<(gpui_pd::playback::Playback, f64)>,
    presentation_sync: session_views::PresentationSync,
    pending_page: Option<Page>,
    #[cfg(feature="scan")]
    scan: Option<Entity<crate::scan::Chamber>>,
    #[cfg(feature="scan")]
    atlas_printer: Option<Entity<crate::scan::printer::Printer>>,
    tour_picker:Option<Entity<atlas_tour::StructurePicker>>,
    tour_show_all:bool,
    tour_mri:atlas_tour::TourMri,
    tour_elapsed:f32,
    tour_clock:web_time::Instant,
    tour_playing:bool,
    editor_mode:bool,
    editor:Option<story_editor::Workspace>,
    script_appearance:bool,
    model: Model,
    qr: Entity<crate::qr_ui::QrUi>,
    ble_dialog:bool,
    connection_monitor:connection_monitor::Monitor,
    music_mode:bool,
    pd_mode:bool,
    #[cfg(feature="pd-editor")]
    pd_workspace:Option<Entity<gpui_pd::Workspace>>,
    #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
    pd_native_host:Option<std::rc::Rc<gpui_pd::native_host::NativeHost>>,
    #[cfg(feature="pd-editor")]
    music_dock:Option<music_dock::MusicDock>,
    #[cfg(feature="pd-editor")]
    vu_monitor:Entity<vu_monitor::VuMonitor>,
    #[cfg(feature="pd-editor")]
    vu_visible:bool,
    music_tree:Entity<gpui_kit::component::tree::TreeState>,
    music_tree_choice:Option<usize>,
    music_queue:music_page::MusicQueue,
    music_connection_key:String,
    music_connection_events:u64,
    requested_view: Option<RequestedView>,
    loading: bool,
    load_task: Option<Task<()>>,
    preparation_task: Option<Task<()>>,
    cutaway_view: bool,
    exploded_view: bool,
    exploded_portrait: bool,
    exploded_player: Option<brain_viewer_core::cinema::Player>,
    exploded_clock: web_time::Instant,
    dicom_mode: bool,
    slice_volume: Option<Arc<brain_viewer_core::cutaway::SliceVolume>>,
    dicom_world_bounds: [[f32;3];2],
    dicom_bounds: [[f32;4];3],
    dicom_images: [Option<Arc<RenderImage>>;3],
    dicom_image_sizes: [[u32;2];3],
    dicom_last_cut: Option<[u32;3]>,
    dicom_drag: Option<usize>,
    atlas_enabled: bool,
    atlas_selection: Option<u8>,
    atlas_press: Option<(usize,[f32;2])>,
    drag_buttons: crate::drag::Buttons,
    slice_tool: bool,
    cinema: Option<brain_viewer_core::cinema::Player>,
    cinema_clock: web_time::Instant,
    transition_image: Option<Arc<RenderImage>>,
    transition_started: Option<web_time::Instant>,
    script_loading: bool,
    script_generation: u64,
    script_source: Option<String>,
    script_editor: Option<Entity<gpui_kit::base::input::EditorState>>,
    script_editor_open: bool,
    script_editor_was_paused: bool,
    script_editor_error: Option<String>,
    script_edit_path: Option<std::path::PathBuf>,
    #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
    shell_session: Option<crate::scripting::Session>,
    #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
    script_path: Option<std::path::PathBuf>,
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
    renderer: Option<Renderer>,
    camera_fit: Option<brain_viewer_core::renderer::CameraFit>,
    last_animation_tick: web_time::Instant,
    render_mode: crate::render_mode::RenderMode,
    render_menu: bool,
    phone_preview: bool,
    images: [Option<Arc<RenderImage>>; 3],
    retired_images: Vec<Arc<RenderImage>>,
    busy: bool,
    preparing: bool,
    preparation_status: String,
    prepared_threshold: Option<u32>,
    dirty: bool,
    error: Option<String>,
    details: String,
    last_pointer: Option<Point<Pixels>>,
    mesh: Option<Arc<Mesh>>,
    view_cache: brain_viewer_core::view_cache::ViewCache,
    threshold_percent: f32,
    export_status: Option<String>,
    export_after_load: bool,
    show_controls: bool,
    controls_visible: bool,
    music: crate::music::Player,
    music_menu: bool,
    header_bottom: f32,
    page_scroll: ScrollHandle,
    view_nav_scroll: ScrollHandle,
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
        #[cfg(target_family="wasm")]
        let pd_mode=cfg!(feature="pd-editor")&&web_sys::window().and_then(|w|w.location().search().ok()).is_some_and(|q|q.trim_start_matches('?').split('&').any(|p|p.split('=').next()==Some("pd")));
        #[cfg(not(target_family="wasm"))]
        let pd_mode=cfg!(feature="pd-editor")&&std::env::args().any(|v|v=="--pd");
        #[cfg(target_family="wasm")]
        let music_mode=web_sys::window().and_then(|w|w.location().search().ok()).is_some_and(|q|q.trim_start_matches('?').split('&').any(|p|p.split('=').next()==Some("music")));
        #[cfg(not(target_family="wasm"))]
        let music_mode=std::env::args().any(|v|v=="--music");
        #[cfg(target_family="wasm")]
        let editor_mode=web_sys::window().and_then(|w|w.location().search().ok()).is_some_and(|q|q.trim_start_matches('?').split('&').any(|p|p.split('=').next()==Some("editor")));
        #[cfg(not(target_family="wasm"))]
        let editor_mode=std::env::args().any(|v|v=="--editor");
        #[cfg(target_family = "wasm")]
        let initial_model = Model::from_query(
            &web_sys::window()
                .and_then(|w| w.location().search().ok())
                .unwrap_or_default(),
        );
        #[cfg(not(target_family = "wasm"))]
        let initial_model = if std::env::args().any(|a|a=="--tour") {Model::AtlasRegion(brain_viewer_core::atlas::ALL_NO_BROAD_TISSUE)} else {crate::native_mesh::selection().0};
        #[cfg(target_family = "wasm")]
        let cutaway_view = Cutaway::from_query(&web_sys::window().and_then(|w|w.location().search().ok()).unwrap_or_default());
        #[cfg(not(target_family = "wasm"))]
        let cutaway_view = std::env::args().any(|v|v=="--cutaway-view");
        #[cfg(target_family="wasm")]
        let dicom_mode=Cutaway::dicom_from_query(&web_sys::window().and_then(|w|w.location().search().ok()).unwrap_or_default());
        #[cfg(not(target_family="wasm"))]
        let dicom_mode=std::env::args().any(|v|v=="--dicom-view");
        let cutaway_view=cutaway_view || dicom_mode;
        #[cfg(target_family="wasm")]
        let exploded_view=web_sys::window().and_then(|w|w.location().search().ok()).is_some_and(|q|q.trim_start_matches('?').split('&').any(|f|f.split('=').next()==Some("exploded")));
        #[cfg(not(target_family="wasm"))]
        let exploded_view=std::env::args().any(|arg|arg=="--exploded-view");
        let initial_model = if cutaway_view || exploded_view { Model::All } else { initial_model };
        #[cfg(target_family = "wasm")]
        let phone_preview = crate::web_worker::phone_preview();
        #[cfg(not(target_family = "wasm"))]
        let phone_preview = false;
        let base = Camera {
            auto_fit:matches!(initial_model,Model::AtlasRegion(_)),
            slice: cutaway_view.then(||Cutaway {height:dicom_mode.then_some(0.),..Default::default()}),
            zoom: if matches!(initial_model,Model::AtlasRegion(_)) {0.25} else if matches!(initial_model, Model::All | Model::Skin | Model::Skull) {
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
        let qr=cx.new(crate::qr_ui::QrUi::new);
        #[cfg(feature="pd-editor")]
        let vu_monitor=cx.new(|_|vu_monitor::VuMonitor::new());
        #[cfg(feature="pd-editor")]
        cx.subscribe(&vu_monitor,|this,_,event,cx|{
            match event{
                vu_monitor::Event::Close=>{this.vu_visible=false;this.refresh_pd_view_menu(cx);},
                vu_monitor::Event::Mute=>this.mute_vu_source(cx),
                vu_monitor::Event::Volume(volume)=>this.volume_vu_source(*volume,cx),
            }cx.notify();
        }).detach();
        let music_tree=cx.new(|cx|gpui_kit::component::tree::TreeState::new(cx).items(Self::music_tree_items()));
        cx.subscribe(&qr,|this,_,event,cx| {
            #[cfg(target_family="wasm")]
            if let crate::qr_ui::Event::PrepareAudio=event {this.music.warm_audio();}
            #[cfg(not(target_family="wasm"))]
            if let crate::qr_ui::Event::Host=event {this.music.start_network(e_midi::network::Options::host());}
            if let crate::qr_ui::Event::Join(pairing)=event {
                #[cfg(not(target_family="wasm"))]
                crate::qr_pairing::remember(pairing.clone());
                #[cfg(not(target_family="wasm"))]
                if let Some(endpoint)=&pairing.native {this.music.start_network(e_midi::network::Options::join(Some(endpoint.clone())));}
                #[cfg(target_family="wasm")]
                if pairing.browser.is_some() {if let Ok(link)=pairing.link() {this.music.leave_network();crate::qr_ui::web::join_link(&link);this.music.join_groups();}}
            }
            cx.notify();
        }).detach();
        let mut viewer = Self {
            #[cfg(feature="scan")]
            scan: None,
            #[cfg(feature="scan")]
            atlas_printer: None,
            tour_picker:None,tour_show_all:false,tour_mri:Default::default(),
            tour_elapsed:0.,tour_clock:web_time::Instant::now(),tour_playing:true,
            editor_mode,editor:None,script_appearance:false,
            model: initial_model,
            qr,
            ble_dialog:false,
            connection_monitor:Default::default(),
            music_mode,pd_mode,
            #[cfg(feature="pd-editor")]
            pd_workspace:None,
            #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
            pd_native_host:None,
            #[cfg(feature="pd-editor")]
            music_dock:None,
            #[cfg(feature="pd-editor")]
            vu_monitor,
            #[cfg(feature="pd-editor")]
            vu_visible:false,
            #[cfg(feature="pd-editor")]
            pd_cue: None,
            #[cfg(feature="pd-editor")]
            pd_pending: None,
            presentation_sync:Default::default(),pending_page:None,
            music_tree,music_tree_choice:None,music_queue:music_page::MusicQueue::default(),music_connection_key:String::new(),music_connection_events:0,
            requested_view: None,
            loading: false,
            load_task: None,
            preparation_task: None,
            cutaway_view,
            exploded_view,
            exploded_portrait: phone_preview,
            exploded_player: None,
            exploded_clock: web_time::Instant::now(),
            dicom_mode,
            slice_volume:None,
            dicom_world_bounds:[[-1.;3],[1.;3]],
            dicom_bounds:[[0.;4];3],
            dicom_images:std::array::from_fn(|_|None),
            dicom_image_sizes:[[256;2];3],
            dicom_last_cut:None,
            dicom_drag:None,
            atlas_enabled:true,
            atlas_selection:None,
            atlas_press:None,
            drag_buttons:Default::default(),
            slice_tool: true,
            cinema: None,
            cinema_clock: web_time::Instant::now(),
            transition_image: None,
            transition_started: None,
            script_loading: false,
            script_generation: 0,
            script_source:None,
            script_editor:None,
            script_editor_open:false,
            script_editor_was_paused:false,
            script_editor_error:None,
            script_edit_path:None,
            #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
            shell_session: None,
            #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
            script_path: None,
            cameras,
            active_view: 0,
            view_count: 1,
            vertical_views: false,
            panel_extent: 120.,
            render_size: [1000, 720],
            animate: [!dicom_mode; 3],
            animation_enabled: [!dicom_mode; 3],
            last_interaction: [None; 3],
            resuming: [false; 3],
            animation_bases: cameras,
            animation_started: [web_time::Instant::now(); 3],
            rendering: false,
            generation: 0,
            touches: std::array::from_fn(|_| crate::touch::Tracker::default()),
            renderer: None,
            camera_fit: None,
            last_animation_tick: web_time::Instant::now(),
            render_mode: crate::render_mode::RenderMode::load(),
            render_menu: false,
            phone_preview,
            view_cache: brain_viewer_core::view_cache::ViewCache::for_previews(phone_preview || cfg!(target_os="android")),
            images: std::array::from_fn(|_| None),
            retired_images: Vec::new(),
            busy: false,
            preparing: false,
            preparation_status: String::new(),
            prepared_threshold: None,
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
            page_scroll:ScrollHandle::new(),
            view_nav_scroll:ScrollHandle::new(),
            #[cfg(target_family = "wasm")]
            last_snapshot: web_time::Instant::now(),
            #[cfg(target_os = "android")]
            last_export: crate::export::latest_android_export(),
            webp_size: 3,
            #[cfg(target_family = "wasm")]
            clipboard_export: None,
        };
        #[cfg(target_family = "wasm")]
        if let Some((model, cameras, enabled, active, controls, threshold, webp_size)) = if editor_mode {None} else {crate::web_recovery::restore()} {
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
        if cutaway_view {
            viewer.model = Model::All;
            for camera in &mut viewer.cameras { let slice=camera.slice.get_or_insert_with(Cutaway::default); if dicom_mode {slice.height.get_or_insert(0.);} }
        }
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(poll_ms) = this.update(cx, |this, _| {
                    #[cfg(feature="pd-editor")]
                    if this.pd_workspace.is_some() && this.pd_cue.is_some() {return 8;}
                    this.render_budget().frame_ms.min(50)
                }) else { break; };
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(poll_ms))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        this.poll_session_view(cx);
                        #[cfg(all(feature="pd-editor",any(debug_assertions,feature="pd-timing"),not(target_family="wasm")))]
                        {
                            if pd_audit::pending(){cx.notify();}
                            this.poll_probe();
                        }
                        if this.music_mode || this.pd_mode {this.poll_music(cx);return;}
                        this.follow_requested_view(cx);
                        crate::touch::set_popup_open(gpui_kit::base::GlobalState::is_in_deferred_context(cx));
                        #[cfg(target_family="wasm")]
                        this.story_poll_viewport(cx);
                        this.tick_exploded(cx);
                        this.tick_atlas_tour(cx);
                        this.tick_cinema(cx);
                        this.poll_music(cx);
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
                                    let (_,offset,source)=this.presentation_sync.phase[i]
                                        .filter(|(at,_,_)| *at==this.animation_started[i])
                                        .unwrap_or((this.animation_started[i],0.,i));
                                    let elapsed = this.animation_started[i].elapsed().as_secs_f32()+offset;
                                    let phase = elapsed
                                        / (crate::animation::TOUR_SECONDS * (1. + source as f32 * 0.17));
                                    let mut camera = if this.cutaway_view && !this.dicom_mode {
                                        crate::animation::cutaway_tour(this.animation_bases[i], elapsed)
                                    } else {crate::animation::tour(this.animation_bases[i], phase, source)};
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
        if exploded_view {viewer.apply_exploded_layout(phone_preview);}
        if editor_mode {viewer.animate=[false;3];viewer.animation_enabled=[false;3];viewer.view_count=1;}
        #[cfg(feature="scan")]
        if crate::scan_start_requested() {
            viewer.scan=Some(cx.new(crate::scan::Chamber::new));
            return viewer;
        }
        if !editor_mode&&!music_mode&&!pd_mode {viewer.load(viewer.model, cx);}
        viewer
    }
    #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
    pub(crate) fn start_script(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_dicom();
        match crate::scripting::load(path, window, cx) {
            Ok((session, player)) => {
                log::info!("Cinema script loaded: {}", path.display());
                self.script_editor_open=false;
                self.script_editor=None;
                self.script_editor_error=None;
                self.script_path = Some(path.to_path_buf());
                self.shell_session = Some(session);
                if self.editor_mode {self.story_sync_script(&player,cx);}
                let initial=player.initial_view();
                self.cinema = Some(player);
                self.cinema_clock = web_time::Instant::now();
                self.active_view = 0;
                self.animate = [false; 3];
                self.animation_enabled = [false; 3];
                self.error = None;
                if self.editor_mode {self.story_prime_view(initial,cx);}
                else if self.renderer.is_none() && !self.busy {
                    self.cutaway_view=false;
                    for camera in &mut self.cameras {camera.slice=None;}
                    self.load(Model::All,cx);
                }
                self.prepare_views(cx);
            }
            Err(error) => {if let Some(player)=&mut self.cinema {player.paused=true;} self.script_editor_error=Some(format!("{error:#}")); self.error = Some(format!("Cinema script: {error:#}"));},
        }
        cx.notify();
    }
    fn clear_transition(&mut self) {
        if let Some(image)=self.transition_image.take() {
            if !self.images.iter().flatten().any(|current|Arc::ptr_eq(current,&image)) {
                self.retired_images.push(image);
            }
        }
        self.transition_started=None;
    }
    fn stop_cinema(&mut self) {
        self.clear_transition();
        self.script_generation += 1;
        self.script_loading = false;
        self.cinema = None;
        #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
        { self.shell_session = None; }
    }
    fn tick_cinema(&mut self, cx: &mut Context<Self>) {
        let now = web_time::Instant::now();
        let dt = now.duration_since(self.cinema_clock).as_secs_f64();
        self.cinema_clock = now;
        if self.cinema.as_ref().is_some_and(|player|player.paused) && self.transition_image.is_some() {
            if let Some(start)=&mut self.transition_started {
                *start += std::time::Duration::from_secs_f64(dt);
            }
            return;
        }
        if self.transition_image.is_some() {
            if self.transition_started.is_some_and(|start|start.elapsed().as_secs_f32()>=0.7) {
                self.clear_transition();
                cx.notify();
            } else {
                cx.notify();
                return;
            }
        }
        let Some(player) = self.cinema.as_mut() else { return; };
        let was_complete = player.complete;
        let previous_cycle=player.cycle;
        let action = player.tick(dt, self.busy || self.requested_view.is_some() || self.script_loading || self.renderer.is_none(), self.cameras[0]);
        if player.cycle!=previous_cycle {log::info!("Cinema loop completed: {}",player.cycle);}
        if player.complete && !was_complete { log::info!("Cinema script completed"); cx.notify(); }
        use brain_viewer_core::cinema::Action;
        match action {
            Ok(Some(Action::Dicom)) => {
                self.requested_view=Some(RequestedView::Dicom);
                self.follow_requested_view(cx);
            },
            Ok(Some(Action::View(model, cutaway))) => {
                log::info!("Cinema view: {model:?}, cutaway={cutaway}");
                self.requested_view=Some(RequestedView::Model(model,cutaway));
                self.follow_requested_view(cx);
            }
            Ok(Some(Action::Camera(camera))) => { self.cameras[0]=camera; self.change(cx); }
            Ok(Some(Action::FrameCamera(camera)))=>{self.script_appearance=true;self.atlas_enabled=camera.atlas;self.atlas_selection=None;self.cameras[0]=camera;self.dicom_last_cut=None;self.change(cx);}
            Ok(Some(Action::Surface(surface))) => {
                log::info!("Cinema surface: {surface:?}");
                if self.cameras[0].slice.is_some_and(|slice|slice.surface!=surface) {
                    self.clear_transition();
                    self.transition_image=self.images[0].clone();
                }
                if let Some(slice)=&mut self.cameras[0].slice { slice.surface=surface; }
                self.change(cx);
            }
            Ok(Some(Action::Caption(_))) => cx.notify(),
            Ok(None) => (),
            Err(error) => { if let Some(player)=&mut self.cinema {player.paused=true;} self.error=Some(format!("Cinema: {error:#}")); cx.notify(); }
        }
    }
    fn cinema_controls(&self, cx: &mut Context<Self>) -> Div {
        let Some(player)=&self.cinema else { return div(); };
        div().flex().flex_col().gap_1().p_2().rounded_lg().bg(rgb(0x152d31))
            .child(div().flex().flex_wrap().items_center().gap_1()
                .child(div().text_xs().text_color(rgb(0x79e3cf)).child(if player.paused {"Cinema · Paused"} else if player.complete {"Cinema · Complete"} else if self.preparing {"Cinema · Playing · preparing views"} else {"Cinema · Playing"}))
                .when(player.looping,|bar|bar.child(div().text_xs().child(format!("Loop {}",player.cycle+1))))
                .child(self.button("cinema-pause",if player.paused {"Resume"} else {"Pause"},false).disabled(player.complete)
                    .on_click(cx.listener(|this,_,_,cx| {if let Some(p)=&mut this.cinema {p.paused=!p.paused;}cx.notify();})))
                .child(self.button("cinema-replay","Replay",false)
                    .on_click(cx.listener(|this,_,_,cx| {if let Some(p)=&mut this.cinema {p.restart();}this.error=None;cx.notify();})))
                .child(self.script_edit_button(cx))
                .child(self.button("cinema-stop","Stop",false)
                    .on_click(cx.listener(|this,_,_,cx| {this.stop_cinema();cx.notify();}))))
            .child(div().text_sm().min_h(px(20.)).child(player.caption.clone()))
    }
    fn status_bar(&self, _compact: bool) -> Div {
        let label = if self.exploded_view {"Exploded"} else if self.dicom_mode {"DICOM + cutaway"} else if self.cutaway_view {"Cutaway"} else {match self.model {
            Model::All=>"Scene",Model::Skin=>"Skin",Model::Skull=>"Skull",Model::Tissue=>"Brain",Model::BrainMask=>"Mask",Model::AtlasRegion(_)=>"Tour",
        }};
        let (message,color) = if let Some(view)=self.requested_view {(format!("Switching to {}...",view.label()),0xf2d18b)}
            else if let Some(error)=&self.error {(error.clone(),0xffb6ab)}
            else if self.preparing {(self.preparation_status.clone(),0xf2d18b)}
            else if self.busy {(self.export_status.clone().unwrap_or_else(||format!("Loading {label}...")),0xf2d18b)}
            else if self.script_loading {("Loading cinema script...".into(),0xf2d18b)}
            else if let Some(status)=&self.export_status {(status.clone(),0x79e3cf)}
            else if self.prepared_threshold.is_some() {("Ready - all views prepared".into(),0x79e3cf)}
            else {("Ready".into(),0x79e3cf)};
        let demo = self.cinema.as_ref().map(|p| if p.paused {"Demo paused"} else if p.complete {"Demo complete"} else if self.preparing {"Demo playing · preparing views"} else {"Demo playing"});
        let detail = self.mesh.as_ref().map(|mesh| format!("{label} - {} triangles",mesh.indices.len()/3)).unwrap_or_else(||label.into());
        div().flex().flex_shrink_0().items_center().w_full().h(px(28.))
            .justify_between().px_2().py_1().gap_1()
            .border_t_1().border_color(rgb(0x26364c)).bg(rgb(0x101d2e)).text_xs()
            .child(div().flex().flex_1().items_center().gap_2().min_w_0().overflow_hidden()
                .child(div().flex_shrink_0().w(px(6.)).h(px(6.)).rounded_full().bg(rgb(color)))
                .child(div().min_w_0().truncate().text_color(rgb(color)).child(message))
                .when_some(demo,|bar,text|bar.child(div().flex_shrink_0().text_color(rgb(0xc1d2e8)).child(text))))
            .child(div().flex_shrink_0().max_w(relative(0.5)).text_right().truncate().text_color(rgb(0x8fa4bf)).child(detail))
    }
    #[cfg(any(target_family="wasm",target_os="android",all(feature="scripting",not(target_os="android"))))]
    pub(crate) fn start_demo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.music_mode=false;self.pd_mode=false;
        self.stop_cinema();
        self.cancel_view_calculation();
        self.requested_view = None;
        self.exploded_view = false;
        self.exploded_player=None;
        if !self.music.network_status().active { self.start_music(); }
        #[cfg(target_family = "wasm")]
        crate::web_recovery::set_view_url("demo");
        self.leave_dicom();
        #[cfg(target_family="wasm")]
        {let _=window; self.start_browser_demo(self.script_source.clone(),cx);}
        #[cfg(all(feature="scripting",not(any(target_family="wasm",target_os="android"))))]
        match crate::scripting::bundled_demo() {
            Ok(path)=>self.start_script(&path,window,cx),
            Err(error)=>{self.error=Some(format!("Cinema: {error:#}"));cx.notify();}
        }
        #[cfg(target_os="android")]
        {
            let portrait=window.viewport_size().width<window.viewport_size().height;
            let source=if portrait {include_str!("../../../scripts/cinema-demo/android/portrait.json")} else {include_str!("../../../scripts/cinema-demo/android/wide.json")};
            match serde_json::from_str::<Vec<brain_viewer_core::cinema::Cue>>(source)
                .map_err(anyhow::Error::from).and_then(brain_viewer_core::cinema::Player::new) {
                Ok(player)=>{
                    self.cinema=Some(player);self.cinema_clock=web_time::Instant::now();
                    self.active_view=0;self.animate=[false;3];self.animation_enabled=[false;3];
                    self.error=None;
                    if self.renderer.is_none() && !self.busy {self.cutaway_view=false;self.load(Model::All,cx);}
                    self.prepare_views(cx);
                }
                Err(error)=>self.error=Some(format!("Cinema: {error:#}")),
            }
            cx.notify();
        }
    }
    fn script_edit_button(&self, cx: &mut Context<Self>) -> Div {
        div().child(self.button("cinema-edit","Edit script",false).disabled(self.script_loading)
            .on_click(cx.listener(|this,_,window,cx|this.open_script_editor(window,cx))))
    }
    fn cancel_view_calculation(&mut self) {
        if !self.loading && !self.preparing {return;}
        #[cfg(target_family="wasm")]
        crate::web_worker::cancel_reconstruction();
        self.load_task.take();
        self.preparation_task.take();
        if self.loading {
            self.generation+=1;
            self.loading=false;
            self.busy=false;
        }
        if self.preparing {self.prepared_threshold=None;}
        self.preparing=false;
        self.export_after_load=false;
    }
    fn enable_model_animation(&mut self) {
        self.animate=[true;3];
        self.animation_enabled=[true;3];
        self.last_interaction=[None;3];
        self.resuming=[false;3];
        for camera in &mut self.cameras {camera.models=[Default::default();3];}
        self.animation_bases=self.cameras;
        self.animation_started=[web_time::Instant::now();3];
        self.dirty=true;
    }
    fn request_view(&mut self, view: RequestedView, cx: &mut Context<Self>) {
        #[cfg(feature="scan")]
        {self.scan=None;}
        let leaving_cinema=self.cinema.is_some() || self.script_loading;
        self.stop_cinema();
        if leaving_cinema && matches!(view,RequestedView::Model(_,false)) {self.enable_model_animation();}
        self.cancel_view_calculation();
        self.requested_view=Some(view);
        self.export_status=None;
        #[cfg(target_family="wasm")]
        crate::web_recovery::set_view_url(if self.editor_mode {"editor"} else {view.query()});
        self.follow_requested_view(cx);
        cx.notify();
    }
    fn view_is_cached(&mut self, view: RequestedView) -> bool {
        let model=match view {RequestedView::Dicom|RequestedView::Exploded=>Model::All,RequestedView::Model(model,_)=>model};
        self.view_cache.get(model,self.threshold_percent,self.phone_preview,model==Model::All).is_some()
    }
    fn follow_requested_view(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.script_loading {return;}
        if self.preparing && self.requested_view.is_some_and(|view|!self.view_is_cached(view)) {return;}
        if let Some(view)=self.requested_view.take() {
            match view {
                RequestedView::Model(model,cutaway)=>self.select_view(model,cutaway,cx),
                RequestedView::Dicom=>self.open_dicom(cx),
                RequestedView::Exploded=>self.open_exploded(cx),
            }
            cx.notify();
        }
    }
    fn apply_exploded_layout(&mut self, portrait: bool) {
        self.exploded_portrait=portrait;
        self.animate=[false;3];self.animation_enabled=[false;3];
        self.exploded_player=Some(brain_viewer_core::cinema::exploded_player(portrait).expect("valid exploded animation"));
        self.exploded_clock=web_time::Instant::now();
        let camera=Camera {zoom:2.8,cutaway_percent:0.,auto_fit:false,..Default::default()};
        self.cameras=[camera;3];self.animation_bases=self.cameras;self.active_view=0;self.dirty=true;
    }
    fn tick_exploded(&mut self, cx: &mut Context<Self>) {
        let now=web_time::Instant::now();let dt=now.duration_since(self.exploded_clock).as_secs_f64();self.exploded_clock=now;
        if !self.exploded_view {return;}
        let Some(player)=&mut self.exploded_player else {return;};
        match player.tick(dt,self.busy || self.script_editor_open || self.renderer.is_none(),self.cameras[0]) {
            Ok(Some(brain_viewer_core::cinema::Action::Camera(camera)))=>{self.cameras[0]=camera;self.change(cx);},
            Err(error)=>{player.paused=true;self.error=Some(format!("Exploded animation: {error:#}"));cx.notify();},
            _=>{},
        }
    }
    fn exploded_controls(&self, cx: &mut Context<Self>) -> GroupBox {
        let paused=self.exploded_player.as_ref().is_some_and(|p|p.paused);
        self.controls_group("controls-exploded","Exploded animation",div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_1()
                .child(self.button("exploded-pause",if paused {"Resume"} else {"Pause"},false)
                    .on_click(cx.listener(|this,_,_,cx| {if let Some(p)=&mut this.exploded_player {p.paused=!p.paused;}cx.notify();})))
                .child(self.button("exploded-replay","Replay",false)
                    .on_click(cx.listener(|this,_,_,cx| {this.apply_exploded_layout(this.exploded_portrait);cx.notify();}))))
            .child("Layers separate, rotate and reassemble continuously. Drag to pause and inspect."))
    }
    fn open_exploded(&mut self, cx: &mut Context<Self>) {
        self.select_view(Model::All,false,cx);
        self.exploded_view=true;
        self.apply_exploded_layout(self.exploded_portrait);
        #[cfg(target_family="wasm")]
        crate::web_recovery::set_view_url("exploded");
        cx.notify();
    }
    fn select_view(&mut self, model: Model, cutaway: bool, cx: &mut Context<Self>) {
        #[cfg(target_family="wasm")]
        if !self.busy && !self.preparing && self.cinema.is_none() {
            crate::web_recovery::set_view_url(if cutaway {"cutaway"} else {match model {
                Model::All=>"scene",Model::Skin=>"skin",Model::Skull=>"skull",Model::Tissue=>"brain",Model::BrainMask=>"mask",Model::AtlasRegion(_)=>"tour",
            }});
        }
        if self.busy || (self.preparing && !self.view_is_cached(RequestedView::Model(model,cutaway))) || (!self.dicom_mode && !self.exploded_view && self.model == model && self.cutaway_view == cutaway && self.mesh.is_some() && self.renderer.is_some() && self.error.is_none()) { return; }
        self.leave_dicom();
        self.exploded_view=false;
        self.exploded_player=None;
        self.cutaway_view = cutaway;
        self.last_pointer = None;
        self.drag_buttons=Default::default();
        if self.cinema.is_some() {
            self.slice_tool = true;
            for camera in &mut self.cameras {
                camera.slice = cutaway.then(Cutaway::default);
                if cutaway {camera.models=[Default::default();3];}
                camera.auto_fit = false;
            }
        } else if cutaway {
            self.slice_tool = true;
            let base = Camera { slice: Some(Cutaway::default()), zoom: 1.55, auto_fit: true, ..Camera::default() };
            self.cameras = [base, Camera { yaw: -0.8, pitch: 0.45, ..base }, Camera { yaw: 2.3, pitch: -0.15, ..base }];
            self.enable_model_animation();
        } else {
            for camera in &mut self.cameras { camera.slice = None; camera.auto_fit = true; }
            self.enable_model_animation();
        }
        if matches!(model,Model::AtlasRegion(_)) {
            self.cameras=[Camera {auto_fit:true,zoom:0.25,..Default::default()};3];
            self.animation_bases=self.cameras;self.animation_started=[web_time::Instant::now();3];
            self.animate=[self.tour_playing;3];self.tour_elapsed=0.;self.tour_clock=web_time::Instant::now();
        }
        self.load(model, cx);
    }
    fn view_navigation(&self, cx: &mut Context<Self>) -> Div {
        use gpui_kit::component::tab::{Tab,TabBar};
        let mut tabs=Vec::new();
        let mut selected=0;
        #[cfg(any(target_family="wasm",target_os="android",all(feature="scripting",not(target_os="android"))))]
        tabs.push(Tab::new().label(if self.script_loading {"Loading demo"} else {"Demo"})
            .on_click(cx.listener(|this,_,w,cx|this.choose_page(Page::Demo,w,cx))));
        for page in Page::ALL[1..10].iter().copied() {
            let label = page.label();
            let target = page.target();
            let active=target.is_some_and(|target|self.requested_view.map_or_else(||match target {
                RequestedView::Dicom=>self.dicom_mode,
                RequestedView::Exploded=>self.exploded_view,
                RequestedView::Model(model,cutaway)=>!self.dicom_mode&&!self.exploded_view&&self.cutaway_view==cutaway&&(self.model==model||matches!((model,self.model),(Model::AtlasRegion(_),Model::AtlasRegion(_)))||(model==Model::Tissue&&self.model==Model::BrainMask)),
            },|pending|pending==target));
            if active && self.cinema.is_none()&&!self.music_mode&&!self.pd_mode {selected=tabs.len();}
            tabs.push(Tab::new().label(label).on_click(cx.listener(move |this,_,w,cx| {
                this.choose_page(page,w,cx);
            })));
        }
        if self.music_mode {selected=tabs.len();}
        tabs.push(Tab::new().label("Music").on_click(cx.listener(|this,_,window,cx|this.choose_page(Page::Music,window,cx))));
        #[cfg(feature="pd-editor")]
        {
            if self.pd_mode {selected=tabs.len();}
            tabs.push(Tab::new().label("Pd").on_click(cx.listener(|this,_,w,cx|this.choose_page(Page::Pd,w,cx))));
        }
        #[cfg(feature="scan")]
        tabs.push(Tab::new().label("Scan").on_click(cx.listener(|this,_,w,cx|this.choose_page(Page::Scan,w,cx))));
        div().min_w_0().w_full().rounded_lg().bg(rgb(0x101d2e)).border_1().border_color(rgb(0x26364c))
            .child(TabBar::new("view-navigation").pill().small().menu(true)
                .track_scroll(&self.view_nav_scroll).selected_index(selected).children(tabs))
    }
    /// One preparation pass per threshold, keeping the visible renderer alive.
    fn prepare_views(&mut self, cx: &mut Context<Self>) {
        if self.cinema.is_none() || self.busy || self.preparing || (!self.editor_mode && self.prepared_threshold == Some(self.threshold_percent.to_bits())) { return; }
        let models=if self.editor_mode {
            let Some(model)=self.cinema.as_ref().and_then(|p|p.next_view_model(self.model)) else {return;};
            if self.view_cache.get(model,self.threshold_percent,self.phone_preview,model==Model::All).is_some() {return;}
            vec![model]
        } else {vec![Model::All,Model::Skin,Model::Skull,Model::Tissue]};
        self.preparing = true;
        self.prepared_threshold = Some(self.threshold_percent.to_bits());
        let threshold = self.threshold_percent;
        let preview = self.phone_preview;
        let scripted=self.editor_mode;
        self.preparation_task=Some(cx.spawn(async move |this, cx| {
            let total=models.len();
            let mut failure = None;
            let mut cancelled = false;
            for (i, model) in models.into_iter().enumerate() {
                if !this.update(cx, |this,_|this.cinema.is_some()).unwrap_or(false) {
                    cancelled=true;
                    break;
                }
                let slices = model == Model::All;
                let Ok(cached) = this.update(cx, |this,cx| {
                    this.preparation_status = if scripted {format!("Preparing next view in background - {}",model.title())} else {format!("Preparing all views - {}/{total} - {}", i+1, model.title())};
                    cx.notify();
                    this.view_cache.get(model,threshold,preview,slices).is_some()
                }) else { break; };
                if cached {
                    cx.background_executor().timer(std::time::Duration::from_millis(1)).await;
                    continue;
                }
                log::info!("Preparing view in background: {model:?}");
                #[cfg(target_family="wasm")]
                let result = crate::web_worker::reconstruct_prepared(model,threshold,slices,true).await
                    .map(|(mesh,volume)| brain_viewer_core::view_cache::CachedView {mesh:Arc::new(mesh),volume:volume.map(Arc::new)});
                #[cfg(not(target_family="wasm"))]
                let result = cx.background_executor().spawn(async move {
                    let mesh=crate::native_mesh::reconstruct(model,threshold)?;
                    let volume=if slices {Some(Arc::new(brain_viewer_core::reconstruction::slice_volume(&mesh,threshold,false)?))} else {None};
                    Ok::<_,anyhow::Error>(brain_viewer_core::view_cache::CachedView {mesh,volume})
                }).await;
                match result {
                    Ok(view) => { if this.update(cx,|this,_|this.view_cache.insert(model,threshold,preview,view)).is_err() {break;} }
                    Err(error) => {failure=Some(format!("View preparation: {error:#}. Other views can still load on demand."));break;}
                }
            }
            #[cfg(target_family="wasm")]
            crate::web_worker::finish_preparation();
            let _=this.update(cx,|this,cx| {
                this.preparing=false;
                this.preparation_status=if cancelled {"View preparation stopped"} else {"All views prepared"}.into();
                if cancelled {this.prepared_threshold=None;}
                if let Some(error)=failure {this.error=Some(error);this.prepared_threshold=None;}
                if this.threshold_percent.to_bits()!=threshold.to_bits() {this.load(this.model,cx);}
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn load(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.busy || (self.preparing && !self.view_is_cached(RequestedView::Model(model,self.cutaway_view))) {
            return;
        }
        self.clear_transition();
        log::info!("Loading view: {model:?}");
        if self.cinema.is_some() {self.transition_image=self.images[0].clone();}
        self.busy = true;
        self.loading = true;
        self.generation += 1;
        self.rendering = false;
        if self.model != model && self.cinema.is_none() {
            for camera in &mut self.cameras {
                camera.zoom = if matches!(model, Model::All | Model::Skin | Model::Skull) {
                    1.55
                } else {
                    1.05
                };
                camera.pan = [0.; 2];
            }
        }
        if self.cutaway_view && model != Model::All {
            self.cutaway_view = false;
            for camera in &mut self.cameras { camera.slice = None; }
        }
        self.model = model;
        for camera in &mut self.cameras {
            camera.model_override=match model {Model::Skin=>Some(1),Model::Skull=>Some(2),_=>None};
        }
        #[cfg(target_family = "wasm")]
        crate::web_recovery::set_view_url(if self.editor_mode {"editor"} else if self.cinema.is_some() || self.script_loading {"demo"} else if self.exploded_view {"exploded"} else if self.dicom_mode {"dicom"} else if self.cutaway_view { "cutaway" } else { match model {
            Model::All => "scene", Model::Skin => "skin", Model::Skull => "skull", Model::Tissue => "brain", Model::BrainMask => "mask",Model::AtlasRegion(_)=>"tour",
        }});
        self.error = None;
        self.renderer = None;
        self.camera_fit = None;
        // Keep the previous image until the replacement's first frame is ready.
        self.mesh = None;
        self.details = if matches!(model,Model::AtlasRegion(_)) {
            "Meshing registered atlas labels locally...".into()
        } else if model == Model::Skull {
            "Segmenting the skull locally in Rust from the embedded MRI...".into()
        } else {
            format!(
                "Calculating {} locally from 124 DICOM slices…",
                model.title()
            )
        };
        let threshold = self.threshold_percent;
        let cutaway = self.cutaway_view;
        let slices = model == Model::All;
        let preview = self.phone_preview;
        let cached = self.view_cache.get(model,threshold,preview,slices);
        #[cfg(target_family = "wasm")]
        if cached.is_some() { crate::web_worker::report_cache_hit(); }
        let early_dicom = self.dicom_mode && cached.is_none() && self.slice_volume.is_none();
        let generation = self.generation;
        #[cfg(not(target_family = "wasm"))]
        if early_dicom {
            let preview = cx.background_spawn(async { brain_viewer_core::reconstruction::dicom_preview() });
            cx.spawn(async move |this, cx| {
                if let Ok((volume,bounds))=preview.await {
                    let _=this.update(cx,|this,cx| {
                        if this.dicom_mode && this.generation==generation && this.renderer.is_none() {
                            this.slice_volume=Some(Arc::new(volume));
                            this.dicom_world_bounds=bounds;
                            this.dicom_last_cut=None;
                            cx.notify();
                        }
                    });
                }
            }).detach();
        }
        #[cfg(not(target_family = "wasm"))]
        let reconstruction = cx.background_spawn(async move {
            if let Some(cached)=cached { return Ok::<_,anyhow::Error>(cached); }
            let mesh = crate::native_mesh::reconstruct(model,threshold)?;
            let volume = if slices { Some(Arc::new(brain_viewer_core::reconstruction::slice_volume(&mesh,threshold,false)?)) } else { None };
            Ok(brain_viewer_core::view_cache::CachedView {mesh,volume})
        });
        self.load_task=Some(cx.spawn(async move |this, cx| {
            let result = async {
                #[cfg(target_family = "wasm")]
                let loaded = if let Some(cached)=cached { cached } else {
                    if early_dicom {
                        if let Ok((volume,bounds))=crate::web_worker::dicom_preview().await {
                            let _=this.update(cx,|this,cx| {
                                if this.dicom_mode && this.generation==generation && this.renderer.is_none() {
                                    this.slice_volume=Some(Arc::new(volume));
                                    this.dicom_world_bounds=bounds;
                                    this.dicom_last_cut=None;
                                    cx.notify();
                                }
                            });
                        }
                    }
                    let (mesh,volume) = if early_dicom {
                        let result=crate::web_worker::reconstruct_prepared(model,threshold,slices,true).await;
                        crate::web_worker::finish_preparation();
                        result?
                    } else {crate::web_worker::reconstruct(model,threshold,slices).await?};
                    brain_viewer_core::view_cache::CachedView {mesh:Arc::new(mesh),volume:volume.map(Arc::new)}
                };
                #[cfg(not(target_family = "wasm"))]
                let loaded = reconstruction.await?;
                let mesh=&loaded.mesh;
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
                let renderer = Renderer::new_with_slices(mesh,if cutaway {loaded.volume.as_deref()} else {None}).await?;
                #[cfg(target_family = "wasm")]
                crate::web_worker::report_memory();
                Ok::<_, anyhow::Error>((renderer, info, loaded))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {return;}
                this.loading = false;
                this.busy = false;
                match result {
                    Ok((renderer, info, loaded)) => {
                        this.mesh = Some(loaded.mesh.clone());
                        this.slice_volume=if this.cutaway_view || this.dicom_mode {loaded.volume.clone()} else {None};
                        this.dicom_last_cut=None;
                        this.dicom_world_bounds=loaded.mesh.vertices.iter().fold([[f32::INFINITY;3],[f32::NEG_INFINITY;3]],|mut bounds,v| {
                            for axis in 0..3 {bounds[0][axis]=bounds[0][axis].min(v.position[axis]);bounds[1][axis]=bounds[1][axis].max(v.position[axis]);} bounds
                        });
                        this.view_cache.insert(model,threshold,preview,loaded);
                        this.details = info;
                        this.camera_fit = Some(renderer.camera_fit());
                        this.renderer = Some(renderer);
                        this.animation_bases = this.cameras;
                        this.animation_started = [web_time::Instant::now(); 3];
                        this.dirty = true;
                        this.prepare_views(cx);
                        if this.export_after_load {
                            this.export_after_load = false;
                            this.export(cx);
                        }
                    }
                    Err(error) => {
                        this.clear_transition();
                        this.export_after_load = false;
                        if let Some(player)=&mut this.cinema {player.paused=true;}
                        let previous = if this.images.iter().any(Option::is_some) { " The previous view remains visible." } else { "" };
                        this.error = Some(format!("{error:#}{previous}"));
                    }
                }
                cx.notify();
            });
        }));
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
            self.cameras[i].show_tour_structures=matches!(self.model,Model::AtlasRegion(_)) && self.tour_show_all;
            self.cameras[i].atlas=self.atlas_enabled && (self.dicom_mode || self.cutaway_view || self.editor_mode || self.script_appearance);
            if self.cutaway_view && !self.editor_mode && !self.script_appearance {self.cameras[i].models[1].ghost=1.;}
            self.cameras[i].selected_region=if self.dicom_mode {self.atlas_selection.unwrap_or(0)} else {0};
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
                // A resize or panel-count change invalidates an in-flight readback.
                // Keep the displayed frame until its correctly sized replacement arrives.
                if this.render_size != [width,height] || this.view_count != count {
                    this.dirty = true;
                    cx.notify();
                    return;
                }
                match result {
                    Ok(frames) => {
                        if this.transition_image.is_some() && this.transition_started.is_none() {
                            this.transition_started=Some(web_time::Instant::now());
                        }
                        for (i, mut rgba) in frames.into_iter().enumerate() {
                            for p in rgba.chunks_exact_mut(4) {
                                p.swap(0, 2);
                            }
                            let buffer =
                                image::RgbaImage::from_raw(width, height, rgba).expect("RGBA size");
                            if let Some(old) = this.images[i].take() {
                                if !this.transition_image.as_ref().is_some_and(|image|Arc::ptr_eq(image,&old)) {
                                    this.retired_images.push(old);
                                }
                            }
                            this.images[i] = Some(Arc::new(RenderImage::new(smallvec::smallvec![
                                image::Frame::new(buffer)
                            ])));
                        }
                    }
                    Err(error) => {
                        this.clear_transition();
                        if let Some(player)=&mut this.cinema {player.paused=true;}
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
        if let Some(p)=&mut self.exploded_player {p.paused=true;}
        if let Some(player)=&mut self.cinema {player.paused=true;}
        self.animate[self.active_view] = false;
        self.last_interaction[self.active_view] = Some(web_time::Instant::now());
        self.cameras[self.active_view].auto_fit = false;
        self.change(cx);
    }
    fn model_animation_enabled(&self)->bool {
        if self.exploded_view {self.exploded_player.as_ref().is_some_and(|p|!p.paused)} else {self.animation_enabled[self.active_view]}
    }
    fn toggle_animation(&mut self, cx: &mut Context<Self>) {
        if self.exploded_view {if let Some(p)=&mut self.exploded_player {p.paused=!p.paused;}cx.notify();return;}
        let i = self.active_view;
        self.animation_enabled[i] = !self.animation_enabled[i];
        self.animate[i] = self.animation_enabled[i];
        self.last_interaction[i] = None;
        self.resuming[i] = self.animate[i];
        self.animation_bases[i] = self.cameras[i];
        self.animation_started[i] = web_time::Instant::now();
        cx.notify();
    }
    #[cfg(feature="scan")]
    pub(crate) fn scan_touch(&mut self, event: crate::touch::Contact, cx: &mut Context<Self>) -> bool {
        if let Some(printer)=self.atlas_printer.clone() {return printer.update(cx,|printer,cx|printer.touch(event,cx));}
        self.scan.clone().is_some_and(|scan| scan.update(cx, |scan,cx| scan.touch(event,cx)))
    }
    pub(crate) fn touch(&mut self, event: crate::touch::Contact, cx: &mut Context<Self>) {
        let Some(i) = event.view else {
            return;
        };
        if i >= self.view_count {
            return;
        }
        if event.phase==0 {
            self.atlas_press=if self.touches[i].is_active() {None} else {Some((i,event.position))};
        } else if event.phase==2 {
            if let Some((view,start))=self.atlas_press.take() {
                if view==i && (start[0]-event.position[0]).hypot(start[1]-event.position[1])<5. {
                    self.pick_scene_region(i,event.position,cx);
                }
            }
        } else if event.phase==3 {self.atlas_press=None;}
        self.active_view = i;
        self.animate[i] = false;
        self.last_interaction[i] = Some(web_time::Instant::now());
        self.cameras[i].auto_fit = false;
        if let Some(motion) = self.touches[i].apply(event) {
            match motion {
                crate::touch::Motion::Orbit(d) => {
                    if self.cutaway_view && self.slice_tool {
                        if let Some(slice)=&mut self.cameras[i].slice { slice.drag(d[0],d[1],crate::touch::height(i)); }
                        self.change(cx);
                        return;
                    }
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
        let quarter = self.export_cut();
        let filename = if let Some(quarter) = quarter { Self::cut_filename(quarter, threshold) } else if model == Model::All {
            format!("scene-cutaway-{cut:03.0}pct-threshold-{threshold:02.0}-life-size-mm.stl")
        } else { model.export_filename(threshold) };
        self.busy = true;
        self.export_status = Some("Calculating STL in a temporary worker…".into());
        cx.spawn(async move |this, cx| {
            let result = crate::web_worker::export_stl(model, threshold, cut, &filename, quarter).await;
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
            let quarter = self.export_cut();
            let filename = if let Some(quarter) = quarter { Self::cut_filename(quarter, threshold) } else {
                format!("scene-cutaway-{cut:03.0}pct-threshold-{threshold:02.0}-life-size-mm.stl") };
            self.export_status =
                Some("Preparing capped scene STL at the current cutaway...".into());
            let task = cx.background_spawn(async move {
                if let Some(quarter) = quarter {
                    brain_viewer_core::reconstruction::reconstruct_quarter(&mesh, threshold, quarter)
                } else { brain_viewer_core::reconstruction::reconstruct_scene(&mesh, threshold, cut) }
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
        let mesh=if matches!(self.model,Model::AtlasRegion(_)) {
            let Some(region)=mesh.extract_model(Model::Tissue) else {return;};Arc::new(region)
        } else {mesh};
        self.save_mesh(mesh, filename, cx);
    }
    #[cfg(not(target_family = "wasm"))]
    fn save_mesh(&mut self, mesh: Arc<Mesh>, filename: String, cx: &mut Context<Self>) {
        let registered=matches!(self.model,Model::AtlasRegion(_));
        #[cfg(not(any(target_family = "wasm", target_os = "android")))]
        {
            let selected = cx.prompt_for_new_path(std::path::Path::new("."), Some(&filename));
            cx.spawn(async move |this, cx| {
                let result = async {
                    if let Some(path) = selected.await?? {
                        std::fs::write(&path, if registered {mesh.stl_bytes_registered()} else {mesh.stl_bytes()})?;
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
                    match std::fs::write(&path, if registered {mesh.stl_bytes_registered()} else {mesh.stl_bytes()}) {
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
    fn cutaway_actions(&self, cx: &mut Context<Self>) -> Div {
        let selected = self.cameras[self.active_view].slice.unwrap_or_default().quarter;
        let weak = cx.entity().downgrade();
        div().flex().flex_wrap().gap_1()
            .child(self.button("cut-quarter", format!("Remove: {}", selected.label()), false)
                .dropdown_menu(move |mut menu, _, _| {
                    for quarter in Quarter::ALL {
                        let weak = weak.clone();
                        menu = menu.item(PopupMenuItem::new(quarter.label()).checked(quarter == selected)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    for camera in &mut this.cameras {
                                        if let Some(slice) = &mut camera.slice { slice.quarter = quarter; }
                                    }
                                    this.manual_change(cx);
                                });
                            }));
                    }
                    menu
                }))
            .child(self.button("cut-stl", "Download STL", false)
                .disabled(self.busy || self.preparing || self.mesh.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.export(cx))))
            .child(self.button("brain-mask-nifti","Brain mask NIfTI",false)
                .on_click(cx.listener(|this,_,_,cx|this.export_brain_mask(cx))))
    }
    fn export_cut(&self) -> Option<Cutaway> {
        if self.cutaway_view || self.dicom_mode { self.cameras[self.active_view].slice } else { None }
    }
    fn cut_filename(cut: Cutaway, threshold: f32) -> String {
        format!("cutaway-{}-x{:.0}-z{:.0}-y{}-threshold{threshold:.0}-life-size-mm.stl",
            cut.quarter.slug(), (cut.offset[0]+1.)*50., (cut.offset[1]+1.)*50.,
            cut.height.map(|y| format!("{:.0}",(y+1.)*50.)).unwrap_or_else(|| "all".into()))
    }
    fn controls_group(&self, id: &'static str, title: &'static str, content: impl IntoElement) -> GroupBox {
        let mut spacing=div().p_2().gap_2();
        GroupBox::new().id(id).title(title).outline().text_xs().gap_1()
            .content_style(spacing.style().clone()).child(content)
    }
    fn cutaway_controls(&self, cx: &mut Context<Self>) -> GroupBox {
        let surface=self.cameras[self.active_view].slice.unwrap_or_default().surface;
        self.controls_group("controls-cutaway","Cut surface",div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_1().children([
                ("slice-model","Model",Surface::Model),
                ("slice-dicom","DICOM",Surface::Dicom),
                ("slice-both","Both",Surface::Both),
            ].map(|(id,label,mode)|self.button(id,label,surface==mode)
                .on_click(cx.listener(move |this,_,_,cx| {
                    if let Some(slice)=&mut this.cameras[this.active_view].slice {slice.surface=mode;}
                    this.manual_change(cx);
                })))))
            .child(div().flex().flex_wrap().gap_1()
                .child(self.button("slice-tool",if self.slice_tool {"Drag: slice"} else {"Drag: rotate"},self.slice_tool)
                    .on_click(cx.listener(|this,_,_,cx| {this.slice_tool=!this.slice_tool;cx.notify();})))
                .child(self.button("slice-reset","Reset quarter",false)
                    .on_click(cx.listener(|this,_,_,cx| {
                        if let Some(slice)=&mut this.cameras[this.active_view].slice {slice.offset=[0.;2];}
                        this.manual_change(cx);
                    })))
                .child(self.button("slice-fit","Fit",false).ghost()
                    .on_click(cx.listener(|this,_,_,cx| {
                        this.cameras[this.active_view].auto_fit=true;this.change(cx);
                    }))))
            .child(self.cutaway_actions(cx))
            .child(div().text_xs().text_color(rgb(0x8fa4bf)).child(
                "Left-drag: slice · Right-drag: rotate · Left+right-drag: pan · Scroll: zoom")))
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
            .when(self.controls_visible && !self.dicom_mode, |view| {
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
                            if this.active_view!=i || this.last_pointer.is_none() {this.drag_buttons=Default::default();}
                            this.active_view = i;
                            this.animate[i] = false;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                            this.last_pointer = Some(e.position);
                            this.drag_buttons.left=true;
                            this.atlas_press=Some((i,[e.position.x.into(),e.position.y.into()]));
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            if this.active_view!=i || this.last_pointer.is_none() {this.drag_buttons=Default::default();}
                            this.active_view = i;
                            this.animate[i] = false;
                            this.last_interaction[i] = Some(web_time::Instant::now());
                            this.last_pointer = Some(e.position);
                            this.drag_buttons.right=true;
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, e:&MouseUpEvent, _, cx| {
                            if let Some((view,start))=this.atlas_press.take() {
                                let p=[f32::from(e.position.x),f32::from(e.position.y)];
                                if view==i && (start[0]-p[0]).hypot(start[1]-p[1])<5. {this.pick_scene_region(i,p,cx);}
                            }
                            this.drag_buttons.left=false;
                            this.last_pointer = this.drag_buttons.right.then_some(e.position);
                            this.last_interaction[i] = Some(web_time::Instant::now());
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(move |this, e:&MouseUpEvent, _, _| {
                            this.drag_buttons.right=false;
                            this.last_pointer = this.drag_buttons.left.then_some(e.position);
                            this.last_interaction[i] = Some(web_time::Instant::now());
                        }),
                    )
                    .on_mouse_up_out(MouseButton::Left,cx.listener(|this,_,_,_| {this.drag_buttons.left=false;this.last_pointer=None;}))
                    .on_mouse_up_out(MouseButton::Right,cx.listener(|this,_,_,_| {this.drag_buttons.right=false;this.last_pointer=None;}))
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button.is_none() {this.drag_buttons=Default::default();}
                        let motion=this.drag_buttons.motion(this.cutaway_view,this.slice_tool,e.modifiers.shift);
                        if motion!=crate::drag::Motion::None {
                            if let Some(last) = this.last_pointer {
                                this.active_view = i;
                                let dx = f32::from(e.position.x - last.x);
                                let dy = f32::from(e.position.y - last.y);
                                if motion==crate::drag::Motion::Slice {
                                    if let Some(slice) = &mut this.cameras[i].slice {
                                        slice.drag(dx,dy,crate::touch::height(i));
                                    }
                                } else if motion==crate::drag::Motion::Pan {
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
                        if this.controls_visible && !e.modifiers.control {return;}
                        cx.stop_propagation();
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
                    .when(i==0, |view|view.when_some(self.transition_image.clone(),|view,image| {
                        let elapsed=self.transition_started.map_or(0.,|start|start.elapsed().as_secs_f32());
                        let t=(elapsed/0.7).clamp(0.,1.);
                        let opacity=1.-t*t*(3.-2.*t);
                        view.child(div().absolute().size_full().opacity(opacity)
                            .child(img(image).absolute().size_full().object_fit(ObjectFit::Contain)))
                    }))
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
    fn start_music(&mut self) {
        #[cfg(target_family="wasm")]
        if !self.music.playing && !crate::music::gesture_active() { return; }
        if self.music.muted { self.music.mute(); }
        if self.music.volume == 0 { self.music.change_volume(40); }
        if !self.music.playing { self.music.toggle(); }
    }
    fn compact_music_button(&self, cx: &mut Context<Self>) -> Button {
        let audible = self.music.playing && !self.music.muted && self.music.volume > 0;
        let color = if audible { 0xef4444 } else { 0x3b82f6 };
        let foreground = if audible { 0xffb4b4 } else { 0x9ecbff };
        let label = if audible { "Mute" } else if cfg!(target_family="wasm") && !self.music.playing { "Click to play" } else { "Play" };
        self.button("quick-music", label, false)
            .custom(ButtonCustomVariant::new(cx).color(rgb(color).into())
                .foreground(rgb(foreground).into()).hover(rgb(if audible {0x7f1d1d} else {0x1e3a8a}).into())
                .active(rgb(if audible {0x991b1b} else {0x1d4ed8}).into()))
            .on_click(cx.listener(move |this,_,_,cx| {
                if audible { this.music.mute(); } else { this.start_music(); }
                cx.notify();
            }))
    }
    fn top_bar(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().gap_2()
            .child(div().flex().items_center().justify_between().gap_2()
                .child(div().flex().items_center().gap_2()
                    .child(div().flex().items_center().justify_center().w(px(32.)).h(px(32.))
                        .rounded_lg().bg(rgb(0x163c3c)).text_color(rgb(0x79e3cf))
                        .text_xs().font_weight(FontWeight::SEMIBOLD).child("VD"))
                    .child(div().flex().flex_col()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Visible Dave"))
                        ))
                .child(div().flex().gap_1()
                    .child(self.compact_music_button(cx))
                    .child(self.button("toggle-controls", if self.controls_visible {"Less"} else {"Controls"}, self.controls_visible)
                        .on_click(cx.listener(|this,_,_,cx| {
                            this.controls_visible=!this.controls_visible; this.page_scroll.set_offset(point(px(0.),px(0.))); this.render_menu=false; cx.notify();
                        })))
                    .child(self.button("github","GitHub",false).ghost()
                        .on_click(cx.listener(|_,_,_,cx| cx.open_url("https://github.com/davehorner/1-visible-dave"))))))
            .child(self.view_navigation(cx))
            .when(self.cinema.is_some(), |bar| bar.child(self.cinema_controls(cx)))
            .when(self.music.playing || self.music.network_status().active, |bar|bar.child(self.music_badge()))
            .when(self.controls_visible, |bar|bar.child(
                div().flex().flex_col().gap_3().py_2()
                    .child(self.controls_group("controls-rendering","Rendering",self.render_controls(cx)))
                    .child(self.controls_group("controls-music","Music",self.music_controls(cx)))
                    .child(self.controls_group("controls-network","Music connection",self.network_controls(cx)))
                    .when(self.exploded_view,|view|view.child(self.exploded_controls(cx)))
                    .when(self.dicom_mode,|view|view.child(self.dicom_controls(cx)))
                    .when(self.cutaway_view || self.dicom_mode,|view|view.child(self.atlas_controls(cx)))
                    .when(self.cutaway_view && !self.dicom_mode,|view|view.child(self.cutaway_controls(cx)))))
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
    fn music_meter(&self, cx:&mut Context<Self>)->Div {
        let levels=self.music.meters();
        div().flex().flex_wrap().items_center().gap_2()
            .child("Output · RMS / peak dBFS")
            .children((0..2).map(|i|{
                let rms=levels.rms[i];let peak=levels.peak[i];
                let fill=((rms+60.)/60.).clamp(0.,1.);
                let marker=((peak+60.)/60.).clamp(0.,1.);
                div().flex().items_center().gap_1()
                    .child(if i==0 {"L"} else {"R"})
                    .child(div().relative().w(px(100.)).h(px(9.))
                        .child(gpui_kit::component::progress::Progress::new(("music-rms",i)).value(fill*100.).small().color(rgb(if rms > -6. {0xe9ad36}else{0x44bca2})))
                        .when(peak > -99.,|d|d.child(div().absolute().left(px(marker*98.)).top_0().w(px(2.)).h(px(9.)).bg(rgb(if peak > -1. {0xf05252}else{0xf3d260})))))
                    .child(format!("{rms:.0} / {peak:.0}"))
            }))
            .child(self.button("music-meter-mute",if self.music.muted {"Unmute"}else{"Mute"},self.music.muted)
                .on_click(cx.listener(|this,_,_,cx|{this.music.mute();cx.notify();})))
    }
    fn music_controls(&self, cx: &mut Context<Self>) -> Div {
        let songs = e_midi::portable::embedded_songs();
        let joined = self.music.network_status().active;
        div().w_full().flex().flex_col().gap_1().text_xs()
            .child(div().flex().flex_wrap().gap_1().items_center()
                .when(!self.music_mode,|row|row.child(self.button("music-song", format!("Song: {}...", e_midi::portable::playback_song(self.music.selected).map_or("Assigned patch",|s|s.title)), self.music_menu)
                    .on_click(cx.listener(|this, _, _, cx| { this.music_menu = !this.music_menu; cx.notify(); }))))
                .child(self.button("music-play", if joined { if self.music.playing { "Pause together" } else { "Restart together" } } else if self.music.playing { "Pause" } else { "Play" }, self.music.playing)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.toggle(); cx.notify(); })))
                .child(self.button("music-quieter", "Vol −", false)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.change_volume(-10); cx.notify(); })))
                .child(format!("{}%", self.music.volume))
                .child(self.button("music-louder", "Vol +", false)
                    .on_click(cx.listener(|this, _, _, cx| { this.music.change_volume(10); cx.notify(); })))
                .child(self.button("music-pitch", format!("This device pitch: {}", match self.music.transpose() {12 => "+1 octave", -12 => "−1 octave", _ => "Original"}), false)
                    .on_click(cx.listener(|this,_,_,cx|{this.music.cycle_transpose();cx.notify();})))
                .child(self.music.status.clone()))
            .child(self.music_meter(cx))
            .when(self.music_menu, |view| view.child(div().id("music-song-list").max_h(px(150.)).overflow_y_scroll().flex().flex_col().gap_1()
                .children(songs.iter().enumerate().map(|(i, song)| {
                    self.button(("music-choice", i), song.title, self.music.selected == i)
                        .on_click(cx.listener(move |this, _, _, cx| { this.music.select(i); this.music_menu = false; cx.notify(); }))
                }))))

    }
    #[cfg(target_family="wasm")]
    fn network_controls(&self,cx:&mut Context<Self>)->Div {
        let s=self.music.network_status();
        let (bars,parts)=self.music.group_settings();
        div().flex().flex_wrap().gap_1().items_center()
            .child(self.qr_button(cx))
            .child(self.ble_button(cx))
            .child(self.button("music-browser-join","Join groups",s.ready).on_click(cx.listener(|this,_,_,cx|{this.music.join_groups();cx.notify();})))
            .child(self.button("music-browser-connection","Connection…",false).on_click(cx.listener(|this,_,_,cx|{this.music.change_connection();cx.notify();})))
            .child(self.button("music-browser-group",format!("Next group: {}",(b'A'+s.my_group) as char),false).on_click(cx.listener(|this,_,_,cx|{let g=this.music.network_status().my_group;this.music.set_group((g+1)%2);cx.notify();})))
            .when(s.active,|v|v.child(self.button("music-browser-leave","Leave groups",false).on_click(cx.listener(|this,_,_,cx|{this.music.leave_network();cx.notify();}))))
            .when(s.ready || self.music_mode, |v| v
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
        #[cfg(target_os="android")]
        let ble_status=if crate::ble_clock::enabled()&&s.ready>0{format!("BLE clock: {} synchronized peer(s)",s.ready)}else{crate::ble_clock::status()};
        #[cfg(not(target_os="android"))]
        let ble_status=String::new();
        div().flex().flex_wrap().items_center().gap_1()
            .child(self.qr_button(cx))
            .when(cfg!(any(target_os="android",feature="ble")),|view|view.child(self.ble_button(cx)))
            .child(self.button("music-host", if !s.host && s.native_port > 0 { "Relaying BLE to LAN" } else { "Host LAN" }, s.active && (s.host||s.native_port>0)).on_click(cx.listener(|this, _, _, cx| {this.music.start_network(e_midi::network::Options::host());cx.notify();})))
            .child(self.button("music-join", if discovery { "Join LAN" } else { "Join copied address" }, s.active && !s.host).on_click(cx.listener(move |this, _, _, cx| {
                let endpoint = if discovery { None } else {
                    let address = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                    let address = address.trim();
                    if !address.starts_with("tcp/") || address.chars().any(char::is_whitespace) {
                        this.music.status = "Copy the host's pairing address before joining".into();
                        cx.notify();
                        return;
                    }
                    Some(address.to_owned())
                };
                this.music.start_network(e_midi::network::Options::join(endpoint));
                cx.notify();
            })))
            .when(!discovery, |v| v.child("Use QR pairing or copy the host's tcp/HOST:PORT address"))
            .when(s.active, |v| v.child(self.button("music-leave", "Leave session", false).on_click(cx.listener(|this, _, _, cx| {this.disconnect_session();cx.notify();}))))
            .when(!s.browser_endpoint.is_empty(), |v| v.child(self.button("music-browser-link","Copy browser join link",false).on_click(cx.listener(|this,_,_,cx| {
                let status=this.music.network_status();
                match crate::qr_pairing::host_link(&status.browser_endpoint,status.native_port) {
                    Ok(link)=>cx.write_to_clipboard(ClipboardItem::new_string(link)),
                    Err(error)=>this.export_status=Some(error.to_string()),
                }
                cx.notify();
            }))))
            .when(s.active, |v| v.child(self.button("music-my-group", format!("Next group: {}", (b'A'+s.my_group) as char),false).on_click(cx.listener(|this, _, _, cx| {let group=this.music.network_status().my_group;this.music.set_group((group+1)%2);cx.notify();}))))
            .when((s.active && s.host) || self.music_mode, |v| v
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
            .when(!ble_status.is_empty(),|view|view.child(ble_status))
            .when(s.active && (s.alternating || s.group_performance), |v| v.child(format!("Bar {} · {}", s.bar + 1, s.turn)))
            .when_some(s.drift_ms, |v, drift| v.child(format!("Estimated drift {drift:+.1} ms")))
    }
    fn ble_button(&self,cx:&mut Context<Self>)->Button {
        #[cfg(target_family="wasm")]
        let active={let s=self.music.network_status();s.active&&s.transport=="BLE"};
        #[cfg(target_os="android")]
        let active=crate::ble_clock::enabled();
        #[cfg(all(feature="ble",not(any(target_family="wasm",target_os="android"))))]
        let active=crate::ble_native::enabled();
        #[cfg(all(not(feature="ble"),not(any(target_family="wasm",target_os="android"))))]
        let active=false;
        self.button("music-ble-pairing","BLE pairing",active).on_click(cx.listener(|this,_,_,cx|{
            #[cfg(target_family="wasm")]
            {connection_monitor::warm_alarm();this.music.join_ble();}
            #[cfg(target_os="android")]
            {this.ble_dialog=true;}
            #[cfg(not(any(target_family="wasm",target_os="android")))]
            {this.ble_dialog=true;}
            cx.notify();
        }))
    }
    fn ble_dialog(&self,cx:&mut Context<Self>)->Div {
        let mut content=div().flex().flex_col().gap_3().p_4().bg(rgb(0x202630)).rounded_lg().w(px(340.)).child("BLE music connection");
        #[cfg(target_family="wasm")]
        {
            content=content.child("Available through this computer's BLE connection");
            for (id,name) in self.music.ble_devices(){content=content.child(self.button(SharedString::from(format!("ble-desktop-{id}")),SharedString::from(name),false).on_click(cx.listener(move|this,_,_,cx|{this.music.select_ble_device(&id);this.ble_dialog=false;cx.notify();})));}
        }
        #[cfg(target_os="android")]
        {content=content.child(self.button("ble-role-host","Host",false).on_click(cx.listener(|this,_,_,cx|{if let Err(e)=crate::ble_clock::host(){this.music.status=e;}cx.notify();})))
            .child(self.button("ble-role-join","Join",false).on_click(cx.listener(|this,_,_,cx|{if let Err(e)=crate::ble_clock::join(){this.music.status=e;}cx.notify();})))
            .child(crate::ble_clock::status())
            .child(self.button("ble-stop","Disconnect",false).on_click(cx.listener(|this,_,_,cx|{this.disconnect_session();cx.notify();})));
            for (id,name) in crate::ble_clock::devices(){content=content.child(self.button(SharedString::from(format!("ble-device-{id}")),SharedString::from(name),false).on_click(cx.listener(move|this,_,_,cx|{if let Err(e)=crate::ble_clock::select(&id){this.music.status=e;}cx.notify();})));}
        }
        #[cfg(all(feature="ble",not(any(target_family="wasm",target_os="android"))))]
        {content=content
            .child(self.button("ble-role-host","Host",false).on_click(cx.listener(|this,_,_,cx|{
                if !this.music.network_status().host{let mut options=e_midi::network::Options::host();options.advertise=false;this.music.start_network(options);}
                match this.music.peer_host(){Ok(host)=>crate::ble_native::host(host),Err(e)=>this.music.status=e.to_string()};cx.notify();
            })))
            .child(self.button("ble-role-join","Join",false).on_click(cx.listener(|this,_,_,cx|{crate::ble_native::scan(this.music.join_ble_transport());cx.notify();})))
            .child(crate::ble_native::status());
            for (id,name) in crate::ble_native::devices(){content=content.child(self.button(SharedString::from(format!("ble-device-{id}")),SharedString::from(name),false).on_click(cx.listener(move|_,_,_,cx|{crate::ble_native::select(id.clone());cx.notify();})));}
            content=content.child(self.button("ble-stop","Disconnect",false).on_click(cx.listener(|this,_,_,cx|{this.disconnect_session();cx.notify();})));
        }
        content=content.child(self.button("ble-dialog-close","Close",false).on_click(cx.listener(|this,_,_,cx|{
            #[cfg(target_family="wasm")]
            this.music.select_ble_device("");
            this.ble_dialog=false;cx.notify();
        })));
        div().absolute().inset_0().occlude().flex().items_center().justify_center().bg(rgba(0x00000099)).child(content)
    }
    fn qr_button(&self,cx:&mut Context<Self>)->Button {
        self.button("music-qr-pairing","QR pairing",false).on_click(cx.listener(|this,_,window,cx| {
            #[cfg(not(target_family="wasm"))]
            let result={let status=this.music.network_status();if status.host||status.native_port>0 {Some(crate::qr_pairing::host_link(&status.browser_endpoint,status.native_port))} else if status.active {crate::qr_pairing::joined_pairing(&status.remote_endpoint).map(|p|p.link())}else{None}};
            #[cfg(not(target_family="wasm"))]
            let link=result.as_ref().and_then(|v|v.as_ref().ok()).cloned();
            #[cfg(target_family="wasm")]
            let link={let text=crate::qr_ui::web::current_link();if text.is_empty(){None}else{Some(text)}};
            #[cfg(target_family="wasm")]
            let joined={let status=this.music.network_status();status.active&&status.ready};
            this.qr.update(cx,|qr,cx| {
                qr.show(link,window,cx);
                #[cfg(not(target_family="wasm"))]
                qr.show_native_connection(&this.music.network_status(),cx);
                #[cfg(target_family="wasm")]
                if joined {qr.show_connected(cx);}
                #[cfg(not(target_family="wasm"))]
                if let Some(Err(error))=result {qr.report(error.to_string(),cx);}
            });cx.notify();
        }))
    }
    fn compact_view_controls(&self, cx: &mut Context<Self>) -> Div {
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
            .child(div().text_xs().text_color(rgb(0xa9bbcf)).child(details))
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
    ) -> Button {
        Button::new(id).label(label).small().rounded(px(8.))
            .when(active, |button| button.primary().selected(true))
    }

}
impl Viewer {
    fn render_content(&mut self, window: &mut Window, cx: &mut Context<Self>, safe: (f32, f32, f32, f32)) -> Div {
        #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
        self.poll_pd_audit(window,cx);
        #[cfg(target_family="wasm")]
        crate::web_recovery::viewer_started();
        #[cfg(all(feature="pd-editor",feature="scan"))]
        gpui_pd::set_active(self.pd_mode && self.scan.is_none() && self.atlas_printer.is_none());
        #[cfg(feature="scan")]
        if let Some(printer)=self.atlas_printer.clone() {
            crate::touch::set_scene_input_enabled(false);
            return div().size_full().flex().flex_col().bg(rgb(0x080b0d))
                .child(self.button("leave-atlas-printer","← Anatomy viewer",false).on_click(cx.listener(|this,_,_,cx| {this.atlas_printer=None;cx.notify();})))
                .child(div().flex_1().min_h_0().child(printer));
        }
        #[cfg(feature="scan")]
        if let Some(scan)=self.scan.clone() {
            crate::touch::set_scene_input_enabled(false);
            return div().size_full().flex().flex_col().bg(rgb(0x080b0d))
                .child(div().p_1().child(self.button("leave-scan","← Anatomy viewer",false)
                    .on_click(cx.listener(|this,_,w,cx|this.choose_page(Page::Scene,w,cx)))))
                .child(div().flex_1().min_h_0().child(scan));
        }
        #[cfg(target_family = "wasm")]
        crate::web_recovery::viewer_started();
        #[cfg(target_family = "wasm")]
        if !self.editor_mode && self.last_snapshot.elapsed().as_secs_f32() >= 1. {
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
        #[cfg(feature="pd-editor")]
        {
            gpui_pd::set_active(self.pd_mode);
            if self.music_mode||self.pd_mode{return self.music_dock_page(window,cx);}
        }
        if self.music_mode {return self.music_workspace(window,cx,true);}
        if self.editor_mode {return self.story_workspace(window,cx);}
        if matches!(self.model,Model::AtlasRegion(_)) {return self.atlas_tour_workspace(window,cx);}
        crate::touch::set_scene_input_enabled(!self.script_editor_open && !self.controls_visible && !self.qr.read(cx).open && !self.ble_dialog);
        let width = f32::from(window.viewport_size().width) - safe.1 - safe.3;
        let height = f32::from(window.viewport_size().height) - safe.0 - safe.2;
        let portrait=height>width;
        if self.exploded_view && portrait!=self.exploded_portrait {self.apply_exploded_layout(portrait);}
        let vertical = !self.dicom_mode && !self.exploded_view && height >= 650. && height > width * 1.25;
        let count = if self.cutaway_view || self.exploded_view || self.cinema.is_some() { 1 } else if vertical || width >= 1700. {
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
            // Hidden panels must not reappear with a frame from an older view.
            for image in &mut self.images[count.min(self.view_count)..] {
                if let Some(old)=image.take() {self.retired_images.push(old);}
            }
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
        } + if self.error.is_some() { 38. } else { 0. } + 28.;
        let expanded_height=(height*0.85).clamp(360.,1000.)
            .max(if vertical {count as f32*300.+4.*(count-1) as f32} else if self.dicom_mode {600.} else {360.});
        let content_height = if self.controls_visible {expanded_height} else {(height - self.header_bottom - reserve_now).max(120.)};
        self.panel_extent = if self.dicom_mode {content_height/2.-2.} else if vertical {
            (content_height - 4. * (count - 1) as f32) / count as f32
        } else {
            content_height
        };
        let panel_width = if self.dicom_mode {width/2.-2.} else if vertical {
            width
        } else {
            (width - 4. * (count - 1) as f32) / count as f32
        };
        let panel_height =
            (self.panel_extent - if self.dicom_mode {24.} else if self.controls_visible { 26. } else { 0. }).max(64.);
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
        self.refresh_demo_region();
        self.refresh_dicom();
        self.paint(cx);
        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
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
                Model::AtlasRegion(_) => "Atlas structure in native MRI coordinates (mm).",
                Model::Tissue => "Recommended brain STL: intensity-derived folds at native MRI resolution (1 x 1 x 1.5 mm). Life size, without decimation.",
            }));
        let compact = f32::from(window.viewport_size().width) < 600.;
        let header = if compact {
            self.compact_view_controls(cx)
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
                        if self.model_animation_enabled() {
                            "Animate: on"
                        } else {
                            "Animate: off"
                        },
                        self.model_animation_enabled(),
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
                            if this.exploded_view {this.apply_exploded_layout(this.exploded_portrait);cx.notify();return;}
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
        let header = if self.controls_visible && !self.dicom_mode && !self.cutaway_view {
            div().flex().flex_col().gap_3().p_2().child(self.top_bar(cx))
                .child(self.controls_group("controls-view","View and export",header))
        } else {
            div().p_2().child(self.top_bar(cx))
        };
        let weak = cx.entity().downgrade();
        let page_scroll=self.page_scroll.clone();
        let header = header.when_some(self.selected_region_name().filter(|_|self.dicom_mode),|view,name|
            view.child(div().px_2().py_1().text_sm().text_color(rgb(0xd4eee6)).child(format!("{}: {name}",if self.demo_region_follows_cut() {"Cut intersection estimate"} else {"Region estimate"}))));
        let header = header.flex_shrink_0().relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, _, cx| {
                    let bottom = f32::from(bounds.origin.y + bounds.size.height)-f32::from(page_scroll.offset().y);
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
        } + if self.error.is_some() { 38. } else { 0. } + 28.;
        let view_height = if self.controls_visible {expanded_height} else {
            (f32::from(window.viewport_size().height) - self.header_bottom - reserve - safe.2).max(120.)
        };
        let viewport = div()
            .flex()
            .when(!self.controls_visible,|view|view.flex_grow(1.))
            .when(self.vertical_views, |view| view.flex_col())
            .gap_1()
            .h(px(view_height))
            .flex_shrink_0()
            .min_h_0()
            .w_full()
            .when(!self.dicom_mode,|view|view.children((0..self.view_count).map(|i|self.scene_panel(i,cx))))
            .when(self.dicom_mode,|view|view.flex_col()
                .child(div().flex().flex_1().min_h_0().gap_1().child(self.dicom_panel(0,cx)).child(self.dicom_panel(2,cx)))
                .child(div().flex().flex_1().min_h_0().gap_1().child(self.dicom_panel(1,cx))
                    .child(div().flex().flex_col().flex_1().min_w_0().min_h_0()
                        .child(div().text_xs().h(px(24.)).px_2().child("3D cutaway - orbit / drag to slice"))
                        .child(self.scene_panel(0,cx)))));
        div().relative().flex().flex_col().size_full().font_family("Inter").bg(rgb(0x0c1422)).text_color(rgb(0xe5edf7))
            .child(div().relative().flex_1().min_h_0().w_full().child(
                div().id("viewer-page-scroll").size_full().overflow_y_scroll().track_scroll(&self.page_scroll)
                    .child(div().flex().flex_col().min_h_full().w_full()
                        .child(header).child(viewport)
            .when_some(self.error.clone(),|view,error|view.child(div().p_3().text_color(rgb(0xffb6ab)).child(error)))
            .when_some(self.export_status.clone().filter(|_|self.controls_visible),|view,status|view.child(div().p_3().text_xs().child(status)))
            .when(self.controls_visible,|view|view.child(div().p_3().text_xs().text_color(rgb(0xa9bbcf)).child(if compact {"Scroll the page to reach each view"} else {"Scroll the page to reach the views · Ctrl+wheel: zoom · Drag: orbit · Shift/right-drag: pan"})))
                    )
            ).child(gpui_kit::component::scroll::Scrollbar::vertical(&self.page_scroll)
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always)))
            .child(self.status_bar(compact))
            .child(self.script_editor_overlay(cx)).child(self.qr.clone())
    }
}

impl Render for Viewer {
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        if let Some(page) = self.pending_page.take() {
            self.apply_page(page, window, cx);
            // A late join packet can carry the page and its state together.
            self.poll_session_view(cx);
        }
        #[cfg(feature="pd-editor")]
        if self.presentation_sync.live.pending.is_some() {
            self.ensure_pd_workspace(window,cx);
            if let (Some(workspace),Some(doc))=(&self.pd_workspace,self.presentation_sync.live.pending.take()){
                if let Err(error)=workspace.update(cx,|w,cx|w.follow_document(&doc,cx)) {
                    log::warn!("Pd document sync: {error}");
                    self.pd_pending=None;
                }
            }
        }
        #[cfg(feature="pd-editor")]
        if self.pd_pending.is_some() {
            self.ensure_pd_workspace(window,cx);
            if let (Some((frame, at)), Some(clock)) = (self.pd_pending.take(), self.music.session_clock()) {
                self.follow_pd(frame,clock.host_ms-at);
            }
        }
        #[cfg(target_os = "android")]
        let safe = gpui_mobile::android::jni::platform()
            .and_then(|platform| platform.primary_window())
            .map(|win| { let s=win.safe_area_insets_logical(); (s.top,s.right,s.bottom,s.left) })
            .unwrap_or_default();
        #[cfg(target_os = "windows")]
        let safe = if window.is_maximized() && !window.is_fullscreen() {
            window.display(cx).map(|display| {
                let bottom = taskbar_inset(
                    display.bounds().bottom().into(),
                    display.visible_bounds().bottom().into(),
                    window.bounds().bottom().into(),
                );
                (0., 0., bottom, 0.)
            }).unwrap_or_default()
        } else { Default::default() };
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        let safe = (0., 0., 0., 0.);
        let content=self.render_content(window,cx,safe);
        let content=div().relative().size_full().child(content).when(self.ble_dialog,|view|view.child(self.ble_dialog(cx)));
        #[cfg(feature="pd-editor")]
        let content=self.with_vu_overlay(content,window,cx);
        let content=self.with_connection_monitor(content,window,cx);
        // Apply system bars to every view, including Music/Pd's early returns.
        // Layout supplies absolute hit-test bounds, so touch coordinates stay in
        // window space and must not have the insets subtracted a second time.
        if safe != (0., 0., 0., 0.) {
            div().size_full().bg(rgb(0x0c1422))
                .pt(px(safe.0)).pr(px(safe.1)).pb(px(safe.2)).pl(px(safe.3))
                .child(content)
        } else { content }
    }
}

// GPUI reports logical screen coordinates. An auto-hidden taskbar leaves
// almost the whole monitor in the work area, then covers the bottom row.
#[cfg(any(target_os = "windows", test))]
fn taskbar_inset(screen_bottom: f32, work_bottom: f32, client_bottom: f32) -> f32 {
    let usable_bottom = if screen_bottom - work_bottom <= 2. {
        screen_bottom - 48.
    } else {
        work_bottom
    };
    (client_bottom - usable_bottom).max(0.).ceil()
}

#[cfg(test)]
mod taskbar_tests {
    use super::taskbar_inset;

    #[test]
    fn maximized_taskbar_clearance() {
        assert_eq!(taskbar_inset(1080., 1032., 1032.), 0.);
        assert_eq!(taskbar_inset(1080., 1016., 1080.), 64.);
        assert_eq!(taskbar_inset(1080., 1078., 1078.), 46.);
        assert_eq!(taskbar_inset(0., 0., 0.), 48.);
    }
}

#[cfg(test)]
mod android_timeline_tests {
    #[test]
    fn bundled_timelines_validate() {
        use brain_viewer_core::cinema::{Cue,Player};
        for source in [include_str!("../../../scripts/cinema-demo/android/portrait.json"),include_str!("../../../scripts/cinema-demo/android/wide.json")] {
            let cues:Vec<Cue>=serde_json::from_str(source).unwrap();
            assert!(cues.len()>80);
            assert!(Player::new(cues).unwrap().looping);
        }
    }
}
