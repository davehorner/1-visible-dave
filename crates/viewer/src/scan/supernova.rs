//! Chamber 04: containment, collapse, a slow-motion radial detonation, then aftermath.
use nalgebra_glm as glm;
use nightshade_render::data::geometry::{Mesh,Vertex};
pub const DURATION:f32=72.;
pub const PHASE_STARTS:[f32;6]=[0.,4.,12.,24.,32.,54.];
pub const PHASES:[&str;6]=["Blackout","Ignition","Containment","Critical mass","Detonation","Aftermath"];
pub fn time(time:f32)->f32 {time.rem_euclid(DURATION)}
pub fn phase(time:f32)->usize {let t=self::time(time);PHASE_STARTS.iter().rposition(|s|t>=*s).unwrap_or(0)}
fn smooth(x:f32)->f32 {let x=x.clamp(0.,1.);x*x*(3.-2.*x)}
pub fn progress(time:f32)->f32 {
    let t=self::time(time);
    if t<32. {0.}else if t<40. {(t-32.)*0.025}else{0.2+0.8*smooth((t-40.)/14.)}
}
pub fn camera(time:f32)->(f32,f32,f32,glm::Vec3) {
    let t=self::time(time);let detonate=smooth((t-32.)/8.);let settle=smooth((t-54.)/18.);
    let yaw=if t<32. {0.25+t*0.055}else{2.01+(t-32.)*0.018};
    let distance=10.-3.*smooth(t/24.)+5.*detonate+settle;
    let kick=if (32.0..33.2).contains(&t) {0.025*(1.-(t-32.)/1.2)}else{0.};
    (yaw+kick*(t*39.).sin(),0.12+0.15*smooth(t/24.)-0.08*detonate+kick*(t*27.).cos(),distance,glm::vec3(0.,2.5-1.1*detonate,0.))
}
pub fn body_pose(pivot:glm::Vec3,time:f32)->glm::Mat4 {
    let t=self::time(time);let spread=0.9*smooth((t-12.)/8.)*(1.-smooth((t-24.)/8.));
    let offset=glm::vec3(pivot.x*spread,pivot.y*spread,pivot.z*spread);
    glm::translation(&(glm::vec3(0.,2.5,0.)+offset))
}
pub fn ring_mesh()->Mesh {
    let mut vertices=Vec::new();let mut indices=Vec::new();
    for i in 0..128 {
        let a=i as f32*std::f32::consts::TAU/128.;let b=(i+1) as f32*std::f32::consts::TAU/128.;
        let start=vertices.len() as u32;
        for (angle,radius) in [(a,0.985),(a,1.015),(b,1.015),(b,0.985)] {
            vertices.push(Vertex::new(glm::vec3(angle.cos()*radius,0.,angle.sin()*radius),glm::vec3(0.,1.,0.)));
        }
        indices.extend([start,start+1,start+2,start,start+2,start+3]);
    }
    Mesh::new(vertices,indices)
}
pub fn ring_pose(index:usize,time:f32)->Option<glm::Mat4> {
    let t=self::time(time);
    if index==3 {
        if !(32.0..36.0).contains(&t) {return None;}
        let radius=0.4+(t-32.)*2.8;
        return Some(glm::translation(&glm::vec3(0.,0.05,0.))*glm::scaling(&glm::vec3(radius,1.,radius)));
    }
    if !(4.0..33.2).contains(&t) {return None;}
    let charge=smooth((t-24.)/8.);
    let radius=(2.2+index as f32*0.25)*(0.35+0.65*smooth((t-4.)/4.))*(1.-0.78*charge)
        +if t>=32. {(t-32.)*6.}else{0.};
    let axis=match index {0=>glm::vec3(1.,0.,0.),1=>glm::vec3(0.,0.,1.),_=>glm::normalize(&glm::vec3(1.,0.,1.))};
    Some(glm::translation(&glm::vec3(0.,2.5,0.))*glm::rotation(t*(0.2+index as f32*0.08)+index as f32,&axis)
        *glm::scaling(&glm::vec3(radius,1.,radius)))
}
pub fn spark_pose(index:usize,time:f32)->Option<glm::Mat4> {
    let t=self::time(time)-32.;if !(0.0..3.0).contains(&t) {return None;}
    let angle=index as f32*2.399963;
    let direction=glm::normalize(&glm::vec3(angle.cos(),0.2+(index%5) as f32*0.18,angle.sin()));
    let position=glm::vec3(0.,2.5,0.)+direction*(0.4+t*4.)-glm::vec3(0.,t*t*0.4,0.);
    Some(glm::translation(&position)*glm::rotation(-angle,&glm::vec3(0.,1.,0.))
        *glm::scaling(&glm::vec3((1.-t/3.)*0.035,0.035,0.3)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detonation_slows_then_settles_and_restarts_without_nan() {
        assert_eq!(progress(31.9),0.);assert_eq!(progress(32.),0.);
        assert!((progress(40.)-0.2).abs()<1e-5);assert_eq!(progress(54.),1.);assert_eq!(phase(DURATION),0);
        let mut last=0.;for i in 0..720 {let t=i as f32*0.1;let p=progress(t);assert!(p>=last);last=p;
            let (y,p,d,target)=camera(t);assert!(y.is_finite()&&p.is_finite()&&d>=7.&&target.iter().all(|x|x.is_finite()));}
        assert!(ring_pose(3,31.).is_none());assert!(ring_pose(3,33.).is_some());assert!(ring_pose(0,54.).is_none());
    }
}
