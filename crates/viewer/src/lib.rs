pub mod animation;
mod music;
#[cfg(not(target_family = "wasm"))]
mod native_mesh;
mod export;
mod touch;
mod ui;
#[cfg(target_family = "wasm")]
mod web_recovery;
#[cfg(target_family = "wasm")]
mod web_worker;
use gpui::{App, AppContext, Bounds, WindowBounds, WindowOptions, px, size};

pub fn open_window(cx: &mut App) {
    let _ = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(
        include_bytes!("../../../assets/Inter-Regular.ttf").as_slice(),
    )]);
    let bounds = Bounds::centered(None, size(px(1120.), px(820.)), cx);
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Visible Dave - DICOM brain viewer");
                cx.new(ui::Viewer::new)
            },
        )
        .expect("Cannot open viewer window");
    touch::install(handle, cx);
    cx.activate(true);
}

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub fn run() {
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
