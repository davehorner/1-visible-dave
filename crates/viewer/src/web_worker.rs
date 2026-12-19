use brain_viewer_core::{Mesh, Model};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
let workerModule;
let warmWorker;
let jobEpoch = 0;
const activeJobs = new Set();
export function cancelReconstruction() {
    jobEpoch++;
    for (const cancel of [...activeJobs]) cancel();
    finishPreparation();
}
export function finishPreparation() { warmWorker?.terminate(); warmWorker = null; console.info('Visible Dave preparation worker released'); }
async function compiledWorkerModule() {
    if (!workerModule) {
        workerModule = (async () => {
            const controller = new AbortController();
            const timer = setTimeout(() => controller.abort(), 60000);
            try {
                const url = new URL('reconstruction-worker_bg.wasm', document.baseURI);
                const response = await fetch(url, {signal: controller.signal});
                if (!response.ok) throw new Error('Reconstruction module download failed: ' + response.status);
                const compiled = await WebAssembly.compile(await response.arrayBuffer());
                console.info('Visible Dave reconstruction module compiled once');
                return compiled;
            } finally { clearTimeout(timer); }
        })().catch(error => { workerModule = null; throw error; });
    }
    return workerModule;
}
export function reportViewCacheHit() {
    console.info('Visible Dave reused cached view; no reconstruction worker');
}
export async function runReconstruction(model, threshold, stl, cut, filename, slices, preparing, cutaway, forcePreview=false) {
    const epoch = jobEpoch;
    const module = await compiledWorkerModule();
    if (epoch !== jobEpoch) throw new Error('Calculation cancelled');
    return new Promise((resolve, reject) => {
        const url = new URL('reconstruct-job.js', document.baseURI);
        url.searchParams.set('protocol', '7');
        let worker;
        let timer;
        let finished = false;
        const finish = (error, result) => {
            if (finished) return;
            finished = true;
            activeJobs.delete(cancel);
            clearTimeout(timer);
            if (error || !preparing) worker?.terminate();
            if (error && warmWorker === worker) warmWorker = null;
            worker = null;
            console.info('Visible Dave reconstruction job', error ? 'failed' : preparing ? 'prepared' : 'complete');
            if (error) reject(new Error(error)); else resolve(result);
        };
        const cancel = () => finish('Calculation cancelled');
        activeJobs.add(cancel);
        try {
            worker = preparing && warmWorker ? warmWorker : new Worker(url, {type: 'module', name: 'Visible Dave reconstruction'});
            if (preparing) warmWorker = worker;
            worker.onerror = event => { event.preventDefault(); finish(event.message || 'Reconstruction worker failed'); };
            worker.onmessageerror = () => finish('Cannot read reconstruction worker response');
            worker.onmessage = ({data}) => {
                if (data.error) { finish(data.error); return; }
                try {
                    console.info('Visible Dave worker WASM working memory MiB=' + (data.workerBytes / 1048576).toFixed(1));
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
            worker.postMessage({module, model, threshold, stl, cut, slices, cutaway, preview: !stl && (forcePreview || phonePreview())});
        } catch (error) { finish(String(error)); }
    });
}
export function runScanPreview(model,threshold){return runReconstruction(model,threshold,false,0,"",false,false,"",true);}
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
    fn run(model: &str, threshold: f32, stl: bool, cut: f32, filename: &str, slices: bool, preparing: bool, cutaway: &str) -> js_sys::Promise;
    #[wasm_bindgen(js_name = finishPreparation)]
    pub fn finish_preparation();
    #[wasm_bindgen(js_name=runScanPreview)]
    fn scan_preview(model:&str,threshold:f32)->js_sys::Promise;
    #[wasm_bindgen(js_name=cancelReconstruction)]
    pub fn cancel_reconstruction();
    #[wasm_bindgen(js_name = reportViewCacheHit)]
    pub fn report_cache_hit();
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
    slices: bool,
    preparing: bool,
    cutaway: &str,
) -> anyhow::Result<JsValue> {
    let model = serde_json::to_string(&model)?;
    wasm_bindgen_futures::JsFuture::from(run(&model, threshold, stl, cut, filename, slices, preparing, cutaway))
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

pub async fn reconstruct(model: Model, threshold: f32, slices: bool) -> anyhow::Result<(Mesh, Option<brain_viewer_core::cutaway::SliceVolume>)> {
    reconstruct_prepared(model, threshold, slices, false).await
}

pub async fn reconstruct_prepared(model: Model, threshold: f32, slices: bool, preparing: bool) -> anyhow::Result<(Mesh, Option<brain_viewer_core::cutaway::SliceVolume>)> {
    let result = job(model, threshold, false, 0., "", slices, preparing, "").await?;
    let geometry = read::<f32>(&result, "geometry")?;
    anyhow::ensure!(geometry.len() == 6, "Invalid worker mesh geometry");
    let vertices = read(&result, "vertices")?;
    let indices = read(&result, "indices")?;
    let volume = if slices {
        let dims = read::<u32>(&result, "slice_dims")?;
        let rows = read::<f32>(&result, "slice_transform")?;
        anyhow::ensure!(dims.len()==3 && rows.len()==12, "Invalid slice metadata");
        let volume = brain_viewer_core::cutaway::SliceVolume {
            dims:dims.try_into().map_err(|_|anyhow::anyhow!("Invalid slice dimensions"))?,
            voxels:read(&result,"slice_voxels")?,
            world_to_texture:std::array::from_fn(|i| rows[i*4..i*4+4].try_into().unwrap()),
        };
        volume.validate()?;
        Some(volume)
    } else {None};
    Ok((Mesh {
        vertices,
        indices,
        dimensions_mm: geometry[..3].try_into()?,
        center_mm: geometry[3..].try_into()?,
    }, volume))
}

/// Scan geometry is always a display preview, built away from the UI/DICOM loop.
pub async fn reconstruct_scan_preview(threshold:f32)->anyhow::Result<Mesh> {
    let model=serde_json::to_string(&Model::All)?;
    let result=wasm_bindgen_futures::JsFuture::from(scan_preview(&model,threshold)).await.map_err(|e|anyhow::anyhow!("Scan reconstruction: {e:?}"))?;
    let geometry=read::<f32>(&result,"geometry")?;
    anyhow::ensure!(geometry.len()==6,"Invalid scan geometry");
    Ok(Mesh{vertices:read(&result,"vertices")?,indices:read(&result,"indices")?,dimensions_mm:geometry[..3].try_into()?,center_mm:geometry[3..].try_into()?})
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
    quarter: Option<brain_viewer_core::cutaway::Cutaway>,
) -> anyhow::Result<String> {
    let quarter = quarter.map(|q| serde_json::to_string(&q)).transpose()?.unwrap_or_default();
    Ok(job(model, threshold, true, cut, filename, false, false, &quarter)
        .await?
        .as_string()
        .unwrap_or_default())
}

pub async fn dicom_preview() -> anyhow::Result<(brain_viewer_core::cutaway::SliceVolume, [[f32;3];2])> {
    let result=job(Model::All,28.,false,-1.,"",false,true,"").await?;
    let dims=read::<u32>(&result,"slice_dims")?;
    let rows=read::<f32>(&result,"slice_transform")?;
    let bounds=read::<f32>(&result,"bounds")?;
    anyhow::ensure!(dims.len()==3 && rows.len()==12 && bounds.len()==6,"Invalid early DICOM metadata");
    let volume=brain_viewer_core::cutaway::SliceVolume {dims:dims.try_into().unwrap(),voxels:read(&result,"slice_voxels")?,world_to_texture:std::array::from_fn(|i|rows[i*4..i*4+4].try_into().unwrap())};
    volume.validate()?;
    Ok((volume,[bounds[..3].try_into().unwrap(),bounds[3..].try_into().unwrap()]))
}
