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
    #[wasm_bindgen(js_name = saveGpuState)]
    fn save_state(state: &str);
    #[wasm_bindgen(js_name = loadGpuState)]
    fn load_state() -> String;
}

pub fn save(state: &Snapshot) {
    if let Ok(json) = serde_json::to_string(state) {
        save_state(&json);
    }
}
pub fn restore() -> Option<Snapshot> {
    serde_json::from_str(&load_state()).ok()
}
