//! Bounded in-memory LRU of reconstructed views. No patient data is persisted.
use crate::{Mesh, Model, cutaway::SliceVolume};
use std::sync::Arc;

#[derive(Clone)]
pub struct CachedView {
    pub mesh: Arc<Mesh>,
    pub volume: Option<Arc<SliceVolume>>,
}
#[derive(PartialEq, Eq)]
struct Key {
    model: Model,
    threshold: u32,
    preview: bool,
}
impl Key {
    fn new(model: Model, threshold: f32, preview: bool) -> Self {
        Self {
            model,
            threshold: if matches!(model, Model::All | Model::Tissue) {
                threshold.to_bits()
            } else {
                0
            },
            preview,
        }
    }
}
struct Entry {
    key: Key,
    view: CachedView,
    bytes: usize,
    used: u64,
}
pub struct ViewCache {
    entries: Vec<Entry>,
    budget: usize,
    clock: u64,
}
impl ViewCache {
    pub fn for_previews(phone: bool) -> Self {
        Self::new(if phone {
            48 * 1024 * 1024
        } else {
            192 * 1024 * 1024
        })
    }
    pub fn new(budget: usize) -> Self {
        Self {
            entries: Vec::new(),
            budget,
            clock: 0,
        }
    }
    pub fn get(
        &mut self,
        model: Model,
        threshold: f32,
        preview: bool,
        needs_volume: bool,
    ) -> Option<CachedView> {
        let key = Key::new(model, threshold, preview);
        if !needs_volume && !self.entries.iter().any(|entry|entry.key==key) {
            let scene_key=Key::new(Model::All,threshold,preview);
            let derived=self.entries.iter().find(|entry|entry.key==scene_key)
                .and_then(|entry|entry.view.mesh.extract_model(model));
            if let Some(mesh)=derived {self.insert(model,threshold,preview,CachedView {mesh:Arc::new(mesh),volume:None});}
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.key == key && (!needs_volume || e.view.volume.is_some()))?;
        self.clock += 1;
        entry.used = self.clock;
        Some(CachedView {
            mesh: entry.view.mesh.clone(),
            volume: if needs_volume {
                entry.view.volume.clone()
            } else {
                None
            },
        })
    }
    pub fn insert(&mut self, model: Model, threshold: f32, preview: bool, mut view: CachedView) {
        let key = Key::new(model, threshold, preview);
        if let Some(i) = self.entries.iter().position(|e| e.key == key) {
            let old = self.entries.remove(i);
            if view.volume.is_none() {
                view.volume = old.view.volume;
            }
        }
        let bytes = view.mesh.vertices.capacity() * std::mem::size_of::<crate::mesh::Vertex>()
            + view.mesh.indices.capacity() * std::mem::size_of::<u32>()
            + view.volume.as_ref().map_or(0, |v| v.voxels.capacity());
        // An uncacheable large view must not evict every useful smaller view.
        if bytes > self.budget {
            return;
        }
        self.clock += 1;
        self.entries.push(Entry {
            key,
            view,
            bytes,
            used: self.clock,
        });
        while self.resident_bytes() > self.budget {
            let oldest = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.used)
                .unwrap()
                .0;
            self.entries.remove(oldest);
        }
    }
    pub fn resident_bytes(&self) -> usize {
        self.entries.iter().map(|e| e.bytes).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loaded_scene_supplies_registered_standalone_layers() {
        let scene=Arc::new(crate::reconstruction::reconstruct_preview(Model::All,28.).unwrap());
        let mut cache=ViewCache::for_previews(true);
        cache.insert(Model::All,28.,true,CachedView {mesh:scene.clone(),volume:None});
        for model in [Model::Skin,Model::Skull,Model::Tissue] {
            let derived=cache.get(model,28.,true,false).expect("Layer must be reused from scene");
            let original=crate::reconstruction::reconstruct_preview(model,28.).unwrap();
            assert_eq!(derived.mesh.indices.len(),original.indices.len());
            assert!(derived.mesh.vertices.iter().all(|v|v.layer==0.));
            for axis in 0..3 {
                assert!((derived.mesh.center_mm[axis]-original.center_mm[axis]).abs()<0.002);
                assert!((derived.mesh.dimensions_mm[axis]-original.dimensions_mm[axis]).abs()<0.002);
            }
        }
        assert!(Arc::ptr_eq(&cache.get(Model::All,28.,true,false).unwrap().mesh,&scene));
        assert!(cache.get(Model::BrainMask,28.,true,false).is_none());
    }
    fn view() -> CachedView {
        CachedView {
            mesh: Arc::new(Mesh {
                vertices: vec![
                    crate::mesh::Vertex {
                        position: [0.; 3],
                        normal: [0.; 3],
                        color: [1.; 3],
                        layer: 0.
                    };
                    3
                ],
                indices: vec![0, 1, 2],
                dimensions_mm: [1.; 3],
                center_mm: [0.; 3],
            }),
            volume: None,
        }
    }
    #[test]
    fn cache_keys_include_brain_threshold_and_resolution_and_evict_least_recent() {
        let bytes = 3 * std::mem::size_of::<crate::mesh::Vertex>() + 12;
        let mut cache = ViewCache::new(2 * bytes);
        cache.insert(Model::Tissue, 28., false, view());
        cache.insert(Model::Skull, 28., false, view());
        assert!(cache.get(Model::Tissue, 30., false, false).is_none());
        assert!(cache.get(Model::Tissue, 28., true, false).is_none());
        assert!(cache.get(Model::Tissue, 28., false, false).is_some());
        cache.insert(Model::Skin, 28., false, view());
        assert!(cache.get(Model::Skull, 28., false, false).is_none());
        assert!(cache.get(Model::Skin, 60., false, false).is_some());
        assert!(cache.resident_bytes() <= 2 * bytes);
    }
    #[test]
    fn prepared_anatomy_views_fit_both_preview_budgets() {
        for preview in [false, true] {
            let mut cache = ViewCache::for_previews(preview);
            for model in [
                Model::All,
                Model::Skin,
                Model::Skull,
                Model::Tissue,
                Model::BrainMask,
            ] {
                let mesh = Arc::new(if preview {
                    crate::reconstruction::reconstruct_preview(model, 28.).unwrap()
                } else {
                    model.reconstruct(28.).unwrap()
                });
                let volume = if model == Model::All {
                    Some(Arc::new(
                        crate::reconstruction::slice_volume(&mesh, 28., preview).unwrap(),
                    ))
                } else {
                    None
                };
                cache.insert(model, 28., preview, CachedView { mesh, volume });
            }
            println!(
                "prepared preview={preview}: {} MiB",
                cache.resident_bytes() / 1048576
            );
            for model in [
                Model::All,
                Model::Skin,
                Model::Skull,
                Model::Tissue,
                Model::BrainMask,
            ] {
                assert!(
                    cache
                        .get(model, 28., preview, model == Model::All)
                        .is_some(),
                    "missing prepared {model:?}"
                );
            }
        }
    }
    #[test]
    fn scene_and_cutaway_share_geometry_but_require_registered_volume() {
        let mut cache = ViewCache::new(1024);
        cache.insert(Model::All, 28., false, view());
        assert!(cache.get(Model::All, 28., false, true).is_none());
        let mut enriched = view();
        enriched.volume = Some(Arc::new(SliceVolume {
            dims: [1; 3],
            voxels: vec![0; 4],
            world_to_texture: [[0.; 4]; 3],
        }));
        cache.insert(Model::All, 28., false, enriched);
        let cutaway = cache.get(Model::All, 28., false, true).unwrap();
        let scene = cache.get(Model::All, 28., false, false).unwrap();
        assert!(Arc::ptr_eq(&cutaway.mesh, &scene.mesh));
        assert!(scene.volume.is_none());
        assert!(
            cache
                .get(Model::All, 28., false, true)
                .unwrap()
                .volume
                .is_some()
        );
    }
}
