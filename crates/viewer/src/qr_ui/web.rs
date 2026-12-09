use super::Scan;
use std::sync::mpsc;
use wasm_bindgen::{closure::Closure, prelude::*};
#[wasm_bindgen(inline_js = r#"
export function stopQrCamera(){globalThis.visibleDaveQrStop?.();}
export function stopQrWork(){stopQrCamera();globalThis.visibleDaveQrProbeStop?.();}
export function startQrCamera(decode,result){
    stopQrCamera();let stopped=false,stream=null,timer=null;
    const root=document.createElement('div');
    root.style.cssText='position:fixed;inset:0;z-index:200000;background:#0c1422;color:white;display:flex;flex-direction:column;gap:12px;padding:16px;box-sizing:border-box;font:16px sans-serif';
    const title=document.createElement('div');title.textContent='Scan a music pairing QR code';
    const video=document.createElement('video');video.autoplay=true;video.playsInline=true;video.muted=true;video.style.cssText='width:100%;min-height:0;flex:1;object-fit:contain';
    const close=document.createElement('button');close.textContent='Cancel camera';close.style.cssText='padding:12px;font:inherit';
    root.append(title,video,close);document.body.append(root);
    const stop=()=>{if(stopped)return;stopped=true;clearTimeout(timer);globalThis.removeEventListener?.('pagehide',stop);stream?.getTracks().forEach(t=>t.stop());video.srcObject=null;root.remove();if(globalThis.visibleDaveQrStop===stop)globalThis.visibleDaveQrStop=null;};
    globalThis.visibleDaveQrStop=stop;close.onclick=()=>{stop();result('!Camera scan cancelled');};
    addEventListener('pagehide',stop,{once:true});
    const canvas=document.createElement('canvas');const ctx=canvas.getContext('2d',{willReadFrequently:true});
    const scan=()=>{
        if(stopped)return;
        if(video.readyState>=2){
            const scale=Math.min(1,960/video.videoWidth,720/video.videoHeight);canvas.width=Math.max(1,Math.round(video.videoWidth*scale));canvas.height=Math.max(1,Math.round(video.videoHeight*scale));
            ctx.drawImage(video,0,0,canvas.width,canvas.height);const frame=ctx.getImageData(0,0,canvas.width,canvas.height);
            const value=decode(frame.data,canvas.width,canvas.height);if(value){stop();result(value);return;}
        }
        timer=setTimeout(scan,250);
    };
    (async()=>{try{
        if(!navigator.mediaDevices?.getUserMedia)throw new Error('Camera needs HTTPS or localhost. Use Scan image instead.');
        stream=await navigator.mediaDevices.getUserMedia({video:{facingMode:{ideal:'environment'},width:{ideal:1280}},audio:false});
        if(stopped){stream.getTracks().forEach(t=>t.stop());return;}
        video.srcObject=stream;await video.play();scan();
    }catch(e){if(stopped)return;stop();result('!'+(e.message||'Camera permission was denied'));}})();
}
export function importQrImage(decode,result){
    const input=document.createElement('input');input.type='file';input.accept='image/*';
    input.onchange=async()=>{try{
        const file=input.files?.[0];if(!file)return;
        if(file.size>20*1024*1024)throw new Error('Choose an image smaller than 20 MB');
        const bitmap=await createImageBitmap(file);const scale=Math.min(1,1600/bitmap.width,1600/bitmap.height);
        const canvas=document.createElement('canvas');canvas.width=Math.max(1,Math.round(bitmap.width*scale));canvas.height=Math.max(1,Math.round(bitmap.height*scale));
        const ctx=canvas.getContext('2d',{willReadFrequently:true});ctx.drawImage(bitmap,0,0,canvas.width,canvas.height);bitmap.close();
        const frame=ctx.getImageData(0,0,canvas.width,canvas.height);const value=decode(frame.data,canvas.width,canvas.height);
        result(value||'!No music pairing QR code found in this image');
    }catch(e){result('!'+e.message);}};input.click();
}
export function probeQrHost(endpoint,result){
    globalThis.visibleDaveQrProbeStop?.();let done=false,socket=null,timer=null;
    const stop=()=>{if(done)return;done=true;clearTimeout(timer);socket?.close();if(globalThis.visibleDaveQrProbeStop===stop)globalThis.visibleDaveQrProbeStop=null;};
    const finish=value=>{if(done)return;stop();result(value);};globalThis.visibleDaveQrProbeStop=stop;
    try{socket=new WebSocket(endpoint);socket.onopen=()=>finish(true);socket.onerror=()=>finish(false);socket.onclose=()=>finish(false);timer=setTimeout(()=>finish(false),8000);}catch(_){finish(false);}
}
export function qrBrowserLink(){const p=new URLSearchParams(location.hash.slice(1));return p.get('music')?location.href:'';}
export function useQrBrowserPairing(link){const incoming=new URLSearchParams(new URL(link).hash.slice(1)),p=new URLSearchParams(location.hash.slice(1));for(const key of ['music','native','wifi_ssid','wifi_security','wifi_password']){p.delete(key);if(incoming.has(key))p.set(key,incoming.get(key));}history.replaceState(null,'',location.pathname+location.search+'#'+p);}
"#)]
extern "C" {
    #[wasm_bindgen(js_name=stopQrWork)]
    pub fn stop();
    #[wasm_bindgen(js_name=probeQrHost)]
    fn probe_host(endpoint: &str, result: &JsValue);
    #[wasm_bindgen(js_name=startQrCamera)]
    fn start(decode: &JsValue, result: &JsValue);
    #[wasm_bindgen(js_name=importQrImage)]
    fn pick(decode: &JsValue, result: &JsValue);
    #[wasm_bindgen(js_name=qrBrowserLink)]
    pub fn current_link() -> String;
    #[wasm_bindgen(js_name=useQrBrowserPairing)]
    pub fn join_link(link: &str);
}
fn callbacks(tx: mpsc::SyncSender<Scan>) -> (JsValue, JsValue) {
    let decode = Closure::<dyn FnMut(js_sys::Uint8Array, u32, u32) -> String>::new(
        move |data: js_sys::Uint8Array, width: u32, height: u32| -> String {
            if width > 1600 || height > 1600 {
                return String::new();
            }
            image::RgbaImage::from_raw(width, height, data.to_vec())
                .and_then(|image| {
                    crate::qr_pairing::decode(image::DynamicImage::ImageRgba8(image).to_luma8())
                        .ok()
                        .flatten()
                })
                .unwrap_or_default()
        },
    )
    .into_js_value();
    let result = Closure::<dyn FnMut(String)>::new(move |value: String| {
        let event = if let Some(e) = value.strip_prefix('!') {
            Scan::Error(e.into())
        } else {
            Scan::Found(value)
        };
        let _ = tx.try_send(event);
    })
    .into_js_value();
    (decode, result)
}
pub(super) fn scan(tx: mpsc::SyncSender<Scan>) {
    let (decode, result) = callbacks(tx);
    start(&decode, &result);
}
pub(super) fn import(tx: mpsc::SyncSender<Scan>) {
    let (decode, result) = callbacks(tx);
    pick(&decode, &result);
}

pub(super) fn probe(
    tx: mpsc::SyncSender<Scan>,
    pairing: crate::qr_pairing::Pairing,
    allow_hotspot: bool,
) {
    let endpoint = pairing.browser.clone().unwrap_or_default();
    let result = Closure::<dyn FnMut(bool)>::new(move |connected: bool| {
        let _ = tx.try_send(Scan::Reachable {
            pairing: pairing.clone(),
            connected,
            allow_hotspot,
        });
    })
    .into_js_value();
    probe_host(&endpoint, &result);
}
