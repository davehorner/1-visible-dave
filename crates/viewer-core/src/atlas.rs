//! Offline-registered anatomical labels. Runtime work is only sampling/color lookup.
use crate::{cutaway::SliceVolume, mesh::Mesh, renderer::{Camera, CameraFit}};
use anyhow::{Result, ensure};
use glam::Vec3;
use serde::Deserialize;
use std::{io::Read, sync::OnceLock};
#[path="atlas_mesh.rs"]
mod atlas_mesh;

#[derive(Deserialize)]
pub struct CharmLabel {
    pub id: Option<u16>,
    pub name: String,
    pub color: [u8; 3],
    pub voxels: usize,
}

pub fn charm_labels() -> &'static [CharmLabel] {
    static LABELS: OnceLock<Vec<CharmLabel>> = OnceLock::new();
    LABELS.get_or_init(|| serde_json::from_str(include_str!("../../../assets/charm.json"))
        .expect("embedded CHARM catalog"))
}
/// Sentinel for the combined tour/export, distinct from unassigned label zero.
pub const ALL_TOUR_STRUCTURES:u8=255;
/// Combined selection excluding the six broad tissue classes; tiny named labels remain.
pub const ALL_NO_BROAD_TISSUE:u8=254;
pub const BROAD_TISSUE_LABELS:[u8;6]=[97,98,108,109,146,147];
pub fn is_combined_tour(id:u8)->bool {matches!(id,ALL_TOUR_STRUCTURES|ALL_NO_BROAD_TISSUE)}
pub fn tour_selection_contains(selection:u8,label:u8)->bool {
    if !TOUR_REGIONS.contains(&label) {return false;}
    match selection {
        ALL_TOUR_STRUCTURES=>true,
        ALL_NO_BROAD_TISSUE=>!BROAD_TISSUE_LABELS.contains(&label),
        _=>selection==label,
    }
}
pub fn tour_selection_count(selection:u8)->usize {TOUR_REGIONS.iter().filter(|&&id|tour_selection_contains(selection,id)).count()}

/// Bilateral deep nuclei, brainstem, cortical landmarks and cerebellar lobules.
// Every nonzero registered label, including generic tissues and one-voxel regions.
pub const TOUR_REGIONS:[u8;147]=[
    105,115,100,111,106,116,101,112,102,113,103,114,107,117,
    104,1,49,7,55,17,65,48,96,2,50,125,127,118,
    119,122,124,3,51,4,52,5,53,6,54,8,56,9,
    57,10,58,11,59,12,60,18,66,21,69,29,77,30,
    78,31,79,36,84,45,93,120,121,128,130,134,136,140,
    142,13,14,15,16,19,20,22,23,24,25,26,27,28,
    32,33,34,35,37,38,39,40,41,42,43,44,46,47,
    61,62,63,64,67,68,70,71,72,73,74,75,76,80,
    81,82,83,85,86,87,88,89,90,91,92,94,95,99,
    110,123,129,131,132,133,135,137,138,139,141,143,144,145,
    97,98,108,109,126,146,147,
];

#[derive(Deserialize)]
pub struct Region {
    pub id: u8,
    pub name: String,
    pub color: [u8; 3],
}
#[derive(Deserialize)]
struct Metadata {
    dims: [usize; 3],
    spacing: [f32; 3],
    origin: [f32; 3],
    direction: [[f32; 3]; 3],
    regions: Vec<Region>,
}
pub struct Atlas {
    meta: Metadata,
    labels: Vec<u8>,
    brain_support: Vec<u8>,
}
static ATLAS: OnceLock<Result<Atlas, String>> = OnceLock::new();
impl Atlas {
    /// Native uint8 NIfTI, identical voxel-for-voxel to brain_contains().
    pub fn brain_mask_nifti() -> &'static [u8] {
        include_bytes!("../../../assets/atlas/brain-mask.nii.gz")
    }
    pub fn embedded() -> Result<&'static Self> {
        ATLAS.get_or_init(|| Self::load(false, false).map_err(|e| format!("{e:#}")))
            .as_ref().map_err(|e| anyhow::anyhow!(e.clone()))
    }
    pub fn charm() -> Result<&'static Self> {
        static CHARM: OnceLock<Result<Atlas, String>> = OnceLock::new();
        CHARM.get_or_init(|| Self::load(true, false).map_err(|e| format!("{e:#}")))
            .as_ref().map_err(|e| anyhow::anyhow!(e.clone()))
    }
    /// Only the superficial estimate needs the split fat codes.
    pub fn charm_for(index: usize) -> Result<&'static Self> {
        if index != 2 { return Self::charm(); }
        static SPLIT: OnceLock<Result<Atlas, String>> = OnceLock::new();
        SPLIT.get_or_init(|| Self::load(true, true).map_err(|e| format!("{e:#}")))
            .as_ref().map_err(|e| anyhow::anyhow!(e.clone()))
    }
    fn load(charm: bool, split_fat: bool) -> Result<Self> {
        let mut meta: Metadata = serde_json::from_str(include_str!("../../../assets/atlas/regions.json"))?;
        let compressed = if charm {
            meta.regions.truncate(1);
            for (index, item) in charm_labels().iter().enumerate() {
                let color = match item.id {
                    Some(506) => [89, 212, 255],
                    Some(511) => [209, 107, 71],
                    Some(525) => [255, 171, 31],
                    _ => item.color,
                };
                meta.regions.push(Region { id: (index + 1) as u8, name: item.name.clone(), color });
            }
            include_bytes!("../../../assets/charm.bin.gz").as_slice()
        } else {
            include_bytes!("../../../assets/atlas/labels.bin.gz").as_slice()
        };
        ensure!(meta.dims == [256, 256, 124], "Atlas grid differs from the embedded MRI");
        ensure!(meta.regions.len() <= 256 && meta.regions.iter().enumerate().all(|(i,r)| i == r.id as usize), "Invalid atlas lookup table");
        let count = meta.dims.iter().product::<usize>();
        let mut labels = Vec::with_capacity(count);
        flate2::read::GzDecoder::new(compressed)
            .take(count as u64 + 1).read_to_end(&mut labels)?;
        ensure!(labels.len() == count && labels.iter().all(|&id| (id as usize) < meta.regions.len()), "Invalid atlas labels");
        if charm && !split_fat {
            for id in &mut labels {
                if *id == 3 { *id = 4; }
            }
        }
        let packed_count=count.div_ceil(8);
        let mut brain_support=Vec::with_capacity(packed_count);
        flate2::read::GzDecoder::new(include_bytes!("../../../assets/atlas/brain-mask.bits.gz").as_slice())
            .take(packed_count as u64+1).read_to_end(&mut brain_support)?;
        ensure!(brain_support.len()==packed_count,"Invalid native brain support mask");
        ensure!(charm || labels.iter().enumerate().all(|(i,&id)|id==0 || brain_support[i/8]&(1<<(i%8))!=0),"Region outside native brain support");
        Ok(Self { meta, labels, brain_support })
    }
    pub fn brain_contains(&self,x:usize,y:usize,z:usize)->bool {
        if x>=self.meta.dims[0] || y>=self.meta.dims[1] || z>=self.meta.dims[2] {return false;}
        let i=x+self.meta.dims[0]*(y+self.meta.dims[1]*z);
        self.brain_support[i/8]&(1<<(i%8))!=0
    }
    pub fn region(&self, id: u8) -> Option<&Region> { self.meta.regions.get(id as usize) }
    pub fn palette(&self) -> [[f32; 4]; 256] {
        std::array::from_fn(|id| self.region(id as u8).map_or([0.;4], |r| [r.color[0] as f32/255.,r.color[1] as f32/255.,r.color[2] as f32/255.,1.]))
    }
    pub fn color(&self, id: u8, selected: u8) -> [f32; 3] {
        let color = self.region(id).map_or([0;3], |r|r.color).map(|v|v as f32/255.);
        if selected == 0 {color} else if selected == id {color.map(|v|v*0.7+0.3)} else {color.map(|v|v*0.55)}
    }
    pub fn label_at_voxel(&self, p: [f32;3]) -> u8 {
        if p.iter().enumerate().any(|(i,&v)| !v.is_finite() || v < -0.5 || v >= self.meta.dims[i] as f32-0.5) {return 0;}
        let p = p.map(|v|v.round().max(0.) as usize);
        self.labels[p[0]+self.meta.dims[0]*(p[1]+self.meta.dims[1]*p[2])]
    }
    pub fn label_at_patient(&self, point: [f32;3]) -> u8 {
        let delta = Vec3::from_array(point)-Vec3::from_array(self.meta.origin);
        self.label_at_voxel(std::array::from_fn(|i| {
            delta.dot(Vec3::new(self.meta.direction[0][i],self.meta.direction[1][i],self.meta.direction[2][i]))/self.meta.spacing[i]
        }))
    }
    pub fn surface_label(&self, world: [f32;3], normal: [f32;3], center: [f32;3]) -> u8 {
        let point = Vec3::new(world[0],-world[2],world[1])*100.+Vec3::from_array(center);
        let id = self.label_at_patient(point.to_array());
        if id != 0 {return id;}
        let normal = Vec3::new(normal[0],-normal[2],normal[1]).normalize_or_zero();
        // The isosurface can lie just outside the labeled voxel centers.
        self.label_at_patient((point-normal*1.5).to_array())
    }
    pub fn label_at_slice_uv(&self, volume: &SliceVolume, uv: [f32;3]) -> u8 {
        if uv.iter().any(|&v| !(0. ..=1.).contains(&v)) {return 0;}
        self.label_at_voxel(std::array::from_fn(|i| {
            (uv[i]*volume.dims[i] as f32-0.5)*(self.meta.dims[i] as f32/volume.dims[i] as f32)
        }))
    }
    /// Region at the linked slice crosshair. Without an axial cut, use the
    /// midpoint height of the two vertical cut planes as the reference point.
    pub fn label_at_cut_intersection(&self,volume:&SliceVolume,bounds:[[f32;3];2],cut:crate::cutaway::Cutaway)->u8 {
        let fraction=crate::dicom_view::positions(cut).map(|v|(v+1.)*0.5);
        let point=std::array::from_fn::<_,3,_>(|i|bounds[0][i]+(bounds[1][i]-bounds[0][i])*fraction[i]);
        let uv=volume.world_to_texture.map(|r|r[0]*point[0]+r[1]*point[1]+r[2]*point[2]+r[3]);
        self.label_at_slice_uv(volume,uv)
    }
    /// Interior anchor for each region, registered to the reslice sampler.
    /// Nearest labeled voxel to the centroid also supports concave/tiny labels.
    pub fn region_slice_points(&self,volume:&SliceVolume,ids:&[u8])->Result<Vec<[f32;3]>> {
        Ok(self.region_slice_ranges(volume, ids)?.into_iter().map(|range| range[1]).collect())
    }

    /// World-space minima, interior anchor and maxima of the labeled voxel centers.
    pub fn region_slice_ranges(&self, volume: &SliceVolume, ids: &[u8]) -> Result<Vec<[[f32; 3]; 3]>> {
        let mut selected=[false;256];for &id in ids {ensure!(id>0 && self.region(id).is_some(),"Unknown atlas region {id}");selected[id as usize]=true;}
        let mut sums=[[0f64;3];256];let mut counts=[0usize;256];
        let [nx,ny,_]=self.meta.dims;
        let voxel=|i:usize|[(i%nx) as f32,((i/nx)%ny) as f32,(i/(nx*ny)) as f32];
        for (i,&id) in self.labels.iter().enumerate() {if selected[id as usize] {
            let p=voxel(i);counts[id as usize]+=1;for axis in 0..3 {sums[id as usize][axis]+=p[axis] as f64;}
        }}
        let r=volume.world_to_texture;
        let inverse=glam::Mat4::from_cols_array_2d(&[r[0],r[1],r[2],[0.,0.,0.,1.]]).transpose().inverse();
        ensure!(inverse.is_finite(),"Invalid registered MRI transform");
        let world = |p: [f32; 3]| {
            let uv = std::array::from_fn(|axis| p[axis] / self.meta.dims[axis] as f32 + 0.5 / volume.dims[axis] as f32);
            inverse.transform_point3(Vec3::from_array(uv))
        };
        let mut low = [Vec3::splat(f32::INFINITY); 256];
        let mut high = [Vec3::splat(f32::NEG_INFINITY); 256];
        let mut nearest=[[0.;3];256];let mut distances=[f32::INFINITY;256];
        for (i,&id) in self.labels.iter().enumerate() {if selected[id as usize] {
            let id=id as usize;let p=voxel(i);
            let position = world(p);
            low[id] = low[id].min(position);
            high[id] = high[id].max(position);
            let distance=(0..3).map(|axis|(p[axis]- (sums[id][axis]/counts[id] as f64) as f32).powi(2)).sum::<f32>();
            if distance<distances[id] {distances[id]=distance;nearest[id]=p;}
        }}
        ids.iter().map(|&id| {
            ensure!(counts[id as usize]>0,"Atlas region {id} is empty");
            let i = id as usize;
            Ok([low[i].to_array(), world(nearest[i]).to_array(), high[i].to_array()])
        }).collect()
    }
    pub fn slice_labels(&self, dims: [u32;3]) -> Vec<u8> {
        let mut labels = Vec::with_capacity(dims.iter().map(|&v|v as usize).product());
        for z in 0..dims[2] {for y in 0..dims[1] {for x in 0..dims[0] {
            labels.push(self.label_at_voxel(std::array::from_fn(|i| [x,y,z][i] as f32*self.meta.dims[i] as f32/dims[i] as f32)));
        }}}
        labels
    }
    /// Orthographic ray picking against the same clipped, registered tissue
    /// occupancy used for caps. This avoids scanning millions of triangles on
    /// the UI thread, and respects opaque skin and removed quarter geometry.
    pub fn pick(&self, mesh: &Mesh, volume: &SliceVolume, fit: CameraFit, camera: Camera, aspect: f32, anchor: [f32;2]) -> u8 {
        let (origin, direction) = fit.screen_ray(camera,aspect,anchor);
        let bounds = fit.bounds();
        let mut near = 0f32;
        let mut far = 30f32;
        for i in 0..3 {
            if direction[i].abs()<1e-7 {
                if origin[i]<bounds[0][i] || origin[i]>bounds[1][i] {return 0;}
            } else {
                let a=(bounds[0][i]-origin[i])/direction[i];
                let b=(bounds[1][i]-origin[i])/direction[i];
                near=near.max(a.min(b)); far=far.min(a.max(b));
            }
        }
        if near>far {return 0;}
        let duv = volume.world_to_texture.map(|r|Vec3::new(r[0],r[1],r[2]).dot(direction));
        let speed=(0..3).map(|i|duv[i].abs()*volume.dims[i] as f32).fold(0f32,f32::max);
        let step=(0.45/speed.max(0.001)).clamp(0.001,0.05);
        let cut=camera.slice.unwrap_or_default();
        let planes=cut.planes(bounds);
        let signs=cut.quarter.signs();
        let height=cut.height.map(|v|bounds[0].y+(bounds[1].y-bounds[0].y)*(v+1.)*0.5);
        let mut t=near;
        while t<=far {
            let p=origin+direction*t;
            if camera.slice.is_some() && ((p.x-planes[0])*signs[0]>0. && (p.z-planes[1])*signs[1]>0. || height.is_some_and(|h|p.y>h)) {t+=step;continue;}
            let uv=volume.world_to_texture.map(|r|r[0]*p.x+r[1]*p.y+r[2]*p.z+r[3]);
            if uv.iter().all(|v|(0. ..=1.).contains(v)) {
                let xyz=std::array::from_fn::<_,3,_>(|i|(uv[i]*volume.dims[i] as f32-0.5).round().clamp(0.,(volume.dims[i]-1) as f32) as usize);
                let i=(xyz[0]+volume.dims[0] as usize*(xyz[1]+volume.dims[1] as usize*xyz[2]))*4;
                if volume.voxels[i+1..i+4].iter().any(|&v|v>=128) {return self.label_at_slice_uv(volume,uv);}
            }
            t+=step;
        }
        let _=mesh;
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animated_cut_intersection_tracks_regions_instead_of_retaining_a_tapped_name() {
        let atlas=Atlas::embedded().unwrap();
        let volume=SliceVolume {dims:[256,256,124],voxels:vec![],world_to_texture:[
            [1./256.,0.,0.,0.5/256.],[0.,1./256.,0.,0.5/256.],[0.,0.,1./124.,0.5/124.]]};
        let bounds=[[0.;3],[255.,255.,123.]];
        let mut regions=std::collections::HashSet::new();
        for x in (0..256).step_by(4) {
            let cut=crate::cutaway::Cutaway {offset:[2.*x as f32/255.-1.,2.*62./123.-1.],height:Some(2.*120./255.-1.),..Default::default()};
            let id=atlas.label_at_cut_intersection(&volume,bounds,cut);
            assert_eq!(id,atlas.label_at_voxel([x as f32,120.,62.]));
            regions.insert(id);
        }
        assert!(regions.len()>5,"The sweep must visit multiple anatomical regions");
    }
    #[test]
    fn upper_brain_surface_uses_registered_anatomical_support() {
        let mesh=crate::reconstruction::reconstruct_preview(crate::Model::Tissue,28.).unwrap();
        let atlas=Atlas::embedded().unwrap();
        let lo=mesh.vertices.iter().map(|v|v.position[1]).fold(f32::INFINITY,f32::min);
        let hi=mesh.vertices.iter().map(|v|v.position[1]).fold(f32::NEG_INFINITY,f32::max);
        let upper:Vec<_>=mesh.vertices.iter().filter(|v|v.position[1]>lo+(hi-lo)*2./3.).collect();
        let assigned=upper.iter().filter(|v|atlas.surface_label(v.position,v.normal,mesh.center_mm)!=0).count();
        assert!(assigned as f32/upper.len() as f32>0.95,"Upper surface must agree with atlas support: {assigned}/{}",upper.len());
    }
    #[test]
    fn frontal_cortex_at_reported_axial_level_is_not_extracted_away() {
        let atlas=Atlas::embedded().unwrap();
        // MRI tissue inside the frontal gyri at native Y=45. The earlier ITK
        // mask excluded all three, despite high-signal tissue on the scan.
        for [x,y,z] in [[105,45,52],[110,45,67],[114,45,57]] {
            assert!(atlas.brain_contains(x,y,z),"Frontal tissue excluded at {x},{y},{z}");
            assert_ne!(atlas.label_at_voxel([x as f32,y as f32,z as f32]),0,"Frontal tissue unassigned at {x},{y},{z}");
        }
    }
    #[test]
    fn picking_respects_opaque_tissue_and_exposed_cut_surface() {
        let mut labels=vec![0;27]; labels[13]=145;
        let a=Atlas {meta:Metadata {dims:[3;3],spacing:[1.;3],origin:[0.;3],direction:[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],regions:vec![]},labels,brain_support:vec![255;4]};
        let mesh=Mesh {vertices:[[-1.;3],[1.;3]].map(|position|crate::mesh::Vertex {position,normal:[0.,1.,0.],color:[1.;3],layer:0.}).to_vec(),indices:vec![],dimensions_mm:[200.;3],center_mm:[0.;3]};
        let fit=CameraFit::from_mesh(&mesh);
        let volume=SliceVolume {dims:[3;3],voxels:[100,255,0,0].repeat(27),world_to_texture:[[0.5,0.,0.,0.5],[0.,0.5,0.,0.5],[0.,0.,0.5,0.5]]};
        let camera=Camera {yaw:0.,pitch:std::f32::consts::FRAC_PI_2,slice:None,cutaway_percent:0.,..Default::default()};
        assert_eq!(a.pick(&mesh,&volume,fit,camera,1.,[0.;2]),0,"Opaque exterior must prevent selecting hidden brain");
        let cut=crate::cutaway::Cutaway {height:Some(0.),..Default::default()};
        assert_eq!(a.pick(&mesh,&volume,fit,Camera {slice:Some(cut),..camera},1.,[0.;2]),145,"Exposed center must return its full 8-bit region ID");
        assert_eq!(a.pick(&mesh,&volume,fit,camera,1.,[5.;2]),0);
    }
    #[test]
    fn registered_geometry_and_region_ids_match_the_embedded_dicom() {
        let a=Atlas::embedded().unwrap(); let v=crate::volume::Volume::embedded().unwrap();
        assert_eq!(a.meta.dims,v.dims); assert_eq!(a.meta.spacing,v.spacing);
        assert_eq!(a.meta.origin,v.origin.to_array());
        for (i,d) in [v.column_direction,v.row_direction,v.normal].iter().enumerate() {
            assert_eq!(d.to_array(),[a.meta.direction[0][i],a.meta.direction[1][i],a.meta.direction[2][i]]);
        }
        assert_eq!(a.meta.regions.len(),148);
        let mut counts=[0usize;256]; for &id in &a.labels {counts[id as usize]+=1;}
        assert!(counts[1..].iter().sum::<usize>()>500_000);
        assert!(a.meta.regions.iter().any(|r|r.name=="Left Hippocampus" && counts[r.id as usize]>100));
        assert!(counts[118..146].iter().sum::<usize>()>100_000,"Cerebellar labels must cover native brain voxels");
        assert!(a.meta.regions.iter().any(|r|r.id>127 && r.name.starts_with("Cerebellum") && counts[r.id as usize]>100));
        assert_eq!(a.region(146).unwrap().name,"White matter (native MRI segmentation)");
        assert!(counts[146]>0,"Native white matter must fill previously unassigned voxels");
        assert_eq!(a.region(147).unwrap().name,"Cortical gray matter (native MRI segmentation)");
        assert!(counts[147]>0);
        for p in [[40.,70.,60.],[120.,130.,50.],[190.,150.,80.]] {
            let patient=v.patient_position(Vec3::from_array(p)*Vec3::from_array(v.spacing));
            assert_eq!(a.label_at_voxel(p),a.label_at_patient(patient.to_array()));
        }
        assert_eq!(a.label_at_voxel([-1.,0.,0.]),0);
    }
    #[test]
    fn preview_atlas_voxels_sample_the_same_native_positions() {
        let a=Atlas::embedded().unwrap(); let dims=[128,128,62]; let labels=a.slice_labels(dims);
        for [x,y,z] in [[20usize,30,40],[64,64,31],[90,50,25]] {
            let v=SliceVolume {dims,voxels:vec![],world_to_texture:[[0.;4];3]};
            let uv=[(x as f32+0.5)/128.,(y as f32+0.5)/128.,(z as f32+0.5)/62.];
            let id=a.label_at_voxel([x as f32*2.,y as f32*2.,z as f32*2.]);
            assert_eq!(labels[x+128*(y+128*z)],id); assert_eq!(a.label_at_slice_uv(&v,uv),id);
        }
    }
}
