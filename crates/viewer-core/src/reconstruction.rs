use crate::{
    mesh::{Mesh, Model},
    segmentation::{self, BrainMask},
    volume::Volume,
};
use anyhow::{Result, ensure};
use glam::Vec3;
use std::sync::OnceLock;

struct Dataset {
    volume: Volume,
    mask: BrainMask,
}
static DATA: OnceLock<Result<Dataset, String>> = OnceLock::new();
fn dataset() -> Result<&'static Dataset> {
    DATA.get_or_init(|| {
        let volume = Volume::embedded().map_err(|e| format!("{e:#}"))?;
        let mask = segmentation::extract(&volume);
        Ok(Dataset { volume, mask })
    })
    .as_ref()
    .map_err(|e| anyhow::anyhow!(e.clone()))
}
pub fn reconstruct(model: Model, threshold_percent: f32) -> Result<Mesh> {
    ensure!(
        (5. ..=80.).contains(&threshold_percent),
        "Surface threshold must be between 5 and 80 percent"
    );
    let data = dataset()?;
    let v = &data.volume;
    let [nx, ny, nz] = v.dims;
    let d = [nx + 2, ny + 2, nz + 2];
    let mut field = vec![0f32; d.iter().product()];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                if data.mask.contains(x, y, z) {
                    field[(x + 1) + d[0] * ((y + 1) + d[1] * (z + 1))] = match model {
                        Model::Tissue => v.values[x + nx * (y + ny * z)],
                        Model::BrainMask => 1.,
                    };
                }
            }
        }
    }
    let iso = match model {
        Model::Tissue => 176. * threshold_percent / 100.,
        Model::BrainMask => 0.5,
    };
    let [sx, sy, sz] = v.spacing;
    let mc = mcubes::MarchingCubes::new(
        (d[0], d[1], d[2]),
        (sx, sy, sz),
        (1., 1., 1.),
        lin_alg::f32::Vec3::new_zero(),
        field,
        iso,
    )?;
    let generated = mc.generate(mcubes::MeshSide::OutsideOnly);
    drop(mc);
    let points = generated
        .vertices
        .into_iter()
        .map(|p| {
            v.patient_position(Vec3::new(p.posit.x - sx, p.posit.y - sy, p.posit.z - sz))
                .to_array()
        })
        .collect();
    Mesh::from_geometry(
        points,
        generated.indices.into_iter().map(|i| i as u32).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_reconstruction_round_trips_to_a_life_size_stl() {
        let mesh = reconstruct(Model::Tissue, 28.).unwrap();
        assert!(mesh.indices.len() / 3 > 100_000);
        for (extent, range) in
            mesh.dimensions_mm
                .into_iter()
                .zip([120. ..160., 160. ..205., 135. ..185.])
        {
            assert!(range.contains(&extent), "Unexpected brain extent: {extent}");
        }
        let exported = Mesh::from_stl(&mesh.stl_bytes()).unwrap();
        assert_eq!(exported.indices.len(), mesh.indices.len());
        for (a, b) in exported.dimensions_mm.into_iter().zip(mesh.dimensions_mm) {
            assert!((a - b).abs() < 0.001);
        }
    }
}
