//! Captured shots: movement is independent of appearance and the authoring UI.
use crate::{
    Camera, Model,
    cinema::Cue,
    cutaway::{Cutaway, Quarter, Surface},
    model_pose::ModelPose,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    Scene,
    Cutaway,
    Dicom,
    Skin,
    Skull,
    Brain,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    #[default]
    Static,
    Orbit,
    Swirl,
    PushIn,
    PullBack,
    Pan,
    Crane,
}
impl Motion {
    pub const ALL: [Self; 7] = [
        Self::Static,
        Self::Orbit,
        Self::Swirl,
        Self::PushIn,
        Self::PullBack,
        Self::Pan,
        Self::Crane,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Static => "Static",
            Self::Orbit => "Orbit",
            Self::Swirl => "Swirl",
            Self::PushIn => "Push in",
            Self::PullBack => "Pull back",
            Self::Pan => "Pan",
            Self::Crane => "Crane",
        }
    }
}
fn default_strength() -> f32 {
    0.55
}
impl View {
    pub fn cue(self) -> Cue {
        match self {
            Self::Dicom => Cue::Dicom,
            _ => Cue::View(
                match self {
                    Self::Skin => Model::Skin,
                    Self::Skull => Model::Skull,
                    Self::Brain => Model::Tissue,
                    _ => Model::All,
                },
                self == Self::Cutaway,
            ),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Movement {
    #[serde(default)]
    pub motion: Motion,
    #[serde(default = "default_strength")]
    pub strength: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub cutaway: f32,
    pub side: f32,
    pub front: f32,
    pub axial: Option<f32>,
    #[serde(with = "quarter_name")]
    pub quarter: Quarter,
    #[serde(with = "model_names")]
    pub models: [ModelPose; 3],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Appearance {
    #[serde(with = "surface_name")]
    pub surface: Surface,
    pub atlas: bool,
    pub skin_opacity: f32,
    pub facets: bool,
    pub light: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shot {
    pub name: String,
    pub view: View,
    pub duration: f64,
    pub hold: f64,
    pub movement: Movement,
    pub appearance: Appearance,
}
impl Shot {
    pub fn capture(name: String, view: View, camera: Camera) -> Self {
        let cut = camera.slice.unwrap_or_default();
        Self {
            name,
            view,
            duration: 4.,
            hold: 8.,
            movement: Movement {
                motion: Motion::Orbit,
                strength: default_strength(),
                yaw: camera.yaw,
                pitch: camera.pitch,
                zoom: camera.zoom,
                pan: camera.pan,
                cutaway: camera.cutaway_percent,
                side: cut.offset[0],
                front: cut.offset[1],
                axial: cut.height,
                quarter: cut.quarter,
                models: camera.models,
            },
            appearance: Appearance {
                surface: cut.surface,
                atlas: camera.atlas,
                skin_opacity: 1. - camera.models[1].ghost * 0.5,
                facets: camera.facets,
                light: camera.light,
            },
        }
    }
    pub fn camera(&self) -> Camera {
        let m = &self.movement;
        let a = &self.appearance;
        let mut models = m.models;
        models[1].ghost = (1. - a.skin_opacity) * 2.;
        Camera {
            yaw: m.yaw,
            pitch: m.pitch,
            zoom: m.zoom,
            pan: m.pan,
            cutaway_percent: m.cutaway,
            models,
            atlas: a.atlas,
            facets: a.facets,
            light: a.light,
            auto_fit: false,
            slice: matches!(self.view, View::Cutaway | View::Dicom).then_some(Cutaway {
                offset: [m.side, m.front],
                height: if self.view == View::Dicom {
                    Some(m.axial.unwrap_or(0.))
                } else {
                    None
                },
                quarter: m.quarter,
                surface: a.surface,
            }),
            ..Camera::default()
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.movement.strength.is_finite() && (0. ..=1.).contains(&self.movement.strength),
            "Motion strength must be within 0..1"
        );
        ensure!(
            !self.name.trim().is_empty() && self.name.len() <= 160,
            "Shot name must contain 1–160 bytes"
        );
        let c = self.camera();
        Cue::Camera {
            yaw: c.yaw,
            pitch: c.pitch,
            zoom: c.zoom,
            seconds: self.duration,
        }
        .validate()?;
        Cue::Pan {
            position: c.pan,
            seconds: 0.,
        }
        .validate()?;
        Cue::Cut {
            offset: [self.movement.side, self.movement.front],
            seconds: 0.,
        }
        .validate()?;
        Cue::Wait(self.hold).validate()?;
        ensure!(
            self.movement
                .axial
                .is_none_or(|v| v.is_finite() && (-0.98..=0.98).contains(&v)),
            "Axial slice must be within -0.98..0.98"
        );
        ensure!(
            c.cutaway_percent.is_finite() && (0. ..=100.).contains(&c.cutaway_percent),
            "Scene cutaway must be within 0..100"
        );
        ensure!(self.appearance.light.is_finite(), "Light must be finite");
        ensure!(
            (0.5..=1.).contains(&self.appearance.skin_opacity),
            "Camera-facing skin opacity must be 0.5..1"
        );
        for (model, pose) in [Model::Tissue, Model::Skin, Model::Skull]
            .into_iter()
            .zip(self.movement.models)
        {
            Cue::Model {
                model,
                pose,
                seconds: 0.,
            }
            .validate()?;
        }
        Ok(())
    }
    pub fn script(&self) -> String {
        format!(
            "keyframe({});",
            serde_json::to_string_pretty(self).expect("validated shot")
        )
    }
    /// Directed movement during the shot's screen time, separate from the
    /// transition into its anchor pose. Loading and pause freeze this clock.
    pub fn directed_camera(&self, seconds: f64) -> Camera {
        let mut c = self.camera();
        let t = if self.hold > 0. {
            (seconds / self.hold).clamp(0., 1.) as f32
        } else {
            0.
        };
        let u = t * t * (3. - 2. * t);
        let strength = self.movement.strength;
        match self.movement.motion {
            Motion::Static => {}
            Motion::Orbit => {
                c.yaw += 1.6 * strength * u;
                c.pitch += 0.08 * strength * (std::f32::consts::PI * u).sin();
            }
            Motion::Swirl => {
                c.yaw += std::f32::consts::TAU * strength * u;
                c.pitch += 0.28 * strength * (std::f32::consts::TAU * u).sin();
                c.zoom *= 1. - 0.12 * strength * (std::f32::consts::PI * u).sin();
            }
            Motion::PushIn => c.zoom *= 1. - 0.4 * strength * u,
            Motion::PullBack => c.zoom *= 1. + 0.5 * strength * u,
            Motion::Pan => c.pan[0] += 0.5 * strength * u,
            Motion::Crane => {
                c.pan[1] += 0.4 * strength * u;
                c.pitch += 0.2 * strength * u;
            }
        }
        c.zoom = c.zoom.clamp(0.25, 3.);
        c.pitch = c.pitch.clamp(-1.5, 1.5);
        c
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Section {
    pub name: String,
    pub shots: Vec<Shot>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Storyboard {
    pub version: u32,
    pub sections: Vec<Section>,
}
impl Default for Storyboard {
    fn default() -> Self {
        Self {
            version: 1,
            sections: vec![Section {
                name: "Opening".into(),
                shots: vec![],
            }],
        }
    }
}
impl Storyboard {
    pub fn from_json(text: &str) -> Result<Self> {
        let mut value: serde_json::Value = serde_json::from_str(text)?;
        // Preserve drafts captured by the first editor prototype, before slice
        // coordinates and model layers were given explicit parameter names.
        if let Some(sections) = value["sections"].as_array_mut() {
            for section in sections {
                if let Some(shots) = section["shots"].as_array_mut() {
                    for shot in shots {
                        if let Some(m) = shot["movement"].as_object_mut() {
                            if let Some(serde_json::Value::Array(slices)) = m.remove("slices") {
                                if slices.len() == 2 {
                                    m.insert("side".into(), slices[0].clone());
                                    m.insert("front".into(), slices[1].clone());
                                }
                            }
                            if let Some(serde_json::Value::Array(models)) = m.get("models").cloned()
                            {
                                if models.len() == 3 {
                                    m.insert("models".into(),serde_json::json!({"brain":models[0],"skin":models[1],"skull":models[2]}));
                                }
                            }
                        }
                    }
                }
            }
        }
        let doc: Self = serde_json::from_value(value)?;
        doc.validate()?;
        Ok(doc)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported storyboard version");
        ensure!(
            !self.sections.is_empty() && self.sections.len() <= 128,
            "A project needs 1–128 sections"
        );
        ensure!(
            self.sections.iter().map(|s| s.shots.len()).sum::<usize>() <= 512,
            "A project supports up to 512 keyframes"
        );
        for s in &self.sections {
            ensure!(!s.name.trim().is_empty(), "Section names cannot be empty");
            Cue::Caption(s.name.clone()).validate()?;
            for shot in &s.shots {
                shot.validate()?;
            }
        }
        Ok(())
    }
    pub fn cues(&self, section: Option<usize>) -> Result<Vec<Cue>> {
        self.validate()?;
        let mut cues = vec![];
        for (i, s) in self
            .sections
            .iter()
            .enumerate()
            .filter(|(i, _)| section.is_none_or(|n| n == *i))
        {
            let _ = i;
            Cue::Caption(s.name.clone()).validate()?;
            cues.push(Cue::Caption(s.name.clone()));
            for shot in &s.shots {
                shot.validate()?;
                cues.push(Cue::Frame(shot.clone()));
            }
        }
        ensure!(
            cues.iter().any(|c| matches!(c, Cue::Frame(_))),
            "Add a keyframe before previewing"
        );
        Ok(cues)
    }
    pub fn script(&self) -> String {
        let mut out="// Captured Visible Dave storyboard. Angles: radians; zoom: 0.25–3.\n// duration/hold: seconds; slices: -0.98..0.98; model positions: mm.\n// movement controls geometry/camera; appearance controls colors and skin opacity.\nexport function sequence({ frame, caption }) {\n  const keyframe = options => frame(JSON.stringify(options));\n  const section = ({ name }, body) => { caption(name); body(); };\n".to_owned();
        for s in &self.sections {
            out += &format!(
                "\n  section({{ name: {} }}, () => {{\n",
                serde_json::to_string(&s.name).unwrap()
            );
            for shot in &s.shots {
                for line in shot.script().lines() {
                    out += "    ";
                    out += line;
                    out += "\n";
                }
            }
            out += "  });\n";
        }
        out += "}\n";
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captures_roundtrip_named_parameters_without_losing_appearance() {
        let c = Camera {
            slice: Some(Cutaway {
                quarter: Quarter::RightBack,
                offset: [0.3, -0.2],
                ..Default::default()
            }),
            atlas: true,
            ..Default::default()
        };
        let shot = Shot::capture("Frontal \"MRI\"".into(), View::Cutaway, c);
        shot.validate().unwrap();
        let loaded: Shot = serde_json::from_str(&serde_json::to_string(&shot).unwrap()).unwrap();
        assert_eq!(loaded.camera().slice.unwrap().quarter, Quarter::RightBack);
        assert!(loaded.camera().atlas);
        let mut document = Storyboard::default();
        document.sections[0].shots.push(loaded);
        assert!(document.script().contains("movement"));
        assert!(document.script().contains("appearance"));
        assert_eq!(document.cues(None).unwrap().len(), 2);
        assert!(document.cues(Some(9)).is_err());
        document.sections[0].shots[0].duration = f64::NAN;
        assert!(document.cues(None).is_err());
    }
}

mod quarter_name {
    use super::*;
    pub fn serialize<S: serde::Serializer>(
        q: &Quarter,
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(q.slug())
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Quarter, D::Error> {
        let value = String::deserialize(d)?;
        match value.replace('-', "").to_lowercase().as_str() {
            "leftfront" => Ok(Quarter::LeftFront),
            "leftback" => Ok(Quarter::LeftBack),
            "rightfront" => Ok(Quarter::RightFront),
            "rightback" => Ok(Quarter::RightBack),
            _ => Err(serde::de::Error::custom("Unknown quarter")),
        }
    }
}
mod surface_name {
    use super::*;
    pub fn serialize<S: serde::Serializer>(
        v: &Surface,
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(match v {
            Surface::Model => "model",
            Surface::Dicom => "dicom",
            Surface::Both => "both",
        })
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Surface, D::Error> {
        match String::deserialize(d)?.to_lowercase().as_str() {
            "model" => Ok(Surface::Model),
            "dicom" => Ok(Surface::Dicom),
            "both" => Ok(Surface::Both),
            _ => Err(serde::de::Error::custom("Unknown surface")),
        }
    }
}
mod model_names {
    use super::*;
    #[derive(Serialize, Deserialize)]
    struct Named {
        brain: ModelPose,
        skin: ModelPose,
        skull: ModelPose,
    }
    pub fn serialize<S: serde::Serializer>(
        v: &[ModelPose; 3],
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        Named {
            brain: v[0],
            skin: v[1],
            skull: v[2],
        }
        .serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<[ModelPose; 3], D::Error> {
        let v = Named::deserialize(d)?;
        Ok([v.brain, v.skin, v.skull])
    }
}
