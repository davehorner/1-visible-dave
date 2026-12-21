#[cfg(target_family = "wasm")]
mod print_web;
// Desktop scanning chamber. Nightshade stays on one dedicated worker; GPUI
// receives only completed images through a single coalesced mailbox.
mod fracture;
mod fracture_sync;
mod classic;
mod supernova;
mod physics;
mod hand;
mod tour;
mod name_picture;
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
    published:Option<(usize,fracture_sync::Plan)>,
    remote_plan:Option<fracture_sync::Plan>,
    remote_time: Option<(Instant,f32)>,
    chamber:usize,
    censored:bool,
    resume_at: Option<Instant>,
    play_action_at: Option<Instant>,
    chamber_action_at:Option<Instant>,
    dicom_time: f32,
    dicom_frame_driven: bool,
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
            published:None,remote_plan:None,remote_time:None, chamber:classic::ORIGINAL,censored:false,
            resume_at: None,
            play_action_at: None,
            chamber_action_at:None,
            dicom_time: 0.,
            dicom_frame_driven: false,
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
impl Controls {
    fn enter_chamber(&mut self, chamber: usize) {
        if self.chamber == chamber { return; }
        self.chamber = chamber;
        if chamber == classic::CHARM { self.cloud = false; self.slices = None; }
        self.dicom_time = 0.;
        self.published = None;
        self.seek = None;
        self.remote_time = None;
        self.remote_plan = None;
    }
    fn timeline(&self) -> f32 {
        if self.published.is_none() {
            if let Some((at, position)) = self.remote_time {
                return follow_position(position,at.elapsed().as_secs_f32().min(2.),self.paused,tour::duration(self.chamber));
            }
        }
        self.seek.unwrap_or(self.dicom_time)
    }
    fn switch_chamber(&mut self) {
        let now=Instant::now();
        if self.remote_time.is_some_and(|(at,_)|now.saturating_duration_since(at)<Duration::from_secs(2)) {return;}
        if self.chamber_action_at.is_some_and(|last|now.saturating_duration_since(last)<Duration::from_millis(350)) {return;}
        self.chamber_action_at=Some(now);self.enter_chamber(classic::next(self.chamber));self.resume();self.seek=Some(0.);
    }
    fn pinch_zoom(&mut self,ratio:f32,now:Instant) {
        self.interaction(now);self.zoom=(self.zoom*ratio).clamp(0.6,1.6);
    }
    fn interaction(&mut self,now:Instant) {
        self.resume_at=Some(now+Duration::from_secs(3));
    }
    fn resume(&mut self) {
        self.resume_at=None;
        self.slices=None;
        self.cloud=false;
        self.paused=false;
    }
    fn toggle_playback(&mut self,now:Instant)->Option<bool> {
        // Android can deliver a native touch click and a synthesized mouse
        // click for the same tap. Apply only one playback action per tap.
        if self.play_action_at.is_some_and(|last|now.saturating_duration_since(last)<Duration::from_millis(350)) {return None;}
        self.play_action_at=Some(now);
        let resuming=self.paused || self.slices.is_some();
        if resuming {self.resume();}else{self.resume_at=None;self.paused=true;}
        Some(resuming)
    }
    fn resume_idle(&mut self,now:Instant,holding:bool)->bool {
        if holding {if self.resume_at.is_some(){self.interaction(now);}return false;}
        if self.resume_at.is_some_and(|deadline|now>=deadline){
            self.resume();return true;
        }
        false
    }
}
#[cfg(test)]
fn advance_chamber(time: f32, delta: f32, paused: bool, seek: Option<f32>, full_cycle: &mut bool, completed: &mut bool) -> f32 {
    advance_timeline(time,delta,paused,seek,full_cycle,completed,scene::DURATION)
}
fn advance_timeline(time:f32,delta:f32,paused:bool,seek:Option<f32>,full_cycle:&mut bool,completed:&mut bool,duration:f32)->f32 {
    if let Some(seek)=seek {
        *full_cycle=seek==0.;
        return seek;
    }
    if paused {return time;}
    let next=time+delta;
    if next>=duration {
        *completed |= *full_cycle;
        *full_cycle=true;
    }
    next%duration
}
// The host owns chamber transitions. Hold the last frame across a delayed boundary.
fn follow_position(position:f32,age:f32,paused:bool,duration:f32)->f32 {
    (position+if paused {0.} else {age}).clamp(0.,duration-0.001)
}
fn natural_loop_finished(previous:f32,next:f32,paused:bool,seek:Option<f32>)->bool {
    !paused && seek.is_none() && next<previous
}
struct MriUpdate {
    atlas_region:Option<u8>,
    colored_rows: [Option<[f32; 2]>; 3],
    images: [brain_viewer_core::dicom_view::SliceImage; 3],
    slices: slicing::Slices,
}
#[derive(Clone, Copy)]
struct Presentation {
    visible_atlas: Option<u8>,
    chamber:usize,
    physical_pieces:usize,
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
    Dicom { view:usize, gesture:slicing::SliceGesture, rect:[f32;4], start:[f32;2], slices:slicing::Slices },
}
#[derive(serde::Serialize,serde::Deserialize)]
pub(crate) struct ScanSnapshot {
    fracture:fracture_sync::Page,
    chamber:usize, position:f32, paused:bool,
    yaw:f32,pitch:f32,zoom:f32,cloud:bool,
    slices:Option<slicing::Slices>,
    pub(crate) video:crate::reference_video::VideoSnapshot,
}
impl Chamber {
    #[cfg(feature="pd-timing")]
    pub(crate) fn audit_scan(&mut self, action:i32, cx:&mut Context<Self>) -> serde_json::Value {
        if action == 245 || (1800..=2200).contains(&action) || (2800..=3200).contains(&action) {
            self.reference.update(cx,|v,cx|v.calibrate(action,cx));
        }
        if action == 243 {
            self.reference.update(cx, |v,cx| v.toggle_playback(cx));
        }
        if action == 244 {
            self.reference.update(cx,|v,cx|v.next_track(cx));
        }
        let mut c = self.controls.lock().unwrap();
        match action {
            241 => c.switch_chamber(),
            242 => {
                c.yaw += 0.45;
                c.pitch = 0.22;
                c.pinch_zoom(1.2, Instant::now());
            }
            _ => {}
        }
        let result = serde_json::json!({
            "chamber":c.chamber,"time":c.timeline(),"paused":c.paused,
            "rendered":self.presentation.filter(|p|p.chamber==c.chamber).map(|p|p.time),
            "players":crate::reference_video::audit_players(),
            "trim_ms":self.reference.read(cx).trim(),
            "media_trim_ms":self.reference.read(cx).media_trim(),
            "prepare":self.reference.read(cx).snapshot().prepare_id,
            "camera":[c.yaw,c.pitch,c.zoom],"age":c.remote_time.map(|(t,_)|t.elapsed().as_secs_f32()),
            "video":self.reference.read(cx).snapshot()
        });
        drop(c);
        if action != 239 {cx.notify();}
        result
    }
    pub(crate) fn set_video_follower(&self, following: bool, cx: &mut App) {
        if self.reference.read(cx).following() != following {
            self.reference.update(cx, |video,cx| video.set_following(following,cx));
        }
    }
    pub(crate) fn video_transition(&self,cx:&App)->(bool,usize,u32,Option<u32>,bool) {
        self.reference.read(cx).transition()
    }
    pub(crate) fn snapshot(&self,cx:&App,rtt:Option<f64>,ack:Option<u32>)->Option<ScanSnapshot> {
        let c=self.controls.lock().unwrap().clone();
        let video=self.reference.read(cx).session_snapshot(rtt,ack);
        let (chamber,plan)=c.published?;
        if chamber!=c.chamber {return None;}
        let key=(chamber,plan.floor.len());
        let cursor=if self.sent_floor.get()==Some(key) {self.page_cursor.get()}else{0};
        self.sent_floor.set(Some(key));
        self.page_cursor.set(cursor.wrapping_add(1));
        Some(ScanSnapshot {fracture:plan.page(cursor),chamber,position:c.seek.unwrap_or(c.dicom_time),paused:c.paused,
            yaw:c.yaw,pitch:c.pitch,zoom:c.zoom,cloud:c.cloud,slices:c.slices,
            video})
    }
    pub(crate) fn follow(&mut self,s:ScanSnapshot,age:f32,cx:&mut Context<Self>) {
        if s.chamber>classic::CHARM || !s.position.is_finite() || !s.zoom.is_finite()
            || !s.yaw.is_finite() || !s.pitch.is_finite()
            || s.slices.is_some_and(|v|v.active>=3 || v.positions.iter().any(|x|!x.is_finite())) {return;}
        if !s.fracture.valid_for(s.chamber) {return;}
        let plan=self.receivers[s.chamber].receive(s.fracture);
        let mut c=self.controls.lock().unwrap();
        c.enter_chamber(s.chamber);
        c.remote_plan=plan;
        c.paused=s.paused;
        c.remote_time=Some((Instant::now(),s.position.max(0.)+if s.paused {0.}else{age}));
        c.yaw=s.yaw;c.pitch=s.pitch;c.zoom=s.zoom.clamp(0.6,1.6);
        c.cloud=s.cloud;c.slices=s.slices;c.resume_at=None;
        drop(c);
        self.reference.update(cx,|v,cx|v.follow(s.video,age,cx));
        cx.notify();
    }
}
pub struct Chamber {
    sent_floor:std::cell::Cell<Option<(usize,usize)>>,
    page_cursor:std::cell::Cell<usize>,
    receivers:[fracture_sync::Receiver;5],
    fracture_count_input: Option<Entity<gpui_kit::component::combobox::ComboboxState<gpui_kit::component::searchable_list::SearchableVec<String>>>>,
    fracture_input_count:usize,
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
    mri_region:Option<u8>,
    colored_rows: [Option<[f32; 2]>; 3],
    viewport_bounds: [f32; 4],
    chamber_label_bounds:[f32;4],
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
    viewport_touches:crate::touch::Tracker,
    pinching:bool,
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
fn requested_slices(c: &Controls) -> slicing::Slices {
    let mut slices=c.slices.unwrap_or_else(||if c.chamber==classic::ORIGINAL {classic::slices(c.dicom_time)}else{slicing::animated_slices(c.dicom_time)});
    slices.positions=slices.positions.map(|p|(p*256.).round()/256.);
    slices
}
fn dicom_update_for(chamber:usize,volume:&brain_viewer_core::cutaway::SliceVolume,bounds:[[f32;3];2],slices:slicing::Slices)->MriUpdate {
    let images=std::array::from_fn(|axis| {
        let mut image=brain_viewer_core::dicom_view::reslice_with_lines(volume,bounds,axis,slices.cut(),false);
        match chamber {
            classic::CHARM | classic::ATLAS => {},
            classic::ORIGINAL => slicing::mark_crosshair(&mut image, axis, slices),
            _ => slicing::mark_plane_intersections(&mut image, axis, slices),
        }
        image
    });
    MriUpdate{images,slices,atlas_region:None,colored_rows:[None;3]}
}
fn atlas_dicom_update(volume:&brain_viewer_core::cutaway::SliceVolume,bounds:[[f32;3];2],slices:slicing::Slices,atlas:&brain_viewer_core::atlas::Atlas,selected:Option<u8>)->MriUpdate {
    use brain_viewer_core::atlas::{ALL_NO_BROAD_TISSUE, tour_selection_contains};
    let Some(selection) = selected else {
        return dicom_update_for(classic::ATLAS, volume, bounds, slices);
    };
    let region = if selection == ALL_NO_BROAD_TISSUE {
        Some(atlas.label_at_cut_intersection(volume, bounds, slices.cut()))
            .filter(|&id| tour_selection_contains(selection, id))
    } else {
        Some(selection)
    };
    let images = std::array::from_fn(|axis| {
        brain_viewer_core::dicom_view::reslice_selected_with_lines(
            volume, bounds, axis, slices.cut(), atlas, selection, false)
    });
    let colored_rows = std::array::from_fn(|axis| region.and_then(|_| tour::colored_rows(&images[axis])));
    MriUpdate { images, slices, atlas_region: region, colored_rows }
}
fn publish_dicom(chamber:usize,volume:&brain_viewer_core::cutaway::SliceVolume,bounds:[[f32;3];2],slices:slicing::Slices,mailbox:&Arc<Mutex<Mailbox>>) {
    let update=dicom_update_for(chamber,volume,bounds,slices);
    mailbox.lock().unwrap().mri=Some(update);
}
type DicomData=(Arc<brain_viewer_core::cutaway::SliceVolume>,[[f32;3];2]);
#[cfg(not(target_family="wasm"))]
fn start_dicom(controls:Arc<Mutex<Controls>>,mailbox:Arc<Mutex<Mailbox>>,stop:Arc<AtomicBool>) -> Result<DicomData,Box<dyn std::error::Error>> {
    let (ready,loaded)=std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new().name("dave-dicom-slices".into()).spawn(move||{
        let (volume,bounds)=match brain_viewer_core::reconstruction::dicom_preview(){
            Ok((volume,bounds))=>(Arc::new(volume),bounds),Err(error)=>{let _=ready.send(Err(error.to_string()));return;}
        };
        let (mut slices,mut preview_chamber)={let state=controls.lock().unwrap();(requested_slices(&state),state.chamber)};
        publish_dicom(preview_chamber,&volume,bounds,slices,&mailbox);
        let _=ready.send(Ok((volume.clone(),bounds)));
        while !stop.load(Ordering::Acquire) {
            let state=controls.lock().unwrap();
            if state.dicom_frame_driven {break;}
            let next=requested_slices(&state);
            if slices.key()!=next.key() || preview_chamber!=state.chamber {publish_dicom(state.chamber,&volume,bounds,next,&mailbox);slices=next;preview_chamber=state.chamber;}
            drop(state);
            std::thread::sleep(Duration::from_millis(33));
        }
    })?;
    loaded.recv()?.map_err(|error|std::io::Error::other(error).into())
}
#[cfg(target_family="wasm")]
async fn start_dicom(controls:Arc<Mutex<Controls>>,mailbox:Arc<Mutex<Mailbox>>,stop:Arc<AtomicBool>) -> Result<DicomData,Box<dyn std::error::Error>> {
    let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview()?;
    let volume=Arc::new(volume);let data=(volume.clone(),bounds);
    let (mut slices,mut preview_chamber)={let state=controls.lock().unwrap();(requested_slices(&state),state.chamber)};
    publish_dicom(preview_chamber,&volume,bounds,slices,&mailbox);
    wasm_bindgen_futures::spawn_local(async move{
        while !stop.load(Ordering::Acquire){
            browser_tick().await;
            let state=controls.lock().unwrap();
            if state.dicom_frame_driven {break;}
            let next=requested_slices(&state);
            if slices.key()!=next.key() || preview_chamber!=state.chamber {publish_dicom(state.chamber,&volume,bounds,next,&mailbox);slices=next;preview_chamber=state.chamber;}
        }
    });
    browser_tick().await;
    Ok(data)
}
async fn worker_async(
    controls: Arc<Mutex<Controls>>,
    mailbox: Arc<Mutex<Mailbox>>,
    stop: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(target_family="wasm"))]
    let (volume,bounds)=start_dicom(controls.clone(),mailbox.clone(),stop.clone())?;
    #[cfg(target_family="wasm")]
    let (volume,bounds)=start_dicom(controls.clone(),mailbox.clone(),stop.clone()).await?;
    let size = controls.lock().unwrap().size;
    let mut chamber = scene::ChamberScene::new_async(size[0], size[1]).await?;
    controls.lock().unwrap().dicom_frame_driven=true;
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
    let mut presented_mri_key=None;
    #[cfg(target_os="android")]
    let mut sync_log_bucket=None;
    while !stop.load(Ordering::Acquire) {
        let tick = Instant::now();
        let mut c = {
            let mut c = controls.lock().unwrap();
            let result = c.clone();
            c.seek = None;
            c.print_requested = false;
            result
        };
        let delta = tick.duration_since(previous).as_secs_f32().min(0.1);
        previous = tick;
        chamber.following=c.remote_time.is_some_and(|(at,_)|at.elapsed().as_secs_f32()<2.);
        if c.chamber!=chamber.chamber {
            chamber.select_chamber(c.chamber)?;time=0.;full_cycle=true;last_rendered=None;mri_key=None;
            presentations.clear();
            presented_mri_key=None;
            // Atlas mesh creation can span several snapshots. Read the newest
            // clock and plan before drawing, even if the original cue expired.
            let mut shared=controls.lock().unwrap();
            if shared.chamber!=chamber.chamber {continue;}
            shared.fracture_count=chamber.fracture_count;
            let seek=shared.seek.take().or(c.seek);
            let print=c.print_requested;
            c=shared.clone();
            c.seek=seek;
            c.print_requested=print;
            chamber.following=c.remote_time.is_some_and(|(at,_)|at.elapsed().as_secs_f32()<2.);
            previous=Instant::now();
        }
        if chamber.following {
            // Ignore local fracture clicks during a host-controlled generation.
            fracture_revision=c.fracture_revision;
            if let Some(plan)=c.remote_plan.as_ref() {
                if chamber.incompatible(plan) {
                    // A different host or an independently completed loop has
                    // changed the collision world. Discard that world as a unit.
                    chamber=scene::ChamberScene::new_async(c.size[0],c.size[1]).await?;
                    chamber.set_slice_bounds(bounds);
                    chamber.following=true;
                    chamber.select_chamber(c.chamber)?;
                    presentations.clear();
                    last_rendered=None;
                    mri_key=None;
                    presented_mri_key=None;
                }
                let before=chamber.plan();
                if before.active!=plan.active || before.floor.len()!=plan.floor.len() {
                    chamber.follow_plan(plan);
                    last_rendered=None;
                    presentations.clear();
                    controls.lock().unwrap().fracture_count=chamber.fracture_count;
                    // Refresh the deadline after a potentially expensive physics bake.
                    #[cfg(target_family="wasm")]
                    browser_tick().await;
                    continue;
                }

            } else {
                // Wait for missing history pages instead of committing a local pile.
                #[cfg(target_family="wasm")]
                browser_tick().await;
                #[cfg(not(target_family="wasm"))]
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        }
        let previous_time=time;
        let duration=tour::duration(chamber.chamber);
        if let Some((at, position))=c.remote_time.filter(|(at,_)| at.elapsed().as_secs_f32()<2.) {
            c.seek=Some(follow_position(position,at.elapsed().as_secs_f32(),c.paused,duration));
        }
        time=advance_timeline(time,delta,c.paused,c.seek,&mut full_cycle,&mut chamber_loop_complete,duration);

        if c.fracture_revision != fracture_revision {
            chamber.fracture_count = c.fracture_count;
            chamber.reroll();
            fracture_revision = c.fracture_revision;
        }
        if natural_loop_finished(previous_time,time,c.paused,c.seek) {
            chamber.next_loop();chamber.switch_chamber()?;
            c.chamber=chamber.chamber;last_rendered=None;mri_key=None;
            let mut shared=controls.lock().unwrap();
            if shared.remote_time.is_some_and(|(at,_)|at.elapsed().as_secs_f32()<2.) {continue;}
            shared.enter_chamber(chamber.chamber);
            if shared.fracture_revision==c.fracture_revision {shared.fracture_count=chamber.fracture_count;}
        }
        let atlas_tour=if chamber.chamber==1 {tour::Tour::load(&volume,bounds)?.slices(time)}else{None};
        let mut slices=c.slices.unwrap_or_else(||atlas_tour.map_or_else(||if chamber.chamber==classic::ORIGINAL {classic::slices(time)}else{slicing::animated_slices(tour::scene_time(chamber.chamber,time))},|(_,s)|s));
        if chamber.chamber == classic::CHARM && c.slices.is_none() {
            slices = tour::Tour::charm_slices(&volume, bounds, time)?;
        }
        let precision=if chamber.chamber==1 || chamber.chamber==classic::CHARM {4096.}else{256.};
        slices.positions=slices.positions.map(|p|(p*precision).round()/precision);
        chamber.censored=c.censored;
        chamber.frame_slices=Some(slices);
        chamber.tour_region=if c.slices.is_none() {atlas_tour.map(|(id,_)|id)}else{None};
        chamber.label_region=if chamber.chamber==1 {Some(brain_viewer_core::atlas::Atlas::embedded()?.label_at_cut_intersection(&volume,bounds,slices.cut()))}else{None};
        chamber.inspection = c.slices.map(|_| slices);
        let key = (slices.key(), c.slices.is_some());
        if c.slices.is_some() && mri_key != Some(key) {
            let image=if chamber.chamber==1 {
                brain_viewer_core::dicom_view::reslice_selected_with_lines(&volume,bounds,slices.active,slices.cut(),brain_viewer_core::atlas::Atlas::embedded()?,brain_viewer_core::atlas::ALL_NO_BROAD_TISSUE,false)
            }else{brain_viewer_core::dicom_view::reslice_with_lines(&volume,bounds,slices.active,slices.cut(),false)};
            chamber.update_cap(&image,slices);
            mri_key=Some(key);
        }
        let state = (
            fracture_revision,
            time.to_bits(),
            c.size,
            c.yaw.to_bits(),
            c.pitch.to_bits(),
            c.zoom.to_bits(),
            c.cloud,
            c.censored,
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
                visible_atlas: chamber.visible_atlas,
                chamber:chamber.chamber,physical_pieces:chamber.physical_piece_count(),
                geometry: chamber.geometry(
                    slices,
                    !c.cloud || c.slices.is_some(),
                ),
                slices,
                time,
                seed: chamber.plan().active.seed,
                fragments: chamber.fragments.len(),
            };
            presentations.push_back((chamber.last_sequence(), presentation));
            while presentations.len() > 6 {
                presentations.pop_front();
            }
            last_rendered = Some(state);
        }
        {
            let mut shared=controls.lock().unwrap();
            if shared.chamber==chamber.chamber {
                if !chamber.following && shared.fracture_revision==fracture_revision {
                    shared.fracture_count=chamber.fracture_count;
                }
                shared.dicom_time=time;
                shared.published=Some((chamber.chamber,chamber.plan()));
            }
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
                // Publish the reslices with their completed GPU frame, rather
                // than allowing the MRI clock to run ahead of slow readbacks.
                let charm_phase = (presentation.chamber == classic::CHARM)
                    .then(|| scene::chamber_cue(classic::CHARM, presentation.time).phase);
                let update_key=(presentation.chamber,presentation.slices.key(),charm_phase,presentation.visible_atlas);
                let update=if presented_mri_key!=Some(update_key) {
                    let slices=presentation.slices;
                    presented_mri_key=Some(update_key);
                    Some(if let Some(phase) = charm_phase {
                        use brain_viewer_core::dicom_view::{reslice_atlas_with_lines, reslice_selected_with_lines};
                        let atlas = brain_viewer_core::atlas::Atlas::charm_for(if phase == 2 { 2 } else { 0 })?;
                        let images = std::array::from_fn(|axis| {
                            if phase == 3 {
                                reslice_atlas_with_lines(&volume, bounds, axis, slices.cut(), atlas, 0, false)
                            } else {
                                let id = if phase < 3 { phase + 1 } else { phase };
                                reslice_selected_with_lines(&volume, bounds, axis, slices.cut(), atlas, id as u8, false)
                            }
                        });
                        MriUpdate { images, slices, atlas_region: None, colored_rows: [None; 3] }
                    } else if presentation.chamber==1 {atlas_dicom_update(&volume,bounds,slices,brain_viewer_core::atlas::Atlas::embedded()?,presentation.visible_atlas)}else{dicom_update_for(presentation.chamber,&volume,bounds,slices)})
                } else {None};
                let mut out = mailbox.lock().unwrap();
                let sequence=frame.id.sequence;
                out.frame = Some(frame);
                let mut presentation=*presentation;
                presentation.geometry.occlusion=chamber.take_picture_mask(sequence).unwrap_or([u64::MAX;576]);
                out.presentation = Some(presentation);
                if let Some(update)=update {out.mri=Some(update);}
                #[cfg(target_os="android")]
                if sync_log_bucket!=Some((presentation.time/2.) as u32) {
                    sync_log_bucket=Some((presentation.time/2.) as u32);
                    log::info!("Scan sync: frame={} time={:.3} slices={:?} heads={:?}",sequence,presentation.time,presentation.slices.positions,presentation.geometry.heads);
                }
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
        #[cfg(not(any(target_family = "wasm", target_os = "android")))]
        if std::env::args_os().any(|arg| arg == "--charm") {
            let mut c = controls.lock().unwrap();
            c.enter_chamber(classic::CHARM);
            if std::env::args_os().any(|arg| arg == "--skin") {
                c.seek = Some(tour::phase_start(classic::CHARM, 1));
                c.paused = true;
            }
        }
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
                        let resumed=this.printer.is_none() && this.controls.lock().unwrap().resume_idle(Instant::now(),this.dragging.is_some()||this.touch_id.is_some()||this.viewport_touches.is_active());
                        let selected=this.controls.lock().unwrap().chamber;
                        let mut out = this.mailbox.lock().unwrap();
                        if out.presentation.is_some_and(|p|p.chamber!=selected) {
                            out.presentation=None;
                            out.frame=None;
                            out.mri=None;
                        }
                        let mut changed = resumed;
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
                                this.seed = presentation.seed;
                                this.fragments = presentation.fragments;
                                this.presentation = Some(presentation);
                            }
                        }
                        if let Some(update) = out.mri.take() {
                            changed = true;
                            this.slices = update.slices;
                            this.mri_region=update.atlas_region;
                            this.colored_rows=update.colored_rows;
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
            sent_floor:Default::default(),page_cursor:Default::default(),receivers:Default::default(),
            fracture_count_input: None,
            fracture_input_count:0,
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
            mri_region:None,
            colored_rows: [None; 3],
            viewport_bounds: [0.; 4],
            chamber_label_bounds:[0.;4],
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
            touch_id: None,viewport_touches:Default::default(),pinching:false,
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
        controls.interaction(Instant::now());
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
    fn remote_scan_pause_and_boundary_follow_host() {
        for id in 0..=super::classic::CHARM {
            let duration=super::tour::duration(id);
            assert_eq!(super::follow_position(11.,0.5,true,duration),11.);
            assert_eq!(super::follow_position(11.,0.5,false,duration),11.5);
            assert!(super::follow_position(duration-0.1,1.,false,duration)<duration);
        }
    }
    #[test]
    fn atlas_dicom_colors_only_visible_meshes() {
        let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview().unwrap();
        let tour=super::tour::Tour::load(&volume,bounds).unwrap();let atlas=brain_viewer_core::atlas::Atlas::embedded().unwrap();
        for i in [0,1,21,70,140] {
            let (id,slices)=tour.slices(super::tour::START+i as f32*4.+2.).unwrap();
            let update=super::atlas_dicom_update(&volume,bounds,slices,atlas,Some(id));assert_eq!(update.atlas_region,Some(id));
            let gray=super::dicom_update_for(super::classic::ATLAS,&volume,bounds,slices);assert_eq!(gray.atlas_region,None);
            let hidden = super::atlas_dicom_update(&volume,bounds,slices,atlas,None);
            assert_eq!(hidden.atlas_region, None);
            for (axis, (image,plain)) in update.images.iter().zip(gray.images.iter()).enumerate() {
                assert_eq!(hidden.images[axis].rgba, plain.rgba);
                assert!(plain.rgba.chunks_exact(4).all(|p| p[0]==p[1] && p[1]==p[2]));
                assert!(update.colored_rows[axis].is_some());
                let expected = brain_viewer_core::dicom_view::reslice_selected_with_lines(
                    &volume, bounds, axis, slices.cut(), atlas, id, false);
                assert!(expected.rgba.chunks_exact(4).any(|p| p[0]!=p[1] || p[1]!=p[2]), "missing region {id} on axis {axis}");
                assert!(image.rgba == expected.rgba, "unexpected label on axis {axis}");
                assert!(image.rgba.chunks_exact(4).zip(plain.rgba.chunks_exact(4)).any(|(a,b)|a!=b),"every plane through the selected point must be colored");
            }
        }
    }
    #[test]
    fn pinch_scales_camera_distance_without_changing_slice_selection() {
        let mut c=super::Controls::default();c.slices=Some(super::slicing::Slices::default());let slices=c.slices;
        c.pinch_zoom(0.75,Instant::now());assert_eq!(c.zoom,0.75);assert_eq!(c.slices,slices);
        c.pinch_zoom(2.,Instant::now());assert_eq!(c.zoom,1.5);
        c.pinch_zoom(10.,Instant::now());assert_eq!(c.zoom,1.6);
        c.pinch_zoom(0.01,Instant::now());assert_eq!(c.zoom,0.6);assert!(c.resume_at.is_some());
    }
    #[test]
    fn switching_chambers_discards_the_old_time_before_mesh_loading() {
        let mut c=super::Controls::default();
        c.dicom_time=53.65;
        c.seek=Some(52.);
        c.enter_chamber(super::classic::ATLAS);
        assert_eq!(c.timeline(),0.);
        c.paused=true;
        c.remote_time=Some((Instant::now(),3.25));
        c.enter_chamber(super::classic::ATLAS);
        assert_eq!(c.timeline(),3.25);
        c.enter_chamber(super::classic::DAVE);
        assert_eq!(c.timeline(),0.);
    }
    #[test]
    fn chamber_label_switch_resumes_from_empty_and_ignores_duplicate_taps() {
        let mut controls=super::Controls::default();controls.paused=true;controls.cloud=true;
        controls.slices=Some(super::slicing::Slices::default());controls.switch_chamber();
        assert_eq!(controls.chamber,super::classic::DAVE);assert_eq!(controls.seek,Some(0.));assert!(!controls.paused);assert!(!controls.cloud);assert!(controls.slices.is_none());
        controls.switch_chamber();assert_eq!(controls.chamber,super::classic::DAVE,"native and synthesized clicks must switch only once");
    }
    #[test]
    fn chamber_first_loop_excludes_pauses_and_partial_seeked_cycles() {
        let (mut full,mut completed)=(true,false);
        let t=super::advance_chamber(0.,scene::DURATION-1.,false,None,&mut full,&mut completed);
        assert!(!completed);
        assert_eq!(super::advance_chamber(t,60.,true,None,&mut full,&mut completed),t);
        assert!(!completed);
        assert_eq!(super::advance_chamber(t,1.,false,None,&mut full,&mut completed),0.);
        assert!(completed);
        completed=false;
        let t=super::advance_chamber(0.,0.,false,Some(scene::DURATION-8.),&mut full,&mut completed);
        let t=super::advance_chamber(t,8.,false,None,&mut full,&mut completed);
        assert!(!completed,"seeking near the end does not count as viewing the full chamber");
        super::advance_chamber(t,scene::DURATION,false,None,&mut full,&mut completed);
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
    #[ignore = "requires a GPU adapter; captures the Supernova detonation and persistent floor"]
    fn supernova_cinematic_explodes_all_layers_and_preserves_debris() {
        use nightshade_render::components::render_world::{MeshName,Visible,Transform};
        let mut scene=scene::ChamberScene::new(960,640).unwrap();
        scene.select_chamber(super::classic::SUPERNOVA).unwrap();assert_eq!(scene.physical_piece_count(),24);
        for (label,time) in [("blackout",0.),("ignition",8.),("containment",20.),("critical",30.),("blast",34.),("floor",65.)] {
            for _ in 0..3 {scene.render(time,0.,0.,1.,false).unwrap();let _=frame(&mut scene);}
            scene.render(time,0.,0.,1.,false).unwrap();let image=frame(&mut scene);
            let bodies=scene.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter()
                .filter(|(_, (n,v))|n.0.starts_with("supernova-body-0-") && v.0).count();
            assert_eq!(bodies,if time<12. {0}else{24});
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/supernova-{label}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
        }
        let settled=scene.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter()
            .filter(|(_, (n,_,v))|n.0.starts_with("supernova-body-0-") && v.0).map(|(_, (n,t,_))|(n.0.clone(),t.0)).collect::<Vec<_>>();
        assert!(settled.iter().filter(|(_,t)|t[(0,3)].hypot(t[(2,3)])>1.5).count()>12,"the radial blast must clear the plinth");
        scene.next_loop();assert_eq!(scene.physical_piece_count(),26);
        scene.render(20.,0.,0.,1.,false).unwrap();let _=frame(&mut scene);
        for (name,pose) in &settled {
            let (_,(_,t,v))=scene.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter().find(|(_, (n,_,_))|&n.0==name).unwrap();
            assert!(v.0);assert_eq!(t.0,*pose);
        }
        scene.switch_chamber().unwrap();assert_eq!(scene.chamber,super::classic::ORIGINAL);
        scene.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut scene);
        assert!(!scene.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().any(|(_, (n,v))|n.0.starts_with("supernova-") && v.0));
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
    #[ignore = "requires a GPU adapter; captures the complete anatomy reveal and floor cutaway"]
    fn scan_long_reveal_and_floor_cutaway() {
        let mut chamber=scene::ChamberScene::new(640,480).unwrap();
        let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview().unwrap();
        chamber.set_slice_bounds(bounds);
        let mut previous=None;
        let skull_count=chamber.host.scene.scene_world.query_ref::<&nightshade_render::components::render_world::MeshName>().iter().filter(|(_,name)|name.0.starts_with("skull-piece-")).count();
        assert!((2..=4).contains(&skull_count));
        for (name,time) in [("empty",0.),("cloud",20.),("brain",34.),("skull-assembling",44.),("skull",51.),("skin",68.),("falling",80.),("floor",91.99),("cut-t",97.),("cut-c",107.),("cut-s",116.)] {
            let slices=super::slicing::animated_slices(time);
            if scene::cue(time).cutaway {
                let image=brain_viewer_core::dicom_view::reslice_with_lines(&volume,bounds,slices.active,slices.cut(),false);
                chamber.update_cap(&image,slices);
            }
            chamber.render(time,0.,0.,1.,false).unwrap();
            let image=frame(&mut chamber);
            if name=="floor" {
                use nightshade_render::components::render_world::{MeshName,Transform,Visible};
                let registry=&chamber.host.scene.mesh_cache.registry;
                for (_, (mesh,transform,visible)) in chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter() {
                    if !visible.0 || !mesh.0.starts_with("shell-") {continue;}
                    let geometry=registry.entries[*registry.name_to_index.get(&mesh.0).unwrap() as usize].as_ref().unwrap();
                    let minimum=geometry.vertices.iter().map(|vertex| {
                        let p=vertex.position;(transform.0*nalgebra_glm::vec4(p[0],p[1],p[2],1.)).y
                    }).fold(f32::INFINITY,f32::min);
                    assert!((-0.08..0.25).contains(&minimum),"{} must reach the floor before cutaway, minimum={minimum}",mesh.0);
                }
            }
            if let Some(previous)=previous {assert_ne!(previous,image.rgba,"each anatomy stage must visibly change");}
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/long-scan-{name}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
            previous=Some(image.rgba);
        }
    }
    #[test]
    fn only_natural_playback_wraps_start_a_new_debris_generation() {
        assert!(super::natural_loop_finished(119.99,0.01,false,None));
        assert!(!super::natural_loop_finished(119.99,0.,false,Some(0.)));
        assert!(!super::natural_loop_finished(119.99,0.01,true,None));
        assert!(!super::natural_loop_finished(12.,13.,false,None));
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies the skull and brain fly off and persist on the floor"]
    fn original_hard_hand_persists_skin_skull_and_brain() {
        use nightshade_render::components::render_world::{MeshName,Transform,Visible};
        let mut chamber=scene::ChamberScene::new(960,640).unwrap();chamber.select_chamber(super::classic::ORIGINAL).unwrap();
        let mut floor=std::collections::HashMap::new();
        for (name,time) in [("launch",22.1),("impact",23.2),("flying",24.),("floor",39.9)] {
            for _ in 0..2 {chamber.render(time,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);}
            chamber.render(time,0.,0.,1.,false).unwrap();let image=frame(&mut chamber);
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/chamber-01-hand-{name}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
            if name=="floor" {
                let registry=&chamber.host.scene.mesh_cache.registry;
                for (_, (n,t,v)) in chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter() {
                    if !v.0 || !n.0.starts_with("original-body-0-") {continue;}
                    let mesh=registry.entries[*registry.name_to_index.get(&n.0).unwrap() as usize].as_ref().unwrap();
                    let min=mesh.vertices.iter().map(|v|(t.0*nalgebra_glm::vec4(v.position[0],v.position[1],v.position[2],1.)).y).fold(f32::INFINITY,f32::min);
                    let center=mesh.vertices.iter().map(|v|(t.0*nalgebra_glm::vec4(v.position[0],v.position[1],v.position[2],1.)).xyz()).sum::<nalgebra_glm::Vec3>()/mesh.vertices.len() as f32;
                    assert!(min>=-0.08 && min<1.5 && center.x.hypot(center.z)>1.4,"{} must settle in the floor pile clear of the head/plinth: minimum={min}, center={center:?}",n.0);
                    floor.insert(n.0.clone(),t.0);
                }
                assert_eq!(floor.len(),7,"four skin pieces, two skull halves and the brain must fall");
            }
        }
        chamber.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        assert_eq!(chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().filter(|(_, (n,v))|n.0.starts_with("original-body-0-") && v.0).count(),7,"restarting must keep the settled floor pile");
        chamber.select_chamber(super::classic::DAVE).unwrap();chamber.next_loop();chamber.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        assert!(!chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().any(|(_, (n,v))|n.0.starts_with("original-body-") && v.0));
        chamber.select_chamber(super::classic::ORIGINAL).unwrap();chamber.render(0.,0.,0.,1.,false).unwrap();let image=frame(&mut chamber);
        let restored=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter().filter(|(_, (n,_,v))|n.0.starts_with("original-body-0-") && v.0).map(|(_, (n,t,_))|(n.0.clone(),t.0)).collect::<std::collections::HashMap<_,_>>();
        assert_eq!(floor,restored,"all anatomy debris must stay at exactly the same poses after switching chambers");
        image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/chamber-01-persistent-floor.png"),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
    }
    #[test]
    fn charm_catalog_matches_native_volume_and_timeline() {
        use super::{classic, tour};
        use brain_viewer_core::atlas::{Atlas, charm_labels};
        let labels = charm_labels();
        assert_eq!([labels[0].id, labels[1].id, labels[2].id], [Some(506), Some(511), None]);
        let (volume, bounds) = brain_viewer_core::reconstruction::dicom_preview().unwrap();
        for (index, item) in labels.iter().enumerate() {
            let phase = if index < 3 { index } else { index + 1 };
            let time = tour::phase_start(classic::CHARM, phase);
            assert_eq!(scene::chamber_cue(classic::CHARM, time).phase, phase);
            let atlas = Atlas::charm_for(index).unwrap();
            let slices = tour::Tour::charm_slices(&volume, bounds, time).unwrap();
            let at = |fraction: f32| tour::Tour::charm_slices(&volume, bounds, time + fraction * classic::CHARM_STEP).unwrap().positions;
            let (low, high) = (at(0.75), at(0.25));
            for axis in 0..3 {
                let anchor = slices.positions[axis];
                assert!(low[axis] <= anchor && anchor <= high[axis], "{}", item.name);
                if index == 0 { assert!(high[axis] > low[axis]); }
            }
            assert_eq!(atlas.label_at_cut_intersection(&volume, bounds, slices.cut()), (index + 1) as u8, "{}", item.name);
            assert_eq!(atlas.region((index + 1) as u8).unwrap().name, item.name);
            assert!(item.voxels > 0);
        }
        assert_eq!(scene::chamber_cue(classic::CHARM, tour::duration(classic::CHARM)).phase, 0);
        let eyes = Atlas::charm_mesh(0).unwrap();
        let span = eyes.vertices.iter().map(|v| v.position[0].abs()).fold(0_f32, f32::max);
        assert!(span > 0.25, "both eye globes should be preserved");
    }

    #[test]
    #[ignore = "requires a GPU adapter; renders the three shortcuts and two catalog entries"]
    fn charm_render_layers() {
        use super::classic;
        use nightshade_render::components::render_world::{MeshName, Visible};
        let check_signs = |chamber: &scene::ChamberScene, visible: bool| {
            for name in ["name-picture-text", "description-back", "description-text"] {
                assert!(chamber.host.scene.scene_world.query_ref::<(&MeshName, &Visible)>().iter()
                    .any(|(_, (n, v))| n.0 == name && v.0 == visible), "{name}");
            }
        };
        let mut chamber = scene::ChamberScene::new(960, 640).unwrap();
        chamber.select_chamber(classic::CHARM).unwrap();
        for phase in 0..6 {
            chamber.render(phase as f32 * classic::CHARM_STEP + 2., 0., 0., 1., false).unwrap();
            let image = frame(&mut chamber);
            let count = chamber.host.scene.scene_world.query_ref::<(&MeshName, &Visible)>().iter()
                .filter(|(_, (n, v))| n.0.starts_with("charm-") && v.0).count();
            assert_eq!(count, if phase == 3 { 3 } else { 1 });
            check_signs(&chamber, true);
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../target/charm-{phase}.png"));
            image::save_buffer(path, &image.rgba, image.width, image.height, image::ColorType::Rgba8).unwrap();
        }
        chamber.switch_chamber().unwrap();
        assert_eq!(chamber.chamber, classic::ORIGINAL);
        chamber.render(2., 0., 0., 1., false).unwrap();
        let _ = frame(&mut chamber);
        check_signs(&chamber, false);
        let (volume, bounds) = brain_viewer_core::reconstruction::dicom_preview().unwrap();
        let time = super::tour::START + 2.;
        let (id, slices) = super::tour::Tour::load(&volume, bounds).unwrap().slices(time).unwrap();
        chamber.set_slice_bounds(bounds);
        chamber.select_chamber(classic::ATLAS).unwrap();
        chamber.tour_region = Some(id);
        chamber.frame_slices = Some(slices);
        for _ in 0..2 {
            chamber.render(time, 0., 0., 1., false).unwrap();
            assert_eq!(chamber.visible_atlas, Some(id));
            let _ = frame(&mut chamber);
        }
        chamber.render(time, 0., 0., 1., false).unwrap();
        let image = frame(&mut chamber);
        assert!(image.rgba.chunks_exact(4).any(|p| p[0] > 64), "empty Atlas frame");
        check_signs(&chamber, true);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/atlas-sign.png");
        image::save_buffer(path, &image.rgba, image.width, image.height, image::ColorType::Rgba8).unwrap();
    }

    #[test]
    #[ignore = "requires a GPU adapter; restores the published original and switches all five chambers"]
    fn scan_five_chambers_include_the_published_original() {
        use nightshade_render::components::render_world::{MeshName,Transform,Visible};
        use super::classic;
        let mut chamber=scene::ChamberScene::new(800,600).unwrap();let count=chamber.fracture_count;
        chamber.select_chamber(classic::ORIGINAL).unwrap();assert_eq!(super::tour::duration(chamber.chamber),40.);
        for (name,time) in [("establish",0.),("surface",7.),("separated",14.),("point-cloud",18.),("impact",23.2),("floor",39.9)] {
            for _ in 0..2 {chamber.render(time,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);}
            chamber.render(time,0.,0.,1.,false).unwrap();let image=frame(&mut chamber);
            let halves=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter()
                .filter(|(_, (n,_,v))|n.0.starts_with("classic-skull-") && v.0).map(|(_,(_,t,_))|t.0).collect::<Vec<_>>();
            assert_eq!(halves.len(),if time==18. || time>=22. {0}else{2});
            if time==14. {assert!(halves.iter().all(|m|m[(0,3)].abs()>0.64));}
            if time==0. {assert!(halves.iter().all(|m|m[(0,3)].abs()<0.001));}
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/chamber-01-{name}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
        }
        chamber.next_loop();assert_eq!(chamber.fracture_count,count,"Chamber 01 keeps the requested fracture count across visits");
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,classic::DAVE);assert_eq!(super::tour::duration(chamber.chamber),120.);
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,classic::ATLAS);assert!(super::tour::duration(chamber.chamber)>600.);
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,classic::SUPERNOVA);assert_eq!(super::tour::duration(chamber.chamber),72.);
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,classic::CHARM);
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,classic::ORIGINAL);
    }
    #[test]
    #[ignore = "requires a GPU adapter; captures isolated atlas tour regions and their colored slices"]
    fn scan_atlas_tour_frames() {
        use nightshade_render::components::render_world::{MeshName,Transform,Visible};
        let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview().unwrap();
        let tour=super::tour::Tour::load(&volume,bounds).unwrap();let atlas=brain_viewer_core::atlas::Atlas::embedded().unwrap();
        let mut chamber=scene::ChamberScene::new(960,640).unwrap();chamber.set_slice_bounds(bounds);chamber.switch_chamber().unwrap();
        chamber.censored=true;
        for _ in 0..2 {chamber.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);}
        chamber.render(0.,0.,0.,1.,false).unwrap();let censored=frame(&mut chamber);
        assert_eq!(chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().filter(|(_, (n,v))|n.0.starts_with("censored-picture-") && v.0).count(),4);
        image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/censored-wall.png"),&censored.rgba,censored.width,censored.height,image::ColorType::Rgba8).unwrap();
        chamber.censored=false;
        for i in [0,1,70] {
            let time=super::tour::START+i as f32*4.+2.;let (id,slices)=tour.slices(time).unwrap();
            chamber.frame_slices=Some(slices);chamber.tour_region=Some(id);
            for _ in 0..2 {chamber.render(time,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);}
            chamber.render(time,0.,0.,1.,false).unwrap();let image=frame(&mut chamber);
            let visible=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().filter(|(_, (n,v))|v.0 && n.0.starts_with("atlas-")).count();
            assert_eq!(visible,1,"tour must isolate the named region so deep structures can be seen");
            let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection");
            image::save_buffer(path.join(format!("atlas-tour-{id}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
            let sign=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter().find(|(_, (n,_,_))|n.0=="name-picture-text").map(|(_, (_,t,v))|(t.0,v.0)).unwrap();
            assert!(sign.1,"the floating name picture must be visible in the atlas chamber");
            let before=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter().find(|(_, (n,_,v))|v.0 && n.0.starts_with("atlas-")).map(|(_, (_,t,_))|t.0).unwrap();
            chamber.render(time+0.5,0.,0.,1.,false).unwrap();let rotated=frame(&mut chamber);
            let after=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter().find(|(_, (n,_,v))|v.0 && n.0.starts_with("atlas-")).map(|(_, (_,t,_))|t.0).unwrap();
            assert!((before-after).norm()>0.1,"the actual model must turn");
            let fixed=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform)>().iter().find(|(_, (n,_))|n.0=="name-picture-text").map(|(_, (_,t))|t.0).unwrap();
            assert_eq!(sign.0,fixed,"the floating picture must not turn with the part");
            image::save_buffer(path.join(format!("atlas-tour-{id}-rotated.png")),&rotated.rgba,rotated.width,rotated.height,image::ColorType::Rgba8).unwrap();
            if i==0 {
                for _ in 0..2 {chamber.render(time+0.5,std::f32::consts::PI,0.,1.8,true).unwrap();let _=frame(&mut chamber);}
                chamber.render(time+0.5,std::f32::consts::PI,0.,1.8,true).unwrap();let back=frame(&mut chamber);
                image::save_buffer(path.join("atlas-name-picture-back-cloud.png"),&back.rgba,back.width,back.height,image::ColorType::Rgba8).unwrap();
                assert!(chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter().any(|(_, (n,v))|n.0=="name-picture-text" && v.0));
            }
            let update=super::atlas_dicom_update(&volume,bounds,slices,atlas,Some(id));assert_eq!(update.atlas_region,Some(id));
            for (axis,image) in update.images.iter().enumerate() {image::save_buffer(path.join(format!("atlas-tour-{id}-{axis}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();}
        }
    }
    #[test]
    #[ignore = "requires a GPU adapter; renders atlas pieces and the hand impact"]
    fn scan_atlas_chamber_and_hand_impact() {
        use nightshade_render::components::render_world::{MeshName,Transform,Visible};
        let mut chamber=scene::ChamberScene::new(960,640).unwrap();
        chamber.next_loop();let dave_seed=chamber.seed;
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,1);
        assert!(chamber.physical_piece_count()>100,"atlas anatomy must consist of separate named regions");
        for (name,canonical) in [("atlas-brain",30.),("atlas-hand-impact",78.8),("atlas-hand-fall",81.),("atlas-floor",91.99),("atlas-cutaway",107.)] {
            let time=canonical+if canonical>=42. {super::tour::phase_start(1,3)-42.}else{0.};
            chamber.render(time,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
            chamber.render(time,0.,0.,1.,false).unwrap();let image=frame(&mut chamber);
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/{name}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
        }
        let atlas_floor=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter()
            .filter(|(_, (n,_,v))|v.0 && n.0.starts_with("atlas-1-0-")).count();
        assert!(atlas_floor>100);
        let atlas_assets=chamber.host.scene.mesh_cache.registry.entries.iter().filter(|m|m.is_some()).count();
        let region_index=chamber.host.scene.mesh_cache.registry.name_to_index["atlas-1-0-0"];
        chamber.next_loop();assert_eq!(chamber.fracture_count,6);
        assert_eq!(chamber.host.scene.mesh_cache.registry.name_to_index["atlas-1-1-0"],region_index,"fallen and newly displayed atlas pieces must share their immutable geometry");
        let after=chamber.host.scene.mesh_cache.registry.entries.iter().filter(|m|m.is_some()).count();
        assert!(after-atlas_assets<20,"a later loop must not duplicate all 141 atlas meshes");
        chamber.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        let visible_names=|chamber:&scene::ChamberScene|chamber.host.scene.scene_world.query_ref::<(&MeshName,&Visible)>().iter()
            .filter(|(_, (_,v))|v.0).map(|(_, (n,_))|n.0.clone()).collect::<Vec<_>>();
        assert!(visible_names(&chamber).iter().any(|n|n.starts_with("atlas-1-0-")));
        assert!(!visible_names(&chamber).iter().any(|n|n.starts_with("shell-0-")));
        chamber.select_chamber(0).unwrap();assert_eq!(chamber.chamber,0);assert_eq!(chamber.seed,dave_seed);assert_eq!(chamber.fracture_count,6);
        chamber.render(0.,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        assert!(!visible_names(&chamber).iter().any(|n|n.starts_with("atlas-")));
        assert_eq!(visible_names(&chamber).iter().filter(|n|n.starts_with("shell-0-0-")).count(),4);
        chamber.switch_chamber().unwrap();assert_eq!(chamber.chamber,1);assert_eq!(chamber.fracture_count,6);
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies accumulated floor geometry across complete loops"]
    fn scan_completed_loops_keep_debris_and_add_two_pieces() {
        use nightshade_render::components::render_world::{MeshName,Transform,Visible};
        let mut chamber=scene::ChamberScene::new(640,480).unwrap();
        chamber.render(119.9,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        chamber.next_loop();assert_eq!(chamber.fracture_count,6);assert_eq!(chamber.fragments.len(),6);
        chamber.render(0.,0.,0.,1.,false).unwrap();let first=frame(&mut chamber);
        let original=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter()
            .filter(|(_, (name,_,visible))|name.0.starts_with("shell-0-0-") && visible.0)
            .map(|(_, (name,transform,_))|(name.0.clone(),transform.0)).collect::<std::collections::HashMap<_,_>>();
        assert_eq!(original.len(),4,"the first four fallen pieces must remain visible in the empty stage");
        chamber.render(119.9,0.,0.,1.,false).unwrap();let _=frame(&mut chamber);
        chamber.next_loop();assert_eq!(chamber.fracture_count,8);assert_eq!(chamber.fragments.len(),8);
        chamber.render(0.,0.,0.,1.,false).unwrap();let second=frame(&mut chamber);
        let debris=chamber.host.scene.scene_world.query_ref::<(&MeshName,&Transform,&Visible)>().iter()
            .filter(|(_, (name,_,visible))|name.0.starts_with("shell-") && visible.0)
            .map(|(_, (name,transform,_))|(name.0.clone(),transform.0)).collect::<std::collections::HashMap<_,_>>();
        assert_eq!(debris.len(),10,"four old plus six new fallen pieces must survive the second wrap");
        for (name,pose) in original {assert_eq!(debris[&name],pose,"older floor pieces must not move or change mesh");}
        for (name,image) in [("first-loop-debris",first),("second-loop-debris",second)] {
            image::save_buffer(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../inspection/{name}.png")),&image.rgba,image.width,image.height,image::ColorType::Rgba8).unwrap();
        }
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies phase navigation reuses fracture geometry"]
    fn scan_establish_and_loop_restart_reuse_fractures() {
        let mut scene=scene::ChamberScene::new(320,240).unwrap();
        let seed=scene.seed;
        let mut cloud_frame=None;
        for (time,cloud) in [(16.,true),(0.,false),(119.9,false),(0.,false)] {
            scene.render(time,0.,0.,1.,cloud).unwrap();
            let image=frame(&mut scene);
            assert_eq!(scene.seed,seed,"timeline changes must not reconstruct fracture meshes");
            if cloud {cloud_frame=Some(image.rgba);} else if time==0. {assert_ne!(cloud_frame.as_ref().unwrap(),&image.rgba,"Establish must leave point cloud and render the solid chamber");}
        }
    }
    #[test]
    #[ignore = "requires a GPU adapter; verifies live Nightshade mesh replacement"]
    fn scan_rerolls_fracture_meshes_in_the_same_scene() {
        let mut scene = scene::ChamberScene::new(960, 640).unwrap();
        scene.render(70., 0., 0., 1., false).unwrap();
        let a = frame(&mut scene);
        let seed = scene.seed;
        scene.reroll();
        assert_ne!(seed, scene.seed);
        scene.render(70., 0., 0., 1., false).unwrap();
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
        // Loop boundaries reuse the installed meshes.
        let seed = scene.seed;
        scene.render(0., 0., 0., 1., false).unwrap();
        assert_eq!(seed, scene.seed);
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

#[cfg(all(test,not(target_family="wasm")))]
mod dicom_startup_tests {
    use super::{start_dicom,Controls,Mailbox,slicing};
    use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
    use std::time::{Instant,Duration};
    #[test]
    fn inspection_resumes_after_three_idle_seconds_and_explicit_pause_stays_paused() {
        let now=super::Instant::now();let mut controls=Controls::default();
        controls.interaction(now);controls.paused=true;controls.slices=Some(Default::default());controls.cloud=true;
        assert!(!controls.resume_idle(now+Duration::from_millis(2999),false));
        assert!(controls.resume_idle(now+Duration::from_secs(3),false));
        assert!(!controls.paused);assert!(!controls.cloud);assert!(controls.slices.is_none());
        controls.paused=true;
        assert!(!controls.resume_idle(now+Duration::from_secs(10),false));assert!(controls.paused);
        controls.interaction(now+Duration::from_secs(10));controls.slices=Some(Default::default());
        assert!(controls.resume_idle(now+Duration::from_secs(13),false),"manual slicing must rearm automatic resume even after an explicit pause");
    }
    #[test]
    fn resume_clears_inspection_and_cloud_override_and_advances_the_timeline() {
        let mut controls=Controls::default();controls.paused=true;controls.cloud=true;
        controls.slices=Some(Default::default());controls.interaction(super::Instant::now());
        controls.resume();
        assert!(!controls.paused);assert!(!controls.cloud);assert!(controls.slices.is_none());assert!(controls.resume_at.is_none());
        let mut full_cycle=true;let mut completed=false;
        assert!(super::advance_chamber(12.,0.1,controls.paused,None,&mut full_cycle,&mut completed)>12.);
    }
    #[test]
    fn duplicate_android_click_does_not_pause_immediately_after_resume() {
        let now=super::Instant::now();let mut controls=Controls::default();
        controls.paused=true;controls.slices=Some(Default::default());controls.cloud=true;
        assert_eq!(controls.toggle_playback(now),Some(true));
        assert_eq!(controls.toggle_playback(now+Duration::from_millis(100)),None);
        assert!(!controls.paused);assert!(controls.slices.is_none());assert!(!controls.cloud);
        assert_eq!(controls.toggle_playback(now+Duration::from_millis(400)),Some(false));
        assert!(controls.paused);
    }
    #[test]
    fn holding_and_continued_input_extend_the_idle_deadline() {
        let now=super::Instant::now();let mut controls=Controls::default();controls.interaction(now);controls.paused=true;
        assert!(!controls.resume_idle(now+Duration::from_secs(4),true));
        assert!(!controls.resume_idle(now+Duration::from_secs(6),false));
        assert!(controls.resume_idle(now+Duration::from_secs(7),false));
    }
    #[test]
    fn dicom_is_interactive_before_a_nightshade_scene_exists() {
        let controls=Arc::new(Mutex::new(Controls::default()));
        let mailbox=Arc::new(Mutex::new(Mailbox::default()));
        let stop=Arc::new(AtomicBool::new(false));
        let (_volume,_bounds)=start_dicom(controls.clone(),mailbox.clone(),stop.clone()).unwrap();
        let first=mailbox.lock().unwrap().mri.take().expect("initial slices must be published before starting Nightshade");
        assert!(first.images.iter().all(|image|image.width>0&&image.height>0));
        let requested=slicing::Slices{positions:[0.25,-0.5,0.75],active:2};
        controls.lock().unwrap().slices=Some(requested);
        let deadline=Instant::now()+Duration::from_secs(5);
        let update=loop {
            if let Some(update)=mailbox.lock().unwrap().mri.take(){break update;}
            assert!(Instant::now()<deadline,"slice controls must respond while Nightshade is still loading");
            std::thread::sleep(Duration::from_millis(10));
        };
        stop.store(true,Ordering::Release);
        assert_eq!(update.slices,requested);
        assert!(mailbox.lock().unwrap().frame.is_none());
    }
}
