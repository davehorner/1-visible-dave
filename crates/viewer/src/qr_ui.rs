//! QR pairing dialog shared by native and WASM viewers.
use crate::qr_pairing::{Pairing, Wifi};
use gpui::{prelude::*, *};
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
#[derive(Clone)]
pub enum Event {
    Join(Pairing),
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
        allow_hotspot: bool,
    },
}
pub struct QrUi {
    pub open: bool,
    code: Option<Arc<RenderImage>>,
    preview: Option<Arc<RenderImage>>,
    link: Option<String>,
    base_link: Option<String>,
    include_hotspot: bool,
    ssid: Option<Entity<InputState>>,
    password: Option<Entity<InputState>>,
    security: String,
    joining: bool,
    manual_network: bool,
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
            base_link: None,
            include_hotspot: false,
            ssid: None,
            password: None,
            security: "wpa2".into(),
            joining: false,
            manual_network: false,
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
    pub fn show(&mut self, link: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.ssid.is_none() {
            self.ssid =
                Some(cx.new(|cx| InputState::new(window, cx).placeholder("Hotspot network name")));
            self.password = Some(cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Hotspot password")
                    .masked(true)
            }));
        }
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
        self.include_hotspot = false;
        self.base_link = link.clone();
        self.joining = false;
        self.manual_network = false;
        self.stop_scan();
        self.open = true;
        self.found = None;
        self.link = link;
        self.code = self
            .link
            .as_ref()
            .and_then(|v| crate::qr_pairing::encode(v).ok())
            .map(render_image);
        self.message=if self.code.is_some() {"Scan this code on another device to join this music host. Both devices need a reachable connection."} else {"Start Host LAN to display your pairing code, or scan another host's code."}.into();
        cx.emit(Event::Changed);
        cx.notify();
    }
    fn update_code(&mut self, cx: &mut Context<Self>) {
        let result = (|| -> anyhow::Result<(String, Arc<RenderImage>)> {
            let mut pairing = Pairing::parse(
                self.base_link
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("No host connection is available"))?,
            )?;
            pairing.wifi = if self.include_hotspot {
                Some(Wifi {
                    ssid: self.ssid.as_ref().unwrap().read(cx).value().to_string(),
                    security: self.security.clone(),
                    password: if self.security == "open" {
                        String::new()
                    } else {
                        self.password.as_ref().unwrap().read(cx).value().to_string()
                    },
                })
            } else {
                None
            };
            let link = pairing.link()?;
            let image = render_image(crate::qr_pairing::encode(&link)?);
            Ok((link, image))
        })();
        match result {
            Ok((link, image)) => {
                self.link = Some(link);
                self.code = Some(image);
                self.message=if self.include_hotspot {"One QR contains music pairing and optional hotspot fallback. Joining tries the existing network first."} else {"Join music uses the existing network. No Wi-Fi changes are requested."}.into();
            }
            Err(e) => {
                self.message = e.to_string();
                self.code = None;
                self.link = None;
            }
        }
        cx.notify();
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
                self.stop_scan();
                self.code = None;
                self.link = None;
                self.base_link = None;
                self.manual_network = false;
                self.message=format!("Found music host: {}{}",p.label(),p.wifi.as_ref().map(|w|format!(". Tries your current network first; hotspot {} is available only if needed.",w.ssid)).unwrap_or_default());
                self.found = Some(p);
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
                        if value.get("connected").and_then(|v| v.as_bool()) == Some(true) {
                            if let Some(p) = self.found.clone() {
                                self.probe(p, false, true, cx);
                            }
                            return;
                        }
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
                Scan::Reachable {
                    pairing,
                    connected,
                    allow_hotspot,
                } => {
                    if self.found.as_ref() != Some(&pairing) {
                        continue;
                    }
                    self.joining = false;
                    if connected {
                        cx.emit(Event::Join(pairing));
                        self.close(cx);
                    } else if allow_hotspot && pairing.wifi.is_some() {
                        self.join_hotspot(pairing, cx);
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
    fn probe(&mut self, pairing: Pairing, allow_hotspot: bool, wait: bool, cx: &mut Context<Self>) {
        self.stop_scan();
        self.stop = Arc::new(AtomicBool::new(false));
        self.joining = true;
        self.message = if wait {
            "Waiting for the hotspot, then joining music..."
        } else {
            "Connecting on your current network..."
        }
        .into();
        #[cfg(not(target_family = "wasm"))]
        {
            let tx = self.tx.clone();
            let stop = self.stop.clone();
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_secs(if wait { 30 } else { 3 });
                let connected = loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if crate::wifi_join::reachable(&pairing) {
                        break true;
                    }
                    if std::time::Instant::now() >= deadline {
                        break false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                };
                if !stop.load(Ordering::Relaxed) {
                    let _ = tx.send(Scan::Reachable {
                        pairing,
                        connected,
                        allow_hotspot,
                    });
                }
            });
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = wait;
            web::probe(self.tx.clone(), pairing, allow_hotspot);
        }
        cx.notify();
    }
    fn join_hotspot(&mut self, pairing: Pairing, cx: &mut Context<Self>) {
        let Some(wifi) = pairing.wifi.clone() else {
            return;
        };
        self.manual_network = true;
        #[cfg(target_family = "wasm")]
        {
            self.message = format!(
                "Connect to {} in your device’s Wi-Fi settings, then retry Join music. Browsers cannot switch Wi-Fi automatically.",
                wifi.ssid
            );
            self.joining = false;
        }
        #[cfg(all(not(target_family = "wasm"), not(target_os = "android")))]
        {
            self.stop = Arc::new(AtomicBool::new(false));
            self.joining = true;
            self.message = format!("Joining hotspot {}...", wifi.ssid);
            let tx = self.tx.clone();
            let stop = self.stop.clone();
            std::thread::spawn(move || {
                if let Err(error) = crate::wifi_join::connect(&wifi) {
                    let _ = tx.send(Scan::Error(error.to_string()));
                    return;
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                let connected = loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if crate::wifi_join::reachable(&pairing) {
                        break true;
                    }
                    if std::time::Instant::now() >= deadline {
                        break false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                };
                if !stop.load(Ordering::Relaxed) {
                    let _ = tx.send(Scan::Reachable {
                        pairing,
                        connected,
                        allow_hotspot: false,
                    });
                }
            });
        }
        #[cfg(target_os = "android")]
        self.android_wifi(&wifi);
        cx.notify();
    }
    fn scan(&mut self, cx: &mut Context<Self>) {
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
    fn android_wifi(&mut self, wifi: &Wifi) {
        self.joining = true;
        self.message = format!(
            "Joining {}. Approve the Android Wi-Fi request to continue.",
            wifi.ssid
        );
        let result = (|| -> Result<std::path::PathBuf, String> {
            use jni::objects::JValue;
            let root = crate::EXPORT_DIR
                .get()
                .ok_or("App storage is unavailable")?;
            let path = root.join(format!(
                "qr-wifi-{}.json",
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
                let ssid = env.new_string(&wifi.ssid).map_err(|e| e.to_string())?;
                let password = env.new_string(&wifi.password).map_err(|e| e.to_string())?;
                let security = env.new_string(&wifi.security).map_err(|e| e.to_string())?;
                let value = env
                    .new_string(path.to_string_lossy())
                    .map_err(|e| e.to_string())?;
                env.call_static_method(&class,jni::jni_str!("joinMusicWifi"),jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),&[JValue::Object(&activity),JValue::Object(&ssid),JValue::Object(&password),JValue::Object(&security),JValue::Object(&value)]).map_err(|e|{env.exception_clear();e.to_string()})?;
                Ok(())
            })?;
            Ok(path)
        })();
        match result {
            Ok(path) => self.android_result = Some(path),
            Err(error) => {
                self.joining = false;
                self.message = error;
            }
        }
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
        if self.base_link.is_some() {
            body=body.child(Button::new("qr-hotspot-option").label(if self.include_hotspot {"Hotspot fallback: included"} else {"Include hotspot fallback (optional)"}).small()
                .on_click(cx.listener(|this,_,_,cx|{this.include_hotspot=!this.include_hotspot;this.update_code(cx);})))
                .when(self.include_hotspot,|v|v.child(div().flex().flex_col().gap_2()
                    .child(Input::new(self.ssid.as_ref().unwrap()))
                    .child(Button::new("qr-hotspot-security").label(format!("Security: {}",self.security)).small().on_click(cx.listener(|this,_,_,cx|{this.security=match this.security.as_str(){"wpa2"=>"wpa3","wpa3"=>"open",_=>"wpa2"}.into();cx.notify();})))
                    .when(self.security!="open",|v|v.child(Input::new(self.password.as_ref().unwrap())))
                    .child(Button::new("qr-update-code").label("Update QR code").small().on_click(cx.listener(|this,_,window,cx|{window.blur(cx);this.update_code(cx);})))))
                .child(div().text_xs().child("Use your current Wi-Fi by default. Optional hotspot credentials are shared only inside this QR/link."));
        }
        if self.manual_network {
            if let Some(wifi) = self.found.as_ref().and_then(|p| p.wifi.clone()) {
                body = body.child(
                    div()
                        .text_sm()
                        .child(format!("Network: {} · {}", wifi.ssid, wifi.security)),
                );
                if !wifi.password.is_empty() {
                    body = body.child(
                        Button::new("qr-copy-hotspot-password")
                            .label("Copy hotspot password")
                            .small()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    wifi.password.clone(),
                                ))
                            })),
                    );
                }
            }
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
                    v.child(
                        Button::new("qr-copy")
                            .label("Copy pairing link")
                            .small()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))
                            })),
                    )
                }),
        );
        if let Some(pairing) = self.found.clone() {
            body = body.child(
                Button::new("qr-join")
                    .label(if self.joining {
                        "Connecting..."
                    } else if self.manual_network {
                        "Retry Join music"
                    } else {
                        "Join music"
                    })
                    .primary()
                    .disabled(self.joining)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.blur(cx);
                        this.probe(pairing.clone(), !this.manual_network, false, cx);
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
