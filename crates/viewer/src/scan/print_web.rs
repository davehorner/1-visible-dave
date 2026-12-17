use super::printing;
use wasm_bindgen::prelude::*;
#[wasm_bindgen(inline_js = r#"
let compiled;
export async function runPrint(input,settings,archive) {
    compiled ||= WebAssembly.compileStreaming(fetch(new URL('print-worker_bg.wasm',document.baseURI))).catch(e=>{compiled=null;throw e;});
    const module=await compiled;
    return new Promise((resolve,reject)=>{
        const worker=new Worker(new URL('print-job.js',document.baseURI),{type:'module'});
        const timer=setTimeout(()=>finish(new Error('Print preparation timed out')),600000);
        function finish(error,result) {clearTimeout(timer);worker.terminate();error?reject(error):resolve(new Uint8Array(result));}
        worker.onmessage=({data})=>finish(data.error?new Error(data.error):null,data.result);
        worker.onerror=e=>finish(new Error(e.message || 'Print worker failed'));
        const buffer=input.slice().buffer;
        worker.postMessage({module,input:buffer,settings,archive},[buffer]);
    });
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn runPrint(
        input: js_sys::Uint8Array,
        settings: String,
        archive: bool,
    ) -> Result<JsValue, JsValue>;
}
async fn run(bytes: Vec<u8>, settings: String, archive: bool) -> Result<Vec<u8>, String> {
    runPrint(
        js_sys::Uint8Array::from(bytes.as_slice()),
        settings,
        archive,
    )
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
