pub mod animation;
mod music;
#[cfg(all(feature = "experimental-iox-tunnel", not(target_family = "wasm")))]
mod experimental_tunnel;
#[cfg(not(target_family = "wasm"))]
mod native_mesh;
mod export;
mod touch;
mod ui;
#[cfg(target_family = "wasm")]
mod web_recovery;
#[cfg(target_family = "wasm")]
mod web_worker;
use gpui::{App, AppContext, TaskExt, WindowOptions};
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
use gpui::{Bounds, WindowBounds, px, size};

pub fn open_window(cx: &mut App) {
    let _ = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(
        include_bytes!("../../../assets/Inter-Regular.ttf").as_slice(),
    )]);
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    let bounds = cx.primary_display().map(|display| {
        let work = display.visible_bounds();
        // Reserve frame/title-bar space as well as a small margin around the window.
        let width = f32::from(work.size.width).min(1152.) - 32.;
        let height = f32::from(work.size.height).min(884.) - 64.;
        let extent = size(px(width.max(1.)), px(height.max(1.)));
        Bounds::new(gpui::point(work.origin.x + (work.size.width-extent.width)/2., work.origin.y + (work.size.height-extent.height)/2.), extent)
    }).unwrap_or_else(|| Bounds::centered(None, size(px(960.), px(640.)), cx));
    let opening = cx
        .open_window(
            WindowOptions {
                #[cfg(not(any(target_family = "wasm", target_os = "android")))]
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                #[cfg(any(target_family = "wasm", target_os = "android"))]
                window_bounds: None,
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Visible Dave - DICOM brain viewer");
                cx.new(ui::Viewer::new)
            },
        );
    cx.spawn(async move |cx| {
        let handle = opening.await?;
        cx.update(|cx| {
            touch::install(handle, cx);
            cx.activate(true);
        });
        Ok::<_, anyhow::Error>(())
    })
    .detach_and_log_err(cx);
}

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub fn run() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,e_midi=info,zeroconf=info")).try_init();
    gpui_platform::application().run(open_window);
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    web_recovery::install();
    wasm_bindgen_futures::spawn_local(async {
        if web_recovery::ready().await {
            gpui_platform::web_init();
            gpui_platform::single_threaded_web().run(open_window);
        }
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    if let Some(path) = app
        .external_data_path()
        .or_else(|| app.internal_data_path())
    {
        let _ = EXPORT_DIR.set(path);
    }
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("BrainViewer"),
    );
    gpui_mobile::android::jni::install_panic_hook();
    let _platform = gpui_mobile::android::jni::init_platform(&app);
    if let Some(shared) = gpui_mobile::android::jni::shared_platform() {
        gpui::Application::with_platform(shared.into_rc()).run(open_window);
    }
}

#[cfg(target_os = "android")]
pub(crate) static EXPORT_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
