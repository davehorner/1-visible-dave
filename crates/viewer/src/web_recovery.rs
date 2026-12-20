//! GPUI's pinned web backend cannot recreate its own display device. Recover the
//! complete WASM app, including that device, using a DOM notice independent of GPUI.
use brain_viewer_core::{Camera, Model};
use wasm_bindgen::prelude::*;

pub type Snapshot = (Model, [Camera; 3], [bool; 3], usize, bool, f32, usize);

#[wasm_bindgen(inline_js = r#"
const stateKey = 'visible-dave-gpu-state-v1';
const resumeKey = 'visible-dave-gpu-resume-v1';
const retryKey = 'visible-dave-gpu-retries-v1';
let recovering = false;
let testing = false;
let startupTimer;
export function viewerStarted() {
    clearTimeout(startupTimer);
    document.getElementById('visible-dave-loading')?.remove();
}
function graphicsNotice(message) {
    let notice = document.getElementById('visible-dave-graphics-startup');
    if (!notice) {
        notice = document.createElement('div');
        notice.id = 'visible-dave-graphics-startup';
        notice.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:#101827;color:#e5edf7;display:flex;align-items:center;justify-content:center;font:14px system-ui;padding:20px';
        const box = document.createElement('div');
        box.style.cssText = 'max-width:420px;line-height:1.5';
        const text = document.createElement('p');
        const retry = document.createElement('button');
        retry.textContent = 'Retry graphics';
        retry.style.cssText = 'font:inherit;padding:8px 12px;cursor:pointer';
        retry.onclick = () => location.reload();
        box.append(text, retry); notice.append(box); document.body.append(notice);
        notice.message = text;
    }
    notice.message.textContent = message;
    return notice;
}
async function bounded(promise, milliseconds) {
    let timer;
    try {
        return await Promise.race([promise, new Promise((_, reject) => {
            timer = setTimeout(() => reject(new Error('Graphics readiness timed out')), milliseconds);
        })]);
    } finally { clearTimeout(timer); }
}
export async function waitForGpuReady() {
    if (globalThis.isSecureContext === false || !navigator.gpu) {
        graphicsNotice(globalThis.isSecureContext === false
            ? 'This page needs HTTPS or localhost for WebGPU and PD audio. Open the secure viewer link.'
            : 'WebGPU is unavailable. Check browser support and graphics acceleration.');
        return false;
    }
    let stage = 'WebGPU adapter';
    const delays = [0, 1000, 2000, 4000, 8000];
    for (let attempt = 0; attempt < delays.length; attempt++) {
        if (delays[attempt]) await new Promise(resolve => setTimeout(resolve, delays[attempt]));
        let device;
        let buffer;
        try {
            stage = 'WebGPU adapter';
            globalThis.visibleDaveCheck?.('graphics', 'Checking ' + stage);
            const adapter = await bounded(navigator.gpu.requestAdapter(), 3000);
            if (!adapter) throw new Error('Browser has not restored GPU adapter access');
            // A returned adapter alone does not establish that Android's GPU
            // process can accept work. Exercise a small disposable device first.
            stage = 'WebGPU device';
            const request = adapter.requestDevice();
            let abandoned = false;
            request.then(lateDevice => { if (abandoned) lateDevice.destroy(); }).catch(() => {});
            try { device = await bounded(request, 3000); }
            catch (error) { abandoned = true; throw error; }
            stage = 'WebGPU queue';
            buffer = device.createBuffer({size: 4, usage: GPUBufferUsage.COPY_DST});
            device.queue.writeBuffer(buffer, 0, new Uint32Array([1]));
            await bounded(device.queue.onSubmittedWorkDone(), 3000);
            document.getElementById('visible-dave-graphics-startup')?.remove();
            globalThis.visibleDaveCheck?.('graphics', 'WebGPU ready');
            console.info('Visible Dave graphics readiness passed', attempt + 1);
            startupTimer = setTimeout(() => recover({reason: 'startup-timeout', message: 'Graphics startup did not produce a viewer frame'}), 30000);
            return true;
        } catch (error) {
            console.warn('Visible Dave waiting for browser graphics', attempt + 1, String(error));
            globalThis.visibleDaveCheck?.('graphics', stage + ' failed');
            graphicsNotice(stage + ' failed. Retrying graphics initialization…');
        } finally { buffer?.destroy(); device?.destroy(); }
    }
    graphicsNotice(stage + ' failed after several attempts. Retry or check graphics acceleration.');
    return false;
}
export function setViewerView(mode) {
    const url = new URL(location.href);
    for (const flag of [...url.searchParams.keys()]) if (['scan','pd','music','tour','editor','scene','demo','exploded','skin','skull','brain','mask','cutaway','dicom'].includes(flag.toLowerCase())) url.searchParams.delete(flag);
    if (mode) url.searchParams.set(mode, '');
    history.replaceState(history.state, '', mode === 'scan' ? url.href.replace(/([?&])scan=(?=&|#|$)/, '$1scan') : url);
}
export function editorViewportHeight() {
    return Math.min(innerHeight, visualViewport?.height ?? innerHeight);
}
export function saveGpuState(state) {
    try { sessionStorage.setItem(stateKey, state); } catch (_) {}
}
export function loadGpuState() {
    try {
        if (sessionStorage.getItem(resumeKey) !== '1') return '';
        sessionStorage.removeItem(resumeKey);
        return sessionStorage.getItem(stateKey) || '';
    } catch (_) { return ''; }
}
function recover(info) {
    if (recovering) return;
    clearTimeout(startupTimer);
    recovering = true;
    console.warn('Visible Dave GPU recovery:', info.reason, info.message);
    let retries = [];
    let storageWorks = true;
    try {
        retries = JSON.parse(sessionStorage.getItem(retryKey) || '[]')
            .filter(t => Date.now() - t < 120000);
        retries.push(Date.now());
        sessionStorage.setItem(retryKey, JSON.stringify(retries));
    } catch (_) { storageWorks = false; }
    const automatic = storageWorks && retries.length <= 2;
    const notice = document.createElement('div');
    notice.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:#101827;color:#e5edf7;display:flex;align-items:center;justify-content:center;font:14px system-ui;padding:20px';
    const box = document.createElement('div');
    box.style.cssText = 'max-width:420px;line-height:1.5';
    const text = document.createElement('p');
    text.textContent = automatic
        ? 'The graphics connection was lost. Restarting the viewer and restoring your view…'
        : 'The graphics connection keeps failing. Close other memory-heavy apps, then retry the viewer.';
    const retry = document.createElement('button');
    retry.textContent = 'Retry viewer';
    retry.style.cssText = 'font:inherit;padding:8px 12px;cursor:pointer';
    const reload = () => {
        try { sessionStorage.setItem(resumeKey, '1'); } catch (_) {}
        location.reload();
    };
    let timer;
    retry.onclick = () => {
        clearTimeout(timer);
        try { sessionStorage.removeItem(retryKey); } catch (_) {}
        reload();
    };
    box.append(text, retry); notice.append(box); document.body.append(notice);
    // Give Android's GPU process time to restart. Bound automatic retries to
    // avoid an endless reconstruction/reload loop on a memory-starved phone.
    if (automatic) timer = setTimeout(reload, retries.length * 3000);
}
export function installGpuRecovery() {
    visualViewport?.addEventListener('resize', () => {
        if (new URLSearchParams(location.search).has('editor')) dispatchEvent(new Event('resize'));
    });
    // The pinned GPUI backend reports initialization failure through DOM text,
    // rather than a catchable startup Result. Cover the race after readiness too.
    const observer = new MutationObserver(() => {
        if (document.body.textContent.includes('Failed to initialize browser graphics:')) {
            recover({reason: 'initialization-failed', message: 'GPUI graphics initialization failed after readiness check'});
        }
    });
    observer.observe(document.body, {childList: true, subtree: true});
    if (!globalThis.GPUAdapter) return;
    const testMode = new URLSearchParams(location.search).has('gpu-test');
    const devices = [];
    const original = GPUAdapter.prototype.requestDevice;
    GPUAdapter.prototype.requestDevice = function(...args) {
        const promise = original.apply(this, args);
        promise.then(device => {
            if (testMode) devices.push(new WeakRef(device));
            device.lost.then(info => {
                if (info.reason !== 'destroyed' || testing) recover(info);
            }).catch(error => console.warn('GPU loss observer:', error));
        }).catch(() => {});
        return promise;
    };
    if (testMode) {
        const button = document.createElement('button');
        button.textContent = 'Test GPU recovery';
        button.style.cssText = 'position:fixed;bottom:8px;right:8px;z-index:2147483646;font:12px system-ui;padding:6px';
        button.onclick = () => {
            testing = true;
            for (const ref of devices) ref.deref()?.destroy();
        };
        document.body.append(button);
    }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = installGpuRecovery)]
    pub fn install();
    #[wasm_bindgen(js_name = setViewerView)]
    pub fn set_view_url(mode: &str);
    #[wasm_bindgen(js_name = editorViewportHeight)]
    pub fn editor_viewport_height() -> f32;
    #[wasm_bindgen(js_name = saveGpuState)]
    fn save_state(state: &str);
    #[wasm_bindgen(js_name = loadGpuState)]
    fn load_state() -> String;
    #[wasm_bindgen(js_name = waitForGpuReady)]
    fn wait_for_gpu_ready() -> js_sys::Promise;
    #[wasm_bindgen(js_name = viewerStarted)]
    pub fn viewer_started();
}

pub async fn ready() -> bool {
    wasm_bindgen_futures::JsFuture::from(wait_for_gpu_ready())
        .await.ok().and_then(|value| value.as_bool()).unwrap_or(false)
}

pub fn save(state: &Snapshot) {
    if let Ok(json) = serde_json::to_string(state) {
        save_state(&json);
    }
}
pub fn restore() -> Option<Snapshot> {
    serde_json::from_str(&load_state()).ok()
}
