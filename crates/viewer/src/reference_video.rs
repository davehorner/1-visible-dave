//! Two official YouTube players mixed and moved only inside Scan.
use gpui::{prelude::*, *};
use gpui_kit::component::{Sizable, button::Button};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use web_time::Instant;
pub const IDS: [&str; 2] = ["IXRrc9gljB0", "RFglU47Mxyg"];
const PAGE: &str = include_str!("../../../web/reference-player.html");
static USER_START: AtomicUsize = AtomicUsize::new(0);
static STATUS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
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
const PLACEMENTS: [[usize; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
fn player_failed(error: bool, previous: bool, status: usize, timed_out: bool) -> bool {
    error || status == 2 || status >= 1000 || timed_out || (previous && status == 0)
}
fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}
fn shuffle(slots: [usize; 2], rng: &mut u64) -> [usize; 2] {
    let previous = PLACEMENTS.iter().position(|s| *s == slots).unwrap_or(0);
    PLACEMENTS[(previous + 1 + random(rng) as usize % 5) % 6]
}
pub struct ReferenceVideo {
    players: [Entity<VideoSurface>; 2],
    pub enabled: bool,
    running: bool,
    active: usize,
    slots: [usize; 2],
    rng: u64,
    clock: Instant,
    next_move: f32,
    next_turn: f32,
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
                    .timer(Duration::from_millis(250))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let event = take_start();
                        let now = this.clock.elapsed().as_secs_f32();
                        let mut changed = false;
                        if event > 0 {
                            this.enabled = true;
                            this.running = true;
                            this.active = (event - 1).min(1);
                            this.next_turn = now + 24.;
                            changed = true;
                        }
                        if this.enabled && now >= this.next_move {
                            this.slots = shuffle(this.slots, &mut this.rng);
                            this.next_move = now + 12. + (random(&mut this.rng) % 13) as f32;
                            changed = true;
                        }
                        if this.enabled && this.running && now >= this.next_turn {
                            this.active ^= 1;
                            this.next_turn = now + 22. + (random(&mut this.rng) % 14) as f32;
                            changed = true;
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
            players,
            enabled: true,
            running: false,
            active: 0,
            slots: [1, 0],
            rng: seed,
            clock: Instant::now(),
            next_move: 16.,
            next_turn: 24.,
        }
    }
    fn configure(&mut self, cx: &mut Context<Self>) {
        for i in 0..2 {
            self.players[i].update(cx, |p, cx| {
                p.running = self.enabled && self.running;
                p.audible = i == self.active;
                cx.notify();
            });
        }
    }
    pub fn video(&self, cx: &App) -> bool {
        self.enabled && self.players.iter().any(|p| !p.read(cx).failed)
    }
    pub fn at(&self, axis: usize, cx: &App) -> Option<Entity<VideoSurface>> {
        self.enabled
            .then(|| self.slots.iter().position(|&s| s == axis))
            .flatten()
            .filter(|&i| !self.players[i].read(cx).failed)
            .map(|i| self.players[i].clone())
    }
    pub fn covers(&self, axis: usize, cx: &App) -> bool {
        self.at(axis, cx).is_some_and(|p| p.read(cx).host.presented)
    }
    pub fn hide(&mut self, cx: &mut App) {
        for p in &self.players {
            p.update(cx, |p, _| p.host.hide());
        }
    }
}
impl Render for ReferenceVideo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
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
                            .label(if self.running {
                                "Pause videos"
                            } else {
                                "Video ▶"
                            })
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enabled = true;
                                this.running = !this.running;
                                this.next_turn = this.clock.elapsed().as_secs_f32() + 24.;
                                this.configure(cx);
                                #[cfg(target_family = "wasm")]
                                web::gesture_start(this.active as u32, this.running);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("reference-dicom")
                            .label("DICOM")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enabled = false;
                                this.running = false;
                                this.configure(cx);
                                this.hide(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("reference-shuffle")
                            .label("Shuffle")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enabled = true;
                                this.slots = shuffle(this.slots, &mut this.rng);
                                this.configure(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("reference-next")
                            .label("Next track")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.enabled = true;
                                this.running = true;
                                this.active ^= 1;
                                this.next_turn = this.clock.elapsed().as_secs_f32() + 24.;
                                this.configure(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(div().text_color(rgb(0x9db5c0)).child(if self.running {
                format!(
                    "Video {} audible · other: muted random clips",
                    self.active + 1
                )
            } else {
                "Reference videos / click Video or a player to start".into()
            }))
            .child(div().text_color(rgb(0xffad78)).children((0..2).filter_map(|i| {
                let status=self.players[i].read(cx).status;
                matches!(status,1101|1150).then(||format!("Video {}: YouTube blocks embedded playback in this browser ({}).",i+1,status-1000))
            })))
            .child(
                div().flex().gap_1().children(
                    (0..2)
                        .filter(|&i| self.players[i].read(cx).failed)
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
    index: usize,
    running: bool,
    audible: bool,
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
                        this.status=status;
                        this.failed = player_failed(this.error.is_some(), this.failed, status,
                            status == 0
                                && this.host.visible
                                && this
                                    .loading_since
                                    .is_some_and(|s| s.elapsed() > Duration::from_secs(20)));
                        if this.failed || this.painted.elapsed() > Duration::from_millis(850) {
                            this.host.hide();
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
            running: false,
            audible: index == 0,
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
                    let fits=f32::from(b.size.width)>=200.&&f32::from(b.size.height)>=200.&&f32::from(b.origin.y)>=32.&&f32::from(b.origin.y+b.size.height)<=f32::from(window.viewport_size().height)
                        &&clip.contains(&b.origin)&&clip.contains(&b.bottom_right());
                    let present=this.status==1&&fits;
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
                    if !this.creating&&this.error.is_none(){let command=serde_json::json!({"running":this.running&&present,"audible":this.audible&&present,"suspend":!present,"ready":present}).to_string();
                        match this.host.show(b,window,&command,present){
                            Ok(())=>{if this.status==0 {this.loading_since.get_or_insert_with(Instant::now);}}
                            Err(e)=>this.error=Some(e),
                        }
                    }
                });
            }).absolute().size_full())
    }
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
        android_update(self.index, rect, true, window.scale_factor(), command)?;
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
    fn hide(&mut self) {
        if !self.visible {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(v) = &self.view {
            let _ = v.evaluate_script(
                "window.referenceCommand?.({running:false,audible:false,suspend:true})",
            );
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
                if let Some(i) = v["index"].as_u64().filter(|&i| i < 2) {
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
        .with_visible(false)
        .with_focused(false);
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_https_scheme(true)
    };
    builder.build_as_child(parent).map_err(|e| e.to_string())
}
#[cfg(target_family = "wasm")]
mod web {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
 const frames=new Map();const statuses=[0,0];let pending=0,scrollDelta=0;
 export function referenceScroll(){const delta=scrollDelta;scrollDelta=0;return delta;}
 window.addEventListener('message',e=>{if(e.origin!==location.origin)return;const i=e.data?.index;if((i!==0&&i!==1)||frames.get(i)?.contentWindow!==e.source)return;if(e.data.type==='scan-reference-start')pending=i+1;if(e.data.type==='scan-reference-status')statuses[i]=e.data.status;});
 export function referenceStatus(i){return statuses[i]||0;}
 export function referenceStart(){const i=pending;pending=0;return i;}
 export function showReference(i,x,y,w,h,json,ready){
  let frame=frames.get(i);if(!frame){frame=document.createElement('iframe');frame.title='Reference video '+(i+1);frame.src=new URL('reference-player.html?index='+i,document.baseURI).href;
   frame.allow='autoplay; encrypted-media; picture-in-picture; fullscreen';frame.allowFullscreen=true;frame.referrerPolicy='strict-origin-when-cross-origin';
   const host=document.createElement('div');host.style.cssText='position:fixed;z-index:10000;overflow-y:scroll;overflow-x:hidden;scrollbar-width:none;overscroll-behavior:contain;background:#080d12';
   // A native scroll ancestor receives scroll chaining even from YouTube's cross-origin iframe.
   frame.style.cssText='position:sticky;top:0;display:block;border:0;width:100%;background:#080d12';
   host.append(frame);const spacer=document.createElement('div');spacer.style.height='200000px';host.append(spacer);
   frame.scrollHost=host;frames.set(i,frame);document.body.append(host);
   let last=0,initialized=false;requestAnimationFrame(()=>{host.scrollTop=100000;last=host.scrollTop;initialized=true;});
   host.addEventListener('scroll',()=>{if(!initialized||host.style.display==='none')return;const top=host.scrollTop;scrollDelta+=top-last;last=top;if(top<1000||top>199000){last=100000;host.scrollTop=last;}});
   frame.onload=()=>{frame.contentWindow.postMessage({type:'scan-reference-command',state:JSON.parse(frame.command)},location.origin);};}
  frame.command=json;Object.assign(frame.scrollHost.style,{display:'block',visibility:ready?'visible':'hidden',pointerEvents:ready?'auto':'none',left:x+'px',top:y+'px',width:w+'px',height:h+'px'});frame.style.height=h+'px';
  frame.contentWindow.postMessage({type:'scan-reference-command',state:JSON.parse(json)},location.origin);
 }
 export function hideReference(i,remove){const f=frames.get(i);if(!f)return;f.contentWindow.postMessage({type:'scan-reference-command',state:{running:false,audible:false,suspend:true}},location.origin);f.scrollHost.style.display='none';if(remove){f.scrollHost.remove();frames.delete(i);}}
 export function startReferenceGesture(active,running){for(const [i,f]of frames){try{f.contentWindow.referenceCommand?.({running,audible:i===active,suspend:false});}catch(_){}}}
 document.addEventListener('visibilitychange',()=>{if(document.hidden)for(const i of frames.keys())hideReference(i,false);});
 "#)]
    extern "C" {
        #[wasm_bindgen(js_name=showReference)]
        pub fn show(i: u32, x: i32, y: i32, w: i32, h: i32, command: &str, ready: bool);
        #[wasm_bindgen(js_name=hideReference)]
        pub fn hide(i: u32, remove: bool);
        #[wasm_bindgen(js_name=referenceScroll)]
        pub fn take_scroll() -> f32;
        #[wasm_bindgen(js_name=referenceStatus)]
        pub fn status(i: u32) -> u32;
        #[wasm_bindgen(js_name=referenceStart)]
        pub fn take_start() -> u32;
        #[wasm_bindgen(js_name=startReferenceGesture)]
        pub fn gesture_start(active: u32, running: bool);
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
            assert!(PLACEMENTS.contains(&next));
            seen.insert(next);
            slots = next;
        }
        assert_eq!(seen.len(), 6);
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
