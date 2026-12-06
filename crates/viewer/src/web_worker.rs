use brain_viewer_core::{Mesh, Model};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
export function runReconstruction(model, threshold, stl, cut, filename) {
    return new Promise((resolve, reject) => {
        const url = new URL('reconstruct-job.js', document.baseURI);
        url.search = location.search;
        url.searchParams.set('protocol', '2');
        let worker;
        let timer;
        let finished = false;
        const finish = (error, result) => {
            if (finished) return;
            finished = true;
            clearTimeout(timer);
            worker?.terminate();
            worker = null;
            console.info('Visible Dave reconstruction worker terminated', error ? 'failed' : 'complete');
            if (error) reject(new Error(error)); else resolve(result);
        };
        try {
            worker = new Worker(url, {type: 'module', name: 'Visible Dave reconstruction'});
            worker.onerror = event => { event.preventDefault(); finish(event.message || 'Reconstruction worker failed'); };
            worker.onmessageerror = () => finish('Cannot read reconstruction worker response');
            worker.onmessage = ({data}) => {
                if (data.error) { finish(data.error); return; }
                try {
                    console.info('Visible Dave worker WASM memory released MiB=' + (data.workerBytes / 1048576).toFixed(1));
                    if (stl) {
                        const blob = new Blob([data.result], {type: 'model/stl'});
                        const download = URL.createObjectURL(blob);
                        const anchor = document.createElement('a');
                        anchor.href = download; anchor.download = filename;
                        document.body.append(anchor); anchor.click(); anchor.remove();
                        setTimeout(() => URL.revokeObjectURL(download), 30000);
                        finish(null, 'Downloading ' + filename + ' (millimeters, life size)');
                    } else finish(null, data.result);
                } catch (error) { finish(String(error)); }
            };
            timer = setTimeout(() => finish('Reconstruction timed out; retry the model'), 300000);
            worker.postMessage({model, threshold, stl, cut, preview: !stl && phonePreview()});
        } catch (error) { finish(String(error)); }
    });
}
export function reportViewerMemory(bytes) {
    console.info('Visible Dave viewer WASM memory MiB=' + (bytes / 1048576).toFixed(1));
}
export function phonePreview() {
    const detail = new URLSearchParams(location.search).get('detail');
    return detail === 'phone' || (detail !== 'full' && matchMedia('(pointer:coarse)').matches);
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = runReconstruction)]
    fn run(model: &str, threshold: f32, stl: bool, cut: f32, filename: &str) -> js_sys::Promise;
    #[wasm_bindgen(js_name = reportViewerMemory)]
    fn report(bytes: f64);
    #[wasm_bindgen(js_name = phonePreview)]
    pub fn phone_preview() -> bool;
}

pub fn report_memory() {
    let memory: js_sys::WebAssembly::Memory = wasm_bindgen::memory().unchecked_into();
    if let Ok(bytes) = js_sys::Reflect::get(&memory.buffer(), &"byteLength".into()) {
        report(bytes.as_f64().unwrap_or(0.));
    }
}

async fn job(
    model: Model,
    threshold: f32,
    stl: bool,
    cut: f32,
    filename: &str,
) -> anyhow::Result<JsValue> {
    let model = serde_json::to_string(&model)?;
    wasm_bindgen_futures::JsFuture::from(run(&model, threshold, stl, cut, filename))
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "Reconstruction failed: {}",
                js_sys::Reflect::get(&e, &"message".into())
                    .ok()
                    .and_then(|v| v.as_string())
                    .unwrap_or_else(|| format!("{e:?}"))
            )
        })
}

pub async fn reconstruct(model: Model, threshold: f32) -> anyhow::Result<Mesh> {
    let result = job(model, threshold, false, 0., "").await?;
    let geometry = read::<f32>(&result, "geometry")?;
    anyhow::ensure!(geometry.len() == 6, "Invalid worker mesh geometry");
    let vertices = read(&result, "vertices")?;
    let indices = read(&result, "indices")?;
    Ok(Mesh {
        vertices,
        indices,
        dimensions_mm: geometry[..3].try_into()?,
        center_mm: geometry[3..].try_into()?,
    })
}

fn read<T: bytemuck::Pod + bytemuck::Zeroable>(
    result: &JsValue,
    key: &str,
) -> anyhow::Result<Vec<T>> {
    let buffer = js_sys::Reflect::get(result, &JsValue::from_str(key))
        .map_err(|_| anyhow::anyhow!("Missing worker mesh field: {key}"))?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let len = bytes.length() as usize;
    anyhow::ensure!(
        len > 0 && len <= 256 * 1024 * 1024 && len % std::mem::size_of::<T>() == 0,
        "Invalid worker mesh field: {key}"
    );
    let mut output = vec![T::zeroed(); len / std::mem::size_of::<T>()];
    bytes.copy_to(bytemuck::cast_slice_mut(&mut output));
    Ok(output)
}

pub async fn export_stl(
    model: Model,
    threshold: f32,
    cut: f32,
    filename: &str,
) -> anyhow::Result<String> {
    Ok(job(model, threshold, true, cut, filename)
        .await?
        .as_string()
        .unwrap_or_default())
}
