use brain_viewer_core::{Mesh, Model};
use std::sync::{Arc, Mutex, OnceLock};

type Entry = (Model, u32, Arc<Mesh>);
static MESH: OnceLock<Mutex<Option<Entry>>> = OnceLock::new();
pub fn selection() -> (Model, f32) {
    MESH.get_or_init(Default::default)
        .lock()
        .unwrap()
        .as_ref()
        .map_or((Model::All, 28.), |(model, threshold, _)| {
            (*model, f32::from_bits(*threshold))
        })
}
pub fn reconstruct(model: Model, threshold: f32) -> anyhow::Result<Arc<Mesh>> {
    {
        let mut cache = MESH.get_or_init(Default::default).lock().unwrap();
        if let Some((m, t, mesh)) = cache.as_ref() {
            if *m == model && *t == threshold.to_bits() {
                log::info!("Reusing loaded MRI mesh");
                return Ok(mesh.clone());
            }
        }
        // Retain only one mesh; changing layers frees the previous cached scene.
        cache.take();
    }
    let mesh = Arc::new(model.reconstruct(threshold)?);
    *MESH.get().unwrap().lock().unwrap() = Some((model, threshold.to_bits(), mesh.clone()));
    Ok(mesh)
}
