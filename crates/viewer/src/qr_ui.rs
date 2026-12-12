//! QR pairing dialog shared by native and WASM viewers.
use crate::qr_pairing::Pairing;
use gpui::{prelude::*, *};
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
#[derive(Clone)]
pub enum Event {
    Join(Pairing),
    #[cfg(not(target_family="wasm"))]
    Host,
    #[cfg(target_family="wasm")]
    PrepareAudio,
    Changed,
}
enum Scan {
    #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
    Frame(image::RgbaImage),
    #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
    Devices(Vec<String>),
    Found(String),
    Error(String),
    Reachable {
        pairing: Pairing,
        connected: bool,
    },
}
pub struct QrUi {
    pub open: bool,
    code: Option<Arc<RenderImage>>,
    preview: Option<Arc<RenderImage>>,
    link: Option<String>,
    joining: bool,
    close_on_connect:bool,
    #[cfg(not(target_family="wasm"))]
    awaiting_host:bool,
    found: Option<Pairing>,
    message: String,
    scanning: bool,
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<Scan>,
    rx: mpsc::Receiver<Scan>,
    camera_index: usize,
    camera_names: Vec<String>,
    #[cfg(target_os = "android")]
    android_result: Option<std::path::PathBuf>,
}
impl EventEmitter<Event> for QrUi {}
fn render_image(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
        image
    )]))
}
impl QrUi {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (tx, rx) = mpsc::sync_channel(2);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            open: false,
            code: None,
            preview: None,
            link: None,
            joining: false,
            close_on_connect:true,
            #[cfg(not(target_family="wasm"))]
            awaiting_host:false,
            found: None,
            message: String::new(),
            scanning: false,
            stop: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            camera_index: 0,
            camera_names: Vec::new(),
            #[cfg(target_os = "android")]
            android_result: None,
        }
    }
    pub fn show(&mut self, link: Option<String>, _window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family="wasm"))]
        {self.awaiting_host=false;}
        #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
        {
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                if let Ok(devices) = nokhwa::query(nokhwa::utils::ApiBackend::Auto) {
                    let _ = tx.send(Scan::Devices(
                        devices.iter().map(|d| d.human_name()).collect(),
                    ));
                }
            });
        }
        self.joining = false;
        self.stop_scan();
        self.open = true;
        self.found = None;
        self.link = link.and_then(|text| {
            Pairing::parse(&text)
                .and_then(|pairing| pairing.link())
                .ok()
        });
        self.code = self
            .link
            .as_ref()
            .and_then(|v| crate::qr_pairing::encode(v).ok())
            .map(render_image);
        #[cfg(target_family="wasm")]
        if let Some(link)=&self.link {web::remember(link);}
        self.message = if self.code.is_some() {
            "Scan this code on another device to join this music host. Both devices need a reachable connection."
        } else if cfg!(target_family = "wasm") {
            "Scan a music host's QR code to join. Start hosting in the desktop or Android app."
        } else {
            "Host a music session here, or scan another host's code."
        }.into();
        cx.emit(Event::Changed);
        cx.notify();
    }
    #[cfg(not(target_family="wasm"))]
    pub fn poll_host(&mut self,status:&e_midi::network::Status,cx:&mut Context<Self>){
        if !self.open||!self.awaiting_host{return;}
        if (status.host||status.native_port>0)&&status.native_port>0&&!status.browser_endpoint.is_empty(){
            match crate::qr_pairing::host_link(&status.browser_endpoint,status.native_port){
                Ok(link)=>{self.code=crate::qr_pairing::encode(&link).ok().map(render_image);self.link=Some(link);self.message="Scan this code on another device to join this music host.".into();},
                Err(error)=>self.message=error.to_string(),
            }
            self.show_native_connection(status,cx);
            self.awaiting_host=false;cx.notify();
        }else if !status.active {self.message=status.message.clone();self.awaiting_host=false;cx.notify();}
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn report(&mut self, message: String, cx: &mut Context<Self>) {
        self.message = message;
        cx.notify();
    }
    fn stop_scan(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.scanning = false;
        self.joining = false;
        self.preview = None;
        #[cfg(target_family = "wasm")]
        web::stop();
    }
    #[cfg(not(target_family="wasm"))]
    pub fn show_native_connection(&mut self,status:&e_midi::network::Status,cx:&mut Context<Self>){
        if status.active && !status.host && status.remote_endpoint.is_empty() {
            self.message=if status.native_port>0 && self.code.is_some() {
                let address=self.link.as_deref().and_then(|link|Pairing::parse(link).ok()).map(|p|p.label()).unwrap_or_default();
                format!("Connected to the music host via BLE. Sharing that session over LAN at {address}. Other devices can scan this code to join your LAN relay.")
            } else {
                "Connected to the music host via BLE. Choose Host LAN to share this session with other devices and display a join QR code.".into()
            };
            cx.notify();
        } else if status.active && !status.host {
            self.show_connected(cx);
        }
    }
    pub fn show_connected(&mut self,cx:&mut Context<Self>){
        if let Some(pairing)=self.link.as_deref().and_then(|link|Pairing::parse(link).ok()){
            self.message=format!("You are currently connected to {}. Scan this code on another device to join the same host.",pairing.label());
            cx.notify();
        }
    }
    pub fn connection_ready(&mut self,link:Option<String>,cx:&mut Context<Self>){
        if !self.open{return;}
        self.joining=false;
        if let Some(link)=link {self.code=crate::qr_pairing::encode(&link).ok().map(render_image);self.link=Some(link);self.found=None;self.show_connected(cx);}
        if self.close_on_connect {self.close(cx);}else{cx.notify();}
    }
    fn close(&mut self, cx: &mut Context<Self>) {
        self.stop_scan();
        self.open = false;
        cx.emit(Event::Changed);
        cx.notify();
    }
    fn accept(&mut self, text: String, cx: &mut Context<Self>) {
        match Pairing::parse(&text) {
            Ok(p)
                if if cfg!(target_family = "wasm") {
                    p.browser.is_some()
                } else {
                    p.native.is_some()
                } =>
            {
                if self.joining && self.found.as_ref()==Some(&p){return;}
                self.stop_scan();
                self.code = None;
                self.link = None;
                #[cfg(target_family="wasm")]
                if let Ok(link)=p.link(){
                    web::remember(&link);
                    self.code=crate::qr_pairing::encode(&link).ok().map(render_image);
                    self.link=Some(link);
                }
                self.found = Some(p.clone());
                self.probe(p,cx);
            }
            Ok(_) => {
                self.stop_scan();
                self.message =
                    "This pairing code does not include a connection address for this platform."
                        .into();
            }
            Err(e) => self.message = e.to_string(),
        }
        cx.notify();
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        if let Some(path) = self.android_result.clone().filter(|p| p.is_file()) {
            self.android_result = None;
            if let Ok(text) = std::fs::read_to_string(&path) {
                let _ = std::fs::remove_file(&path);
                let result = match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(value) => {
                        if let Some(v) = value.get("value").and_then(|v| v.as_str()) {
                            Ok(v.to_owned())
                        } else if let Some(p) = value.get("image").and_then(|v| v.as_str()) {
                            crate::qr_pairing::decode_file(std::path::Path::new(p))
                        } else {
                            Err(anyhow::anyhow!(
                                "{}",
                                value
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Scan cancelled")
                            ))
                        }
                    }
                    Err(e) => Err(e.into()),
                };
                let event = match result {
                    Ok(v) => Scan::Found(v),
                    Err(e) => Scan::Error(e.to_string()),
                };
                let _ = self.tx.try_send(event);
                cx.notify();
            }
        }
        while let Ok(event) = self.rx.try_recv() {
            if !self.open {
                continue;
            }
            match event {
                #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
                Scan::Frame(frame) => {
                    if self.scanning {
                        self.preview = Some(render_image(frame));
                        cx.notify();
                    }
                }
                #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
                Scan::Devices(names) => {
                    self.camera_names = names;
                    cx.notify();
                }
                Scan::Found(text) => self.accept(text, cx),
                Scan::Reachable { pairing, connected } => {
                    if self.found.as_ref() != Some(&pairing) {
                        continue;
                    }
                    self.joining = false;
                    if connected {
                        self.message="Joining music host...".into();
                        cx.emit(Event::Join(pairing));
                        cx.notify();
                    } else {
                        self.message =
                            "The host is not reachable. Check the network, then retry Join music."
                                .into();
                        cx.notify();
                    }
                }
                Scan::Error(message) => {
                    self.stop_scan();
                    self.message = message;
                    cx.notify();
                }
            }
        }
    }
    fn probe(&mut self, pairing: Pairing, cx: &mut Context<Self>) {
        #[cfg(target_family="wasm")]
        cx.emit(Event::PrepareAudio);
        self.stop_scan();
        self.stop = Arc::new(AtomicBool::new(false));
        self.joining = true;
        self.message = "Connecting on your current network...".into();
        #[cfg(not(target_family = "wasm"))]
        {
            let tx = self.tx.clone();
            let stop = self.stop.clone();
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                let connected = loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if crate::qr_pairing::reachable(&pairing) {
                        break true;
                    }
                    if std::time::Instant::now() >= deadline {
                        break false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                };
                if !stop.load(Ordering::Relaxed) {
                    let _ = tx.send(Scan::Reachable { pairing, connected });
                }
            });
        }
        #[cfg(target_family = "wasm")]
        {
            web::probe(self.tx.clone(), pairing);
        }
        cx.notify();
    }
    fn scan(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_family="wasm")]
        cx.emit(Event::PrepareAudio);
        self.stop_scan();
        while self.rx.try_recv().is_ok() {}
        self.stop = Arc::new(AtomicBool::new(false));
        self.scanning = true;
        self.found = None;
        self.message = "Point the camera at a music pairing QR code.".into();
        #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
        desktop_scan(self.tx.clone(), self.stop.clone(), self.camera_index);
        #[cfg(target_family = "wasm")]
        web::scan(self.tx.clone());
        #[cfg(target_os = "android")]
        self.android_scan(false);
        cx.notify();
    }
    fn import(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_family="wasm")]
        cx.emit(Event::PrepareAudio);
        self.stop_scan();
        cx.notify();
        #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
        {
            let selected = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Choose a music pairing QR image".into()),
            });
            cx.spawn(async move |this, cx| match selected.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        let path = path.clone();
                        let result = cx
                            .background_executor()
                            .spawn(async move { crate::qr_pairing::decode_file(&path) })
                            .await;
                        let _ = this.update(cx, |this, cx| match result {
                            Ok(text) => this.accept(text, cx),
                            Err(e) => {
                                this.message = e.to_string();
                                cx.notify();
                            }
                        });
                    }
                }
                _ => {}
            })
            .detach();
        }
        #[cfg(target_family = "wasm")]
        web::import(self.tx.clone());
        #[cfg(target_os = "android")]
        self.android_scan(true);
    }
    #[cfg(target_os = "android")]
    fn android_scan(&mut self, import: bool) {
        let result = (|| -> Result<std::path::PathBuf, String> {
            use jni::objects::JValue;
            let root = crate::EXPORT_DIR
                .get()
                .ok_or("App storage is unavailable")?;
            let path = root.join(format!(
                "qr-scan-{}.json",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            ));
            gpui_mobile::android::jni::with_env(|env| {
                let class = gpui_mobile::android::jni::find_app_class(
                    env,
                    "org.visibledave.brain.MainActivity",
                )?;
                let activity = gpui_mobile::android::jni::activity(env)?;
                let value = env
                    .new_string(path.to_string_lossy())
                    .map_err(|e| e.to_string())?;
                env.call_static_method(
                    &class,
                    jni::jni_str!("scanMusicQr"),
                    jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Z)V"),
                    &[
                        JValue::Object(&activity),
                        JValue::Object(&value),
                        JValue::Bool(import),
                    ],
                )
                .map_err(|e| {
                    env.exception_clear();
                    e.to_string()
                })?;
                Ok(())
            })?;
            Ok(path)
        })();
        match result {
            Ok(path) => {
                self.android_result = Some(path);
            }
            Err(e) => {
                self.stop_scan();
                self.message = e;
            }
        }
    }
}
impl Drop for QrUi {
    fn drop(&mut self) {
        self.stop_scan();
    }
}
impl Render for QrUi {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div();
        }
        let mut body =
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .w_full()
                .max_w(px(500.))
                .max_h_full()
                .id("qr-dialog-scroll")
                .overflow_y_scroll()
                .rounded_lg()
                .bg(rgb(0x101d2e))
                .text_color(rgb(0xe5edf7))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child("Music QR pairing")
                        .child(Button::new("qr-close").label("Close").small().on_click(
                            cx.listener(|this, _, window, cx| {
                                window.blur(cx);
                                this.close(cx);
                            }),
                        )),
                )
                .child(div().text_sm().child(self.message.clone()));
        #[cfg(not(target_family="wasm"))]
        if self.link.is_none(){
            body=body.child(Button::new("qr-host").label(if self.awaiting_host{"Starting host..."}else{"Host LAN"})
                .primary().disabled(self.awaiting_host).on_click(cx.listener(|this,_,_,cx|{
                    this.stop_scan();this.found=None;this.awaiting_host=true;
                    this.message="Starting music host on available ports...".into();
                    cx.emit(Event::Host);cx.notify();
                })));
        }
        if let Some(image) = self.preview.as_ref().or(self.code.as_ref()).cloned() {
            body = body.child(
                div().flex().justify_center().min_h_0().child(
                    img(image)
                        .w(px(260.))
                        .max_w_full()
                        .h(px(260.))
                        .object_fit(ObjectFit::Contain),
                ),
            );
        }
        #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
        if !self.camera_names.is_empty() {
            use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
            let names = self.camera_names.clone();
            let selected = self.camera_index % names.len();
            let label = format!("Camera: {}", names[selected]);
            let weak = cx.entity().downgrade();
            body = body.child(
                Button::new("qr-camera-device")
                    .label(label)
                    .small()
                    .dropdown_menu(move |mut menu, _, _| {
                        for (index, name) in names.iter().enumerate() {
                            let weak = weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(name.clone())
                                    .checked(index == selected)
                                    .on_click(move |_, _, cx| {
                                        let _ = weak.update(cx, |this, cx| {
                                            this.camera_index = index;
                                            if this.scanning {
                                                this.scan(cx);
                                            }
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            );
        }
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("qr-camera")
                        .label(if self.scanning {
                            "Restart camera"
                        } else {
                            "Scan camera"
                        })
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.blur(cx);
                            this.scan(cx);
                        })),
                )
                .child(
                    Button::new("qr-import")
                        .label("Scan image")
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.blur(cx);
                            this.import(cx);
                        })),
                )
                .when(self.scanning, |v| {
                    v.child(
                        Button::new("qr-stop")
                            .label("Stop camera")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stop_scan();
                                cx.notify();
                            })),
                    )
                })
                .when_some(self.link.clone(), |v, link| {
                    let copy=link.clone();
                    v.child(
                        Button::new("qr-copy")
                            .label("Copy pairing link")
                            .small()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
                            })),
                    )
                }),
        );
        body=body.child(gpui_kit::component::checkbox::Checkbox::new("qr-close-on-connect")
            .label("Close on connect").checked(self.close_on_connect)
            .on_click(cx.listener(|this,checked,_,cx|{this.close_on_connect=*checked;cx.notify();})));
        if let Some(pairing) = self.found.clone() {
            body = body.child(
                Button::new("qr-join")
                    .label(if self.joining {
                        "Connecting..."
                    } else {
                        "Join music"
                    })
                    .primary()
                    .disabled(self.joining)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.blur(cx);
                        this.probe(pairing.clone(), cx);
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_2()
            .bg(rgba(0x000000bb))
            .child(body)
    }
}
#[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
fn desktop_scan(tx: mpsc::SyncSender<Scan>, stop: Arc<AtomicBool>, index: usize) {
    nokhwa::nokhwa_initialize(move |allowed| {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if !allowed {
            let _ = tx.try_send(Scan::Error(
                "Camera permission was denied. You can scan an image instead.".into(),
            ));
            return;
        }
        let tx = tx.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                use nokhwa::{
                    Camera,
                    pixel_format::RgbFormat,
                    utils::{ApiBackend, RequestedFormat, RequestedFormatType},
                };
                let devices = nokhwa::query(ApiBackend::Auto)?;
                anyhow::ensure!(
                    !devices.is_empty(),
                    "No camera found. Use Scan image instead."
                );
                let mut camera = Camera::new(
                    devices[index % devices.len()].index().clone(),
                    RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(
                        nokhwa::utils::CameraFormat::new(
                            nokhwa::utils::Resolution::new(640, 480),
                            nokhwa::utils::FrameFormat::MJPEG,
                            15,
                        ),
                    )),
                )
                .or_else(|_| {
                    Camera::new(
                        devices[index % devices.len()].index().clone(),
                        // Some webcams expose only YUYV/NV12 rather than MJPEG.
                        RequestedFormat::new::<RgbFormat>(RequestedFormatType::None),
                    )
                })?;
                camera.open_stream()?;
                while !stop.load(Ordering::Relaxed) {
                    let frame = camera.frame()?.decode_image::<RgbFormat>()?;
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let image =
                        image::RgbImage::from_raw(frame.width(), frame.height(), frame.into_raw())
                            .ok_or_else(|| anyhow::anyhow!("Invalid camera frame"))?;
                    let image = image::DynamicImage::ImageRgb8(image).resize(
                        960,
                        720,
                        image::imageops::FilterType::Triangle,
                    );
                    if let Some(text) = crate::qr_pairing::decode(image.to_luma8())? {
                        let _ = tx.send(Scan::Found(text));
                        break;
                    }
                    let _ = tx.try_send(Scan::Frame(image.to_rgba8()));
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                camera.stop_stream()?;
                Ok(())
            })();
            if let Err(e) = result {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let _ = tx.try_send(Scan::Error(format!("Camera: {e}. Try Scan image.")));
            }
        });
    });
}
#[cfg(target_family = "wasm")]
pub mod web;
