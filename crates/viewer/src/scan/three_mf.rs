//! Portable, unsliced 3MF plates with Bambu Studio part/extruder metadata.
use super::{Plan, Mesh};
use std::{collections::HashMap, fmt::Write as _, io::Write as _};

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;").replace('\'', "&apos;")
}
pub(super) fn submesh(mesh: &Mesh, start: usize, count: usize) -> Result<Mesh, String> {
    let indices = mesh.indices.get(start..start.checked_add(count).ok_or("Invalid region range")?)
        .ok_or("Invalid region range")?;
    let mut out = Mesh::default();
    let mut remap = HashMap::new();
    for &index in indices {
        let point = *mesh.vertices.get(index as usize).ok_or("Invalid mesh index")?;
        let mapped = *remap.entry(index).or_insert_with(|| {
            let id = out.vertices.len() as u32;
            out.vertices.push(point); id
        });
        out.indices.push(mapped);
    }
    Ok(out)
}
pub fn plate(plan: &Plan, plate: usize) -> Result<Vec<u8>, String> {
    super::validate_export(plan)?;
    if plate >= plan.plates { return Err("Unknown print plate".into()); }
    let mut model = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><metadata name=\"Application\">Visible Dave</metadata><metadata name=\"Description\">Unsliced print plate; select the matching printer/nozzle profile and verify tool mapping before slicing.</metadata><resources><basematerials id=\"1\">");
    for (i, color) in ["#3DB3A6", "#618CE8", "#C97AB8", "#D4B345", "#8CBF52", "#D16654", "#5CBAD9", "#B39CE0", "#C4AD8C"].iter().enumerate() {
        write!(model, "<base name=\"Tool {}\" displaycolor=\"{}\"/>", i + 1, color).unwrap();
    }
    model.push_str("</basematerials>");
    let mut build = String::new();
    let mut config = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><config>");
    let mut next = 2u32;
    for part in plan.parts.iter().filter(|p| p.plate == plate) {
        let mut children = Vec::new();
        let ranges = if part.regions.is_empty() {
            vec![(part.name.as_str(), part.head, 0, part.mesh.indices.len())]
        } else {
            part.regions.iter().map(|r| (r.name.as_str(), plan.settings.heads.get(&part.name).copied().unwrap_or(r.head), r.start, r.count)).collect()
        };
        for (name, head, start, count) in ranges {
            let mesh = submesh(&part.mesh, start, count)?;
            mesh.validate_solid().map_err(|e| format!("{name}: {e}. 3MF export blocked."))?;
            let id = next; next += 1;
            let head = head.clamp(1,9);
            write!(model, "<object id=\"{id}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{}\"><mesh><vertices>", xml(name), head - 1).unwrap();
            for p in &mesh.vertices {
                write!(model, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]).unwrap();
            }
            model.push_str("</vertices><triangles>");
            for f in mesh.indices.chunks_exact(3) {
                write!(model, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", f[0],f[1],f[2]).unwrap();
            }
            model.push_str("</triangles></mesh></object>");
            children.push((id, name.to_owned(), head));
        }
        let group = next; next += 1;
        write!(model, "<object id=\"{group}\" type=\"model\" name=\"{}\"><components>", xml(&part.name)).unwrap();
        write!(config, "<object id=\"{group}\"><metadata key=\"name\" value=\"{}\"/>", xml(&part.name)).unwrap();
        let object_head=children.first().map_or(1,|p|p.2);
        write!(config,"<metadata key=\"extruder\" value=\"{object_head}\"/>").unwrap();
        for (id, name, head) in children {
            write!(model, "<component objectid=\"{id}\"/>").unwrap();
            write!(config, "<part id=\"{id}\" subtype=\"normal_part\"><metadata key=\"name\" value=\"{}\"/><metadata key=\"extruder\" value=\"{head}\"/></part>", xml(&name)).unwrap();
        }
        config.push_str("</object>");
        model.push_str("</components></object>");
        write!(build, "<item objectid=\"{group}\" transform=\"1 0 0 0 1 0 0 0 1 {} {} 0\"/>", part.position[0],part.position[1]).unwrap();
    }
    write!(model,"</resources><build>{build}</build></model>").unwrap();
    config.push_str("</config>");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/><Default Extension=\"config\" ContentType=\"application/xml\"/></Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    let project = serde_json::json!({
        "filament_colour": ["#3DB3A6", "#618CE8", "#C97AB8", "#D4B345", "#8CBF52", "#D16654", "#5CBAD9", "#B39CE0", "#C4AD8C"],
        "filament_settings_id": ["", "", "", "", "", "", "", "", ""],
        "printable_area": ["0x0",format!("{}x0",plan.settings.bed[0]),format!("{}x{}",plan.settings.bed[0],plan.settings.bed[1]),format!("0x{}",plan.settings.bed[1])],
        "printable_height": plan.settings.bed[2].to_string()
    }).to_string();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1));
    for (path, text) in [("[Content_Types].xml",types), ("_rels/.rels",rels), ("3D/3dmodel.model",model.as_str()), ("Metadata/model_settings.config",config.as_str()), ("Metadata/project_settings.config",project.as_str())] {
        zip.start_file(path,options).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e|e.to_string())?;
    }
    Ok(zip.finish().map_err(|e|e.to_string())?.into_inner())
}
