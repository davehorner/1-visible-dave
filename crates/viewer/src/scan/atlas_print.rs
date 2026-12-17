use super::{Mesh, Settings};
use std::collections::{HashMap, HashSet};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct RegionRange {
    pub id: u8,
    pub name: String,
    pub color: [u8; 3],
    pub start: usize,
    pub count: usize,
    pub head: u8,
}
pub fn key(id: u8) -> String { format!("atlas-{id:03}") }

/// Restore physical registration before any group rotation, scaling or placement.
pub fn meshes(settings: &Settings) -> Result<(Vec<(String, Mesh)>, HashMap<String, Vec<RegionRange>>), String> {
    if settings.atlas_regions.is_empty() { return Ok((Vec::new(), HashMap::new())); }
    let atlas = brain_viewer_core::atlas::Atlas::embedded().map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut raw = Vec::new();
    let mut ranges = HashMap::new();
    let mut assembly = Mesh::default();
    let mut assembly_ranges = Vec::new();
    for &id in &settings.atlas_regions {
        if !seen.insert(id) { continue; }
        let name = key(id);
        if settings.excluded.contains(&name) { continue; }
        if id == 0 { return Err("Choose a named atlas region.".into()); }
        let region = atlas.region(id).ok_or("Unknown atlas region")?;
        let source = atlas.region_mesh(id).map_err(|e| e.to_string())?;
        let c = source.center_mm;
        let mut mesh = Mesh {
            vertices: source.vertices.iter().map(|v| {
                let p = v.position;
                [p[0] * 100. + c[0], -p[2] * 100. + c[1], p[1] * 100. + c[2]]
            }).collect(),
            indices: source.indices,
        };
        // Atlas marching cubes uses inward winding; reverse it for a positive solid.
        if mesh.signed_volume() < 0. { for f in mesh.indices.chunks_exact_mut(3) {f.swap(1,2);} }
        mesh.validate_solid().map_err(|e| format!("{}: {e}. Atlas export blocked.", region.name))?;
        let range = RegionRange {
            id, name: region.name.clone(), color: region.color, start: 0,
            count: mesh.indices.len(),
            head: settings.heads.get(&name).copied().unwrap_or((id - 1) % 9 + 1).clamp(1,9),
        };
        if settings.atlas_together {
            let offset = assembly.vertices.len() as u32;
            assembly_ranges.push(RegionRange { start: assembly.indices.len(), ..range });
            assembly.vertices.extend(mesh.vertices);
            assembly.indices.extend(mesh.indices.into_iter().map(|i| i + offset));
        } else {
            ranges.insert(name.clone(), vec![range]);
            raw.push((name, mesh));
        }
    }
    if !assembly.indices.is_empty() {
        ranges.insert("atlas-assembly".into(), assembly_ranges);
        raw.push(("atlas-assembly".into(), assembly));
    }
    Ok((raw, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_registered_atlas_regions_can_be_prepared_for_h3c() {
        let settings=Settings {atlas_regions:brain_viewer_core::atlas::TOUR_REGIONS.to_vec(),atlas_together:true,..Default::default()};
        let (meshes,ranges)=meshes(&settings).unwrap();
        assert_eq!(meshes.len(),1);
        assert_eq!(ranges["atlas-assembly"].len(),147);
    }
    #[test]
    fn h3c_atlas_together_preserves_registration_and_separate_packs_regions() {
        let empty = || super::super::RenderMesh::new(Vec::new(),Vec::new());
        let snapshot = super::super::Snapshot {fracture_count:super::super::default_fracture_count(),skin_cache:Default::default(),center_mm:None,seed:42,clip:None,skin:empty(),skull:empty(),brain:empty()};
        let mut settings = Settings {skin:false,skull:false,brain:false,atlas_regions:vec![105,115],atlas_together:true,auto_orient:false,..Default::default()};
        settings.h3c();
        settings.heads.insert(key(105),1);
        settings.heads.insert(key(115),9);
        let (registered,_) = meshes(&settings).unwrap();
        let separate_settings = Settings {atlas_together:false,..settings.clone()};
        let (separate,_) = meshes(&separate_settings).unwrap();
        assert_eq!(registered[0].1.vertices.len(),separate.iter().map(|(_,m)|m.vertices.len()).sum::<usize>());
        assert_eq!(registered[0].1.vertices[0],separate[0].1.vertices[0]);
        assert_eq!(registered[0].1.vertices[separate[0].1.vertices.len()],separate[1].1.vertices[0]);
        let together = super::super::prepare(&snapshot,settings).unwrap();
        assert_eq!(together.parts.len(),1);
        assert_eq!(together.parts[0].regions.len(),2);
        assert_eq!(together.settings.bed,[330.,320.,325.]);
        let separate = super::super::prepare(&snapshot,separate_settings).unwrap();
        assert_eq!(separate.parts.len(),2);
        assert!(separate.parts.iter().all(|p|p.fits && p.bad_edges==0));
        assert_eq!(separate.parts.iter().find(|p|p.name==key(115)).unwrap().head,9);
        for (name,plan) in [("together",together),("separate",separate)] {
            let bytes=super::super::three_mf(&plan,0).unwrap();
            let mut zip=zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
            use std::io::Read;
            let mut model=String::new();zip.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut model).unwrap();
            assert!(model.contains("unit=\"millimeter\""));
            assert_eq!(model.matches("<component ").count(),2);
            assert_eq!(model.matches("<item ").count(),if name=="together" {1}else{2});
            let mut config=String::new();zip.by_name("Metadata/model_settings.config").unwrap().read_to_string(&mut config).unwrap();
            assert!(config.contains("key=\"extruder\" value=\"9\""));
            let directory=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(format!("h3c-atlas-{name}.3mf")),bytes).unwrap();
        }
    }
}
