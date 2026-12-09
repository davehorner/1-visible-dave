//! Scripted display transforms; source meshes and physical exports stay registered.
use glam::{EulerRot, Mat4, Quat, Vec3};
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModelPose {
    /// Display translation in millimeters along renderer X, Y (up), Z (front).
    pub position: [f32; 3],
    /// Euler rotations about X, Y, Z, in radians.
    pub rotation: [f32; 3],
    pub scale: f32,
    /// Fraction of the upper skull removed for assembly animation.
    #[serde(default)]
    pub open_top: f32,
    /// Camera-facing skin opacity reduction (0 opaque, 1 half transparent).
    #[serde(default)]
    pub ghost: f32,
}
impl Default for ModelPose {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            rotation: [0.; 3],
            scale: 1.,
            open_top: 0.,
            ghost: 0.,
        }
    }
}
impl ModelPose {
    pub fn matrix(self, pivot: Vec3) -> Mat4 {
        let rotation = Quat::from_euler(
            EulerRot::XYZ,
            self.rotation[0],
            self.rotation[1],
            self.rotation[2],
        );
        Mat4::from_translation(Vec3::from_array(self.position) / 100. + pivot)
            * Mat4::from_scale_rotation_translation(Vec3::splat(self.scale), rotation, Vec3::ZERO)
            * Mat4::from_translation(-pivot)
    }
}
