#[cfg(target_family = "wasm")]
pub fn download(bytes: &[u8]) -> anyhow::Result<()> {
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
    anchor.set_download("brain-local-life-size-mm.stl");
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
