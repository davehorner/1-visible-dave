#[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
mod scripting;
pub mod animation;
mod music;
#[cfg(target_os="android")]
mod ble_clock;
#[cfg(all(feature="ble",not(any(target_family="wasm",target_os="android"))))]
mod ble_native;
#[cfg(not(target_family = "wasm"))]
mod native_mesh;
mod export;
mod touch;
mod drag;
mod ui;
#[cfg(any(target_family = "wasm", test))]
mod ui_assets;
#[cfg(test)]
mod ui_assets_tests;
mod qr_pairing;
mod qr_ui;
mod render_mode;
#[cfg(feature = "scan")]
pub mod scan;
mod reference_video;
#[cfg(target_family = "wasm")]
mod web_recovery;
#[cfg(target_family = "wasm")]
mod web_worker;
#[cfg(target_family = "wasm")]
mod web_cinema;
use gpui::{App, AppContext, TaskExt, WindowOptions};
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
use gpui::{Bounds, WindowBounds, px, size};

pub fn open_window(cx: &mut App) {
    #[cfg(all(windows, any(debug_assertions, feature="pd-timing")))]
    if std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR").is_some() {
        record_lifecycle("opening viewer");
        cx.on_window_closed(|_, _| record_lifecycle("window closed")).detach();
        cx.on_app_quit(|_| {
            record_lifecycle("application quit");
            async {}
        }).detach();
    }
    // Inputs are also constructed outside paint, where GPUI uses its default
    // system-font stack. Bundle a matching fallback for the web backend.
    let _ = cx.text_system().add_fonts(vec![
        std::borrow::Cow::Borrowed(include_bytes!("../../../assets/Inter-Regular.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../../../assets/NotoSans-Regular.ttf").as_slice()),
        std::borrow::Cow::Borrowed(include_bytes!("../../../assets/FiraMono-Medium.ttf").as_slice()),
    ]);
    #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
    gpui_shell::init(cx);
    gpui_kit::init(cx);
    use gpui_kit::component::{Theme, ThemeMode};
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = "Inter".into();
        theme.mono_font_family = "Fira Mono".into();
        theme.font_size = gpui::px(14.);
        theme.radius = gpui::px(8.);
        theme.colors.background = gpui::rgb(0x0c1422).into();
        theme.colors.foreground = gpui::rgb(0xe5edf7).into();
        theme.colors.secondary_foreground = gpui::rgb(0xe5edf7).into();
        theme.colors.accent_foreground = gpui::rgb(0xe5edf7).into();
        theme.colors.primary = gpui::rgb(0x66dbc4).into();
        theme.colors.primary_hover = gpui::rgb(0x85e6d3).into();
        theme.colors.primary_active = gpui::rgb(0x3ac3ab).into();
        theme.colors.primary_foreground = gpui::rgb(0x092d28).into();
        theme.colors.button_primary = gpui::rgb(0x19483f).into();
        theme.colors.button_primary_hover = gpui::rgb(0x1e594d).into();
        theme.colors.button_primary_active = gpui::rgb(0x246b5c).into();
        theme.colors.button_primary_foreground = gpui::rgb(0xb6f6e5).into();
        theme.colors.input = gpui::rgb(0x26364c).into();
        theme.colors.border = gpui::rgb(0x26364c).into();
    });
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    let bounds = cx.primary_display().map(|display| {
        let work = display.visible_bounds();
        // Reserve frame/title-bar space as well as a small margin around the window.
        let width = f32::from(work.size.width).min(1152.) - 32.;
        let height = f32::from(work.size.height).min(884.) - 64.;
        let extent = size(px(width.max(1.)), px(height.max(1.)));
        Bounds::new(gpui::point(work.origin.x + (work.size.width-extent.width)/2., work.origin.y + (work.size.height-extent.height)/2.), extent)
    }).unwrap_or_else(|| Bounds::centered(None, size(px(960.), px(640.)), cx));
    let opening = gpui_kit::open_window(
            WindowOptions {
                #[cfg(not(any(target_family = "wasm", target_os = "android")))]
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                #[cfg(any(target_family = "wasm", target_os = "android"))]
                window_bounds: None,
                ..Default::default()
            },
            cx,
            |window, cx| {
                window.set_window_title("Visible Dave - DICOM brain viewer");
                // Capture the entry URL before Viewer::new normalizes view flags.
                #[cfg(target_family = "wasm")]
                let auto_demo = web_sys::window()
                    .and_then(|w| w.location().search().ok())
                    .is_some_and(|query| query.is_empty() || query.trim_start_matches('?')
                        .split('&').any(|flag| flag.split('=').next() == Some("demo")));
                #[cfg(feature = "scan")]
                let printer = printer_start_requested();
                let viewer = cx.new(ui::Viewer::new);
                #[cfg(feature = "scan")]
                if printer {
                    viewer.update(cx, |view, cx| view.open_charm_printer(window, cx));
                    return viewer;
                }
                #[cfg(target_family = "wasm")]
                if auto_demo {
                    viewer.update(cx, |view, cx| view.start_demo(window, cx));
                }
                #[cfg(target_os = "android")]
                {
                    #[cfg(feature = "scan")]
                    let auto_demo = !scan_start_requested();
                    #[cfg(not(feature = "scan"))]
                    let auto_demo = true;
                    if auto_demo {
                        viewer.update(cx, |view, cx| view.start_demo(window, cx));
                    }
                }
                #[cfg(all(feature = "scripting", not(any(target_family = "wasm", target_os = "android"))))]
                {
                    let args: Vec<_> = std::env::args().collect();
                    if let Some(path) = args.iter().position(|arg| arg == "--script").and_then(|i| args.get(i + 1)) {
                        viewer.update(cx, |view, cx| view.start_script(std::path::Path::new(path), window, cx));
                    } else if desktop_starts_demo(&args) {
                        viewer.update(cx, |view, cx| view.start_demo(window, cx));
                    }
                }
                viewer
            },
        );
    cx.spawn(async move |cx| {
        let (handle, viewer) = opening.await?;
        cx.update(|cx| {
            touch::install(handle, viewer, cx);
            cx.activate(true);
        });
        Ok::<_, anyhow::Error>(())
    })
    .detach_and_log_err(cx);
}

#[cfg(all(feature="scripting",not(any(target_family="wasm",target_os="android"))))]
fn desktop_starts_demo(args:&[String])->bool {
    if crate::printer_requested(args) || crate::scan_requested(args) || args.iter().any(|arg|matches!(arg.as_str(),"--tour"|"--editor"|"--script"|"--music"|"--pd")) {return false;}
    args.iter().any(|arg|arg=="--demo") || !args.iter().any(|arg|matches!(arg.as_str(),
        "--all"|"--scene"|"--brain"|"--skin"|"--skull"|"--mask"|"--experimental-skull"|"--cutaway-view"|"--dicom-view"|"--exploded-view"))
}

/// Desktop and web share the standalone printer query selector.
pub fn printer_requested(args: &[String]) -> bool {
    args.iter().skip(1).any(|arg| arg == "--printer" ||
        arg.split('#').next().unwrap_or("").split_once('?').is_some_and(|(_, query)|
            query.split('&').any(|part| part.split('=').next() == Some("printer"))))
}

#[cfg(feature = "scan")]
fn printer_start_requested() -> bool {
    #[cfg(target_family = "wasm")]
    { printer_requested(&[String::new(), web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()]) }
    #[cfg(not(target_family = "wasm"))]
    { printer_requested(&std::env::args().collect::<Vec<_>>()) }
}

#[test]
fn printer_query_flags() {
    for (arg, expected) in [("?printer", true), ("--printer", true),
        ("https://example.test/?x=2&printer=1#view", true),
        ("?printers", false), ("?view=printer", false), ("#?printer", false)] {
        assert_eq!(printer_requested(&["app".into(), arg.into()]), expected);
    }
}

pub fn scan_requested(args: &[String]) -> bool {
    args.iter().skip(1).any(|arg| arg == "--scan" || arg.split_once('?').is_some_and(|(_, query)|
        query.split('#').next().unwrap_or("").split('&').any(|part| part.split('=').next() == Some("scan"))))
}

#[cfg(all(test,feature="scripting",not(any(target_family="wasm",target_os="android"))))]
mod startup_tests {
    #[test]
    fn desktop_defaults_to_demo_but_preserves_explicit_views_and_scripts() {
        let args=|values:&[&str]|values.iter().map(|v|v.to_string()).collect::<Vec<_>>();
        assert!(super::desktop_starts_demo(&args(&["visible-dave"])));
        for mode in ["--scan","?scan","--pd","--music","--tour","--editor","--script","--all","--cutaway-view","--dicom-view","--exploded-view","--skin","--skull","--mask"] {
            assert!(!super::desktop_starts_demo(&args(&["visible-dave",mode])));
        }
        assert!(super::desktop_starts_demo(&args(&["visible-dave","--demo"])));
    }
}

#[cfg(test)]
mod scan_selector_tests {
    #[test]
    fn scan_selector_matches_query_keys_and_preserves_other_views() {
        let args=|value:&str|vec!["visible-dave".to_owned(),value.to_owned()];
        for value in ["--scan","?scan","?scan=1&other=2","https://example.test/?scan#pairing"] {
            assert!(super::scan_requested(&args(value)),"{value}");
        }
        for value in ["--skin","?scaner","?view=scan","?tour#scan","?scanning"] {
            assert!(!super::scan_requested(&args(value)),"{value}");
        }
    }
}

#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub fn run() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,e_midi=info,zeroconf=info")).try_init();
    gpui_platform::application().with_assets(gpui_kit::assets::Assets::new("")).run(open_window);
    #[cfg(all(windows, any(debug_assertions, feature="pd-timing")))]
    record_lifecycle("event loop returned");
}

#[cfg(all(windows, any(debug_assertions, feature="pd-timing")))]
fn record_lifecycle(event: &str) {
    use std::io::Write;
    if let Some(dir) = std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR") {
        let path = std::path::PathBuf::from(dir).join("lifecycle.log");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{:?} pid={} {event}", std::time::SystemTime::now(), std::process::id());
        }
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    web_recovery::install();
    wasm_bindgen_futures::spawn_local(async {
        if web_recovery::ready().await {
            gpui_platform::web_init();
            let application=gpui_platform::single_threaded_web().with_assets(ui_assets::UiAssets);
            #[cfg(feature="pd-editor")]
            gpui_pd::retain_application(application.run_embedded(open_window));
            #[cfg(not(feature="pd-editor"))]
            application.run(open_window);
        }
    });
}

#[cfg(all(feature="pd-editor",target_family="wasm"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn pd_editor_command(command:&str,argument:&str)->Result<String,wasm_bindgen::JsValue>{gpui_pd::editor_command(command,argument)}
#[cfg(all(feature="pd-editor",target_family="wasm"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn pd_editor_canvas_focused()->bool{gpui_pd::editor_canvas_focused()}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    #[cfg(feature="pd")]
    if let Some(path)=app.internal_data_path(){let _=e_midi::pd::set_storage_directory(path);}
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
        gpui::Application::with_platform(shared.into_rc()).with_assets(gpui_kit::assets::Assets::new("")).run(open_window);
    }
}

#[cfg(target_os = "android")]
pub(crate) static EXPORT_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[cfg(feature="scan")]
pub fn scan_start_requested()->bool {
    #[cfg(target_family="wasm")]
    { return scan_requested(&[String::new(),web_sys::window().and_then(|w|w.location().search().ok()).unwrap_or_default()]); }
    #[cfg(target_os="android")]
    { return gpui_mobile::android::jni::with_env(|env| {
        let class=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        let activity=gpui_mobile::android::jni::activity(env)?;
        env.call_static_method(&class,jni::jni_str!("scanRequested"),jni::jni_sig!("(Landroid/app/Activity;)Z"),&[jni::objects::JValue::Object(&activity)]).and_then(|v|v.z()).map_err(|e|e.to_string())
    }).unwrap_or(false); }
    #[cfg(not(any(target_family="wasm",target_os="android")))]
    { scan_requested(&std::env::args().collect::<Vec<_>>()) }
}
