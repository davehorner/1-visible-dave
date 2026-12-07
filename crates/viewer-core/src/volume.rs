use anyhow::{Context, Result, ensure};
use glam::Vec3;
use std::io::{Cursor, Read};

pub struct Volume {
    pub dims: [usize; 3],
    pub spacing: [f32; 3],
    pub origin: Vec3,
    pub column_direction: Vec3,
    pub row_direction: Vec3,
    pub normal: Vec3,
    pub values: Vec<f32>,
}
impl Volume {
    pub fn embedded() -> Result<Self> {
        let mut reader = flate2::read::GzDecoder::new(
            include_bytes!(concat!(env!("OUT_DIR"), "/mri-dicoms.pack.gz")).as_slice(),
        )
        .take(128 * 1024 * 1024);
        let mut magic = [0; 8];
        reader.read_exact(&mut magic)?;
        ensure!(&magic == b"VDICOM01", "Invalid DICOM archive");
        fn integer(reader: &mut impl Read) -> Result<usize> {
            let mut b = [0; 4];
            reader.read_exact(&mut b)?;
            Ok(u32::from_le_bytes(b) as usize)
        }
        let count = integer(&mut reader)?;
        ensure!((2..=1024).contains(&count), "Invalid slice count");
        let mut slices = Vec::new();
        let mut dimensions = [0usize; 2];
        let mut pixel_spacing = [0f32; 2];
        let mut directions = None;
        let mut series = None;
        for _ in 0..count {
            let len = integer(&mut reader)?;
            ensure!(len <= 16 * 1024 * 1024, "DICOM slice is too large");
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes)?;
            let obj = dicom_object::from_reader(Cursor::new(bytes))
                .context("Cannot parse embedded DICOM")?;
            ensure!(
                obj.meta().transfer_syntax() == "1.2.840.10008.1.2",
                "This embedded series must use implicit VR little endian"
            );
            let cols = obj.element_by_name("Columns")?.to_int::<u16>()? as usize;
            let rows = obj.element_by_name("Rows")?.to_int::<u16>()? as usize;
            ensure!(
                cols > 1 && rows > 1 && cols * rows <= 1024 * 1024,
                "Invalid image dimensions"
            );
            let uid = obj
                .element_by_name("SeriesInstanceUID")?
                .to_str()?
                .into_owned();
            if let Some(ref previous) = series {
                ensure!(previous == &uid, "Mixed DICOM series");
            } else {
                series = Some(uid);
            }
            let orient = obj
                .element_by_name("ImageOrientationPatient")?
                .to_multi_float32()?;
            let position = obj
                .element_by_name("ImagePositionPatient")?
                .to_multi_float32()?;
            let spacing = obj.element_by_name("PixelSpacing")?.to_multi_float32()?;
            ensure!(
                orient.len() == 6 && position.len() == 3 && spacing.len() == 2,
                "Invalid DICOM spatial tags"
            );
            let c = Vec3::from_slice(&orient[..3]);
            let r = Vec3::from_slice(&orient[3..]);
            ensure!(
                (c.length() - 1.).abs() < 1e-4
                    && (r.length() - 1.).abs() < 1e-4
                    && c.dot(r).abs() < 1e-4,
                "Invalid slice orientation"
            );
            let n = c.cross(r).normalize();
            let p = Vec3::from_slice(&position);
            if let Some((prev_c, prev_r, _)) = directions {
                ensure!(
                    c.abs_diff_eq(prev_c, 1e-4) && r.abs_diff_eq(prev_r, 1e-4),
                    "Inconsistent orientations"
                );
            }
            directions = Some((c, r, n));
            if dimensions[0] != 0 {
                ensure!(
                    dimensions == [cols, rows] && pixel_spacing == [spacing[1], spacing[0]],
                    "Inconsistent image grid"
                );
            }
            dimensions = [cols, rows];
            pixel_spacing = [spacing[1], spacing[0]];
            ensure!(
                obj.element_by_name("BitsAllocated")?.to_int::<u16>()? == 16,
                "Expected 16-bit MRI pixels"
            );
            let signed = obj
                .element_by_name("PixelRepresentation")?
                .to_int::<u16>()?
                == 1;
            let slope = obj
                .element_by_name("RescaleSlope")
                .ok()
                .and_then(|e| e.to_float32().ok())
                .unwrap_or(1.);
            let intercept = obj
                .element_by_name("RescaleIntercept")
                .ok()
                .and_then(|e| e.to_float32().ok())
                .unwrap_or(0.);
            let pixels = obj.element_by_name("PixelData")?.to_bytes()?;
            ensure!(
                pixels.len() == cols * rows * 2,
                "Unexpected MRI pixel payload length"
            );
            let values: Vec<f32> = pixels
                .as_chunks::<2>().0.iter()
                .map(|b| {
                    let a = [b[0], b[1]];
                    let v = if signed {
                        i16::from_le_bytes(a) as f32
                    } else {
                        u16::from_le_bytes(a) as f32
                    };
                    v * slope + intercept
                })
                .collect();
            ensure!(
                values.iter().all(|v| v.is_finite()),
                "Non-finite MRI intensity"
            );
            slices.push((p.dot(n), p, values));
        }
        slices.sort_by(|a, b| a.0.total_cmp(&b.0));
        let step = slices[1].0 - slices[0].0;
        ensure!(step > 0. && step < 20., "Invalid slice spacing");
        let (column_direction, row_direction, normal) = directions.unwrap();
        for pair in slices.windows(2) {
            ensure!(
                (pair[1].0 - pair[0].0 - step).abs() < 1e-3
                    && (pair[1].1 - pair[0].1 - normal * step).length() < 1e-3,
                "Nonuniform or shifted slice positions"
            );
        }
        let origin = slices[0].1;
        let mut values = Vec::with_capacity(dimensions[0] * dimensions[1] * count);
        for (_, _, slice) in slices {
            values.extend_from_slice(&slice);
        }
        Ok(Self {
            dims: [dimensions[0], dimensions[1], count],
            spacing: [pixel_spacing[0], pixel_spacing[1], step],
            origin,
            column_direction,
            row_direction,
            normal,
            values,
        })
    }
    pub fn patient_position(&self, p: Vec3) -> Vec3 {
        self.origin + self.column_direction * p.x + self.row_direction * p.y + self.normal * p.z
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_dicoms_form_the_correct_physical_volume() {
        let volume = Volume::embedded().unwrap();
        assert_eq!(volume.dims, [256, 256, 124]);
        assert_eq!(volume.spacing, [1., 1., 1.5]);
        assert_eq!(volume.values.len(), 256 * 256 * 124);
        assert!(
            volume
                .patient_position(Vec3::new(0., 0., 184.5))
                .abs_diff_eq(Vec3::new(-184.5, 0., 0.), 1e-4)
        );
    }
}
