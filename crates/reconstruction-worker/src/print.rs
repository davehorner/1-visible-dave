#[path = "../../viewer/src/scan/fracture.rs"]
mod fracture;
#[path = "../../viewer/src/scan/printing.rs"]
mod printing;
#[path = "../../viewer/src/scan/slicing.rs"]
mod slicing;
#[path = "../../viewer/src/scan/classic.rs"]
mod classic;
fn main() {}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn run_print_job(
    input: &[u8],
    settings: &str,
    archive: bool,
) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    let run = || -> Result<Vec<u8>, String> {
        if archive {
            let plan = serde_json::from_slice(input).map_err(|e| format!("Could not read the prepared plate: {e}"))?;
            if let Some(plate) = settings.strip_prefix("3mf:") {
                printing::three_mf(&plan, plate.parse().map_err(|_| "Invalid plate")?)
            } else { printing::archive(&plan) }
        } else {
            let snapshot = printing::snapshot_from_bytes(input).map_err(|e| format!("Could not read print geometry: {e}"))?;
            let settings = serde_json::from_str(settings).map_err(|e| format!("Could not read printer settings: {e}"))?;
            serde_json::to_vec(&printing::prepare(&snapshot, settings)?).map_err(|e| e.to_string())
        }
    };
    run().map_err(|e| wasm_bindgen::JsValue::from_str(&e))
}
