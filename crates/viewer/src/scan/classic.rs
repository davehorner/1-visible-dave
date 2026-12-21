//! Original published Chamber 01, from deployment e65b85697df6e9124fe7b9a89a90544468b643f6.
//! Stable internal IDs retain the existing mesh/debris namespaces: Dave=0, Atlas=1, Original=2.
pub const DAVE:usize=0;
pub const ATLAS:usize=1;
pub const ORIGINAL:usize=2;
pub const CHARM:usize=4;
pub const CHARM_PHASES:[&str;4]=["Eyes","Skin","Subcutaneous fat","Compare"];
pub const CHARM_STEP:f32=10.;
pub const SUPERNOVA:usize=3;
pub const DURATION:f32=40.;
pub const PHASE_STARTS:[f32;6]=[0.,4.,10.,16.,22.,32.];
pub const PHASES:[&str;6]=["Establish","Surface scan","Layer separation","Point-cloud inspection","Hand impact","Floor debris"];
pub fn next(chamber:usize)->usize {match chamber {DAVE=>ATLAS,ATLAS=>SUPERNOVA,SUPERNOVA=>CHARM,CHARM=>ORIGINAL,_=>DAVE}}
pub fn label(chamber:usize)->&'static str {match chamber {DAVE=>"CHAMBER 02 / DAVE",ATLAS=>"CHAMBER 03 / ATLAS",CHARM=>"CHAMBER 05 / CHARM",SUPERNOVA=>"CHAMBER 04 / SUPERNOVA",_=>"CHAMBER 01 / ORIGINAL"}}
#[derive(Clone,Copy)]
pub struct Cue {pub time:f32,pub phase:usize,pub scan:f32,pub open:f32,pub cloud:bool}
pub fn cue(time:f32)->Cue {
    let time=time.rem_euclid(DURATION);
    let phase=PHASE_STARTS.iter().rposition(|start|time>=*start).unwrap_or(0);
    let smooth=|v:f32| {let v=v.clamp(0.,1.);v*v*(3.-2.*v)};
    Cue{time,phase,scan:((time-4.)/6.).clamp(0.,1.),open:if time>=22. {0.}else{smooth((time-10.)/4.)},cloud:phase==3}
}
pub fn fall_progress(time:f32)->f32 {((time-22.)/10.).clamp(0.,1.)}
pub fn slices(time:f32)->super::slicing::Slices {
    super::slicing::Slices{positions:[0.,0.8-1.6*cue(time).scan,0.],active:1}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_intro_leads_to_a_hand_impact_and_persistent_floor_stage() {
        assert_eq!(next(ORIGINAL),DAVE);assert_eq!(next(DAVE),ATLAS);assert_eq!(next(ATLAS),SUPERNOVA);assert_eq!(next(SUPERNOVA),CHARM);assert_eq!(next(CHARM),ORIGINAL);
        for (i,time) in PHASE_STARTS.into_iter().enumerate() {assert_eq!(cue(time).phase,i);}
        assert_eq!(cue(0.).open,0.);assert_eq!(cue(14.).open,1.);assert!(cue(18.).cloud);assert!(cue(27.99).open<0.001);
        assert_eq!(cue(DURATION).phase,0);assert_eq!(slices(4.).positions[1],0.8);assert!((slices(10.).positions[1]+0.8).abs()<1e-5);
        assert!(label(ORIGINAL).starts_with("CHAMBER 01"));assert!(label(DAVE).starts_with("CHAMBER 02"));assert!(label(ATLAS).starts_with("CHAMBER 03"));
    }
}
