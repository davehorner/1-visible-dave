//! Interactive quarter cut and registered MRI data for its two exposed faces.
use crate::{Mesh, volume::Volume};
use glam::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Surface {
    Model,
    Dicom,
    #[default]
    Both,
}
impl Surface {
    pub fn number(self) -> f32 {
        match self {
            Self::Model => 0.,
            Self::Dicom => 1.,
            Self::Both => 2.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Quarter {#[default] LeftFront,LeftBack,RightFront,RightBack}
impl Quarter {
    pub const ALL:[Self;4]=[Self::LeftFront,Self::LeftBack,Self::RightFront,Self::RightBack];
    pub fn signs(self)->[f32;2] {match self {Self::LeftFront=>[1.,1.],Self::LeftBack=>[1.,-1.],Self::RightFront=>[-1.,1.],Self::RightBack=>[-1.,-1.]}}
    pub fn label(self)->&'static str {match self {Self::LeftFront=>"Left front",Self::LeftBack=>"Left back",Self::RightFront=>"Right front",Self::RightBack=>"Right back"}}
    pub fn slug(self)->&'static str {match self {Self::LeftFront=>"left-front",Self::LeftBack=>"left-back",Self::RightFront=>"right-front",Self::RightBack=>"right-back"}}
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Cutaway {
    /// Fractions of the X and Z bounds. Centered planes remove one quarter.
    pub offset: [f32; 2],
    pub surface: Surface,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub quarter: Quarter,
}
impl Default for Cutaway {
    fn default() -> Self {
        Self {
            offset: [0.; 2],
            surface: Surface::Both,
            height: None,
            quarter: Quarter::default(),
        }
    }
}
impl Cutaway {
    pub fn dicom_from_query(query: &str) -> bool {
        query.trim_start_matches('?').split('&').any(|part| {
            part.split('=')
                .next()
                .is_some_and(|key| key.eq_ignore_ascii_case("dicom"))
        })
    }
    pub fn from_query(query: &str) -> bool {
        query
            .trim_start_matches('?')
            .split('&')
            .any(|part| part.split('=').next() == Some("cutaway"))
    }
    pub fn drag(&mut self, dx: f32, dy: f32, height: f32) {
        let scale = 2. / height.max(1.);
        self.offset[0] = (self.offset[0] + dx * scale).clamp(-0.98, 0.98);
        self.offset[1] = (self.offset[1] - dy * scale).clamp(-0.98, 0.98);
    }
    pub fn planes(self, bounds: [Vec3; 2]) -> [f32; 2] {
        [0, 2].map(|axis| {
            let i = usize::from(axis == 2);
            let t = (self.offset[i].clamp(-0.98, 0.98) + 1.) * 0.5;
            bounds[0][axis] + (bounds[1][axis] - bounds[0][axis]) * t
        })
    }
}

pub struct SliceVolume {
    pub dims: [u32; 3],
    /// RGBA = intensity, skin occupancy, skull occupancy, detailed brain occupancy.
    pub voxels: Vec<u8>,
    pub world_to_texture: [[f32; 4]; 3],
}
impl SliceVolume {
    /// DICOM patient directions and spacing, including downsampling and texel centers.
    pub fn transform(volume: &Volume, mesh: &Mesh, step: usize, dims: [u32; 3]) -> [[f32; 4]; 3] {
        let center = Vec3::from_array(mesh.center_mm);
        [volume.column_direction, volume.row_direction, volume.normal]
            .into_iter()
            .enumerate()
            .map(|(axis, direction)| {
                let extent = volume.spacing[axis] * step as f32 * dims[axis] as f32;
                [
                    100. * direction.x / extent,
                    100. * direction.z / extent,
                    -100. * direction.y / extent,
                    direction.dot(center - volume.origin) / extent + 0.5 / dims[axis] as f32,
                ]
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.dims.iter().all(|&n| n > 0 && n <= 256),
            "Invalid slice volume dimensions"
        );
        let count = self.dims.iter().map(|&n| n as usize).product::<usize>() * 4;
        anyhow::ensure!(self.voxels.len() == count, "Invalid slice volume length");
        anyhow::ensure!(
            self.world_to_texture
                .iter()
                .flatten()
                .all(|v| v.is_finite()),
            "Invalid slice registration"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_removes_quarter_and_mouse_moves_both_planes_with_limits() {
        let bounds = [Vec3::splat(-1.), Vec3::splat(1.)];
        let mut cut = Cutaway::default();
        assert_eq!(cut.planes(bounds), [0., 0.]);
        cut.drag(100., -50., 400.);
        assert_eq!(cut.planes(bounds), [0.5, 0.25]);
        cut.drag(10000., 10000., 400.);
        assert_eq!(cut.offset, [0.98, -0.98]);
        assert!(Cutaway::from_query("?cutaway&detail=phone"));
        assert!(!Cutaway::from_query("?other=cutaway"));
    }
    #[test]
    fn texture_mapping_round_trips_oblique_dicom_coordinates_at_both_resolutions() {
        let volume = Volume {
            dims: [8, 10, 12],
            spacing: [1., 2., 3.],
            origin: Vec3::new(12., -4., 30.),
            column_direction: Vec3::Y,
            row_direction: Vec3::NEG_X,
            normal: Vec3::Z,
            values: Vec::new(),
        };
        let mesh = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            dimensions_mm: [10.; 3],
            center_mm: [8., 5., 36.],
        };
        for step in [1, 2] {
            let dims = volume.dims.map(|v| (v / step) as u32);
            let rows = SliceVolume::transform(&volume, &mesh, step, dims);
            let index = Vec3::new(2., 4., 6.);
            let patient = volume.patient_position(index * Vec3::from_array(volume.spacing));
            let delta = (patient - Vec3::from_array(mesh.center_mm)) / 100.;
            let world = Vec3::new(delta.x, delta.z, -delta.y).extend(1.);
            for axis in 0..3 {
                let actual = glam::Vec4::from_array(rows[axis]).dot(world);
                let expected = (index[axis] / step as f32 + 0.5) / dims[axis] as f32;
                assert!((actual - expected).abs() < 1e-5);
            }
        }
    }
}
