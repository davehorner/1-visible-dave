//! Chamber 03 spends time on every registered named atlas structure.
use super::{scene,slicing::Slices};
use brain_viewer_core::{atlas::{Atlas,TOUR_REGIONS,ALL_NO_BROAD_TISSUE,BROAD_TISSUE_LABELS,tour_selection_contains},cutaway::SliceVolume};
use std::sync::OnceLock;
pub const SECONDS_PER_REGION:f32=4.;
pub const START:f32=32.;
pub const COUNT:usize=TOUR_REGIONS.len()-BROAD_TISSUE_LABELS.len();
pub const END:f32=START+COUNT as f32*SECONDS_PER_REGION;
const EXTRA:f32=END-42.;
pub fn ids()->impl Iterator<Item=u8> {TOUR_REGIONS.into_iter().filter(|&id|tour_selection_contains(ALL_NO_BROAD_TISSUE,id))}
pub fn duration(chamber:usize)->f32 {if chamber==super::classic::CHARM {return super::classic::CHARM_STEP*(brain_viewer_core::atlas::charm_labels().len()+1) as f32;}if chamber==super::classic::SUPERNOVA {return super::supernova::DURATION;}if chamber==super::classic::ORIGINAL {return super::classic::DURATION;}scene::DURATION+if chamber==1 {EXTRA}else{0.}}
pub fn phase_start(chamber:usize,phase:usize)->f32 {if chamber==super::classic::CHARM {return super::classic::CHARM_STEP*phase as f32;}if chamber==super::classic::SUPERNOVA {return super::supernova::PHASE_STARTS[phase];}if chamber==super::classic::ORIGINAL {return super::classic::PHASE_STARTS[phase];}scene::PHASE_STARTS[phase]+if chamber==1 && phase>=3 {EXTRA}else{0.}}
pub fn scene_time(chamber:usize,time:f32)->f32 {
    if chamber==super::classic::SUPERNOVA {return super::supernova::time(time)/super::supernova::DURATION*scene::DURATION;}
    if chamber!=1 {return time;}
    let time=time.rem_euclid(duration(chamber));
    if time<START {time}else if time<END {41.99}else{time-EXTRA}
}
pub fn step(time:f32)->Option<(usize,f32)> {
    if !(START..END).contains(&time) {return None;}
    let step=(time-START)/SECONDS_PER_REGION;Some((step.floor() as usize,step.fract()*SECONDS_PER_REGION))
}
type Range = [[f32; 3]; 3];

fn normalize(range: Range, bounds: [[f32; 3]; 2]) -> Range {
    range.map(|point| std::array::from_fn(|i| {
        ((point[i] - bounds[0][i]) / (bounds[1][i] - bounds[0][i]) * 2. - 1.).clamp(-1., 1.)
    }))
}

// Start on a labeled voxel, visit both limits and return to the anchor.
fn sweep([low, anchor, high]: Range, progress: f32) -> [f32; 3] {
    let t = (progress * std::f32::consts::TAU).sin();
    let edge = if t < 0. { low } else { high };
    std::array::from_fn(|i| anchor[i] + (edge[i] - anchor[i]) * t.abs())
}

pub struct Tour { entries:Vec<(u8,Range)> }
static TOUR:OnceLock<Result<Tour,String>>=OnceLock::new();
impl Tour {
    pub fn load(volume:&SliceVolume,bounds:[[f32;3];2])->Result<&'static Self,String> {
        TOUR.get_or_init(|| {
            let atlas=Atlas::embedded().map_err(|e|e.to_string())?;let ids=ids().collect::<Vec<_>>();
            let points=atlas.region_slice_ranges(volume,&ids).map_err(|e|e.to_string())?;
            let entries = ids.into_iter().zip(points).map(|(id, range)| (id, normalize(range, bounds))).collect();
            Ok(Self{entries})
        }).as_ref().map_err(Clone::clone)
    }
    pub fn charm_slices(volume: &SliceVolume, bounds: [[f32; 3]; 2], time: f32) -> Result<Slices, String> {
        static POINTS: OnceLock<Result<Vec<Range>, String>> = OnceLock::new();
        let points = POINTS.get_or_init(|| {
            let atlas = Atlas::charm().map_err(|e| e.to_string())?;
            let ids = (1..=brain_viewer_core::atlas::charm_labels().len() as u8)
                .filter(|&id| id != 3).collect::<Vec<_>>();
            let mut points = atlas.region_slice_ranges(volume, &ids).map_err(|e| e.to_string())?;
            let fat = Atlas::charm_for(2).and_then(|a| a.region_slice_ranges(volume, &[3]))
                .map_err(|e| e.to_string())?;
            points.insert(2, fat[0]);
            Ok(points)
        }).as_ref().map_err(Clone::clone)?;
        let cue = scene::chamber_cue(super::classic::CHARM, time);
        let index = match cue.phase { 0..=2 => cue.phase, 3 => 0, _ => cue.phase - 1 };
        let range = normalize(points[index], bounds);
        let positions = if cue.phase == 3 {
            range[1] // The comparison view has no single selected label.
        } else {
            sweep(range, (cue.time / super::classic::CHARM_STEP).fract())
        };
        Ok(Slices { positions, active: 1 })
    }
    pub fn slices(&self,time:f32)->Option<(u8,Slices)> {
        let (index,elapsed)=step(time)?;let (id,target)=self.entries[index];
        Some((id, Slices {
            positions: sweep(target, elapsed / SECONDS_PER_REGION),
            active: [1,2,0][index%3],
        }))
    }
}
/// Display rotation about the part's own center; registered slice positions stay fixed.
pub fn turntable(pivot:nalgebra_glm::Vec3,time:f32)->nalgebra_glm::Mat4 {
    use nalgebra_glm as glm;
    let angle=step(time).map_or(0.,|(_,elapsed)|elapsed/SECONDS_PER_REGION*std::f32::consts::TAU);
    glm::translation(&(pivot+glm::vec3(0.,2.5,0.)))*glm::rotation(angle,&glm::vec3(0.,1.,0.))*glm::translation(&-pivot)
}
/// The MRI background is grayscale. Reserve every tinted row, including
/// disconnected pieces and other visible labels in the overview.
pub fn colored_rows(image: &brain_viewer_core::dicom_view::SliceImage) -> Option<[f32; 2]> {
    let rows = image.rgba.chunks_exact(image.width as usize * 4);
    let colored = |row: &[u8]| row.chunks_exact(4).any(|p| p[0] != p[1] || p[1] != p[2]);
    let first = rows.clone().position(colored)?;
    let end = rows.clone().rposition(colored)? + 1;
    Some([first as f32 / image.height as f32, end as f32 / image.height as f32])
}

/// Use the roomier side of the tissue. A cramped pane uses its header instead.
pub fn label_space([first, end]: [f32; 2], rect: [f32; 4], height: f32) -> Option<(bool, f32)> {
    let above = rect[1] + first * rect[3] - 6.;
    let below = height - (rect[1] + end * rect[3]) - 6.;
    let space = above.max(below);
    (space >= 48.).then_some((above >= below, space))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sweep_visits_both_edges_on_each_axis_and_returns_to_the_label() {
        let range = [[-0.8, -0.3, 0.1], [0.2, 0.0, 0.3], [0.4, 0.7, 0.8]];
        for (t, index) in [(0., 1), (0.25, 2), (0.5, 1), (0.75, 0), (1., 1)] {
            let p = sweep(range, t);
            for axis in 0..3 {
                assert!((p[axis] - range[index][axis]).abs() < 1e-6);
            }
        }
    }
    #[test]
    fn turntable_keeps_the_center_fixed_and_preserves_shape() {
        use nalgebra_glm as glm;
        let pivot=glm::vec3(0.4,0.3,-0.2);let sample=pivot+glm::vec3(0.5,0.2,0.1);
        let a=turntable(pivot,START);let b=turntable(pivot,START+1.);
        let center=(b*glm::vec4(pivot.x,pivot.y,pivot.z,1.)).xyz();
        assert!((center-(pivot+glm::vec3(0.,2.5,0.))).norm()<1e-5);
        let p=(a*glm::vec4(sample.x,sample.y,sample.z,1.)).xyz();let q=(b*glm::vec4(sample.x,sample.y,sample.z,1.)).xyz();
        assert!((p-q).norm()>0.5);assert!(((q-center).norm()-(sample-pivot).norm()).abs()<1e-5);
    }
    #[test]
    fn every_named_region_gets_four_seconds_before_the_hand_sequence() {
        assert_eq!(ids().count(),COUNT);
        for i in 0..COUNT {assert_eq!(step(START+i as f32*4.+2.).unwrap().0,i);assert_eq!(scene::cue(scene_time(1,START+i as f32*4.+2.)).phase,2);}
        assert_eq!(scene_time(1,END),42.);assert_eq!(scene_time(1,phase_start(1,5)),78.);
        assert_eq!(scene_time(1,duration(1)),0.);assert!(step(END).is_none());assert_eq!(duration(0),120.);
    }
    #[test]
    fn tour_anchors_are_inside_the_named_region_on_all_three_linked_slices() {
        let (volume,bounds)=brain_viewer_core::reconstruction::dicom_preview().unwrap();
        let tour=Tour::load(&volume,bounds).unwrap();let atlas=Atlas::embedded().unwrap();
        for (i,(id,_)) in tour.entries.iter().enumerate() {
            let (_,mut slices)=tour.slices(START+i as f32*4.+2.).unwrap();
            slices.positions=slices.positions.map(|p|(p*4096.).round()/4096.);
            assert_eq!(atlas.label_at_cut_intersection(&volume,bounds,slices.cut()),*id,"tour anchor for {}",atlas.region(*id).unwrap().name);
        }
    }
    #[test]
    fn labels_avoid_tissue_and_account_for_letterboxing() {
        let rect = [0., 20., 100., 100.];
        assert_eq!(label_space([0., 0.25], rect, 140.), Some((false, 89.)));
        assert_eq!(label_space([0.75, 1.], rect, 140.), Some((true, 89.)));
        assert_eq!(label_space([0., 1.], rect, 140.), None);
        let mut image = brain_viewer_core::dicom_view::SliceImage { width: 2, height: 4, rgba: vec![0; 32] };
        assert_eq!(colored_rows(&image), None);
        image.rgba[12] = 255;
        image.rgba[24] = 255;
        assert_eq!(colored_rows(&image), Some([0.25, 1.]));
    }
}
