fn main() {}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn run_job(
    model: &str,
    threshold: f32,
    stl: bool,
    cut: f32,
    preview: bool,
    slices: bool,
    cutaway: &str,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    use brain_viewer_core::Model;
    use wasm_bindgen::prelude::*;
    let model: Model =
        serde_json::from_str(model).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let mut mesh = (if let Model::AtlasRegion(id)=model {
        if stl {brain_viewer_core::atlas::Atlas::embedded().and_then(|a|a.export_tour_mesh(id))} else {model.reconstruct(threshold)}
    } else if preview && !stl {
        brain_viewer_core::reconstruction::reconstruct_preview(model, threshold)
    } else {
        model.reconstruct(threshold)
    })
    .map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    if stl && model == Model::All {
        // Assignment drops the complete preview mesh before allocating STL bytes.
        mesh = (if cutaway.is_empty() {
            brain_viewer_core::reconstruction::reconstruct_scene(&mesh, threshold, cut)
        } else {
            let quarter = serde_json::from_str(cutaway).map_err(|e| JsValue::from_str(&e.to_string()))?;
            brain_viewer_core::reconstruction::reconstruct_quarter(&mesh, threshold, quarter)
        }).map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    }
    if stl {
        return Ok(js_sys::Uint8Array::from((if matches!(model,Model::AtlasRegion(_)) {mesh.stl_bytes_registered()} else {mesh.stl_bytes()}).as_slice())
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
    if slices {
        let volume=brain_viewer_core::reconstruction::slice_volume(&mesh,threshold,preview)
            .map_err(|e|JsValue::from_str(&format!("{e:#}")))?;
        for (key,bytes) in [
            ("slice_voxels",volume.voxels.as_slice()),
            ("slice_dims",bytemuck::cast_slice(volume.dims.as_slice())),
            ("slice_transform",bytemuck::cast_slice(volume.world_to_texture.as_slice())),
        ] {
            js_sys::Reflect::set(&result,&key.into(),&js_sys::Uint8Array::from(bytes).buffer())?;
        }
    }
    Ok(result.into())
}

#[cfg(target_family="wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn dicom_preview() -> Result<wasm_bindgen::JsValue,wasm_bindgen::JsValue> {
    use wasm_bindgen::prelude::*;
    let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview().map_err(|e|JsValue::from_str(&format!("{e:#}")))?;
    let result=js_sys::Object::new();
    for (key,bytes) in [("slice_voxels",volume.voxels.as_slice()),("slice_dims",bytemuck::cast_slice(volume.dims.as_slice())),("slice_transform",bytemuck::cast_slice(volume.world_to_texture.as_slice())),("bounds",bytemuck::cast_slice(bounds.as_slice()))] {
        js_sys::Reflect::set(&result,&key.into(),&js_sys::Uint8Array::from(bytes).buffer())?;
    }
    Ok(result.into())
}
