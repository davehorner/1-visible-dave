//! Two official YouTube players mixed and moved only inside Scan.
#[path="video_rounds.rs"]
mod video_rounds;
use gpui::{prelude::*, *};
use gpui_kit::component::{Disableable, Sizable, button::{Button, DropdownButton}, menu::PopupMenuItem};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use web_time::Instant;
pub const IDS: [&str; 2] = ["IXRrc9gljB0", "RFglU47Mxyg"];
const PAGE: &str = include_str!("../../../web/reference-player.html");
// Local to this viewer process. Survives Scan page recreation, never serialized.
static SPEAKER_OFFSET_MS: std::sync::atomic::AtomicI16 = std::sync::atomic::AtomicI16::new(0);
fn speaker_offset() -> i16 { SPEAKER_OFFSET_MS.load(Ordering::Relaxed) }
fn set_speaker_offset(ms:i16) { SPEAKER_OFFSET_MS.store(ms.clamp(-200,200),Ordering::Relaxed); }
fn follower_position(seconds:f64, advancing:bool, offset:i16)->f64 {
    if advancing { (seconds+f64::from(offset)/1000.).max(0.) } else { seconds }
}
static TIMELINES: std::sync::Mutex<[Option<serde_json::Value>;2]> = std::sync::Mutex::new([None,None]);
#[cfg(feature="pd-timing")]
pub(crate) fn audit_players()->[Option<serde_json::Value>;2] {
    TIMELINES.lock().unwrap().clone()
}
static AUDIO_READY: AtomicUsize = AtomicUsize::new(0);
static ENDED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static USER_START: AtomicUsize = AtomicUsize::new(0);
static STATUS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static SCROLL: std::sync::Mutex<f32> = std::sync::Mutex::new(0.);
pub fn take_scroll() -> f32 {
    #[cfg(target_family = "wasm")]
    {
        return web::take_scroll();
    }
    #[cfg(target_os = "android")]
    {
        return gpui_mobile::android::jni::with_env(|env| {
            let c = gpui_mobile::android::jni::find_app_class(
                env,
                "org.visibledave.brain.MainActivity",
            )?;
            env.call_static_method(
                &c,
                jni::jni_str!("takeReferenceScroll"),
                jni::jni_sig!("()F"),
                &[],
            )
            .and_then(|v| v.f())
            .map_err(|e| e.to_string())
        })
        .unwrap_or(0.);
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    {
        std::mem::take(&mut *SCROLL.lock().unwrap())
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
enum Scope {All,Dicom,Censored}
impl Scope {
    fn wall(self)->bool {self==Self::All}
    fn playback(self,running:bool)->bool {running && self!=Self::Censored}
    fn label(self)->&'static str {match self {Self::All=>"All",Self::Dicom=>"DICOM",Self::Censored=>"Censored"}}
}
const PLACEMENTS: [[usize; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
fn player_failed(error: bool, previous: bool, status: usize, timed_out: bool) -> bool {
    error || status == 2 || status >= 1000 || timed_out || (previous && status == 0)
}
fn playback_command(running: bool, audible: bool, present: bool) -> String {
    let playing=running;
    serde_json::json!({"running":playing,"audible":playing&&audible,"suspend":!playing,"ready":present}).to_string()
}
fn inside_clip(bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> bool {
    // Content masks use exclusive edges; full-size players share those edges.
    f32::from(bounds.origin.x) >= f32::from(clip.origin.x) - 1.
        && f32::from(bounds.origin.y) >= f32::from(clip.origin.y) - 1.
        && f32::from(bounds.right()) <= f32::from(clip.right()) + 1.
        && f32::from(bounds.bottom()) <= f32::from(clip.bottom()) + 1.
}
fn overlay_fits(bounds: Bounds<Pixels>, clip: Bounds<Pixels>, height: Pixels) -> bool {
    f32::from(bounds.size.width)>0. && f32::from(bounds.size.height)>0.
        && f32::from(bounds.origin.y)>=32.
        && bounds.bottom()<=height && inside_clip(bounds,clip)
}
fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}
fn shuffle(slots: [usize; 2], rng: &mut u64) -> [usize; 2] {
    let choices = &PLACEMENTS;
    let candidates: Vec<_> = choices.iter().copied().filter(|s| *s != slots).collect();
    candidates[random(rng) as usize % candidates.len()]
}
fn shuffle_target(slots: [usize;2], active: usize, visible: [bool;3], available: [bool;2]) -> Option<usize> {
    let candidates=[active,active^1];
    candidates.into_iter().find(|&i| available[i] && slots[i]<3 && !visible[slots[i]])
        .or_else(||candidates.into_iter().find(|&i|available[i] && slots[i]<3))
        .map(|i|slots[i])
}
#[derive(Clone,serde::Serialize,serde::Deserialize)]
pub(crate) struct VideoSnapshot {
    enabled:bool, running:bool, active:usize, slots:[usize;2], scope:Scope,
    positions:[Option<f64>;2],
    #[serde(skip)]
    pub(crate) fade_ms:Option<(u16,u16)>,
    #[serde(skip)]
    pub(crate) prime:bool,
    #[serde(skip)]
    pub(crate) turn:u32,
    #[cfg(feature="pd-timing")]
    #[serde(skip)]
    pub(crate) chirp: Option<(u32,u16)>,
    #[serde(skip)]
    pub(crate) prepare_id:Option<u32>,
}

#[cfg(target_os="android")]
fn source_playing(index:usize)->bool {
    gpui_mobile::android::jni::with_env(|env| {
        let c=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        env.call_static_method(&c,jni::jni_str!("referencePlaying"),jni::jni_sig!("(I)Z"),
            &[jni::objects::JValue::Int(index as i32)]).and_then(|v|v.z()).map_err(|e|e.to_string())
    }).unwrap_or(false)
}
#[cfg(not(target_os="android"))]
fn source_playing(index:usize)->bool {
    TIMELINES.lock().unwrap()[index].as_ref().is_some_and(|s|s["running"]==true)
}
impl VideoSnapshot {
    pub(crate) fn acknowledgement(&self,age:f64)->Option<u32> {
        let token=self.prepare_id?;
        if self.active>1 || !self.enabled || !self.scope.playback(self.running) {return None;}
        let next=if self.prime {self.active}else{self.active^1};
        let target=follower_position(self.positions[next]?+age,true,speaker_offset());
        let error=(sampled_position(next)?-target).abs();
        (error<0.15 && source_playing(next)).then_some(token)
    }
}

static NEXT_HANDOFF:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(1);

#[cfg(target_os="android")]
fn sampled_position(index:usize)->Option<f64>{
    gpui_mobile::android::jni::with_env(|env| {
        let c=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        env.call_static_method(&c,jni::jni_str!("referencePosition"),jni::jni_sig!("(I)D"),
            &[jni::objects::JValue::Int(index as i32)]).and_then(|v|v.d()).map_err(|e|e.to_string())
    }).ok().filter(|t|*t>=0.)
}
#[cfg(not(target_os="android"))]
fn sampled_position(index:usize)->Option<f64>{
    let times=TIMELINES.lock().ok()?;
    let source=times[index].as_ref()?;
    let now=web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).ok()?.as_secs_f64();
    let age=now-source["stamp"].as_f64()?/1000.;
    if age.abs()>2. {return None;}
    Some(source["time"].as_f64()? + if source["running"].as_bool()? {age.max(0.)} else {0.})
}

// Add 8 ms per millisecond of worst-peer RTT, up to one extra second.
// The lead-in covers four snapshot periods plus the same network allowance.
fn fade_duration_ms(rtt:f64)->u16 {
    2000+(rtt*8.).round().clamp(0.,1000.) as u16
}
fn fade_window_ms(duration:u16)->u16 { duration*2-400 }

// The commit is sent immediately. Keep a full snapshot interval plus two
// round trips for a missed packet, without paying the preparation cost again.
fn committed_phase(duration:u16, acknowledged:bool)->f32 {
    let lead = if acknowledged { 420 + (duration-2000)/4 } else { 800 };
    f32::from(duration-400-lead)/1000.
}

impl ReferenceVideo {
    pub(crate) fn transition(&self)->(bool,usize,u32,Option<u32>,bool) {
        (self.running,self.active,self.turn,self.waiting.map(|(id,_)|id),self.fade_start.is_some())
    }
    pub(crate) fn session_snapshot(&self,rtt:Option<f64>,ack:Option<u32>)->VideoSnapshot {
        self.last_snapshot.set(rtt.map(|rtt|(Instant::now(),fade_duration_ms(rtt),ack)));
        self.snapshot()
    }
    #[cfg(feature="pd-timing")]
    pub(crate) fn calibrate(&mut self, action:i32, cx:&mut Context<Self>) {
        // The opt-in microphone controller updates the next media target
        // while playing. Never start a chirp on top of the music.
        if self.running && !(2800..=3200).contains(&action) { return; }
        if action == 245 {
            let id = NEXT_HANDOFF.fetch_add(1,Ordering::Relaxed);
            self.chirp = Some((id, Instant::now()+Duration::from_millis(1800), false));
            self.configure(cx);
            cx.notify();
        } else if (1800..=2200).contains(&action) {
            self.trim_ms = (action-2000) as i16;
        } else if (2800..=3200).contains(&action) {
            set_speaker_offset((action-3000) as i16);
            cx.notify();
        }
    }
    #[cfg(feature="pd-timing")]
    pub(crate) fn trim(&self) -> i16 { self.trim_ms }
    #[cfg(feature="pd-timing")]
    pub(crate) fn media_trim(&self) -> i16 { speaker_offset() }
    pub(crate) fn following(&self) -> bool { self.following }

    pub(crate) fn set_following(&mut self, following: bool, cx: &mut Context<Self>) {
        self.following = following;
        // Discard any local handoff already queued before joining, or a stale
        // remote target when leaving. A missing clock sample changes neither.
        self.pending = None;
        self.waiting = None;
        self.priming = false;
        self.fade_start = None;
        self.last_snapshot.set(None);
        self.round = Default::default();
        for player in &self.players {
            player.update(cx, |p,_| p.session_time=None);
        }
        self.configure(cx);
        cx.notify();
    }
    fn restricted(&self, cx:&App) -> bool {
        self.players.iter().chain(&self.mirrors).any(|p|matches!(p.read(cx).status,1101|1150))
    }
    fn routes(&self, cx:&App) -> [Option<usize>;2] {
        video_rounds::routes(
            std::array::from_fn(|i|self.players[i].read(cx).failed),
            std::array::from_fn(|i|self.mirrors[i].read(cx).failed),
            self.scope.wall() && self.restricted(cx),
        )
    }
    fn select_turn(&mut self, next:usize) {
        self.active=next;
        self.turn=self.turn.wrapping_add(1).max(1);
        self.pending=None;
        self.priming=false;
        self.fade_start=None;
        self.waiting=None;
        self.turn_started=Instant::now();
        self.first=(random(&mut self.rng)&1) as usize;
    }
    fn handoff(&mut self,next:usize,cx:&App) {
        if self.running && !self.restricted(cx) && next!=self.active && !self.players[self.active].read(cx).failed {
            self.pending=Some(next);
            self.priming=false;
            self.fade_start=None;
            self.waiting=None;
            self.prepare_since=Instant::now();
        } else {
            self.select_turn(next);
        }
    }
    pub(crate) fn next_track(&mut self,cx:&mut Context<Self>) {
        if self.following {return;}
        self.enabled=true;
        let available=self.routes(cx).map(|v|v.is_some());
        if let Some(next)=self.round.finish(self.active,available,self.active^1) {
            self.handoff(next,cx);
        }
        self.configure(cx);
        cx.notify();
    }
    // Full playback primes both sources. Restricted playback primes one.
    fn begin_playback(&mut self) {
        self.fade_start=None;
        self.priming=self.running && self.scope.playback(true) &&
            self.last_snapshot.get().is_some_and(|(at,_,_)|at.elapsed()<Duration::from_secs(2));
        self.pending=self.priming.then_some(self.active);
        self.waiting=self.priming.then(||(
            NEXT_HANDOFF.fetch_add(1,Ordering::Relaxed),self.clock.elapsed().as_secs_f32()));
    }
    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        self.enabled = true;
        self.running = !self.running;
        #[cfg(target_os="android")]
        if self.running {
            // Retry a timed-out local page on explicit Play, keeping YouTube errors intact.
            for player in self.players.iter().chain(self.mirrors.iter()) {
                player.update(cx, |p,_| {
                    if p.status==0 && p.error.is_none() {
                        p.failed=false;
                        p.loading_since=None;
                    }
                });
            }
        }
        self.begin_playback();
        self.configure(cx);
        #[cfg(target_family = "wasm")]
        if let Some(owner)=self.routes(cx)[self.active] {
            web::gesture_start(owner as u32, self.running, self.turn,self.reduced);
        }
        cx.notify();
    }
    pub(crate) fn snapshot(&self)->VideoSnapshot {
        VideoSnapshot {turn:self.turn,enabled:self.enabled,running:self.running,active:self.active,slots:self.slots,
            #[cfg(feature="pd-timing")]
            chirp:self.chirp.and_then(|(id,at,remote)| {
                let remaining = at.checked_duration_since(Instant::now())?.as_millis();
                (!remote && !self.running && remaining>100)
                    .then_some((id, (remaining as u16).saturating_add_signed(-self.trim_ms)))
            }),
            prime:self.priming,prepare_id:self.waiting.filter(|_|self.pending.is_some()).map(|(id,_)|id),
            scope:self.scope,positions:std::array::from_fn(|i| {
                if i!=self.active && self.reduced {return None;}
                if i==self.active && self.turn_started.elapsed()<Duration::from_millis(350) {return Some(0.);}
                sampled_position(i)
            }),
            fade_ms:self.fade_start.filter(|_|self.running).and_then(|(start,duration)|{
                let elapsed=((self.clock.elapsed().as_secs_f32()-start)*1000.) as u16;
                (elapsed<fade_window_ms(duration)).then_some((elapsed,duration))
            })}
    }
    pub(crate) fn follow(&mut self,s:VideoSnapshot,age:f32,cx:&mut Context<Self>) {
        if s.active>=2 || s.slots.iter().any(|&slot|slot>=3) || s.slots[0]==s.slots[1] {return;}
        #[cfg(feature="pd-timing")]
        {
            self.chirp = s.chirp.and_then(|(id,ms)| {
                let delay = f32::from(ms)/1000. - age;
                (!s.running && (0.05..=2.1).contains(&delay)).then(||
                    (id, Instant::now()+Duration::from_secs_f32(delay), true))
            });
        }
        self.enabled=s.enabled;
        self.running=s.running;
        self.priming=s.prime;
        self.following=true;
        if s.turn!=0 {self.turn=s.turn;}
        else if self.active!=s.active {self.turn=self.turn.wrapping_add(1).max(1);}
        self.active=s.active;
        self.waiting=None;
        self.fade_start=s.fade_ms.map(|(ms,duration)|(self.clock.elapsed().as_secs_f32()-ms as f32/1000.-age,duration));
        self.pending=None;
        self.scope=s.scope;
        if self.slots!=s.slots {self.slots=s.slots;self.shuffle_revision+=1;}
        let now=self.clock.elapsed().as_secs_f32();
        self.next_move=now+16.;
        for (i,player) in self.players.iter().enumerate(){
            player.update(cx,|p,_|{
                p.session_time=s.positions[i].filter(|v|v.is_finite()&&*v>=0.).map(|t|
                    (Instant::now(),t+if s.scope.playback(s.running){age as f64}else{0.}));
            });
        }
        self.configure(cx);
        cx.notify();
    }
}

pub struct ReferenceVideo {
    players: [Entity<VideoSurface>; 2],
    mirrors: [Entity<VideoSurface>; 2],
    pub enabled: bool,
    running: bool,
    active: usize,
    priming:bool,
    #[cfg(feature="pd-timing")]
    chirp: Option<(u32,Instant,bool)>,
    #[cfg(feature="pd-timing")]
    trim_ms: i16,
    pending: Option<usize>,
    last_snapshot:std::cell::Cell<Option<(Instant,u16,Option<u32>)>>,
    waiting:Option<(u32,f32)>,
    fade_start:Option<(f32,u16)>,
    slots: [usize; 2],
    scope:Scope,
    shuffle_revision: u64,
    visible_axes: [bool;3],
    rng: u64,
    clock: Instant,
    next_move: f32,
    turn: u32,
    turn_started: Instant,
    prepare_since: Instant,
    first: usize,
    reduced: bool,
    round: video_rounds::Round,
    following: bool,
    routes: [Option<usize>;2],
}
impl ReferenceVideo {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let players = std::array::from_fn(|i| cx.new(|cx| VideoSurface::new(i, cx)));
        for player in &players {
            cx.observe(player, |_, _, cx| cx.notify()).detach();
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let event = take_start();
                        let ended = take_end();
                        if this.following {
                            // Drain local callbacks, including late callbacks from
                            // the previous turn. Only the host picks a track or slot.
                            let _ = take_prepared();
                            if this.routes(cx)!=this.routes || this.restricted(cx)!=this.reduced {
                                this.configure(cx);
                                cx.notify();
                            }
                            return;
                        }
                        let now = this.clock.elapsed().as_secs_f32();
                        let mut changed = false;
                        if event > 0 {
                            this.enabled = true;
                            this.running = true;
                            this.active = (event - 1).min(1);
                            this.begin_playback();
                            changed = true;
                        }
                        if this.enabled && this.running && now >= this.next_move {
                            this.slots = shuffle(this.slots, &mut this.rng);
                            this.shuffle_revision+=1;
                            this.next_move = now + 12. + (random(&mut this.rng) % 13) as f32;
                            changed = true;
                        }
                        if let Some(target)=this.pending {
                            if !this.priming && this.restricted(cx) {
                                if this.routes(cx)[target].is_some() {this.select_turn(target);}
                                else {this.pending=None;this.waiting=None;}
                                changed=true;
                            } else if this.routes(cx)[target].is_none() {
                                this.pending=None;this.priming=false;this.waiting=None;changed=true;
                            } else if this.scope.playback(this.running) {
                                let session=this.last_snapshot.get().filter(|(at,_,_)|at.elapsed()<Duration::from_secs(2));
                                let prepared=take_prepared()==target+1 && !this.priming;
                                if prepared && session.is_some() && this.waiting.is_none(){
                                    this.waiting=Some((NEXT_HANDOFF.fetch_add(1,Ordering::Relaxed),now));
                                }
                                let ack=session.and_then(|(_,_,ack)|ack);
                                let commit=this.waiting.is_some_and(|(id,since)|(ack==Some(id)&&(!this.priming||source_playing(target)))||now-since>=3.);
                                let switching=target!=this.active;
                                if commit || (prepared && session.is_none()) || (switching && this.prepare_since.elapsed()>Duration::from_secs(3)) {
                                    let acknowledged=this.waiting.is_some_and(|(id,_)|ack==Some(id));
                                    if switching {this.select_turn(target);}
                                    this.pending=None;this.priming=false;
                                    // Freeze the duration for both players until the next handoff.
                                    this.fade_start=session.map(|(_,duration,_)|{
                                        (now-committed_phase(duration,acknowledged),duration)
                                    }).or_else(||switching.then_some((now-1.6,2000)));
                                    this.waiting=None;
                                    changed=true;
                                }
                            }
                        }
                        let routes=this.routes(cx);
                        changed |= routes!=this.routes || this.reduced!=this.restricted(cx);
                        if this.enabled && this.scope.playback(this.running)
                            && this.pending.is_none() && (ended==this.turn || routes[this.active].is_none()) {
                            let first=this.first;
                            if let Some(next)=this.round.finish(this.active,routes.map(|r|r.is_some()),first) {
                                this.handoff(next,cx);
                            } else {
                                this.running=false;
                                this.pending=None;
                                this.priming=false;
                                this.waiting=None;
                            }
                            changed=true;
                        }
                        if changed {
                            this.configure(cx);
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
        let seed = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64
            | 1;
        Self {
            mirrors: std::array::from_fn(|i| cx.new(|cx| VideoSurface::new(i+2,cx))),
            players,
            enabled: true,
            running: false,
            active: 0,
            priming:false,
            #[cfg(feature="pd-timing")]
            chirp: None,
            #[cfg(feature="pd-timing")]
            trim_ms: 0,
            pending: None,
            fade_start:None,
            last_snapshot:std::cell::Cell::new(None),
            waiting:None,
            slots: [1, 0],
            scope:Scope::All,
            shuffle_revision: 0,
            visible_axes: [true;3],
            rng: seed,
            clock: Instant::now(),
            next_move: 16.,
            turn: (seed as u32).max(1),
            turn_started: Instant::now(),
            prepare_since: Instant::now(),
            first: (seed>>12) as usize & 1,
            reduced: false,
            round: Default::default(),
            following: false,
            routes: [Some(0),Some(1)],
        }
    }
    pub fn wall_picture(&mut self, projections: [Option<[[f32; 4]; 3]>; 2], image_size: [u32; 2], mask: String, cx: &mut Context<Self>) {
        for i in 0..2 { self.mirrors[i].update(cx, |p, _| { p.occlusion = mask.clone(); p.wall = true; p.projection = projections[i]; p.image_size = image_size; p.selected=i==self.active; p.session_active=self.scope.wall(); }); }
    }
    fn configure(&mut self, cx: &mut Context<Self>) {
        let fade=self.fade_start.map(|(start,duration)|(Instant::now(),self.clock.elapsed().as_secs_f32()-start,duration));
        self.routes=self.routes(cx);
        self.reduced=self.restricted(cx);
        let next=self.round.clone().finish(self.active,self.routes.map(|r|r.is_some()),self.first);
        let lead=if next==Some(self.active^1) {
            self.last_snapshot.get().map_or(2.2,|(_,duration,_)|f32::from(duration)/1000.+0.9)
        } else {0.};
        for i in 0..2 {
            let owner=self.routes[i];
            let playing=self.enabled && self.scope.playback(self.running);
            self.players[i].update(cx, |p, cx| {
                p.turn=self.turn;
                p.following=self.following;
                p.owner=owner==Some(i) && i==self.active;
                p.reduced=self.reduced;
                p.mix_lead=lead;
                p.running = playing && (!self.reduced || p.owner);
                p.session_active=self.scope!=Scope::Censored;
                if !p.session_active {p.host.hide();}
                p.audible = p.running && i==self.active;
                p.preparing = !self.priming && self.pending==Some(i);
                p.priming=self.priming && p.running;
                #[cfg(feature="pd-timing")]
                { p.chirp = self.chirp.filter(|_| i==0 && !self.running); }
                p.fade=fade;
                p.parked = self.slots[i] < 3 && !self.visible_axes[self.slots[i]];
                cx.notify();
            });
        }
        for (i,mirror) in self.mirrors.iter().enumerate() {
            let session_time=self.players[i].read(cx).session_time;
            mirror.update(cx,|p,cx| {
                p.session_active=self.scope.wall();
                p.turn=self.turn;
                p.following=self.following;
                p.owner=self.routes[i]==Some(i+2) && i==self.active;
                p.reduced=self.reduced;
                p.running=(!self.reduced || p.owner) && self.enabled && self.scope.playback(self.running) && self.scope.wall();
                p.audible=self.reduced && p.running;
                p.priming=self.priming && p.running;
                p.session_time=session_time;
                p.fade=fade;
                if !p.session_active {p.host.hide();}
                cx.notify();
            });
        }
    }
    fn reshuffle(&mut self, cx: &mut Context<Self>) {
        self.enabled=true;
        self.slots=shuffle(self.slots,&mut self.rng);
        self.shuffle_revision+=1;
        self.next_move=self.clock.elapsed().as_secs_f32()+16.;
        self.configure(cx);
        cx.notify();
    }
    pub fn video(&self, cx: &App) -> bool {
        self.enabled && self.scope!=Scope::Censored && self.players.iter().any(|p| !p.read(cx).failed)
    }
    pub fn wall_players(&self, cx: &App) -> Vec<Entity<VideoSurface>> {
        (0..2).filter(|&i| self.enabled && self.scope.wall() && !self.mirrors[i].read(cx).failed)
            .map(|i| self.mirrors[i].clone()).collect()
    }
    pub fn at(&self, axis: usize, cx: &App) -> Option<Entity<VideoSurface>> {
        (self.enabled && self.scope!=Scope::Censored)
            .then(|| self.slots.iter().position(|&s| s == axis))
            .flatten()
            .filter(|&i| !self.players[i].read(cx).failed)
            .map(|i| self.players[i].clone())
    }
    pub fn is_censored(&self)->bool {self.scope==Scope::Censored}
    pub fn shuffle_focus(&self, cx: &App) -> (u64,Option<usize>) {
        let available=std::array::from_fn(|i| self.enabled && self.scope.playback(self.running) && !self.players[i].read(cx).failed);
        (self.shuffle_revision,shuffle_target(self.slots,self.active,self.visible_axes,available))
    }
    pub fn active_view(&self, cx: &App) -> Option<(usize,usize)> {
        (self.enabled && self.scope.playback(self.running) && !self.players[self.active].read(cx).failed)
            .then_some((self.active,self.slots[self.active]))
    }
    pub fn slice_video_target(&self, cx: &App) -> Option<usize> {
        [self.active, self.active^1].into_iter()
            .find(|&i| self.enabled && self.slots[i]<3 && self.scope.playback(self.running) && !self.players[i].read(cx).failed)
            .map(|i| self.slots[i])
    }
    pub fn visible_axes(&mut self, axes: [bool;3], cx: &mut Context<Self>) {
        if self.visible_axes != axes {
            self.visible_axes = axes;
            self.configure(cx);
            cx.notify();
        }
    }
    pub fn hide(&mut self, cx: &mut App) {
        for p in self.players.iter().chain(self.mirrors.iter()) {
            p.update(cx, |p, _| {p.session_active=false;p.host.hide();});
        }
    }
}
impl Render for ReferenceVideo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for player in &self.players { player.update(cx, |player,_| player.session_active=self.scope!=Scope::Censored); }
        let parked = self.players.iter().filter(|p| p.read(cx).parked && self.enabled && self.scope!=Scope::Censored && !p.read(cx).failed).cloned().collect::<Vec<_>>();
        let weak = cx.entity().downgrade();
        let scope = self.scope;
        let shuffle_menu = DropdownButton::new("reference-shuffle")
            .button(Button::new("reference-shuffle-action")
                .label("Shuffle")
                .on_click(cx.listener(|this,_,_,cx| this.reshuffle(cx))))
            .small().menu_accessibility_label(format!("Shuffle scope: {}",scope.label()))
            .dropdown_menu(move |mut menu, _, _| {
                for (value, label) in [(Scope::All, "All"), (Scope::Dicom, "DICOM"), (Scope::Censored,"Censored")] {
                    let weak = weak.clone();
                    menu = menu.item(PopupMenuItem::new(label).checked(scope == value)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.scope = value;this.pending=None;this.priming=false;this.waiting=None;
                                this.reshuffle(cx);
                            });
                        }));
                }
                menu
            });
        div()
            .relative()
            .children(parked.into_iter().map(|player| div().absolute().top_0().left_0().w(px(200.)).h(px(200.)).child(player)))
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .text_size(px(10.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new("reference-play")
                            .disabled(self.is_censored())
                            .label(if self.is_censored() {"Censored"}else if self.priming {"Cancel start"}else if self.running {
                                "Pause videos"
                            } else {
                                "Play videos"
                            })
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_playback(cx);
                            })),
                    )
                    .child(
                        Button::new("reference-dicom")
                            .label("DICOM")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enabled = false;
                                this.running = false;
                                this.pending=None;this.priming=false;this.waiting=None;
                                this.configure(cx);
                                this.hide(cx);
                                cx.notify();
                            })),
                    )
                    .child(shuffle_menu)
                    .child(Button::new("speaker-minus-five").label("−5 ms").small()
                        .on_click(cx.listener(|_,_,_,cx|{set_speaker_offset(speaker_offset()-5);cx.notify();})))
                    .child(Button::new("speaker-minus-one").label("−1").small()
                        .on_click(cx.listener(|_,_,_,cx|{set_speaker_offset(speaker_offset()-1);cx.notify();})))
                    .child(Button::new("speaker-reset").label(format!("Follower {:+} ms · Reset",speaker_offset())).small()
                        .on_click(cx.listener(|_,_,_,cx|{set_speaker_offset(0);cx.notify();})))
                    .child(Button::new("speaker-plus-one").label("+1").small()
                        .on_click(cx.listener(|_,_,_,cx|{set_speaker_offset(speaker_offset()+1);cx.notify();})))
                    .child(Button::new("speaker-plus-five").label("+5 ms").small()
                        .on_click(cx.listener(|_,_,_,cx|{set_speaker_offset(speaker_offset()+5);cx.notify();})))
                    .child(
                        Button::new("reference-next")
                            .label(if self.following {"Host selects track"} else {"Next track"})
                            .disabled(self.following)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.next_track(cx);
                            })),
                    ),
            )
            .child(div().text_color(rgb(0x9db5c0)).child(if self.is_censored() {"Censored pictures · playback paused".into()}else if self.running && self.routes[self.active].is_none() {
                format!("Video {} unavailable on this device", self.active + 1)
            } else if cfg!(target_os="android") && self.running && !source_playing(self.active) {
                format!("Waiting for video {} on this device", self.active + 1)
            } else if self.running && self.routes[self.active]==Some(self.active+2) {
                format!("Video {} · wall playback",self.active+1)
            } else if self.running {
                format!(
                    "Video {} audible · other muted",
                    self.active + 1
                )
            } else {
                "Reference videos / click Video to start".into()
            }))
            .child(div().text_color(rgb(0xffad78)).children((0..2).filter_map(|i| {
                let status=self.players[i].read(cx).status;
                (self.routes[i].is_none() && matches!(status,1101|1150)).then(||format!("Video {}: YouTube declined embedded playback ({}).",i+1,status-1000))
            })))
            .child(
                div().flex().gap_1().children(
                    (0..2)
                        .filter(|&i| self.routes[i].is_none())
                        .map(|i| {
                            Button::new(SharedString::from(format!("reference-open-{i}")))
                                .label(format!("Open {} in YouTube ↗", i + 1))
                                .small()
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&format!(
                                        "https://www.youtube.com/watch?v={}",
                                        IDS[i]
                                    ))
                                })
                        }),
                ),
            )
    }
}
pub struct VideoSurface {
    fade:Option<(Instant,f32,u16)>,
    #[cfg(feature="pd-timing")]
    chirp: Option<(u32,Instant,bool)>,
    session_time:Option<(Instant,f64)>,
    index: usize,
    turn: u32,
    owner: bool,
    following: bool,
    reduced: bool,
    mix_lead: f32,
    parked: bool,
    wall: bool,
    projection: Option<[[f32; 4]; 3]>,
    image_size: [u32; 2],
    session_active: bool,
    running: bool,
    audible: bool,
    priming:bool,
    preparing: bool,
    selected: bool,
    occlusion: String,
    host: Host,
    creating: bool,
    error: Option<String>,
    painted: Instant,
    failed: bool,
    status: usize,
    loading_since: Option<Instant>,
}
impl VideoSurface {
    fn new(index: usize, cx: &mut Context<Self>) -> Self {
        STATUS[index].store(0, Ordering::Relaxed);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let status = player_status(this.index);
                        if status==1 {this.loading_since=None;}
                        this.status=status;
                        this.failed = player_failed(this.error.is_some(), this.failed, status,
                            status == 0
                                && this.host.visible
                                && this
                                    .loading_since
                                    .is_some_and(|s| s.elapsed() > Duration::from_secs(20)));
                        if this.failed || !this.session_active {
                            this.host.hide();
                        } else if this.painted.elapsed() > Duration::from_millis(850) {
                            this.host.conceal(this.running && !this.wall, this.audible);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            index,
            #[cfg(feature="pd-timing")]
            chirp:None,
            session_time:None,parked: false,turn:0,owner:false,following:false,reduced:false,mix_lead:0.,
            fade:None,
            wall: false, projection: None, image_size: [0,0],
            session_active: true,
            running: false,
            audible: index == 0,
            priming:false,
            preparing: false,
            selected: false,
            occlusion: String::new(),
            host: Host::new(index),
            creating: false,
            error: None,
            painted: Instant::now(),
            failed: false,
            status: 0,
            loading_since: None,
        }
    }
}
impl Render for VideoSurface {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        // Initialize the player without replacing the underlying MRI while it loads.
        div().size_full().relative()
            .child(canvas(|_,_,_|(),move |b,_,window,cx|{
                let _=weak.update(cx,|this,cx|{
                    this.painted=Instant::now();
                    if this.failed {this.host.hide();return;}
                    let clip=window.content_mask().bounds;
                    let fits=overlay_fits(b,clip,window.viewport_size().height);
                    // If the active wall rotates out of sight, keep its one player in a visible inset.
                    let inset=this.reduced && this.wall && this.owner && this.running && this.projection.is_none();
                    let present=this.running && this.status==1
                        && fits && !this.parked && (!this.wall || this.projection.is_some() || inset);
                    #[cfg(any(windows,target_os="macos"))]
                    if this.host.view.is_none()&&!this.creating&&this.error.is_none(){
                        use wry::raw_window_handle::HasWindowHandle;
                        let parent=match HasWindowHandle::window_handle(window){Ok(h)=>Parent(h.as_raw()),Err(e)=>{this.error=Some(e.to_string());return;}};
                        this.creating=true;let index=this.index;
                        cx.spawn(async move |this,cx|{
                            // WebView2 initialization pumps OS messages; keep App/entity borrows released.
                            let result=create_native(b,&parent,index);
                            let _=this.update(cx,|this,cx|{this.creating=false;match result{Ok(view)=>this.host.view=Some(view),Err(e)=>this.error=Some(format!("YouTube unavailable: {e}"))}cx.notify();});
                        }).detach();return;
                    }
                    if !this.creating&&this.error.is_none(){let mut state: serde_json::Value=serde_json::from_str(&playback_command(this.running && (!this.wall || present),this.audible,present)).unwrap();
                        #[cfg(feature="pd-timing")]
                        if let Some((id,at,remote))=this.chirp {
                            if let Some(delay)=at.checked_duration_since(Instant::now()) {
                                // Only the local WebView bridge uses wall time, never peer clocks.
                                let now=web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap_or_default();
                                state["chirp"]=serde_json::json!([id,(now+delay).as_millis() as u64,remote]);
                            }
                        }
                        if this.reduced {
                            state["turn"]=serde_json::json!(this.turn);
                        } else {
                            state["mixTurn"]=serde_json::json!(this.turn);
                            state["mixLead"]=serde_json::json!(this.mix_lead);
                        }
                        state["owner"]=serde_json::json!(this.owner);
                        state["following"]=serde_json::json!(this.following);
                        if inset {state["wallInset"]=serde_json::json!(true);}
                        let mut local_offset=0;
                        if let Some((stamp,t))=this.session_time {
                            let elapsed=stamp.elapsed().as_secs_f64();
                            if elapsed<2. {
                                local_offset=speaker_offset();
                                state["speakerOffsetMs"]=serde_json::json!(local_offset);
                                let cursor=if this.running {t+elapsed}else{t};
                                state["sessionTime"]=serde_json::json!(follower_position(cursor,this.running,local_offset));
                                // Account for time queued between native rendering and the iframe.
                                // This stamp never crosses devices.
                                if let Ok(now)=web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH) {
                                    state["sessionStamp"]=serde_json::json!(now.as_secs_f64()*1000.);
                                }
                            }
                        }
                        if let Some((stamp,phase,duration))=this.fade {
                            let elapsed=(phase+stamp.elapsed().as_secs_f32())*1000.;
                            if elapsed<f32::from(fade_window_ms(duration)) {
                                state["fadeMs"]=serde_json::json!((elapsed+f32::from(local_offset)).max(0.));
                                state["fadeDurationMs"]=serde_json::json!(duration);
                                state["fadeLeadMs"]=serde_json::json!(duration-400);
                            }
                        }
                        state["prime"]=serde_json::json!(this.priming);
                        state["prepare"]=serde_json::json!(this.preparing);
                        if this.wall { if let Some([o,u,v])=this.projection {
                            let rect=crate::scan::picture_image_rect([0.,0.,b.size.width.into(),b.size.height.into()],this.image_size);
                            let x=|p:[f32;4]| rect[2]*0.5*p[0]+(rect[0]+rect[2]*0.5)*p[3];
                            let y=|p:[f32;4]| -rect[3]*0.5*p[1]+(rect[1]+rect[3]*0.5)*p[3];
                            state["occlusion"]=serde_json::json!({"svg":this.occlusion,"rect":rect});
                            state["active"]=serde_json::json!(this.selected);
                            state["picture"]=serde_json::json!([x(u)/320.,y(u)/320.,0.,u[3]/320.,x(v)/180.,y(v)/180.,0.,v[3]/180.,0.,0.,1.,0.,x(o),y(o),0.,o[3]]);
                        }}
                        if this.index>=2 {state["source"]=TIMELINES.lock().unwrap()[this.index%2].clone().unwrap_or(serde_json::Value::Null);}
                        let command=state.to_string();
                        match this.host.show(b,window,&command,present){
                            Ok(())=>{if this.status==0 {this.loading_since.get_or_insert_with(Instant::now);}}
                            Err(e)=>this.error=Some(e),
                        }
                    }
                });
            }).absolute().size_full())
    }
}
fn take_prepared() -> usize {
    #[cfg(target_family="wasm")] {return web::prepared() as usize;}
    #[cfg(target_os="android")] {return gpui_mobile::android::jni::with_env(|env| {
        let c=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        env.call_static_method(&c,jni::jni_str!("takeReferencePrepared"),jni::jni_sig!("()I"),&[]).and_then(|v|v.i()).map_err(|e|e.to_string())
    }).unwrap_or(0) as usize;}
    #[cfg(not(any(target_family="wasm",target_os="android")))] {AUDIO_READY.swap(0,Ordering::Relaxed)}
}
fn take_end() -> u32 {
    #[cfg(target_family="wasm")] {return web::take_end();}
    #[cfg(target_os="android")] {return gpui_mobile::android::jni::with_env(|env| {
        let c=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        env.call_static_method(&c,jni::jni_str!("takeReferenceEnd"),jni::jni_sig!("()I"),&[])
            .and_then(|v|v.i()).map_err(|e|e.to_string())
    }).unwrap_or(0) as u32;}
    #[cfg(not(any(target_family="wasm",target_os="android")))] {ENDED.swap(0,Ordering::Relaxed)}
}
fn take_start() -> usize {
    #[cfg(target_family = "wasm")]
    {
        return web::take_start() as usize;
    }
    #[cfg(target_os = "android")]
    {
        return android_take_start().unwrap_or(0) as usize;
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    {
        USER_START.swap(0, Ordering::Relaxed)
    }
}
fn player_status(index: usize) -> usize {
    #[cfg(target_family = "wasm")]
    {
        return web::status(index as u32) as usize;
    }
    #[cfg(target_os = "android")]
    {
        return android_status(index).unwrap_or(0) as usize;
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    {
        STATUS[index].load(Ordering::Relaxed)
    }
}
struct Host {
    index: usize,
    visible: bool,
    presented: bool,
    bounds: Option<[i32; 4]>,
    #[cfg(target_os="android")]
    scale: f32,
    command: String,
    #[cfg(any(windows, target_os = "macos"))]
    view: Option<wry::WebView>,
}
impl Host {
    fn new(index: usize) -> Self {
        Self {
            index,
            visible: false,
            presented: false,
            bounds: None,
            #[cfg(target_os="android")]
            scale: 1.,
            command: String::new(),
            #[cfg(any(windows, target_os = "macos"))]
            view: None,
        }
    }
    fn show(
        &mut self,
        b: Bounds<Pixels>,
        window: &mut Window,
        command: &str,
        present: bool,
    ) -> Result<(), String> {
        let rect = [
            f32::from(b.origin.x).round() as i32,
            f32::from(b.origin.y).round() as i32,
            f32::from(b.size.width).round() as i32,
            f32::from(b.size.height).round() as i32,
        ];
        #[cfg(any(windows, target_os = "macos"))]
        {
            let Some(view) = &self.view else {
                return Ok(());
            };
            if self.bounds != Some(rect) {
                view.set_bounds(native_bounds(b))
                    .map_err(|e| e.to_string())?;
            }
            if self.presented != present {
                #[cfg(windows)]
                native_opacity(view, if present {128} else {0})?;
                #[cfg(not(windows))]
                view.set_visible(present).map_err(|e| e.to_string())?;
            }
            {
                view.evaluate_script(&format!("window.referenceCommand?.({command})"))
                    .map_err(|e| e.to_string())?;
            }
        }
        #[cfg(target_family = "wasm")]
        web::show(
            self.index as u32,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            command,
            present,
        );
        #[cfg(target_os = "android")]
        { self.scale=window.scale_factor(); android_update(self.index, rect, true, self.scale, command)?; }
        #[cfg(not(any(
            windows,
            target_os = "macos",
            target_os = "android",
            target_family = "wasm"
        )))]
        {
            let _ = window;
            return Err("Use Open in YouTube on this platform".into());
        }
        self.visible = true;
        self.presented = present;
        self.bounds = Some(rect);
        self.command = command.into();
        Ok(())
    }
    fn conceal(&mut self, running: bool, audible: bool) {
        if !self.visible { return; }
        let command = playback_command(running,audible,false);
        #[cfg(any(windows,target_os="macos"))]
        if let Some(view)=&self.view {
            #[cfg(windows)]
            let _=native_opacity(view,0);
            #[cfg(target_os="macos")]
            let _=view.set_visible(false);
            let _=view.evaluate_script(&format!("window.referenceCommand?.({command})"));
        }
        #[cfg(target_family="wasm")]
        web::conceal(self.index as u32,&command);
        #[cfg(target_os="android")]
        if let Some(rect)=self.bounds {let _=android_update(self.index,rect,true,self.scale,&command);}
        self.presented=false;
        self.command=command;
    }
    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(v) = &self.view {
            let _ = v.evaluate_script(
                "window.referenceCommand?.({running:false,audible:false,suspend:true})",
            );
            #[cfg(windows)]
            let _ = native_opacity(v,0);
            #[cfg(not(windows))]
            let _ = v.set_visible(false);
        }
        #[cfg(target_family = "wasm")]
        web::hide(self.index as u32, false);
        #[cfg(target_os = "android")]
        {
            let _ = android_update(
                self.index,
                [0; 4],
                false,
                1.,
                r#"{"running":false,"audible":false,"suspend":true}"#,
            );
        }
        self.visible = false;
        self.presented = false;
        self.command.clear();
        self.bounds = None;
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.hide();
        #[cfg(target_family = "wasm")]
        web::hide(self.index as u32, true);
    }
}
#[cfg(any(windows, target_os = "macos"))]
struct Parent(wry::raw_window_handle::RawWindowHandle);
#[cfg(any(windows, target_os = "macos"))]
impl wry::raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(
        &self,
    ) -> Result<wry::raw_window_handle::WindowHandle<'_>, wry::raw_window_handle::HandleError> {
        Ok(unsafe { wry::raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}
#[cfg(any(windows, target_os = "macos"))]
fn native_bounds(b: Bounds<Pixels>) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(f32::from(b.origin.x), f32::from(b.origin.y))
            .into(),
        size: wry::dpi::LogicalSize::new(f32::from(b.size.width), f32::from(b.size.height)).into(),
    }
}
#[cfg(any(windows, target_os = "macos"))]
fn create_native(b: Bounds<Pixels>, parent: &Parent, index: usize) -> Result<wry::WebView, String> {
    let builder = wry::WebViewBuilder::new()
        .with_custom_protocol("org".into(), |_, _| {
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Referrer-Policy", "strict-origin-when-cross-origin")
                .body(std::borrow::Cow::Borrowed(PAGE.as_bytes()))
                .unwrap()
        })
        .with_initialization_script_for_main_only(
            format!(
                r#"
            window.addEventListener('wheel',e=>{{
                const delta=e.deltaY*(e.deltaMode===1?20:e.deltaMode===2?innerHeight:1);
                window.top.postMessage({{type:'scan-reference-scroll',index:{index},delta}},'*');
                e.preventDefault();
            }},{{passive:false}});
            if(window===window.top)window.addEventListener('message',e=>{{
                if(e.data?.type==='scan-reference-scroll'&&Number.isFinite(e.data.delta))
                    window.ipc?.postMessage(JSON.stringify(e.data));
            }});
        "#
            ),
            false,
        )
        .with_url(format!(
            "org://visibledave.brain/reference-player.html?index={index}"
        ))
        .with_ipc_handler(|request| {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(request.body()) {
                if let Some(i) = v["index"].as_u64().filter(|&i| i < 4) {
                    if v["type"]=="scan-reference-ended" {
                        if let Some(turn)=v["turn"].as_u64(){ENDED.store(turn as u32,Ordering::Relaxed);}
                    }
                    if i<2 && v["type"] == "scan-reference-audio-ready" {AUDIO_READY.store(i as usize+1,Ordering::Relaxed);}
                    if i<2 && v["type"] == "scan-reference-time" {TIMELINES.lock().unwrap()[i as usize]=Some(v["source"].clone());}
                    if v["type"] == "scan-reference-scroll" {
                        if let Some(delta) = v["delta"].as_f64().filter(|v| v.is_finite()) {
                            *SCROLL.lock().unwrap() += delta.clamp(-10000., 10000.) as f32;
                        }
                    }
                    if v["type"] == "scan-reference-start" {
                        USER_START.store(i as usize + 1, Ordering::Relaxed);
                    }
                    if v["type"] == "scan-reference-status" {
                        STATUS[i as usize].store(
                            v["status"].as_u64().unwrap_or(0) as usize,
                            Ordering::Relaxed,
                        );
                    }
                }
            }
        })
        .with_autoplay(true)
        .with_bounds(native_bounds(b))
        .with_transparent(true)
        .with_visible(false)
        .with_focused(false);
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_https_scheme(true)
    };
    let view = builder.build_as_child(parent).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        native_opacity(&view, 0)?;
        // A disabled child cannot take mouse, keyboard, or tab focus from GPUI.
        use wry::WebViewExtWindows;
        unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(view.hwnd(), false); }
        view.set_visible(true).map_err(|e| e.to_string())?;
    }
    Ok(view)
}
#[cfg(windows)]
fn native_opacity(view: &wry::WebView, alpha: u8) -> Result<(), String> {
    use wry::WebViewExtWindows;
    use windows::Win32::{Foundation::COLORREF, UI::WindowsAndMessaging::*};
    unsafe {
        let hwnd = view.hwnd();
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        SetWindowLongW(hwnd, GWL_EXSTYLE, style | (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as i32);
        SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA).map_err(|e| e.to_string())
    }
}
#[cfg(target_family = "wasm")]
mod web {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
 const frames=new Map();const statuses=[0,0,0,0];let pending=0,audioReady=0,scrollDelta=0,ended=0;
 export function referenceScroll(){const delta=scrollDelta;scrollDelta=0;return delta;}
 window.addEventListener('message',e=>{if(e.origin!==location.origin)return;const i=e.data?.index;if((!Number.isInteger(i)||i<0||i>3)||frames.get(i)?.contentWindow!==e.source)return;if(e.data.type==='scan-reference-ended')ended=e.data.turn;if(e.data.type==='scan-reference-start')pending=i%2+1;if(e.data.type==='scan-reference-audio-ready')audioReady=i+1;if(e.data.type==='scan-reference-status')statuses[i]=e.data.status;});
 export function referenceStatus(i){return statuses[i]||0;}
 export function referencePrepared(){const i=audioReady;audioReady=0;return i;}
 export function referenceEnd(){const turn=ended;ended=0;return turn;}
 export function referenceStart(){const i=pending;pending=0;return i;}
 export function showReference(i,x,y,w,h,json,ready){
  let frame=frames.get(i);if(!frame){frame=document.createElement('iframe');frame.title='Reference video '+(i+1);frame.tabIndex=-1;frame.src=new URL('reference-player.html?index='+i,document.baseURI).href;
   frame.allow='autoplay; encrypted-media; picture-in-picture; fullscreen';frame.allowFullscreen=true;frame.referrerPolicy='strict-origin-when-cross-origin';
   const host=document.createElement('div');host.style.cssText='position:fixed;z-index:10000;overflow-y:scroll;overflow-x:hidden;scrollbar-width:none;overscroll-behavior:contain;background:transparent';
   // A native scroll ancestor receives scroll chaining even from YouTube's cross-origin iframe.
   frame.style.cssText='position:sticky;top:0;display:block;border:0;width:100%;background:transparent';
   host.append(frame);const spacer=document.createElement('div');spacer.style.height='200000px';host.append(spacer);
   frame.scrollHost=host;frames.set(i,frame);document.body.append(host);
   let last=0,initialized=false;requestAnimationFrame(()=>{host.scrollTop=100000;last=host.scrollTop;initialized=true;});
   host.addEventListener('scroll',()=>{if(!initialized||host.style.display==='none')return;const top=host.scrollTop;scrollDelta+=top-last;last=top;if(top<1000||top>199000){last=100000;host.scrollTop=last;}});
   frame.onload=()=>{frame.contentWindow.postMessage({type:'scan-reference-command',state:JSON.parse(frame.command)},location.origin);};}
  frame.command=json;Object.assign(frame.scrollHost.style,{display:'block',visibility:'visible',opacity:ready?'0.5':'0',pointerEvents:'none',left:x+'px',top:y+'px',width:w+'px',height:h+'px'});frame.style.height=h+'px';
  frame.contentWindow.postMessage({type:'scan-reference-command',state:JSON.parse(json)},location.origin);
 }
 export function concealReference(i,json){const f=frames.get(i);if(!f)return;f.scrollHost.style.opacity='0';f.contentWindow.postMessage({type:'scan-reference-command',state:JSON.parse(json)},location.origin);}
 export function hideReference(i,remove){const f=frames.get(i);if(!f)return;f.contentWindow.postMessage({type:'scan-reference-command',state:{running:false,audible:false,suspend:true}},location.origin);f.scrollHost.style.display='none';if(remove){f.scrollHost.remove();frames.delete(i);}}
 export function startReferenceGesture(active,running,turn,reduced){for(const [i,f]of frames){try{const play=running&&(!reduced||i===active);f.contentWindow.referenceCommand?.({...JSON.parse(f.command),turn:reduced?turn:0,mixTurn:reduced?0:turn,owner:i===active,running:play,audible:i===active,suspend:!play});}catch(_){}}}
 document.addEventListener('visibilitychange',()=>{if(document.hidden)for(const i of frames.keys())hideReference(i,false);});
 "#)]
    extern "C" {
        #[wasm_bindgen(js_name=showReference)]
        pub fn show(i: u32, x: i32, y: i32, w: i32, h: i32, command: &str, ready: bool);
        #[wasm_bindgen(js_name=concealReference)]
        pub fn conceal(i:u32,command:&str);
        #[wasm_bindgen(js_name=hideReference)]
        pub fn hide(i: u32, remove: bool);
        #[wasm_bindgen(js_name=referenceScroll)]
        pub fn take_scroll() -> f32;
        #[wasm_bindgen(js_name=referenceStatus)]
        pub fn status(i: u32) -> u32;
        #[wasm_bindgen(js_name=referenceEnd)]
        pub fn take_end() -> u32;
        #[wasm_bindgen(js_name=referenceStart)]
        pub fn take_start() -> u32;
        #[wasm_bindgen(js_name = referencePrepared)]
        pub fn prepared() -> u32;
        #[wasm_bindgen(js_name=startReferenceGesture)]
        pub fn gesture_start(active: u32, running: bool,turn:u32,reduced:bool);
    }
}
#[cfg(target_os = "android")]
fn android_update(
    index: usize,
    rect: [i32; 4],
    visible: bool,
    scale: f32,
    command: &str,
) -> Result<(), String> {
    use jni::objects::JValue;
    gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        let r = rect.map(|v| (v as f32 * scale).round() as i32);
        let message = env.new_string(command).map_err(|e| e.to_string())?;
        let html = env.new_string(PAGE).map_err(|e| e.to_string())?;
        env.call_static_method(
            &class,
            jni::jni_str!("referenceVideo"),
            jni::jni_sig!("(Landroid/app/Activity;IIIIIZLjava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(&activity),
                JValue::Int(index as i32),
                JValue::Int(r[0]),
                JValue::Int(r[1]),
                JValue::Int(r[2]),
                JValue::Int(r[3]),
                JValue::Bool(visible),
                JValue::Object(&message),
                JValue::Object(&html),
            ],
        )
        .map_err(|e| {
            env.exception_clear();
            e.to_string()
        })?;
        Ok(())
    })
}
#[cfg(target_os = "android")]
fn android_take_start() -> Result<i32, String> {
    gpui_mobile::android::jni::with_env(|env| {
        let c =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        env.call_static_method(
            &c,
            jni::jni_str!("takeReferenceStart"),
            jni::jni_sig!("()I"),
            &[],
        )
        .and_then(|v| v.i())
        .map_err(|e| e.to_string())
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn followers_adjust_the_same_clock_independently() {
        let cursor=15.25;
        let a=super::follower_position(cursor,true,26);
        let b=super::follower_position(cursor,true,-14);
        assert!((a-b-0.040).abs()<1e-9);
        assert_eq!(super::follower_position(cursor,false,26),cursor);
        assert_eq!(super::follower_position(cursor,true,0),cursor);
        assert_eq!(super::follower_position(0.005,true,-14),0.);
    }
    #[test]
    fn session_crossfade_scales_with_rtt_and_caps_at_three_seconds(){
        assert_eq!(super::fade_duration_ms(0.),2000);
        assert_eq!(super::fade_duration_ms(62.5),2500);
        assert_eq!(super::fade_duration_ms(600.),3000);
        assert_eq!(super::fade_window_ms(2500),4600);
        for (duration,ready,lead) in [(2000,true,420),(2400,true,520),(3000,true,670),(2400,false,800)] {
            let phase=(super::committed_phase(duration,ready)*1000.).round() as u16;
            assert_eq!(duration-400-phase,lead);
        }
    }
    #[test]
    fn shuffle_reveals_hidden_slice_even_when_the_audible_player_is_already_visible() {
        assert_eq!(super::shuffle_target([0,1],0,[true,false,false],[true,true]),Some(1));
        assert_eq!(super::shuffle_target([0,1],1,[true,false,false],[true,true]),Some(1));
        assert_eq!(super::shuffle_target([3,0],0,[false,true,false],[true,true]),Some(0));
        assert_eq!(super::shuffle_target([0,1],0,[true,false,false],[true,false]),Some(0));
    }
    #[test]
    fn all_scope_shows_wall_immediately_and_censored_pauses_playback() {
        assert!(super::Scope::All.wall(),"no chamber completion condition may hide wall pictures");
        assert!(!super::Scope::Dicom.wall());assert!(!super::Scope::Censored.wall());
        assert!(super::Scope::All.playback(true));assert!(super::Scope::Dicom.playback(true));
        assert!(!super::Scope::Censored.playback(true));
        let mut rng=17;
        let mut slots=[1,0];
        for _ in 0..200 {
            slots=shuffle(slots,&mut rng);
            assert!(slots.iter().all(|&slot|slot<3));
        }
        for _ in 0..200 {
            slots=shuffle(slots,&mut rng);
            assert!(slots.iter().all(|&slot|slot<3), "wall mirrors never replace DICOM players");
        }
    }
    #[test]
    fn compact_visible_videos_are_not_hidden_by_a_200_pixel_cutoff() {
        use gpui::{Bounds, point, px, size};
        let bounds=Bounds::new(point(px(10.),px(80.)),size(px(240.),px(140.)));
        assert!(super::overlay_fits(bounds,bounds,px(300.)));
        assert!(!super::overlay_fits(bounds,bounds,px(200.)));
    }
    #[test]
    fn active_audio_does_not_depend_on_overlay_visibility() {
        for present in [true,false] {
            let command: serde_json::Value=serde_json::from_str(&super::playback_command(true,true,present)).unwrap();
            assert_eq!(command["running"],true);
            assert_eq!(command["audible"],true);
            assert_eq!(command["suspend"],false);
            assert_eq!(command["ready"],present);
        }
        for (running,audible) in [(false,true),(false,false)] {
            let command: serde_json::Value=serde_json::from_str(&super::playback_command(running,audible,false)).unwrap();
            assert_eq!(command["running"],false);
            assert_eq!(command["audible"],false);
        }
    }
    #[test]
    fn hidden_preview_keeps_running_for_seamless_handoffs() {
        let command:serde_json::Value=serde_json::from_str(&super::playback_command(true,false,false)).unwrap();
        assert_eq!(command["running"],true);assert_eq!(command["suspend"],false);
    }
    #[test]
    fn players_aligned_with_clip_edges_are_visible() {
        use gpui::{Bounds, point, px, size};
        let clip = Bounds::new(point(px(694.), px(134.)), size(px(204.), px(267.)));
        assert!(super::inside_clip(clip, clip));
        let mut clipped = clip;
        clipped.origin.y += px(2.);
        assert!(!super::inside_clip(clipped, clip));
    }
    use super::{PLACEMENTS, shuffle, player_failed};
    #[test]
    fn unavailable_players_stay_hidden_until_ready() {
        for status in [2, 1100, 1101, 1150, 1153] {
            assert!(player_failed(false, false, status, false));
        }
        assert!(player_failed(true, false, 1, false));
        assert!(player_failed(false, false, 0, true));
        assert!(player_failed(false, true, 0, false), "hiding a timed-out host must not restart its overlay");
        assert!(!player_failed(false, true, 1, false), "a ready player may recover");
        assert!(!player_failed(false, false, 0, false), "initial loading is not failure");
    }
    #[test]
    fn random_moves_always_change_and_never_share_a_dicom_view() {
        let mut rng = 17;
        let mut slots = [0, 1];
        let mut seen = std::collections::HashSet::new();
        for _ in 0..100 {
            let next = shuffle(slots, &mut rng);
            assert_ne!(next, slots);
            assert_ne!(next[0], next[1]);
            assert!(PLACEMENTS[..6].contains(&next));
            seen.insert(next);
            slots = next;
        }
        assert_eq!(seen.len(), 6);
        seen.clear();
        for _ in 0..300 {
            let next = shuffle(slots, &mut rng);
            assert_ne!(next, slots);
            assert!(next == [3,3] || next[0] != next[1]);
            assert!(PLACEMENTS.contains(&next));
            seen.insert(next);
            slots = next;
        }
        assert_eq!(seen.len(), 6);
        assert!(shuffle([3, 0], &mut rng).iter().all(|s| *s < 3));
    }
}

#[cfg(target_os = "android")]
fn android_status(index: usize) -> Result<i32, String> {
    gpui_mobile::android::jni::with_env(|env| {
        let c =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.MainActivity")?;
        env.call_static_method(
            &c,
            jni::jni_str!("referenceStatus"),
            jni::jni_sig!("(I)I"),
            &[jni::objects::JValue::Int(index as i32)],
        )
        .and_then(|v| v.i())
        .map_err(|e| e.to_string())
    })
}
