//! Offline check of atlas sampling on the actual reconstructed brain surface.
use brain_viewer_core::{atlas::Atlas, reconstruction, Model};
use glam::Vec3;
use std::io::Write;
fn main() -> anyhow::Result<()> {
    std::fs::create_dir_all(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/atlas"))?;
    let mesh = reconstruction::reconstruct_preview(Model::Tissue, 28.)?;
    let atlas = Atlas::embedded()?;
    let min = mesh.vertices.iter().map(|v|v.position[1]).fold(f32::INFINITY,f32::min);
    let max = mesh.vertices.iter().map(|v|v.position[1]).fold(f32::NEG_INFINITY,f32::max);
    let depths = [0.,1.5,3.,5.];
    let mut hits = [[0usize;4];2]; let mut counts=[0usize;2];
    let mut unassigned=std::fs::File::create(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/atlas/unassigned-surface.csv"))?;
    writeln!(unassigned,"x,y,z,upper")?;
    for v in &mesh.vertices {
        let point=Vec3::new(v.position[0],-v.position[2],v.position[1])*100.+Vec3::from_array(mesh.center_mm);
        let normal=Vec3::new(v.normal[0],-v.normal[2],v.normal[1]).normalize_or_zero();
        let upper=v.position[1]>min+(max-min)*2./3.;
        if atlas.surface_label(v.position,v.normal,mesh.center_mm)==0 {writeln!(unassigned,"{},{},{},{}",point.x,point.y,point.z,u8::from(upper))?;}
        let mut assigned=false;
        for (i,&depth) in depths.iter().enumerate() {
            assigned |= atlas.label_at_patient((point-normal*depth).to_array())>0;
            if assigned {hits[0][i]+=1;if upper {hits[1][i]+=1;}}
        }
        counts[0]+=1;if upper {counts[1]+=1;}
    }
    for i in 0..2 {println!("{} vertices: {}; assigned at inward probe depths {:?} mm: {:?}",
        ["All brain","Upper third"][i],counts[i],depths,hits[i].map(|h|h as f32/counts[i] as f32));}
    let scene=reconstruction::reconstruct(Model::All,28.)?;
    let fit=brain_viewer_core::renderer::CameraFit::from_mesh(&scene);
    let bounds=fit.bounds().map(|v|v.to_array());
    let volume=brain_viewer_core::volume::Volume::embedded()?;
    let transform=brain_viewer_core::cutaway::SliceVolume::transform(&volume,&scene,1,volume.dims.map(|d|d as u32));
    let data=serde_json::json!({"bounds":bounds,"center_mm":scene.center_mm,"transform":transform});
    std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/atlas/view-geometry.json"),serde_json::to_string_pretty(&data)?)?;
    Ok(())
}
