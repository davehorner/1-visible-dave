//! Deterministic presentation clock shared by script-driven and future export playback.
use crate::{Camera, Model, cutaway::Surface};
use anyhow::{Result, ensure};
use std::collections::VecDeque;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Cue {
    Frame(crate::storyboard::Shot),
    MoveFrame(crate::storyboard::Shot),
    DirectedFrame(crate::storyboard::Shot),
    QuarterTour(f64),
    Model { model:Model, pose:crate::model_pose::ModelPose, seconds:f64 },
    Dicom,
    DicomShot {
        yaw: f32,
        pitch: f32,
        zoom: f32,
        position: [f32; 3],
        seconds: f64,
    },
    SceneShot {
        yaw: f32,
        pitch: f32,
        zoom: f32,
        cutaway: f32,
        seconds: f64,
    },
    Slices {
        position: [f32; 3],
        seconds: f64,
    },
    View(Model, bool),
    Camera {
        yaw: f32,
        pitch: f32,
        zoom: f32,
        seconds: f64,
    },
    Shot {
        yaw: f32,
        pitch: f32,
        zoom: f32,
        offset: [f32; 2],
        seconds: f64,
    },
    Pan {
        position: [f32; 2],
        seconds: f64,
    },
    Cut {
        offset: [f32; 2],
        seconds: f64,
    },
    Surface(Surface),
    Caption(String),
    Wait(f64),
    Loop,
}
#[derive(Clone, Debug)]
pub enum Action {
    FrameCamera(Camera),
    Dicom,
    View(Model, bool),
    Camera(Camera),
    Surface(Surface),
    Caption(String),
}
#[derive(Clone,serde::Serialize,serde::Deserialize)]
struct Transition {
    frame:bool,
    from: Camera,
    to: Camera,
    elapsed: f64,
    duration: f64,
}
/// A bounded description of a running shot. The script itself stays local.
#[derive(Clone,serde::Serialize,serde::Deserialize)]
pub struct Checkpoint {
    remaining: usize,
    injected: [Option<Cue>;2],
    next_frame: usize,
    frame_view: Option<crate::storyboard::View>,
    directed_frame: Option<(crate::storyboard::Shot,f64)>,
    quarter_tour: Option<(Camera,f64,f64)>,
    transition: Option<Transition>,
    hold: f64,
    paused: bool,
    complete: bool,
    cycle: u64,
    caption: String,
    waiting: bool,
}
pub struct Player {
    injected: usize,
    /// Zero-based captured-frame ordinal, stable even when shot names repeat.
    pub active_frame: Option<usize>,
    next_frame: usize,
    directed_frame:Option<(crate::storyboard::Shot,f64)>,
    frame_view:Option<crate::storyboard::View>,
    quarter_tour: Option<(Camera, f64, f64)>,
    original: Vec<Cue>,
    pending: VecDeque<Cue>,
    transition: Option<Transition>,
    hold: f64,
    pub paused: bool,
    pub complete: bool,
    pub caption: String,
    pub looping: bool,
    pub cycle: u64,
}
impl Player {
    pub fn initial_view(&self)->Option<Cue> {
        self.original.iter().find_map(|cue|match cue {
            Cue::Frame(shot)=>Some(shot.view.cue()),
            Cue::View(..)|Cue::Dicom=>Some(cue.clone()),
            _=>None,
        })
    }
    /// First upcoming different model; prefetch only one view ahead.
    pub fn next_view_model(&self,current:Model)->Option<Model> {
        self.pending.iter().find_map(|cue| {
            let model=match cue {
                Cue::Frame(shot)=>match shot.view.cue() {Cue::View(model,_)=>model,_=>Model::All},
                Cue::View(model,_)=>*model,
                Cue::Dicom=>Model::All,
                _=>return None,
            };
            (model!=current).then_some(model)
        })
    }
    /// Import only scripts made of named sections and captured frames. Legacy
    /// positional commands cannot be represented faithfully as editor keyframes.
    pub fn storyboard(&self) -> Option<crate::storyboard::Storyboard> {
        use crate::storyboard::{Section, Storyboard};
        let mut sections: Vec<Section> = Vec::new();
        for cue in &self.original {
            match cue {
                Cue::Caption(name) => sections.push(Section { name: name.clone(), shots: vec![] }),
                Cue::Frame(shot) => {
                    if sections.is_empty() { sections.push(Section { name: "Opening".into(), shots: vec![] }); }
                    sections.last_mut()?.shots.push(shot.clone());
                }
                _ => return None,
            }
        }
        let doc = Storyboard { version: 1, sections };
        if !doc.sections.iter().any(|s| !s.shots.is_empty()) || doc.validate().is_err() { return None; }
        Some(doc)
    }
    pub fn new(cues: Vec<Cue>) -> Result<Self> {
        ensure!(
            !cues.is_empty() && cues.len() <= 2048,
            "A cinema script must queue 1–2048 cues"
        );
        for cue in &cues {
            cue.validate()?;
        }
        let looping = cues.iter().any(|cue| matches!(cue, Cue::Loop));
        let cues: Vec<_> = cues
            .into_iter()
            .filter(|cue| !matches!(cue, Cue::Loop))
            .collect();
        ensure!(!cues.is_empty(), "A looping script needs presentation cues");
        Ok(Self {
            injected:0,active_frame:None,next_frame:0,
            directed_frame:None,
            frame_view:None,
            quarter_tour: None,
            looping,
            cycle: 0,
            pending: cues.iter().cloned().collect(),
            original: cues,
            transition: None,
            hold: 0.,
            paused: false,
            complete: false,
            caption: String::new(),
        })
    }
    pub fn checkpoint(&self, waiting: bool) -> Checkpoint {
        Checkpoint {
            remaining: self.pending.len() - self.injected,
            injected: std::array::from_fn(|i| if i < self.injected { self.pending.get(i).cloned() } else { None }),
            next_frame: self.next_frame, frame_view: self.frame_view,
            directed_frame: self.directed_frame.clone(), quarter_tour: self.quarter_tour,
            transition: self.transition.clone(), hold: self.hold, paused: self.paused,
            complete: self.complete, cycle: self.cycle, caption: self.caption.chars().take(96).collect(), waiting,
        }
    }

    /// Skip previous cues without issuing their view switches or replaying their actions.
    pub fn restore(&mut self, state: &Checkpoint, age: f64, camera: Camera) -> Result<Camera> {
        ensure!(age.is_finite() && age >= 0. && state.next_frame <= 2048, "Invalid cinema checkpoint");
        ensure!(state.remaining<=2048 && state.cycle<u64::MAX, "Invalid script cursor");
        for cue in state.injected.iter().flatten() {
            ensure!(matches!(cue, Cue::MoveFrame(_) | Cue::DirectedFrame(_) | Cue::Wait(_)), "Invalid frame continuation");
            cue.validate()?;
        }
        if let Some((shot,elapsed))=&state.directed_frame {
            shot.validate()?;
            ensure!(elapsed.is_finite(), "Invalid shot time");
        }
        let tail = self.original.len().saturating_sub(state.remaining);
        self.injected = state.injected.iter().flatten().count();
        self.pending = state.injected.iter().flatten().chain(self.original[tail..].iter()).cloned().collect();
        self.next_frame=state.next_frame;
        self.active_frame=self.next_frame.checked_sub(1);
        self.frame_view=state.frame_view;
        self.directed_frame=state.directed_frame.clone();
        self.quarter_tour=state.quarter_tour;
        self.transition=state.transition.clone();
        self.hold=state.hold;
        self.paused=state.paused || state.waiting;
        self.complete=state.complete;
        self.cycle=state.cycle;
        self.caption.clone_from(&state.caption);
        if self.transition.is_some() || self.quarter_tour.is_some() || self.directed_frame.is_some() {
            if let Some(Action::Camera(c) | Action::FrameCamera(c)) = self.tick(age,false,camera)? {
                return Ok(c);
            }
        } else if !self.paused {
            self.hold=(self.hold-age).max(0.);
        }
        Ok(camera)
    }

    pub fn restart(&mut self) {
        self.injected=0;
        self.active_frame=None;self.next_frame=0;
        self.directed_frame=None;
        self.frame_view=None;
        self.quarter_tour = None;
        self.pending = self.original.iter().cloned().collect();
        self.transition = None;
        self.hold = 0.;
        self.paused = false;
        self.complete = false;
        self.caption.clear();
        self.cycle = 0;
    }
    /// Loading and pause consume no presentation time. Call once per presentation frame.
    pub fn tick(&mut self, dt: f64, loading: bool, camera: Camera) -> Result<Option<Action>> {
        if loading || self.paused || self.complete {
            return Ok(None);
        }
        ensure!(
            dt.is_finite() && dt >= 0.,
            "Invalid presentation clock delta"
        );
        if let Some((shot,elapsed))=&mut self.directed_frame {
            *elapsed=(*elapsed+dt).min(shot.hold);
            let camera=shot.directed_camera(*elapsed);
            if *elapsed>=shot.hold {self.directed_frame=None;}
            return Ok(Some(Action::FrameCamera(camera)));
        }
        if let Some((base, elapsed, duration)) = &mut self.quarter_tour {
            *elapsed = (*elapsed + dt).min(*duration);
            let mut camera = quarter_tour(*base, *elapsed as f32);
            camera.slice.as_mut().unwrap().surface = match ((*elapsed / 12.).floor() as usize) % 3 {
                0 => Surface::Model, 1 => Surface::Dicom, _ => Surface::Both,
            };
            if *elapsed >= *duration {self.quarter_tour = None;}
            return Ok(Some(Action::Camera(camera)));
        }
        if let Some(t) = &mut self.transition {
            t.elapsed = (t.elapsed + dt).min(t.duration);
            let x = (t.elapsed / t.duration) as f32;
            let camera = if t.elapsed >= t.duration {
                t.to
            } else if t.frame {
                interpolate_frame(t.from,t.to,x*x*(3.-2.*x))
            } else {
                interpolate(t.from, t.to, x * x * (3. - 2. * x))
            };
            let frame=t.frame;
            if t.elapsed >= t.duration {
                self.transition = None;
            }
            return Ok(Some(if frame {Action::FrameCamera(camera)} else {Action::Camera(camera)}));
        }
        if self.hold > 0. {
            self.hold = (self.hold - dt).max(0.);
            if self.hold > 0. {
                return Ok(None);
            }
        }
        let Some(cue) = self.pending.pop_front() else {
            if self.looping {
                self.active_frame=None;self.next_frame=0;
                self.pending = self.original.iter().cloned().collect();
                self.cycle += 1;
            } else {
                self.complete = true;
            }
            return Ok(None);
        };
        self.injected=self.injected.saturating_sub(1);
        let frame=matches!(cue,Cue::MoveFrame(_));
        let (to, duration) = match cue {
            Cue::Frame(mut shot)=>{
                self.active_frame=Some(self.next_frame);self.next_frame+=1;
                if self.frame_view.is_none() {shot.duration=0.;}
                self.pending.push_front(if shot.movement.motion==crate::storyboard::Motion::Static {Cue::Wait(shot.hold)} else {Cue::DirectedFrame(shot.clone())});
                self.pending.push_front(Cue::MoveFrame(shot.clone()));
                self.injected=2;
                if self.frame_view!=Some(shot.view) {self.frame_view=Some(shot.view);return Ok(Some(match shot.view.cue() {Cue::Dicom=>Action::Dicom,Cue::View(m,c)=>Action::View(m,c),_=>unreachable!()}));}
                return Ok(None);
            },
            Cue::MoveFrame(shot)=>(shot.camera(),shot.duration),
            Cue::DirectedFrame(shot)=>{let camera=shot.directed_camera(0.);if shot.hold>0. {self.directed_frame=Some((shot,0.));}return Ok(Some(Action::FrameCamera(camera)));},
            Cue::QuarterTour(seconds) => {
                ensure!(camera.slice.is_some_and(|cut|cut.height.is_none()), "quarterTour() requires the Cutaway view");
                self.quarter_tour = Some((camera, 0., seconds));
                return Ok(None);
            },
            Cue::Loop => unreachable!("loop markers are removed at load"),
            Cue::Model {model,pose,seconds} => {
                ensure!(camera.slice.is_none(),"model() animation requires Scene or an individual model view");
                let layer=match model {Model::Tissue=>0,Model::Skin=>1,Model::Skull=>2,_=>unreachable!()};
                let mut to=camera;to.models[layer]=pose;to.auto_fit=false;
                (to,seconds)
            },
            Cue::Dicom => return Ok(Some(Action::Dicom)),
            Cue::DicomShot {
                yaw,
                pitch,
                zoom,
                position,
                seconds,
            } => {
                let mut to = Camera {
                    yaw,
                    pitch,
                    zoom,
                    auto_fit: false,
                    ..camera
                };
                let slice = to
                    .slice
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("dicomShot() requires the DICOM view"))?;
                ensure!(
                    slice.height.is_some(),
                    "dicomShot() requires the DICOM view"
                );
                slice.offset = [position[0], position[2]];
                slice.height = Some(position[1]);
                (to, seconds)
            }
            Cue::SceneShot {
                yaw,
                pitch,
                zoom,
                cutaway,
                seconds,
            } => {
                ensure!(
                    camera.slice.is_none(),
                    "sceneShot() requires the Scene view"
                );
                (
                    Camera {
                        yaw,
                        pitch,
                        zoom,
                        cutaway_percent: cutaway,
                        auto_fit: false,
                        ..camera
                    },
                    seconds,
                )
            }
            Cue::Slices { position, seconds } => {
                let mut to = camera;
                let slice = to
                    .slice
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("slices() requires a cutaway or DICOM view"))?;
                ensure!(slice.height.is_some(), "slices() requires the DICOM view");
                slice.offset = [position[0], position[2]];
                slice.height = Some(position[1]);
                (to, seconds)
            }
            Cue::View(model, cutaway) => return Ok(Some(Action::View(model, cutaway))),
            Cue::Caption(text) => {
                self.caption = text.clone();
                return Ok(Some(Action::Caption(text)));
            }
            Cue::Surface(surface) => {
                ensure!(
                    camera.slice.is_some(),
                    "surface() requires the Cutaway view"
                );
                return Ok(Some(Action::Surface(surface)));
            }
            Cue::Wait(seconds) => {
                self.hold = seconds;
                return Ok(None);
            }
            Cue::Camera {
                yaw,
                pitch,
                zoom,
                seconds,
            } => (
                Camera {
                    yaw,
                    pitch,
                    zoom,
                    auto_fit: false,
                    ..camera
                },
                seconds,
            ),
            Cue::Shot {
                yaw,
                pitch,
                zoom,
                offset,
                seconds,
            } => {
                let mut to = Camera {
                    yaw,
                    pitch,
                    zoom,
                    auto_fit: false,
                    ..camera
                };
                to.slice
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("shot() requires the Cutaway view"))?
                    .offset = offset;
                (to, seconds)
            }
            Cue::Pan { position, seconds } => (
                Camera {
                    pan: position,
                    auto_fit: false,
                    ..camera
                },
                seconds,
            ),
            Cue::Cut { offset, seconds } => {
                let mut to = camera;
                let slice = to
                    .slice
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("cut() requires the Cutaway view"))?;
                slice.offset = offset;
                (to, seconds)
            }
        };
        if duration == 0. {
            return Ok(Some(if frame {Action::FrameCamera(to)} else {Action::Camera(to)}));
        }
        self.transition = Some(Transition {
            frame,
            from: camera,
            to,
            elapsed: 0.,
            duration,
        });
        Ok(Some(if frame {Action::FrameCamera(camera)} else {Action::Camera(camera)}))
    }
}
#[test]
fn late_join_restores_motion_pause_and_next_cue() {
    let cues = vec![Cue::Camera{yaw:1.,pitch:0.,zoom:1.,seconds:4.}, Cue::Caption("next".into())];
    let mut host=Player::new(cues.clone()).unwrap();
    let mut guest=Player::new(cues).unwrap();
    let c=Camera::default();
    host.tick(0.,false,c).unwrap();
    host.tick(1.,false,c).unwrap();
    let snapshot=host.checkpoint(false);
    let actual=guest.restore(&snapshot,1.,c).unwrap();
    let Some(Action::Camera(expected))=host.tick(1.,false,c).unwrap() else {panic!()};
    assert_eq!(actual.yaw,expected.yaw);
    guest.tick(2.,false,c).unwrap();
    assert!(matches!(guest.tick(0.,false,c).unwrap(),Some(Action::Caption(_))));
    host.paused=true;
    assert_eq!(guest.restore(&host.checkpoint(false),5.,expected).unwrap().yaw,expected.yaw);
    assert!(guest.paused);
}

/// The standalone Exploded view uses the same validated model-animation engine.
pub fn exploded_player(portrait:bool) -> Result<Player> {
    use crate::model_pose::ModelPose;
    let scale=if portrait {0.8} else {1.};
    let skin=ModelPose {position:if portrait {[-45.,170.,-160.]} else {[-160.,0.,0.]},scale,ghost:1.,..Default::default()};
    let skull=ModelPose {position:if portrait {[45.,-170.,-55.]} else {[160.,0.,0.]},scale,open_top:1.,..Default::default()};
    let brain=ModelPose {scale,..Default::default()};
    let open=ModelPose {scale,open_top:1.,..Default::default()};
    let closed=ModelPose {scale,..Default::default()};
    Player::new(vec![
        Cue::Camera {yaw:0.,pitch:0.12,zoom:2.8,seconds:2.},
        Cue::Model {model:Model::Tissue,pose:brain,seconds:1.},
        Cue::Model {model:Model::Skin,pose:skin,seconds:3.},
        Cue::Model {model:Model::Skull,pose:skull,seconds:3.},
        Cue::Wait(3.),
        Cue::Model {model:Model::Tissue,pose:ModelPose {position:[0.,140.,0.],..brain},seconds:3.},
        Cue::Model {model:Model::Skull,pose:open,seconds:3.},
        Cue::Model {model:Model::Tissue,pose:brain,seconds:4.},
        Cue::Wait(2.),
        Cue::Model {model:Model::Skull,pose:closed,seconds:2.},
        Cue::Model {model:Model::Skin,pose:ModelPose {ghost:1.,..closed},seconds:4.},
        Cue::Model {model:Model::Skin,pose:ModelPose {ghost:1.,..Default::default()},seconds:1.},
        Cue::Model {model:Model::Skull,pose:ModelPose::default(),seconds:1.},
        Cue::Model {model:Model::Tissue,pose:ModelPose::default(),seconds:1.},
        Cue::Wait(2.),Cue::Loop,
    ])
}

impl Cue {
    pub fn validate(&self) -> Result<()> {
        let duration = match self {
            Self::Frame(shot)|Self::MoveFrame(shot)|Self::DirectedFrame(shot)=>{shot.validate()?;shot.duration},
            Self::Model {model,pose,seconds} => {
                ensure!(matches!(model,Model::Skin|Model::Skull|Model::Tissue),"model() accepts skin, skull or brain");
                ensure!(pose.position.iter().all(|v|v.is_finite() && v.abs()<=500.),"Model positions must be within 500 mm");
                ensure!(pose.rotation.iter().all(|v|v.is_finite() && v.abs()<=64.),"Model rotations must be finite radians within -64 to 64");
                ensure!(pose.ghost.is_finite() && (0. ..=1.).contains(&pose.ghost), "Skin ghosting must be between 0 and 1");
                ensure!(pose.open_top.is_finite() && (0. ..=1.).contains(&pose.open_top), "Skull opening must be between 0 and 1");
                ensure!(pose.scale.is_finite() && (0.1..=4.).contains(&pose.scale),"Model scale must be between 0.1 and 4");
                *seconds
            },
            Self::Camera {
                yaw,
                pitch,
                zoom,
                seconds,
            } => {
                ensure!(
                    yaw.is_finite() && pitch.is_finite() && (-1.56..=1.56).contains(pitch),
                    "Camera angles must be finite; pitch must be between -1.56 and 1.56 radians"
                );
                ensure!(
                    (0.25..=3.).contains(zoom),
                    "Camera zoom must be between 0.25 and 3"
                );
                *seconds
            }
            Self::Shot {
                yaw,
                pitch,
                zoom,
                offset,
                seconds,
            } => {
                Self::Camera {
                    yaw: *yaw,
                    pitch: *pitch,
                    zoom: *zoom,
                    seconds: *seconds,
                }
                .validate()?;
                Self::Cut {
                    offset: *offset,
                    seconds: *seconds,
                }
                .validate()?;
                *seconds
            }
            Self::Pan { position, seconds } => {
                ensure!(
                    position.iter().all(|p| p.is_finite() && p.abs() <= 10.),
                    "Pan values must be finite and within -10 to 10"
                );
                *seconds
            }
            Self::Cut { offset, seconds } => {
                ensure!(
                    offset
                        .iter()
                        .all(|p| p.is_finite() && (-0.98..=0.98).contains(p)),
                    "Cut positions must be between -0.98 and 0.98"
                );
                *seconds
            }
            Self::Wait(seconds) => *seconds,
            Self::QuarterTour(seconds) => {
                ensure!(*seconds > 0., "quarterTour() duration must be positive");
                *seconds
            },
            Self::Caption(text) => {
                ensure!(
                    text.chars().count() <= 240,
                    "Captions are limited to 240 characters"
                );
                0.
            }
            Self::View(model, cutaway) => {
                ensure!(
                    !cutaway || *model == Model::All,
                    "Cutaway requires all layers"
                );
                0.
            }
            Self::Slices { position, seconds } => {
                ensure!(
                    position
                        .iter()
                        .all(|p| p.is_finite() && (-0.98..=0.98).contains(p)),
                    "Slice positions must be between -0.98 and 0.98"
                );
                *seconds
            }
            Self::DicomShot {
                yaw,
                pitch,
                zoom,
                position,
                seconds,
            } => {
                Self::Camera {
                    yaw: *yaw,
                    pitch: *pitch,
                    zoom: *zoom,
                    seconds: *seconds,
                }
                .validate()?;
                Self::Slices {
                    position: *position,
                    seconds: *seconds,
                }
                .validate()?;
                *seconds
            }
            Self::SceneShot {
                yaw,
                pitch,
                zoom,
                cutaway,
                seconds,
            } => {
                Self::Camera {
                    yaw: *yaw,
                    pitch: *pitch,
                    zoom: *zoom,
                    seconds: *seconds,
                }
                .validate()?;
                ensure!(
                    (0. ..=100.).contains(cutaway),
                    "Scene cutaway must be between 0 and 100 percent"
                );
                *seconds
            }
            Self::Surface(_) | Self::Loop | Self::Dicom => 0.,
        };
        ensure!(
            duration.is_finite() && (0. ..=600.).contains(&duration),
            "Cue durations must be between 0 and 600 seconds"
        );
        Ok(())
    }
}
fn interpolate(from: Camera, to: Camera, t: f32) -> Camera {
    let blend = |a: f32, b: f32| a + (b - a) * t;
    let mut camera = to;
    camera.yaw = blend(from.yaw, to.yaw);
    camera.pitch = blend(from.pitch, to.pitch);
    camera.zoom = blend(from.zoom, to.zoom);
    camera.cutaway_percent = blend(from.cutaway_percent, to.cutaway_percent);
    camera.pan = std::array::from_fn(|i| blend(from.pan[i], to.pan[i]));
    for i in 0..3 {
        camera.models[i].position=std::array::from_fn(|axis|blend(from.models[i].position[axis],to.models[i].position[axis]));
        camera.models[i].rotation=std::array::from_fn(|axis|blend(from.models[i].rotation[axis],to.models[i].rotation[axis]));
        camera.models[i].scale=blend(from.models[i].scale,to.models[i].scale);
        camera.models[i].ghost=blend(from.models[i].ghost,to.models[i].ghost);
        camera.models[i].open_top=blend(from.models[i].open_top,to.models[i].open_top);
    }
    if let (Some(a), Some(b)) = (from.slice, camera.slice.as_mut()) {
        b.offset = std::array::from_fn(|i| blend(a.offset[i], b.offset[i]));
        if let (Some(from), Some(to)) = (a.height, b.height) {
            b.height = Some(blend(from, to));
        }
    }
    camera
}

/// Discrete appearance switches halfway; quarter changes close the old cavity
/// before opening the new one. Existing positional cues keep their old behavior.
fn interpolate_frame(from:Camera,to:Camera,t:f32)->Camera {
    let mut target=to;
    let delta=(to.yaw-from.yaw+std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)-std::f32::consts::PI;
    target.yaw=from.yaw+delta;
    let mut out=interpolate(from,target,t);
    out.light=from.light+(to.light-from.light)*t;
    if t<0.5 {out.atlas=from.atlas;out.facets=from.facets;}
    if let (Some(a),Some(b),Some(c))=(from.slice,to.slice,out.slice.as_mut()) {
        c.surface=if t<0.5 {a.surface} else {b.surface};
        if a.quarter!=b.quarter {
            let (cut,phase)=if t<0.5 {(a,t*2.)} else {(b,(1.-t)*2.)};
            c.quarter=cut.quarter;
            c.offset=std::array::from_fn(|i|cut.offset[i]+(cut.quarter.signs()[i]*0.98-cut.offset[i])*phase);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn loading_plan_starts_with_the_script_and_looks_only_one_model_ahead() {
        use crate::storyboard::{Shot,View};
        let skin=Shot::capture("Skin".into(),View::Skin,Camera::default());
        let scene=Shot::capture("Reveal".into(),View::Scene,Camera::default());
        let brain=Shot::capture("Brain".into(),View::Brain,Camera::default());
        let player=Player::new(vec![Cue::Caption("Opening".into()),Cue::Frame(skin.clone()),Cue::Frame(skin.clone()),Cue::Frame(scene),Cue::Frame(brain)]).unwrap();
        assert!(matches!(player.initial_view(),Some(Cue::View(Model::Skin,false))));
        assert_eq!(player.next_view_model(Model::Skin),Some(Model::All));
        let only_skin=Player::new(vec![Cue::Frame(skin)]).unwrap();
        assert_eq!(only_skin.next_view_model(Model::Skin),None);
        assert!(matches!(Player::new(vec![Cue::Dicom]).unwrap().initial_view(),Some(Cue::Dicom)));
    }
    #[test]
    fn active_frame_tracks_duplicate_names_pause_restart_and_loop() {
        use crate::storyboard::{Shot,View,Motion};
        let mut shot=Shot::capture("Same name".into(),View::Scene,Camera::default());
        shot.duration=0.;shot.hold=0.;shot.movement.motion=Motion::Static;
        let mut player=Player::new(vec![Cue::Caption("A".into()),Cue::Frame(shot.clone()),Cue::Caption("B".into()),Cue::Frame(shot),Cue::Loop]).unwrap();
        let camera=Camera::default();
        for _ in 0..12 {player.tick(0.1,false,camera).unwrap();if player.active_frame==Some(1){break;}}
        assert_eq!(player.active_frame,Some(1));
        player.paused=true;player.tick(1.,false,camera).unwrap();assert_eq!(player.active_frame,Some(1));
        player.paused=false;
        for _ in 0..12 {player.tick(0.1,false,camera).unwrap();if player.cycle==1 && player.active_frame==Some(0){break;}}
        assert_eq!(player.cycle,1);assert_eq!(player.active_frame,Some(0));
        player.restart();assert_eq!(player.active_frame,None);
    }
    #[test]
    fn script_storyboard_keeps_sections_shots_and_timing_but_rejects_legacy_commands() {
        use crate::storyboard::{Shot,View};
        let first=Shot::capture("Approach".into(),View::Scene,Camera::default());
        let mut second=first.clone(); second.name="MRI sweep".into(); second.view=View::Dicom;
        second.duration=10.; second.hold=4.;
        let player=Player::new(vec![Cue::Caption("Opening".into()),Cue::Frame(first),Cue::Caption("MRI".into()),Cue::Frame(second),Cue::Loop]).unwrap();
        let doc=player.storyboard().unwrap();
        assert_eq!(doc.sections.len(),2);
        assert_eq!(doc.sections[0].shots[0].name,"Approach");
        assert_eq!(doc.sections[1].name,"MRI");
        assert_eq!(doc.sections[1].shots[0].view,View::Dicom);
        assert_eq!(doc.sections[1].shots[0].duration,10.);
        assert_eq!(doc.sections[1].shots[0].hold,4.);
        assert!(Player::new(vec![Cue::Wait(1.)]).unwrap().storyboard().is_none());
    }
    #[test]
    fn directed_camera_moves_during_shot_and_freezes_for_loading_or_pause() {
        use super::*;
        use crate::storyboard::{Shot,View,Motion};
        let base=Camera::default();
        for motion in Motion::ALL {
            let mut shot=Shot::capture("Directed".into(),View::Scene,base);shot.movement.motion=motion;
            let start=shot.directed_camera(0.);let end=shot.directed_camera(shot.hold);
            if motion!=Motion::Static {assert!(start.yaw!=end.yaw || start.pitch!=end.pitch || start.zoom!=end.zoom || start.pan!=end.pan);}
            assert_eq!(start.atlas,end.atlas);assert_eq!(start.models[1].ghost,end.models[1].ghost);
        }
        let shot=Shot::capture("Orbit".into(),View::Scene,base);
        let mut p=Player::new(vec![Cue::Frame(shot)]).unwrap();
        assert!(matches!(p.tick(0.,false,base).unwrap(),Some(Action::View(_,false))));
        let Some(Action::FrameCamera(anchor))=p.tick(0.,false,base).unwrap() else {panic!("missing anchor")};
        assert!(matches!(p.tick(0.,false,anchor).unwrap(),Some(Action::FrameCamera(_))));
        assert!(p.tick(5.,true,anchor).unwrap().is_none());
        let Some(Action::FrameCamera(mid))=p.tick(4.,false,anchor).unwrap() else {panic!("missing directed motion")};
        assert_ne!(anchor.yaw,mid.yaw);
        p.paused=true;assert!(p.tick(100.,false,mid).unwrap().is_none());p.paused=false;
        let Some(Action::FrameCamera(end))=p.tick(4.,false,mid).unwrap() else {panic!("missing final pose")};
        assert!(end.yaw>mid.yaw);
    }
    #[test]
    fn captured_frames_snap_first_then_animate_quarters_and_appearance() {
        use super::*;
        use crate::{storyboard::{Shot,View},cutaway::{Cutaway,Quarter}};
        let a=Camera {yaw:3.1,slice:Some(Cutaway::default()),atlas:false,..Camera::default()};
        let b=Camera {yaw:-3.1,slice:Some(Cutaway {quarter:Quarter::RightBack,surface:Surface::Dicom,..Default::default()}),atlas:true,..a};
        let mut first=Shot::capture("A".into(),View::Cutaway,a);first.hold=0.;first.movement.motion=crate::storyboard::Motion::Static;
        let mut second=Shot::capture("B".into(),View::Cutaway,b);second.duration=8.;second.hold=0.;second.movement.motion=crate::storyboard::Motion::Static;
        let mut player=Player::new(vec![Cue::Frame(first),Cue::Frame(second)]).unwrap();
        assert!(matches!(player.tick(0.,false,a).unwrap(),Some(Action::View(_,true))));
        let Some(Action::FrameCamera(start))=player.tick(0.,false,a).unwrap() else {panic!("first frame must snap")};
        assert_eq!(start.yaw,a.yaw);
        assert!(player.tick(0.,false,start).unwrap().is_none());
        assert!(player.tick(0.,false,start).unwrap().is_none());
        assert!(matches!(player.tick(0.,false,start).unwrap(),Some(Action::FrameCamera(_))));
        assert!(player.tick(20.,true,start).unwrap().is_none());
        let Some(Action::FrameCamera(mid))=player.tick(4.,false,start).unwrap() else {panic!("missing midpoint")};
        assert!((mid.yaw-a.yaw).abs()<0.1,"Take the short rotation across pi");
        assert!(mid.slice.unwrap().offset.iter().all(|n|n.abs()>0.97),"Close the quarter before changing sides");
        assert!(mid.atlas);assert_eq!(mid.slice.unwrap().surface,Surface::Dicom);
        player.paused=true;assert!(player.tick(10.,false,mid).unwrap().is_none());player.paused=false;
        let Some(Action::FrameCamera(end))=player.tick(4.,false,mid).unwrap() else {panic!("missing endpoint")};
        assert_eq!(end.yaw,b.yaw);assert_eq!(end.slice.unwrap().quarter,Quarter::RightBack);
    }
    #[test]
    fn quarter_tour_pauses_for_loading_and_cycles_surface_modes() {
        use super::*;
        let base=Camera {slice:Some(Default::default()),..Camera::default()};
        let mut player=Player::new(vec![Cue::QuarterTour(48.)]).unwrap();
        assert!(player.tick(0.,false,base).unwrap().is_none());
        assert!(player.tick(20.,true,base).unwrap().is_none());
        for (dt,seconds,surface) in [(1.,1.,Surface::Model),(12.,13.,Surface::Dicom),(12.,25.,Surface::Both)] {
            let Some(Action::Camera(camera))=player.tick(dt,false,base).unwrap() else {panic!("missing animated camera")};
            let expected=quarter_tour(base,seconds);
            assert_eq!(camera.yaw,expected.yaw);
            assert_eq!(camera.slice.unwrap().quarter,expected.slice.unwrap().quarter);
            assert_eq!(camera.slice.unwrap().surface,surface);
        }
        player.restart();
        assert!(player.tick(0.,false,base).unwrap().is_none());
        assert!(Player::new(vec![Cue::QuarterTour(0.)]).is_err());
    }
    use super::*;
    #[test]
    fn standalone_explosion_separates_reassembles_and_repeats() {
        for portrait in [false,true] {
            let mut player=exploded_player(portrait).unwrap();
            let mut camera=Camera {cutaway_percent:0.,zoom:2.8,..Default::default()};
            let mut separated=false;let mut reassembled=false;
            for _ in 0..1200 {
                if let Some(Action::Camera(next))=player.tick(0.1,false,camera).unwrap() {camera=next;}
                let distance=camera.models[1].position.iter().chain(camera.models[2].position.iter()).map(|v|v.abs()).sum::<f32>();
                separated|=distance>300.;
                if separated && distance<0.01 {reassembled=true;}
                if player.cycle>0 {break;}
            }
            assert!(separated && reassembled && player.cycle>0);
        }
    }
    #[test]
    fn model_transitions_move_one_layer_and_hold_for_loading() {
        let pose=crate::model_pose::ModelPose {position:[90.,20.,0.],rotation:[0.,1.,0.],scale:0.8,open_top:0.,ghost:0.};
        let cue=Cue::Model {model:Model::Skull,pose,seconds:4.};
        let mut player=Player::new(vec![cue.clone()]).unwrap();
        let start=Camera::default();
        assert!(matches!(player.tick(0.,false,start).unwrap(),Some(Action::Camera(_))));
        assert!(player.tick(10.,true,start).unwrap().is_none());
        let Some(Action::Camera(mid))=player.tick(2.,false,start).unwrap() else {panic!("Missing model animation")};
        assert_eq!(mid.models[2].position,[45.,10.,0.]);
        assert_eq!(mid.models[2].rotation,[0.,0.5,0.]);
        assert_eq!(mid.models[1].position,[0.;3]);
        let Some(Action::Camera(end))=player.tick(2.,false,mid).unwrap() else {panic!("Missing model endpoint")};
        assert_eq!(end.models[2].position,pose.position);
        let mut invalid=pose;invalid.scale=f32::NAN;
        assert!(Player::new(vec![Cue::Model {model:Model::Skin,pose:invalid,seconds:1.}]).is_err());
        let mut player=Player::new(vec![cue]).unwrap();
        assert!(player.tick(0.,false,Camera {slice:Some(Default::default()),..start}).is_err());
    }
    #[test]
    fn playback_waits_for_loading_and_pause_and_reaches_exact_targets() {
        let mut p = Player::new(vec![
            Cue::Camera {
                yaw: 2.,
                pitch: 0.4,
                zoom: 1.2,
                seconds: 2.,
            },
            Cue::Wait(1.),
            Cue::Caption("Done".into()),
        ])
        .unwrap();
        let camera = Camera {
            yaw: 0.,
            ..Default::default()
        };
        p.tick(0., false, camera).unwrap();
        assert!(p.tick(30., true, camera).unwrap().is_none());
        p.paused = true;
        assert!(p.tick(30., false, camera).unwrap().is_none());
        p.paused = false;
        let Some(Action::Camera(mid)) = p.tick(1., false, camera).unwrap() else {
            panic!("camera");
        };
        assert!((mid.yaw - 1.).abs() < 1e-6);
        let Some(Action::Camera(end)) = p.tick(1., false, mid).unwrap() else {
            panic!("camera");
        };
        assert_eq!(end.yaw, 2.);
        assert_eq!(end.zoom, 1.2);
        p.tick(0., false, end).unwrap();
        assert!(p.tick(0.5, false, end).unwrap().is_none());
        assert!(matches!(
            p.tick(0.5, false, end).unwrap(),
            Some(Action::Caption(_))
        ));
        p.tick(0., false, end).unwrap();
        assert!(p.complete);
        p.restart();
        assert!(!p.complete && p.caption.is_empty());
    }
    #[test]
    fn shot_moves_camera_and_slice_together() {
        let mut p = Player::new(vec![Cue::Shot {
            yaw: 2.,
            pitch: 0.4,
            zoom: 2.,
            offset: [0.4, -0.6],
            seconds: 2.,
        }])
        .unwrap();
        let camera = Camera {
            yaw: 0.,
            pitch: 0.,
            zoom: 1.,
            slice: Some(Default::default()),
            ..Default::default()
        };
        p.tick(0., false, camera).unwrap();
        let Some(Action::Camera(mid)) = p.tick(1., false, camera).unwrap() else {
            panic!("camera")
        };
        assert_eq!(mid.yaw, 1.);
        assert_eq!(mid.slice.unwrap().offset, [0.2, -0.3]);
        let Some(Action::Camera(end)) = p.tick(1., false, mid).unwrap() else {
            panic!("camera")
        };
        assert_eq!(end.yaw, 2.);
        assert_eq!(end.slice.unwrap().offset, [0.4, -0.6]);
        assert!(
            Cue::Shot {
                yaw: 0.,
                pitch: 0.,
                zoom: 1.,
                offset: [2., 0.],
                seconds: 1.
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn dicom_shot_rotates_while_moving_all_slice_planes() {
        let mut p = Player::new(vec![Cue::DicomShot {
            yaw: 2.,
            pitch: 0.5,
            zoom: 1.2,
            position: [0.4, 0.6, -0.2],
            seconds: 2.,
        }])
        .unwrap();
        let camera = Camera {
            yaw: 0.,
            slice: Some(crate::cutaway::Cutaway {
                height: Some(0.),
                ..Default::default()
            }),
            ..Default::default()
        };
        p.tick(0., false, camera).unwrap();
        let Some(Action::Camera(mid)) = p.tick(1., false, camera).unwrap() else {
            panic!("midpoint")
        };
        assert_eq!(mid.yaw, 1.);
        assert_eq!(mid.slice.unwrap().offset, [0.2, -0.1]);
        assert_eq!(mid.slice.unwrap().height, Some(0.3));
        let Some(Action::Camera(end)) = p.tick(1., false, mid).unwrap() else {
            panic!("endpoint")
        };
        assert_eq!(end.yaw, 2.);
        assert_eq!(end.slice.unwrap().height, Some(0.6));
    }
    #[test]
    fn scene_shot_moves_camera_and_peels_layers_together() {
        let mut p = Player::new(vec![Cue::SceneShot {
            yaw: 2.,
            pitch: 0.4,
            zoom: 1.5,
            cutaway: 80.,
            seconds: 2.,
        }])
        .unwrap();
        let camera = Camera {
            yaw: 0.,
            cutaway_percent: 0.,
            ..Default::default()
        };
        p.tick(0., false, camera).unwrap();
        let Some(Action::Camera(mid)) = p.tick(1., false, camera).unwrap() else {
            panic!("midpoint")
        };
        assert_eq!(mid.yaw, 1.);
        assert_eq!(mid.cutaway_percent, 40.);
        let Some(Action::Camera(end)) = p.tick(1., false, mid).unwrap() else {
            panic!("endpoint")
        };
        assert_eq!(end.cutaway_percent, 80.);
        assert!(
            Cue::SceneShot {
                yaw: 0.,
                pitch: 0.,
                zoom: 1.,
                cutaway: 101.,
                seconds: 1.
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn dicom_sweeps_interpolate_all_three_registered_planes() {
        let mut p = Player::new(vec![
            Cue::Dicom,
            Cue::Slices {
                position: [0.4, 0.6, -0.2],
                seconds: 2.,
            },
        ])
        .unwrap();
        let camera = Camera {
            slice: Some(crate::cutaway::Cutaway {
                height: Some(0.),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(matches!(
            p.tick(0., false, camera).unwrap(),
            Some(Action::Dicom)
        ));
        p.tick(0., false, camera).unwrap();
        let Some(Action::Camera(mid)) = p.tick(1., false, camera).unwrap() else {
            panic!("midpoint")
        };
        assert_eq!(mid.slice.unwrap().offset, [0.2, -0.1]);
        assert_eq!(mid.slice.unwrap().height, Some(0.3));
        let Some(Action::Camera(end)) = p.tick(1., false, mid).unwrap() else {
            panic!("endpoint")
        };
        assert_eq!(end.slice.unwrap().offset, [0.4, -0.2]);
        assert_eq!(end.slice.unwrap().height, Some(0.6));
        assert!(
            Cue::Slices {
                position: [0., f32::NAN, 0.],
                seconds: 2.
            }
            .validate()
            .is_err()
        );
        let mut invalid = Player::new(vec![Cue::Slices {
            position: [0.; 3],
            seconds: 1.,
        }])
        .unwrap();
        assert!(invalid.tick(0., false, Camera::default()).is_err());
    }
    #[test]
    fn repeat_restarts_without_completing_and_respects_pause_and_loading() {
        let mut p =
            Player::new(vec![Cue::View(Model::All, false), Cue::Wait(0.), Cue::Loop]).unwrap();
        let camera = Camera::default();
        for cycle in 0..3 {
            assert!(matches!(
                p.tick(0., false, camera).unwrap(),
                Some(Action::View(Model::All, false))
            ));
            p.tick(0., false, camera).unwrap();
            p.paused = true;
            p.tick(10., false, camera).unwrap();
            assert_eq!(p.cycle, cycle);
            p.paused = false;
            p.tick(10., true, camera).unwrap();
            assert_eq!(p.cycle, cycle);
            p.tick(0., false, camera).unwrap();
            assert_eq!(p.cycle, cycle + 1);
            assert!(!p.complete);
        }
        p.restart();
        assert_eq!(p.cycle, 0);
        assert!(Player::new(vec![Cue::Loop]).is_err());
    }
    #[test]
    fn invalid_cues_and_cut_on_regular_views_are_rejected() {
        assert!(Player::new(vec![Cue::Wait(f64::NAN)]).is_err());
        assert!(
            Player::new(vec![Cue::Cut {
                offset: [2., 0.],
                seconds: 1.
            }])
            .is_err()
        );
        let mut p = Player::new(vec![Cue::Cut {
            offset: [0.2, 0.],
            seconds: 1.,
        }])
        .unwrap();
        assert!(p.tick(0., false, Camera::default()).is_err());
    }
}

/// Visit each quarter over 48 seconds. Close the cut before changing sides,
/// then sweep inward again, so changing quarter never swaps an open cavity.
pub fn quarter_tour(base: Camera, seconds: f32) -> Camera {
    use crate::cutaway::Quarter;
    let step = seconds / 12. + 0.5;
    let quarters = [Quarter::LeftFront, Quarter::LeftBack, Quarter::RightBack, Quarter::RightFront];
    let quarter = quarters[(step.floor() as usize) % quarters.len()];
    let t = step.fract() * std::f32::consts::TAU;
    let depth = (1. - t.cos()) * 0.5;
    let signs = quarter.signs();
    let t = seconds / 48. * std::f32::consts::TAU;
    let mut camera = Camera {auto_fit:true, yaw:base.yaw+t+0.12*(2.*t).sin(), pitch:base.pitch+(0.28*t.sin()+0.10*(2.*t).sin())*((1.55-base.pitch.abs()).max(0.).min(0.38)/0.38), zoom:(base.zoom*(1.+0.10*t.sin()+0.07*(2.*t).sin())).clamp(0.25,3.), pan:[base.pan[0]+0.12*t.sin(),base.pan[1]+0.08*(2.*t).sin()], ..base};
    let mut cut = base.slice.unwrap_or_default();
    cut.quarter = quarter;
    cut.offset = signs.map(|sign| sign * (0.98 - 1.15 * depth));
    camera.slice = Some(cut);
    camera
}
