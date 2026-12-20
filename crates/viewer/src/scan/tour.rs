//! Chamber 03 spends time on every registered named atlas structure.
use super::{scene,slicing::{self,Slices}};
use brain_viewer_core::{atlas::{Atlas,TOUR_REGIONS,ALL_NO_BROAD_TISSUE,BROAD_TISSUE_LABELS,tour_selection_contains},cutaway::SliceVolume};
use std::sync::OnceLock;
pub const SECONDS_PER_REGION:f32=4.;
pub const START:f32=32.;
pub const COUNT:usize=TOUR_REGIONS.len()-BROAD_TISSUE_LABELS.len();
pub const END:f32=START+COUNT as f32*SECONDS_PER_REGION;
const EXTRA:f32=END-42.;
pub fn ids()->impl Iterator<Item=u8> {TOUR_REGIONS.into_iter().filter(|&id|tour_selection_contains(ALL_NO_BROAD_TISSUE,id))}
pub fn duration(chamber:usize)->f32 {if chamber==super::classic::SUPERNOVA {return super::supernova::DURATION;}if chamber==super::classic::ORIGINAL {return super::classic::DURATION;}scene::DURATION+if chamber==1 {EXTRA}else{0.}}
pub fn phase_start(chamber:usize,phase:usize)->f32 {if chamber==super::classic::SUPERNOVA {return super::supernova::PHASE_STARTS[phase];}if chamber==super::classic::ORIGINAL {return super::classic::PHASE_STARTS[phase];}scene::PHASE_STARTS[phase]+if chamber==1 && phase>=3 {EXTRA}else{0.}}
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
pub struct Tour {pub entries:Vec<(u8,[f32;3])>}
static TOUR:OnceLock<Result<Tour,String>>=OnceLock::new();
impl Tour {
    pub fn load(volume:&SliceVolume,bounds:[[f32;3];2])->Result<&'static Self,String> {
        TOUR.get_or_init(|| {
            let atlas=Atlas::embedded().map_err(|e|e.to_string())?;let ids=ids().collect::<Vec<_>>();
            let points=atlas.region_slice_points(volume,&ids).map_err(|e|e.to_string())?;
            let entries=ids.into_iter().zip(points).map(|(id,p)| (id,std::array::from_fn(|i|((p[i]-bounds[0][i])/(bounds[1][i]-bounds[0][i])*2.-1.).clamp(-0.98,0.98)))).collect();
            Ok(Self{entries})
        }).as_ref().map_err(Clone::clone)
    }
    pub fn slices(&self,time:f32)->Option<(u8,Slices)> {
        let (index,elapsed)=step(time)?;let (id,target)=self.entries[index];
        let start=if index==0 {slicing::animated_slices(START).positions}else{self.entries[index-1].1};
        let t=(elapsed/0.8).clamp(0.,1.);let blend=t*t*(3.-2.*t);
        Some((id,Slices{positions:std::array::from_fn(|i|start[i]+(target[i]-start[i])*blend),active:[1,2,0][index%3]}))
    }
}
/// Display rotation about the part's own center; registered slice positions stay fixed.
pub fn turntable(pivot:nalgebra_glm::Vec3,time:f32)->nalgebra_glm::Mat4 {
    use nalgebra_glm as glm;
    let angle=step(time).map_or(0.,|(_,elapsed)|elapsed/SECONDS_PER_REGION*std::f32::consts::TAU);
    glm::translation(&(pivot+glm::vec3(0.,2.5,0.)))*glm::rotation(angle,&glm::vec3(0.,1.,0.))*glm::translation(&-pivot)
}
/// Anchor the name on T's horizontal guide, or T's diagonal depth handle.
pub fn label_anchor(axis:usize,slices:Slices,rect:[f32;4])->[f32;2] {
    let [u,v]=slicing::axes(axis);
    let cross=[rect[0]+(slices.positions[u]+1.)*0.5*rect[2],rect[1]+(1.-slices.positions[v])*0.5*rect[3]];
    if axis==1 {[cross[0]+8.,cross[1]-8.]}else{[rect[0]+8.,rect[1]+(1.-slices.positions[1])*0.5*rect[3]]}
}
#[cfg(test)]
mod tests {
    use super::*;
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
    fn names_follow_the_transverse_guide_and_its_depth_handle() {
        let slices=Slices{positions:[0.2,-0.4,0.6],active:1};let rect=[10.,20.,200.,100.];
        for axis in [0,2] {assert_eq!(label_anchor(axis,slices,rect),[18.,90.]);}
        let a=label_anchor(1,slices,rect);assert!((a[0]-138.).abs()<0.001);assert!((a[1]-32.).abs()<0.001);
    }
}
