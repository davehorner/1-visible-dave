//! GPUI Shell compiles a JavaScript presentation into bounded, validated Rust cues.
use anyhow::{Context, Result};
use brain_viewer_core::{
    Model,
    cinema::{Cue, Player},
    cutaway::Surface,
};
use gpui::{App, Entity, Window};
use gpui_shell::{HostArguments, HostError, HostModule, HostValue, ScriptView, ShellRuntime};
use std::{cell::RefCell, path::Path, rc::Rc};

/// Materialize bundled scripts in a writable per-process directory for packaged apps.
pub fn bundled_demo() -> Result<std::path::PathBuf> {
    let root=std::env::temp_dir().join("visible-dave-cinema").join(std::process::id().to_string());
    std::fs::create_dir_all(&root).context("Cannot create demo script directory")?;
    std::fs::write(root.join("timeline.js"),include_str!("../../../scripts/cinema-demo/timeline.js"))?;
    std::fs::write(root.join("main.js"),include_str!("../../../scripts/cinema-demo/main.js"))?;
    Ok(root.join("main.js"))
}

pub struct Session {
    // Script values must drop before the VM that owns them.
    _view: Entity<ScriptView>,
    _runtime: Rc<ShellRuntime>,
}
pub fn load(path: &Path, window: &mut Window, cx: &mut App) -> Result<(Session, Player)> {
    let path = path.canonicalize().context("Cannot find cinema script")?;
    let root = path.parent().context("Script has no parent directory")?;
    let entry = path
        .file_name()
        .and_then(|p| p.to_str())
        .context("Script filename must be UTF-8")?;
    let queue = Rc::new(RefCell::new(Vec::new()));
    let mut module = HostModule::new("visible-dave").declarations(
        r#"
export function aspect(): number;
export function frame(optionsJson: string): void;
export function model(name: "skin" | "skull" | "brain", x: number, y: number, z: number, rx?: number, ry?: number, rz?: number, scale?: number, seconds?: number, openTop?: number, ghost?: number): void;
export function view(name: "scene" | "cutaway" | "skin" | "skull" | "brain" | "mask" | "dicom"): void;
export function camera(yaw: number, pitch: number, zoom: number, seconds?: number): void;
export function shot(yaw: number, pitch: number, zoom: number, side: number, front: number, seconds?: number): void;
export function pan(x: number, y: number, seconds?: number): void;
export function cut(side: number, front: number, seconds?: number): void;
export function surface(mode: "model" | "dicom" | "both"): void;
export function wait(seconds: number): void;
export function quarterTour(seconds?: number): void;
export function caption(text: string): void;
export function repeat(): void;
export function dicomShot(yaw: number, pitch: number, zoom: number, sagittal: number, coronal: number, axial: number, seconds?: number): void;
export function sceneShot(yaw: number, pitch: number, zoom: number, cutaway: number, seconds?: number): void;
export function slices(sagittal: number, coronal: number, axial: number, seconds?: number): void;
"#,
    );
    let aspect=f32::from(window.viewport_size().width)/f32::from(window.viewport_size().height).max(1.);
    module=module.function("aspect",move |_|Ok((aspect as f64).into()));
    for name in [
        "view",
        "frame",
        "model",
        "camera",
        "shot",
        "pan",
        "cut",
        "surface",
        "wait",
        "quarterTour",
        "caption",
        "repeat",
        "slices",
        "sceneShot",
        "dicomShot",
    ] {
        let queue = queue.clone();
        module = module.function(name, move |arguments| {
            let cue = parse(name, arguments)?;
            cue.validate().map_err(|e| HostError::new(e.to_string()))?;
            let mut queue = queue.borrow_mut();
            if queue.len() >= 2048 {
                return Err(HostError::new("Cinema scripts are limited to 2048 cues"));
            }
            queue.push(cue);
            Ok(HostValue::Null)
        });
    }
    gpui_shell::export_module(module)?;
    log::debug!("Creating GPUI Shell runtime");
    // Each load owns a fresh VM. A default runtime remains installed in App
    // even after Session is dropped, so subsequent Demo/Edit runs must isolate it.
    let runtime = ShellRuntime::new_isolated()?;
    log::debug!("Loading cinema module: {}", path.display());
    let application = runtime.load_application(root, entry)?;
    log::debug!("Initializing cinema script");
    let view = runtime.mount_application(&application, window, cx)?;
    let cues = std::mem::take(&mut *queue.borrow_mut());
    let player = Player::new(cues)?;
    Ok((
        Session {
            _view: view,
            _runtime: runtime,
        },
        player,
    ))
}
fn duration(args: &HostArguments, index: usize) -> Result<f64, HostError> {
    match args.get(index) {
        None | Some(HostValue::Null) => Ok(0.),
        Some(_) => args.number(index),
    }
}
fn parse(name: &str, args: &HostArguments) -> Result<Cue, HostError> {
    Ok(match name {
        "frame"=>Cue::Frame(serde_json::from_str(args.string(0)?).map_err(|e|HostError::new(format!("Invalid keyframe: {e}")))?),
        "repeat" => Cue::Loop,
        "model" => Cue::Model {
            model:match args.string(0)? {"skin"=>Model::Skin,"skull"=>Model::Skull,"brain"=>Model::Tissue,_=>return Err(HostError::new("model() accepts skin, skull or brain"))},
            pose:brain_viewer_core::model_pose::ModelPose {
                position:[args.number(1)? as f32,args.number(2)? as f32,args.number(3)? as f32],
                rotation:[duration(args,4)? as f32,duration(args,5)? as f32,duration(args,6)? as f32],
                ghost:match args.get(10) {None|Some(HostValue::Null)=>0.,_=>args.number(10)? as f32},
                open_top:match args.get(9) {None|Some(HostValue::Null)=>0.,_=>args.number(9)? as f32},
                scale:match args.get(7) {None|Some(HostValue::Null)=>1.,_=>args.number(7)? as f32},
            },
            seconds:duration(args,8)?,
        },
        "view" => match args.string(0)? {
            "dicom" => Cue::Dicom,
            "scene" => Cue::View(Model::All, false),
            "cutaway" => Cue::View(Model::All, true),
            "skin" => Cue::View(Model::Skin, false),
            "skull" => Cue::View(Model::Skull, false),
            "brain" => Cue::View(Model::Tissue, false),
            "mask" => Cue::View(Model::BrainMask, false),
            name => return Err(HostError::new(format!("Unknown view: {name}"))),
        },
        "dicomShot" => Cue::DicomShot {
            yaw: args.number(0)? as f32,
            pitch: args.number(1)? as f32,
            zoom: args.number(2)? as f32,
            position: [
                args.number(3)? as f32,
                args.number(5)? as f32,
                args.number(4)? as f32,
            ],
            seconds: duration(args, 6)?,
        },
        "sceneShot" => Cue::SceneShot {
            yaw: args.number(0)? as f32,
            pitch: args.number(1)? as f32,
            zoom: args.number(2)? as f32,
            cutaway: args.number(3)? as f32,
            seconds: duration(args, 4)?,
        },
        "slices" => Cue::Slices {
            position: [
                args.number(0)? as f32,
                args.number(2)? as f32,
                args.number(1)? as f32,
            ],
            seconds: duration(args, 3)?,
        },
        "camera" => Cue::Camera {
            yaw: args.number(0)? as f32,
            pitch: args.number(1)? as f32,
            zoom: args.number(2)? as f32,
            seconds: duration(args, 3)?,
        },
        "shot" => Cue::Shot {
            yaw: args.number(0)? as f32,
            pitch: args.number(1)? as f32,
            zoom: args.number(2)? as f32,
            offset: [args.number(3)? as f32, args.number(4)? as f32],
            seconds: duration(args, 5)?,
        },
        "pan" => Cue::Pan {
            position: [args.number(0)? as f32, args.number(1)? as f32],
            seconds: duration(args, 2)?,
        },
        "cut" => Cue::Cut {
            offset: [args.number(0)? as f32, args.number(1)? as f32],
            seconds: duration(args, 2)?,
        },
        "surface" => Cue::Surface(match args.string(0)? {
            "model" => Surface::Model,
            "dicom" => Surface::Dicom,
            "both" => Surface::Both,
            mode => return Err(HostError::new(format!("Unknown surface mode: {mode}"))),
        }),
        "wait" => Cue::Wait(args.number(0)?),
        "quarterTour" => Cue::QuarterTour(match args.get(0) {None|Some(HostValue::Null)=>48.,_=>args.number(0)?}),
        "caption" => Cue::Caption(args.string(0)?.to_owned()),
        _ => return Err(HostError::new("Unknown cinema command")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_commands_validate_names_types_and_durations() {
        let frame=brain_viewer_core::storyboard::Shot::capture("Named frame".into(),brain_viewer_core::storyboard::View::Scene,brain_viewer_core::Camera::default());
        let cue=parse("frame",&HostArguments::new([serde_json::to_string(&frame).unwrap().into()])).unwrap();
        cue.validate().unwrap();assert!(matches!(cue,Cue::Frame(_)));
        assert!(parse("frame",&HostArguments::new(["{}".into()])).is_err());
        assert!(matches!(
            parse("view", &HostArguments::new(["cutaway".into()])).unwrap(),
            Cue::View(Model::All, true)
        ));
        assert!(parse("view", &HostArguments::new(["unknown".into()])).is_err());
        let shot = parse(
            "shot",
            &HostArguments::new([
                1.0.into(),
                0.3.into(),
                1.5.into(),
                0.4.into(),
                (-0.2).into(),
                4.0.into(),
            ]),
        )
        .unwrap();
        assert!(matches!(
            shot,
            Cue::Shot {
                offset: [0.4, -0.2],
                seconds: 4.0,
                ..
            }
        ));
        shot.validate().unwrap();
        assert!(parse("camera", &HostArguments::new(["bad".into()])).is_err());
        let cue = parse(
            "camera",
            &HostArguments::new([1.2.into(), 0.3.into(), 1.5.into(), (-1.).into()]),
        )
        .unwrap();
        assert!(cue.validate().is_err());
        let model=parse("model",&HostArguments::new(["skin".into(),(-90.).into(),0.0.into(),120.0.into()])).unwrap();
        model.validate().unwrap();
        assert!(matches!(model,Cue::Model {model:Model::Skin,pose:brain_viewer_core::model_pose::ModelPose {position:[-90.,0.,120.],scale:1.,..},seconds:0.}));
        assert!(parse("model",&HostArguments::new(["unknown".into(),0.0.into(),0.0.into(),0.0.into()])).is_err());
    }
}
