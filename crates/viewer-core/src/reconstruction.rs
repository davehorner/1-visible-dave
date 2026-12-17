use crate::{
    mesh::{Mesh, Model},
    segmentation::{self, BrainMask},
    volume::Volume,
};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use std::sync::OnceLock;

struct Dataset {
    volume: &'static Volume,
    mask: BrainMask,
    skin: OnceLock<Vec<f32>>,
    skull: OnceLock<segmentation::SkullSegmentation>,
}
static RAW: OnceLock<Result<Volume,String>> = OnceLock::new();
fn raw_volume() -> Result<&'static Volume> {
    RAW.get_or_init(|| Volume::embedded().map_err(|e|format!("{e:#}"))).as_ref().map_err(|e|anyhow::anyhow!(e.clone()))
}
static DATA: OnceLock<Result<Dataset, String>> = OnceLock::new();
fn dataset() -> Result<&'static Dataset> {
    DATA.get_or_init(|| {
        let volume = raw_volume().map_err(|e|format!("{e:#}"))?;
        let mask = segmentation::extract(&volume);
        Ok(Dataset {
            volume,
            mask,
            skin: OnceLock::new(),
            skull: OnceLock::new(),
        })
    })
    .as_ref()
    .map_err(|e| anyhow::anyhow!(e.clone()))
}
pub fn reconstruct(model: Model, threshold_percent: f32) -> Result<Mesh> {
    reconstruct_sampled(model, threshold_percent, 1)
}
/// Lower-memory live display only; STL export continues to use reconstruct().
pub fn reconstruct_preview(model: Model, threshold_percent: f32) -> Result<Mesh> {
    reconstruct_sampled(model, threshold_percent, 2)
}

/// Intensity-only slices, independent of segmentation and surface reconstruction.
pub fn dicom_preview() -> Result<(crate::cutaway::SliceVolume, [[f32;3];2])> {
    let v=raw_volume()?;
    let step=2;
    let dims=v.dims.map(|n|n.div_ceil(step) as u32);
    let mut voxels=Vec::with_capacity(dims.iter().map(|&n|n as usize).product::<usize>()*4);
    for z in (0..v.dims[2]).step_by(step) {for y in (0..v.dims[1]).step_by(step) {for x in (0..v.dims[0]).step_by(step) {
        let i=x+v.dims[0]*(y+v.dims[1]*z);
        voxels.extend_from_slice(&[(v.values[i]/176.*255.).clamp(0.,255.).round() as u8,0,0,0]);
    }}}
    let mesh=Mesh {vertices:vec![],indices:vec![],dimensions_mm:[0.;3],center_mm:[0.;3]};
    let mut bounds=[[f32::INFINITY;3],[f32::NEG_INFINITY;3]];
    for x in [0.,(v.dims[0]-1) as f32*v.spacing[0]] {for y in [0.,(v.dims[1]-1) as f32*v.spacing[1]] {for z in [0.,(v.dims[2]-1) as f32*v.spacing[2]] {
        let p=v.patient_position(Vec3::new(x,y,z))/100.;
        let world=[p.x,p.z,-p.y];
        for axis in 0..3 {bounds[0][axis]=bounds[0][axis].min(world[axis]);bounds[1][axis]=bounds[1][axis].max(world[axis]);}
    }}}
    Ok((crate::cutaway::SliceVolume {dims,voxels,world_to_texture:crate::cutaway::SliceVolume::transform(v,&mesh,step,dims)},bounds))
}

/// Build the registered cap texture in the reconstruction worker, never on the UI thread.
pub fn slice_volume(mesh: &Mesh, threshold: f32, preview: bool) -> Result<crate::cutaway::SliceVolume> {
    let data = dataset()?;
    let anatomy=crate::atlas::Atlas::embedded()?;
    let v = &data.volume;
    let skin = data.skin.get_or_init(|| segmentation::skin_surface(v, &data.mask));
    let skull = data.skull.get_or_init(|| segmentation::segment_skull(v, &data.mask));
    let step = if preview { 2 } else { 1 };
    let dims = v.dims.map(|n| n.div_ceil(step) as u32);
    let mut voxels = Vec::with_capacity(dims.iter().map(|&n|n as usize).product::<usize>() * 4);
    for z in (0..v.dims[2]).step_by(step) {
        for y in (0..v.dims[1]).step_by(step) {
            for x in (0..v.dims[0]).step_by(step) {
                let i=x+v.dims[0]*(y+v.dims[1]*z);
                let s=x/2+data.mask.dims[0]*(y/2+data.mask.dims[1]*z);
                voxels.extend_from_slice(&[
                    (v.values[i]/176.*255.).clamp(0.,255.).round() as u8,
                    (skin[s]*255.).clamp(0.,255.).round() as u8,
                    if skull.values[i] {255} else {0},
                    if anatomy.brain_contains(x,y,z) && v.values[i]>=176.*threshold/100. {255} else {0},
                ]);
            }
        }
    }
    Ok(crate::cutaway::SliceVolume {dims,voxels,world_to_texture:crate::cutaway::SliceVolume::transform(v,mesh,step,dims)})
}
fn reconstruct_sampled(model: Model, threshold_percent: f32, step: usize) -> Result<Mesh> {
    if let Model::AtlasRegion(id)=model {return crate::atlas::Atlas::embedded()?.tour_mesh(id);}
    ensure!(
        (5. ..=80.).contains(&threshold_percent),
        "Surface threshold must be between 5 and 80 percent"
    );
    if model == Model::All {
        return Ok(Mesh::integrated(vec![
            (
                reconstruct_sampled(Model::Tissue, threshold_percent, step)?,
                0.,
            ),
            (
                reconstruct_sampled(Model::Skull, threshold_percent, step)?,
                2.,
            ),
            (
                reconstruct_sampled(Model::Skin, threshold_percent, step)?,
                1.,
            ),
        ]));
    }
    reconstruct_single(model, threshold_percent, None, step, None)?
        .context("No surface at this threshold")
}

/// Shared plane locations for the GPU preview and the capped scene export.
/// Zero shows complete outer layers; 100 removes both outer layers entirely.
pub fn cutaway_planes(percent: f32, half_width: f32) -> [f32; 2] {
    let p = percent.clamp(0., 100.) / 100.;
    if p <= 0. {
        return [half_width + 0.001; 2];
    }
    if p >= 1. {
        return [-half_width - 0.001; 2];
    }
    let stagger = (std::f32::consts::PI * p).sin();
    [p + 0.20 * stagger, p - 0.08 * stagger].map(|f| half_width * (1. - 2. * f))
}

/// Reconstruct closed solid intersections, rather than discarding STL triangles.
/// Skin and skull receive the same staggered cuts used by the preview; brain is whole.
pub fn reconstruct_scene(scene: &Mesh, threshold: f32, percent: f32) -> Result<Mesh> {
    ensure!(
        (0. ..=100.).contains(&percent),
        "Cutaway must be between 0 and 100 percent"
    );
    ensure!(
        (5. ..=80.).contains(&threshold),
        "Surface threshold must be between 5 and 80 percent"
    );
    if percent == 0. {
        return Ok(scene.clone());
    }
    let mut layers = vec![(reconstruct(Model::Tissue, threshold)?, 0.)];
    if percent < 100. {
        let cuts = cutaway_planes(percent, scene.dimensions_mm[0] / 200.);
        for (model, layer, cut) in [(Model::Skin, 1., cuts[0]), (Model::Skull, 2., cuts[1])] {
            let patient_x = scene.center_mm[0] + cut * 100.;
            if let Some(mesh) = reconstruct_single(model, threshold, Some(patient_x), 1, None)? {
                layers.push((mesh, layer));
            }
        }
    }
    Ok(Mesh::integrated(layers))
}

#[derive(Clone,Copy)]
struct QuarterClip {cut:crate::cutaway::Cutaway,bounds:[Vec3;2],center:Vec3,planes:[Option<(usize,f32,f32)>;2]}
impl QuarterClip {
    fn distance(self,patient:Vec3)->f32 {
        let p=(patient-self.center)/100.;
        let world=Vec3::new(p.x,p.z,-p.y);
        if self.planes[0].is_some() {
            return self.planes.into_iter().flatten().map(|(axis,limit,sign)|(limit-world[axis])*sign).fold(f32::INFINITY,f32::min)*10.;
        }
        let planes=self.cut.planes(self.bounds);
        let signs=self.cut.quarter.signs();
        let mut keep=((planes[0]-world.x)*signs[0]).max((planes[1]-world.z)*signs[1]);
        if let Some(height)=self.cut.height {
            let y=self.bounds[0].y+(self.bounds[1].y-self.bounds[0].y)*(height+1.)*0.5;
            keep=keep.min(y-world.y);
        }
        keep*10.
    }
}
/// Rebuild capped, full-resolution intersections through every visible layer.
pub fn reconstruct_quarter(scene:&Mesh,threshold:f32,cut:crate::cutaway::Cutaway)->Result<Mesh> {
    ensure!((5. ..=80.).contains(&threshold),"Surface threshold must be between 5 and 80 percent");
    ensure!(cut.offset.iter().chain(cut.height.iter()).all(|p|p.is_finite() && (-0.98..=0.98).contains(p)),"Invalid quarter cut position");
    let bounds=scene.vertices.iter().fold([Vec3::splat(f32::INFINITY),Vec3::splat(f32::NEG_INFINITY)],|[lo,hi],v|{let p=Vec3::from_array(v.position);[lo.min(p),hi.max(p)]});
    let clip=QuarterClip {cut,bounds,center:Vec3::from_array(scene.center_mm),planes:[None;2]};
    let mut layers=Vec::new();
    for (model,layer) in [(Model::Tissue,0.),(Model::Skull,2.),(Model::Skin,1.)] {
        if let Some(mesh)=reconstruct_single(model,threshold,None,1,Some(clip))? {layers.push((mesh,layer));}
    }
    ensure!(!layers.is_empty(),"The selected cuts remove the entire model");
    Ok(Mesh::integrated(layers))
}
/// Reconstruct capped planar intersections directly from the MRI scalar field.
/// Plane limits are renderer-world millimeters relative to `center_mm`; positive
/// sign keeps coordinates below the plane, negative keeps coordinates above it.
pub fn reconstruct_planar(model:Model,threshold:f32,center_mm:[f32;3],planes:&[(usize,f32,f32)],preview:bool)->Result<Option<Mesh>> {
    ensure!((5. ..=80.).contains(&threshold),"Surface threshold must be between 5 and 80 percent");
    ensure!(matches!(model,Model::Skin|Model::Skull|Model::Tissue),"Planar export requires an anatomical surface");
    ensure!(!planes.is_empty()&&planes.len()<=2,"Expected one or two clipping planes");
    ensure!(center_mm.iter().all(|v|v.is_finite())&&planes.iter().all(|&(axis,limit,sign)|axis<3&&limit.is_finite()&&matches!(sign,1.0|-1.0)),"Invalid physical clipping plane");
    let mut normalized=[None;2];for (i,&(axis,limit,sign)) in planes.iter().enumerate(){normalized[i]=Some((axis,limit/100.,sign));}
    let clip=QuarterClip {cut:Default::default(),bounds:[Vec3::ZERO;2],center:Vec3::from_array(center_mm),planes:normalized};
    reconstruct_single(model,threshold,None,if preview {2}else{1},Some(clip))
}
fn reconstruct_single(
    model: Model,
    threshold_percent: f32,
    cut_x_mm: Option<f32>,
    step: usize,
    quarter: Option<QuarterClip>,
) -> Result<Option<Mesh>> {
    let data = dataset()?;
    let anatomy=crate::atlas::Atlas::embedded()?;
    let v = &data.volume;
    let outer = matches!(model, Model::Skin);
    let base_dims = if outer { data.mask.dims } else { v.dims };
    let [nx, ny, nz] = base_dims.map(|n| n.div_ceil(step));
    let d = [nx + 2, ny + 2, nz + 2];
    let skin = if outer {
        Some(
            data.skin
                .get_or_init(|| segmentation::skin_surface(v, &data.mask)),
        )
    } else {
        None
    };
    let skull = if model == Model::Skull {
        Some(
            data.skull
                .get_or_init(|| segmentation::segment_skull(v, &data.mask)),
        )
    } else {
        None
    };
    let iso = if model == Model::Tissue {
        176. * threshold_percent / 100.
    } else {
        0.5
    };
    let [mut sx, mut sy, sz] = v.spacing.map(|spacing| spacing * step as f32);
    if outer {
        sx *= 2.;
        sy *= 2.;
    }
    // MC visits X, then Y, then Z. Stream one X cell at a time in that
    // same order, retaining just two scalar planes and one slab's triangle soup.
    let mut mc = mcubes::MarchingCubes::new(
        (2, d[1], d[2]),
        (sx, sy, sz),
        (1., 1., 1.),
        lin_alg::f32::Vec3::new_zero(),
        vec![0.; 2 * d[1] * d[2]],
        iso,
    )?;
    let mut chunks = (0..d[0] - 1)
        .map(|slab| {
            mc.values.fill(0.);
            for z in 0..nz {
                for y in 0..ny {
                    for local_x in 0..2 {
                        let padded_x = slab + local_x;
                        if padded_x == 0 || padded_x > nx {
                            continue;
                        }
                        let x = padded_x - 1;
                        let [xx, yy, zz] = [x, y, z].map(|n| n * step);
                        let i = xx + base_dims[0] * (yy + base_dims[1] * zz);
                        let mut value = match model {
                            Model::Skull => {
                                if skull.unwrap().values[i] {
                                    1.
                                } else {
                                    0.
                                }
                            }
                            Model::Skin => skin.unwrap()[i],
                            Model::Tissue if anatomy.brain_contains(xx, yy, zz) => v.values[i],
                            Model::BrainMask if data.mask.contains(xx, yy, zz) => 1.,
                            _ => 0.,
                        };
                        if let Some(clip)=quarter {
                            let patient=v.patient_position(Vec3::new(x as f32*sx,y as f32*sy,z as f32*sz));
                            value=iso+(value-iso).min(clip.distance(patient));
                        }
                        if let Some(cut) = cut_x_mm {
                            let patient_x = v
                                .patient_position(Vec3::new(
                                    x as f32 * sx,
                                    y as f32 * sy,
                                    z as f32 * sz,
                                ))
                                .x;
                            value = iso + (value - iso).min((cut - patient_x) * 0.1);
                        }
                        mc.values[local_x + 2 * ((y + 1) + d[1] * (z + 1))] = value;
                    }
                }
            }
            mc.offset = lin_alg::f32::Vec3::new(slab as f32 * sx, 0., 0.);
            let generated = mc.generate(mcubes::MeshSide::OutsideOnly);
            let points = generated
                .vertices
                .into_iter()
                .map(|p| {
                    v.patient_position(Vec3::new(p.posit.x - sx, p.posit.y - sy, p.posit.z - sz))
                        .to_array()
                })
                .collect();
            (
                points,
                generated.indices.into_iter().map(|i| i as u32).collect(),
            )
        })
        .filter(|(_, indices): &(Vec<[f32; 3]>, Vec<u32>)| !indices.is_empty())
        .peekable();
    if chunks.peek().is_none() {
        return Ok(None);
    }
    let mut mesh = Mesh::from_geometry_chunks(chunks, model == Model::Skull || cut_x_mm.is_some() || quarter.is_some())?;
    let color = match model {
        Model::Skin => [0.72, 0.43, 0.32],
        Model::Skull => [0.92, 0.80, 0.51],
        _ => [0.83, 0.84, 0.87],
    };
    for vertex in &mut mesh.vertices {
        vertex.color = color;
    }
    Ok(Some(mesh))
}

#[cfg(test)]
mod tests {
    #[test]
    fn planar_print_intersections_close_porous_skull_in_physical_coordinates() {
        use super::*;
        let reference=reconstruct_preview(Model::All,28.).unwrap();
        let mesh=reconstruct_planar(Model::Skull,28.,reference.center_mm,&[(0,0.,1.),(2,0.,1.)],true).unwrap().unwrap();
        let mut edges=std::collections::HashMap::new();
        for face in mesh.indices.chunks_exact(3) {for (a,b) in [(face[0],face[1]),(face[1],face[2]),(face[2],face[0])] {if a!=b {*edges.entry(if a<b{(a,b)}else{(b,a)}).or_insert(0)+=1;}}}
        assert!(edges.values().all(|&n|n==2));
        for vertex in &mesh.vertices {
            let x=vertex.position[0]*100.+mesh.center_mm[0]-reference.center_mm[0];
            let z=vertex.position[2]*100.-mesh.center_mm[1]+reference.center_mm[1];
            assert!(x<=0.01&&z<=0.01,"Capped mesh crossed its physical clipping planes");
        }
    }
    use super::*;
    #[test]
    fn phone_preview_reduces_geometry_and_preserves_physical_scene_scale() {
        let full = reconstruct(Model::All, 28.).unwrap();
        let preview = reconstruct_preview(Model::All, 28.).unwrap();
        assert!(preview.indices.len() < full.indices.len() / 2);
        assert!(preview.indices.len() > full.indices.len() / 20);
        for axis in 0..3 {
            assert!((preview.dimensions_mm[axis] - full.dimensions_mm[axis]).abs() < 6.);
            assert!((preview.center_mm[axis] - full.center_mm[axis]).abs() < 4.);
        }
        for layer in [0., 1., 2.] {
            assert!(preview.vertices.iter().any(|v| v.layer == layer));
        }
        // Preview generation must never change native export sampling or its cache.
        assert_eq!(reconstruct(Model::Tissue, 28.).unwrap().indices.len() / 3, 1_188_324);
        println!("Full scene: {}; phone preview: {} triangles", full.indices.len() / 3, preview.indices.len() / 3);
    }
    #[test]
    fn intensity_preview_produces_three_slices_without_surface_geometry() {
        let (volume,bounds)=dicom_preview().unwrap();
        volume.validate().unwrap();
        assert!(volume.voxels.chunks_exact(4).all(|p|p[1..]==[0,0,0]));
        for axis in 0..3 {
            assert!(bounds[1][axis]>bounds[0][axis]);
            let image=crate::dicom_view::reslice(&volume,bounds,axis,Default::default());
            assert!(image.rgba.chunks_exact(4).filter(|p|p[0]>20 && p[0]==p[1]).count()>1000);
        }
    }
    #[test]
    fn quarter_exports_are_closed_and_keep_all_layers() {
        use std::collections::HashMap;
        use crate::cutaway::{Cutaway, Quarter};
        let full = reconstruct(Model::All, 28.).unwrap();
        for quarter in Quarter::ALL {
            let cut = reconstruct_quarter(&full, 28., Cutaway { quarter, height: Some(0.1), offset: [0.13,-0.07], ..Default::default() }).unwrap();
            for layer in [0.,1.,2.] {
                let mut edges = HashMap::<(u32,u32),usize>::new();
                let mut count=0;
                for face in cut.indices.chunks_exact(3).filter(|f|cut.vertices[f[0] as usize].layer==layer) {
                    count+=1;
                    for (a,b) in [(face[0],face[1]),(face[1],face[2]),(face[2],face[0])] {
                        *edges.entry((a.min(b),a.max(b))).or_default()+=1;
                    }
                }
                assert!(count>100, "Missing layer {layer} for {quarter:?}");
                assert_eq!(edges.values().filter(|&&n|n==1).count(),0,"Open layer {layer} for {quarter:?}");
            }
            assert_eq!(Mesh::from_stl(&cut.stl_bytes()).unwrap().indices.len(),cut.indices.len());
        }
    }
    #[test]
    fn scene_cutaway_exports_capped_layers_and_preserves_brain() {
        use std::collections::HashMap;
        let full = reconstruct(Model::All, 28.).unwrap();
        let closed = reconstruct_scene(&full, 28., 0.).unwrap();
        assert_eq!(closed.indices.len(), full.indices.len());
        let brain_only = reconstruct_scene(&full, 28., 100.).unwrap();
        assert!(brain_only.vertices.iter().all(|v| v.layer == 0.));
        let brain_count = full
            .indices
            .chunks_exact(3)
            .filter(|f| full.vertices[f[0] as usize].layer == 0.)
            .count();
        assert_eq!(brain_only.indices.len() / 3, brain_count);
        let cut = reconstruct_scene(&full, 28., 50.).unwrap();
        let cuts = cutaway_planes(50., full.dimensions_mm[0] / 200.);
        for (layer, plane) in [(1., cuts[0]), (2., cuts[1])] {
            let patient_plane = full.center_mm[0] + plane * 100.;
            let mut caps = 0;
            let mut edges = HashMap::<(u32, u32), u32>::new();
            for face in cut
                .indices
                .chunks_exact(3)
                .filter(|f| cut.vertices[f[0] as usize].layer == layer)
            {
                let p: Vec<_> = face
                    .iter()
                    .map(|&i| cut.vertices[i as usize].position[0] * 100. + cut.center_mm[0])
                    .collect();
                assert!(p.iter().all(|&x| x <= patient_plane + 0.001));
                if p.iter().all(|&x| (x - patient_plane).abs() < 0.001) {
                    caps += 1;
                }
                for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
                    *edges.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
            assert!(caps > 100, "Missing cap triangles for layer {layer}");
            let open = edges.values().filter(|&&count| count == 1).count();
            assert_eq!(open, 0, "Open boundary edges in capped layer {layer}");
        }
        let serialized = Mesh::from_stl(&cut.stl_bytes()).unwrap();
        assert_eq!(serialized.indices.len(), cut.indices.len());
        assert!(reconstruct_scene(&full, 28., -1.).is_err());
        assert!(reconstruct_scene(&full, 28., 101.).is_err());
    }
    #[test]
    fn skull_reconstructs_from_embedded_mri_at_native_scale() {
        let mesh = reconstruct(Model::Skull, 28.).unwrap();
        assert!(mesh.indices.len() / 3 > 100_000);
        let data = dataset().unwrap();
        let skull = data.skull.get().unwrap();
        assert_eq!(skull.values.len(), data.volume.values.len());
        assert!(skull.skull_threshold.is_finite() && skull.skull_threshold > 0.);
        for z in 0..data.volume.dims[2] {
            for y in 0..data.volume.dims[1] {
                for x in 0..data.volume.dims[0] {
                    let i = x + data.volume.dims[0] * (y + data.volume.dims[1] * z);
                    if data.mask.contains(x, y, z) {
                        assert!(!skull.values[i]);
                    }
                }
            }
        }
        let imported = Mesh::from_stl(&mesh.stl_bytes()).unwrap();
        assert_eq!(imported.indices.len(), mesh.indices.len());
        for (a, b) in imported.dimensions_mm.into_iter().zip(mesh.dimensions_mm) {
            assert!((a - b).abs() < 0.001);
        }
    }
    #[test]
    fn query_flags_select_separate_layers_and_default_to_integrated() {
        for (query, model) in [
            ("", Model::All),
            ("?skin", Model::Skin),
            ("?skull", Model::Skull),
            ("?skull=experimental", Model::Skull),
            ("?brain", Model::Tissue),
            ("?mask", Model::BrainMask),
            ("?mask&skin", Model::Skin),
            ("?brain&other=1", Model::Tissue),
            ("?other=skin", Model::All),
            ("?skin&brain", Model::All),
        ] {
            assert_eq!(Model::from_query(query), model);
        }
        assert_eq!(Model::All.export_model(), Model::All);
        assert_eq!(Model::BrainMask.export_model(), Model::Tissue);
        assert_eq!(Model::Skin.export_model(), Model::Skin);
        assert!(
            Model::Skull
                .export_filename(28.)
                .contains("skull-mri-life-size-mm")
        );
    }
    #[test]
    fn integrated_layers_keep_patient_registration_and_complete_export_geometry() {
        let all = reconstruct(Model::All, 28.).unwrap();
        assert_eq!(
            all.indices.len() / 3,
            2_172_712,
            "Native-resolution scene geometry changed"
        );
        // The most anterior 5 mm of skin includes the protruding nose. The
        // default lateral cut must keep that skin instead of bisecting it.
        let front = all
            .vertices
            .iter()
            .filter(|v| v.layer == 1.)
            .map(|v| v.position[2])
            .fold(f32::NEG_INFINITY, f32::max);
        let plane = cutaway_planes(
            crate::Camera::default().cutaway_percent,
            all.dimensions_mm[0] / 200.,
        )[0];
        let nose: Vec<_> = all
            .vertices
            .iter()
            .filter(|v| v.layer == 1. && v.position[2] > front - 0.05)
            .collect();
        assert!(!nose.is_empty());
        assert!(
            nose.iter().all(|v| v.position[0] <= plane),
            "Default cut removes the nose"
        );
        let mut count = 0;
        for (model, layer) in [(Model::Tissue, 0.), (Model::Skin, 1.), (Model::Skull, 2.)] {
            let mesh = reconstruct(model, 28.).unwrap();
            count += mesh.indices.len();
            let selected: Vec<_> = all.vertices.iter().filter(|v| v.layer == layer).collect();
            assert_eq!(selected.len(), mesh.vertices.len());
            for (combined, original) in selected.into_iter().zip(&mesh.vertices) {
                let patient = |v: &crate::mesh::Vertex, center: [f32; 3]| {
                    Vec3::new(
                        v.position[0] * 100. + center[0],
                        -v.position[2] * 100. + center[1],
                        v.position[1] * 100. + center[2],
                    )
                };
                assert!(
                    (patient(combined, all.center_mm) - patient(original, mesh.center_mm)).length()
                        < 0.001
                );
            }
            let roundtrip = Mesh::from_stl(&mesh.stl_bytes()).unwrap();
            assert_eq!(roundtrip.indices.len(), mesh.indices.len());
        }
        assert_eq!(all.indices.len(), count);
    }
    #[test]
    fn local_reconstruction_round_trips_to_a_life_size_stl() {
        let mesh = reconstruct(Model::Tissue, 28.).unwrap();
        assert_eq!(
            mesh.indices.len() / 3,
            1_188_324,
            "Native-resolution brain detail changed"
        );
        assert!(mesh.indices.len() / 3 > 100_000);
        for (extent, range) in
            mesh.dimensions_mm
                .into_iter()
                .zip([120. ..160., 160. ..205., 135. ..185.])
        {
            assert!(range.contains(&extent), "Unexpected brain extent: {extent}");
        }
        let exported = Mesh::from_stl(&mesh.stl_bytes()).unwrap();
        assert_eq!(exported.indices.len(), mesh.indices.len());
        for (a, b) in exported.dimensions_mm.into_iter().zip(mesh.dimensions_mm) {
            assert!((a - b).abs() < 0.001);
        }
    }
}
