use super::{CharmSplit, Mesh, Settings};
use std::collections::{HashMap, HashSet};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct RegionRange {
    pub id: u8,
    #[serde(default)]
    pub charm: bool,
    #[serde(default)]
    pub charm_source_id: Option<u16>,
    pub name: String,
    pub color: [u8; 3],
    pub start: usize,
    pub count: usize,
    pub head: u8,
}
pub fn key(id: u8) -> String { format!("atlas-{id:03}") }

// Use the same registered plane for all tissues, even when Eyes is unselected.
fn split_plane(mode: CharmSplit) -> Result<(usize, f32), String> {
    let eyes = brain_viewer_core::atlas::Atlas::charm_mesh(0).map_err(|e| e.to_string())?;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut top = f32::NEG_INFINITY;
    for v in eyes.vertices {
        let x = v.position[0] * 100. + eyes.center_mm[0];
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        top = top.max(v.position[1] * 100. + eyes.center_mm[2]);
    }
    // A small offset keeps the cut between coplanar CHARM grid vertices.
    const CLEARANCE_MM: f32 = 0.125;
    Ok(match mode {
        CharmSplit::Halves => (0, (min_x + max_x) * 0.5 + CLEARANCE_MM),
        CharmSplit::Cranium => (2, top + 5. + CLEARANCE_MM),
    })
}

fn append(assembly: &mut Mesh, ranges: &mut Vec<RegionRange>, mesh: Mesh, range: RegionRange) {
    let offset = assembly.vertices.len() as u32;
    ranges.push(RegionRange { start: assembly.indices.len(), count: mesh.indices.len(), ..range });
    assembly.vertices.extend(mesh.vertices);
    assembly.indices.extend(mesh.indices.into_iter().map(|i| i + offset));
}

/// Restore physical registration before any group rotation, scaling or placement.
pub fn meshes(settings: &Settings) -> Result<(Vec<(String, Mesh)>, HashMap<String, Vec<RegionRange>>), String> {
    if settings.atlas_regions.is_empty() && settings.charm_regions.is_empty() { return Ok((Vec::new(), HashMap::new())); }
    let atlas = brain_viewer_core::atlas::Atlas::embedded().map_err(|e| e.to_string())?;
    if settings.atlas_together && settings.charm_regions.contains(&3) && settings.charm_regions.contains(&4) {
        return Err("Fat already includes the subcutaneous estimate. Choose one or use Separate.".into());
    }
    let mut seen = HashSet::new();
    let mut raw = Vec::new();
    let mut ranges = HashMap::new();
    let mut assembly = Mesh::default();
    let mut assembly_ranges = Vec::new();
    let split = settings.charm_split.filter(|_| settings.atlas_together && settings.atlas_regions.is_empty());
    let plane = split.map(split_plane).transpose()?;
    let mut halves = [(Mesh::default(), Vec::new()), (Mesh::default(), Vec::new())];
    let selection = settings.atlas_regions.iter().map(|&id| (false, id))
        .chain(settings.charm_regions.iter().map(|&id| (true, id)));
    for (charm, id) in selection {
        if !seen.insert((charm, id)) { continue; }
        let name = if charm { format!("charm-{id:03}") } else { key(id) };
        if settings.excluded.contains(&name) { continue; }
        if id == 0 { return Err("Choose a named atlas region.".into()); }
        let index = (id - 1) as usize;
        let catalog = if charm {
            brain_viewer_core::atlas::Atlas::charm_for(index).map_err(|e| e.to_string())?
        } else { atlas };
        let region = catalog.region(id).ok_or("Unknown anatomy label")?;
        let source = if charm {
            brain_viewer_core::atlas::Atlas::charm_mesh(index)
        } else { atlas.region_mesh(id) }.map_err(|e| e.to_string())?;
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
        mesh.validate_solid().map_err(|e| format!("{}: {e}. Export blocked.", region.name))?;
        let range = RegionRange {
            id, charm,
            charm_source_id: if charm { brain_viewer_core::atlas::charm_labels()[index].id } else { None },
            name: if charm { format!("CHARM {}", region.name) } else { region.name.clone() }, color: region.color, start: 0,
            count: mesh.indices.len(),
            head: settings.heads.get(&name).copied().unwrap_or((id - 1) % 9 + 1).clamp(1,9),
        };
        if let Some((axis, limit)) = plane {
            let bounds = mesh.bounds();
            for (side, (part, labels)) in halves.iter_mut().enumerate() {
                let sign = if side == 0 { 1. } else { -1. };
                if (bounds[side][axis] - limit) * sign >= 0. { continue; }
                let piece = if (bounds[1 - side][axis] - limit) * sign <= 0. {
                    mesh.clone()
                } else {
                    let cut = super::clip(&mesh, axis, limit, sign);
                    cut.validate_solid().map_err(|e| format!("Cannot split {}: {e}", range.name))?;
                    cut
                };
                append(part, labels, piece, range.clone());
            }
        } else if settings.atlas_together {
            append(&mut assembly, &mut assembly_ranges, mesh, range);
        } else {
            ranges.insert(name.clone(), vec![range]);
            raw.push((name, mesh));
        }
    }
    if let Some(mode) = split {
        let names = match mode {
            CharmSplit::Halves => ["right", "left"],
            CharmSplit::Cranium => ["base", "cap"],
        };
        for (side, (mut part, labels)) in halves.into_iter().enumerate() {
            if labels.is_empty() {
                return Err("The selected tissues do not span this cut. Choose another split or add more layers.".into());
            }
            // Place both flat mating faces on the bed.
            let turns = match mode { CharmSplit::Halves => [1, 3], CharmSplit::Cranium => [2, 0] };
            for _ in 0..turns[side] { part.rotate(1); }
            let key = format!("charm-assembly-{}", names[side]);
            ranges.insert(key.clone(), labels);
            raw.push((key, part));
        }
    }
    if !assembly.indices.is_empty() {
        let key = if settings.atlas_regions.is_empty() { "charm-assembly" } else { "atlas-assembly" };
        ranges.insert(key.into(), assembly_ranges);
        raw.push((key.into(), assembly));
    }
    Ok((raw, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "checks both cuts on all native CHARM solids"]
    fn charm_split_native_catalog() {
        for mode in [CharmSplit::Halves, CharmSplit::Cranium] {
            let settings = Settings {
                charm_regions: brain_viewer_core::atlas::charm_labels().iter().enumerate()
                    .filter_map(|(i, item)| item.id.map(|_| i as u8 + 1)).collect(),
                atlas_together: true, charm_split: Some(mode), ..Default::default()
            };
            let (_, ranges) = meshes(&settings).unwrap();
            for id in settings.charm_regions {
                assert!(ranges.values().flatten().any(|r| r.id == id));
            }
        }
    }
    #[test]
    fn charm_split_exports() {
        let empty = || super::super::RenderMesh::new(Vec::new(), Vec::new());
        let snapshot = super::super::Snapshot { fracture_count: 4, skin_cache: Default::default(),
            center_mm: None, seed: 0, clip: None, skin: empty(), skull: empty(), brain: empty() };
        for mode in [CharmSplit::Halves, CharmSplit::Cranium] {
            let mut settings = Settings { skin: false, skull: false, brain: false,
                charm_regions: vec![1, 2, 3], atlas_together: true, charm_split: Some(mode),
                auto_orient: false, ..Default::default() };
            settings.h3c();
            settings.heads.insert("charm-001".into(), 9);
            let plan = super::super::prepare(&snapshot, settings).unwrap();
            assert_eq!(plan.parts.len(), 2);
            for part in &plan.parts {
                assert!(part.fits);
                assert_eq!(part.regions.iter().map(|r| r.count).sum::<usize>(), part.mesh.indices.len());
                assert_eq!(part.mesh.stl().len(), 84 + 50 * part.mesh.indices.len() / 3);
                let eyes = part.regions.iter().find(|r| r.id == 1);
                assert_eq!(eyes.map(|r| r.head), if part.name.ends_with("-cap") { None } else { Some(9) });
            }
            for plate in 0..=plan.parts.iter().map(|p| p.plate).max().unwrap() {
                assert!(!super::super::three_mf(&plan, plate).unwrap().is_empty());
            }
        }
    }
    #[test]
    fn charm_print_exports() {
        let empty = || super::super::RenderMesh::new(Vec::new(), Vec::new());
        let snapshot = super::super::Snapshot { fracture_count: 4, skin_cache: Default::default(),
            center_mm: None, seed: 0, clip: None, skin: empty(), skull: empty(), brain: empty() };
        for together in [true, false] {
            let mut settings = Settings { skin: false, skull: false, brain: false,
                charm_regions: vec![1, 2, 3], atlas_together: together, auto_orient: false, ..Default::default() };
            settings.h3c();
            settings.heads.insert("charm-001".into(), 9);
            let plan = super::super::prepare(&snapshot, settings).unwrap();
            assert_eq!(plan.parts.len(), if together { 1 } else { 3 });
            assert!(plan.parts.iter().flat_map(|p| &p.regions).any(|r| r.charm && r.id == 1 && r.head == 9));
            for part in &plan.parts {
                assert!(part.fits && part.bad_edges == 0);
                let bytes = part.mesh.stl();
                assert_eq!(bytes.len(), 84 + 50 * part.mesh.indices.len() / 3);
            }
            for plate in 0..=plan.parts.iter().map(|p| p.plate).max().unwrap() {
                let bytes = super::super::three_mf(&plan, plate).unwrap();
                let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
                assert!(zip.by_name("3D/3dmodel.model").unwrap().size() > 0);
            }
        }
    }
    #[test]
    fn charm_print() {
        let mut errors = Vec::new();
        for id in 1..=brain_viewer_core::atlas::charm_labels().len() as u8 {
            let settings = Settings { charm_regions: vec![id], ..Default::default() };
            if let Err(e) = meshes(&settings) { errors.push((id, e)); }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }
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
