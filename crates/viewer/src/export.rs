#[cfg(target_family = "wasm")]
pub fn download(bytes: &[u8], filename: &str) -> anyhow::Result<()> {
    use wasm_bindgen::{JsCast, closure::Closure};
    let convert = |e: wasm_bindgen::JsValue| anyhow::anyhow!("Browser download failed: {e:?}");
    let array = js_sys::Uint8Array::from(bytes);
    let blob =
        web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&array)).map_err(convert)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(convert)?;
    let window =
        web_sys::window().ok_or_else(|| anyhow::anyhow!("Browser window is unavailable"))?;
    let document = window
        .document()
        .ok_or_else(|| anyhow::anyhow!("Browser document is unavailable"))?;
    let anchor = document
        .create_element("a")
        .map_err(convert)?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|e| convert(e.into()))?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    document
        .body()
        .ok_or_else(|| anyhow::anyhow!("Browser document body is unavailable"))?
        .append_child(&anchor)
        .map_err(convert)?;
    anchor.click();
    anchor.remove();
    let cleanup = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    window
        .set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 30000)
        .map_err(convert)?;
    Ok(())
}

#[cfg(target_os = "android")]
pub fn open_android(path: &str, share: bool) -> Result<(), String> {
    use jni::objects::JValue;
    gpui_mobile::android::jni::with_env(|env| {
        let class =
            gpui_mobile::android::jni::find_app_class(env, "org.visibledave.brain.ExportProvider")?;
        let activity = gpui_mobile::android::jni::activity(env)?;
        let path = env.new_string(path).map_err(|e| e.to_string())?;
        let opened = env
            .call_static_method(
                &class,
                jni::jni_str!("openExport"),
                jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Z)Z"),
                &[
                    JValue::Object(&activity),
                    JValue::Object(&path),
                    JValue::Bool(share),
                ],
            )
            .and_then(|v| v.z())
            .map_err(|e| {
                env.exception_clear();
                e.to_string()
            })?;
        if opened {
            Ok(())
        } else {
            Err("No compatible viewer installed; try Share export".into())
        }
    })
}

#[cfg(target_os = "android")]
pub fn latest_android_export() -> Option<String> {
    let root = crate::EXPORT_DIR.get()?;
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file() && (matches!(p.extension().and_then(|v| v.to_str()), Some("webp" | "stl")) || p.to_string_lossy().ends_with(".nii.gz"))
        })
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .map(|p| p.to_string_lossy().into_owned())
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export function copyViewerExport(webp, png, animation) {
    if (!globalThis.isSecureContext || !navigator.clipboard || !globalThis.ClipboardItem)
        return Promise.reject(new Error('Clipboard requires HTTPS and a supporting browser. Use Download instead.'));
    const types = {};
    let result = 'Copied PNG still (not animation).';
    if (animation) {
        const supported = type => typeof ClipboardItem.supports === 'function' && ClipboardItem.supports(type);
        const type = supported('image/webp') ? 'image/webp' : supported('web image/webp') ? 'web image/webp' : null;
        if (!type) return Promise.reject(new Error('This browser cannot copy animated WebP. Use Download, or Copy still PNG.'));
        types[type] = new Blob([webp], {type:'image/webp'});
        result = type === 'image/webp'
            ? 'Copied animated WebP. The receiving app must support animated WebP paste.'
            : 'Copied custom WebP plus a PNG still. Most apps will paste the still; Download preserves animation.';
    }
    types['image/png'] = new Blob([png], {type:'image/png'});
    // Invoke write synchronously in the button gesture, before any asynchronous work.
    return navigator.clipboard.write([new ClipboardItem(types)]).then(() => result);
}
"#)]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=copyViewerExport)]
    pub fn copy_viewer_export(
        webp: &js_sys::Uint8Array,
        png: &js_sys::Uint8Array,
        animation: bool,
    ) -> js_sys::Promise;
}

#[cfg(target_os="android")]
pub fn save_android(path:&str)->Result<(),String> {
    use jni::objects::JValue;
    gpui_mobile::android::jni::with_env(|env| {
        let class=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        let activity=gpui_mobile::android::jni::activity(env)?;
        let path=env.new_string(path).map_err(|e|e.to_string())?;
        env.call_static_method(&class,jni::jni_str!("savePrintExport"),jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),&[JValue::Object(&activity),JValue::Object(&path)]).map_err(|e|{env.exception_clear();e.to_string()})?;
        Ok(())
    })
}
