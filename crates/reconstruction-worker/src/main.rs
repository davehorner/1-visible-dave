fn main() {}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn run_job(
    model: &str,
    threshold: f32,
    stl: bool,
    cut: f32,
    preview: bool,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    use brain_viewer_core::Model;
    use wasm_bindgen::prelude::*;
    let model: Model =
        serde_json::from_str(model).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mut mesh = (if preview && !stl {
        brain_viewer_core::reconstruction::reconstruct_preview(model, threshold)
    } else {
        model.reconstruct(threshold)
    })
    .map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    if stl && model == Model::All {
        // Assignment drops the complete preview mesh before allocating STL bytes.
        mesh = brain_viewer_core::reconstruction::reconstruct_scene(&mesh, threshold, cut)
            .map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    }
    if stl {
        return Ok(js_sys::Uint8Array::from(mesh.stl_bytes().as_slice())
            .buffer()
            .into());
    }
    let result = js_sys::Object::new();
    let geometry = [mesh.dimensions_mm, mesh.center_mm];
    for (key, bytes) in [
        ("vertices", bytemuck::cast_slice(mesh.vertices.as_slice())),
        ("indices", bytemuck::cast_slice(mesh.indices.as_slice())),
        ("geometry", bytemuck::cast_slice(geometry.as_slice())),
    ] {
        js_sys::Reflect::set(
            &result,
            &key.into(),
            &js_sys::Uint8Array::from(bytes).buffer(),
        )?;
    }
    Ok(result.into())
}
