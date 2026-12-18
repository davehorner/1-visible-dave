use super::printing;
use wasm_bindgen::prelude::*;
#[wasm_bindgen(inline_js = r#"
let compiled, active, generation=0;
// Resolve beside this immutable module graph, not the page's mutable root.
const printAssets=new URL('../../',import.meta.url);
export function cancelPrint() {
    generation++;
    active?.(new Error('Print preparation cancelled'));
}
export async function runPrint(input,settings,archive) {
    cancelPrint();
    const job=generation;
    compiled ||= WebAssembly.compileStreaming(fetch(new URL('print-worker_bg.wasm',printAssets))).catch(e=>{compiled=null;throw e;});
    const module=await compiled;
    if(job!==generation)throw new Error("Print preparation cancelled");
    return new Promise((resolve,reject)=>{
        const worker=new Worker(new URL('print-job.js',printAssets),{type:'module'});
        const timer=setTimeout(()=>finish(new Error('Print preparation timed out')),600000);
        function finish(error,result) {clearTimeout(timer);worker.terminate();if(active===finish)active=null;error?reject(error):resolve(new Uint8Array(result));}
        active=finish;
        worker.onmessage=({data})=>finish(data.error?new Error(data.error):null,data.result);
        worker.onerror=e=>finish(new Error(e.message || 'Print worker failed'));
        const buffer=input.byteOffset===0&&input.byteLength===input.buffer.byteLength?input.buffer:input.slice().buffer;
        worker.postMessage({module,input:buffer,settings,archive},[buffer]);
    });
}
"#)]
extern "C" {
    pub fn cancelPrint();
    #[wasm_bindgen(catch)]
    async fn runPrint(
        input: js_sys::Uint8Array,
        settings: String,
        archive: bool,
    ) -> Result<JsValue, JsValue>;
}
async fn run(bytes: Vec<u8>, settings: String, archive: bool) -> Result<Vec<u8>, String> {
    let input = js_sys::Uint8Array::from(bytes.as_slice());
    drop(bytes);
    runPrint(input, settings, archive)
    .await
    .map(|v| js_sys::Uint8Array::new(&v).to_vec())
    .map_err(|e| format!("Print preparation failed: {e:?}"))
}
pub async fn prepare(
    snapshot: &printing::Snapshot,
    settings: printing::Settings,
) -> Result<printing::Plan, String> {
    let bytes = run(
        printing::snapshot_bytes(snapshot)?,
        serde_json::to_string(&settings).map_err(|e| e.to_string())?,
        false,
    )
    .await?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
pub async fn archive(plan: &printing::Plan) -> Result<Vec<u8>, String> {
    run(
        serde_json::to_vec(plan).map_err(|e| e.to_string())?,
        String::new(),
        true,
    )
    .await
}

pub async fn three_mf(plan: &printing::Plan, plate: usize) -> Result<Vec<u8>, String> {
    run(serde_json::to_vec(plan).map_err(|e|e.to_string())?, format!("3mf:{plate}"), true).await
}
