use brain_viewer_core::Camera;
use image::{ExtendedColorType, ImageEncoder};

pub const TOUR_SECONDS: f32 = 12.;
pub const WEBP_FRAMES: u32 = 120;
pub const WEBP_WIDTH: u32 = 320;
pub const WEBP_HEIGHT: u32 = 240;

pub use brain_viewer_core::cinema::quarter_tour as cutaway_tour;

/// Ease from a manually framed camera into the fitted tour without a framing jump.
pub fn resume_camera(base: Camera, mut target: Camera, seconds: f32) -> Camera {
    let t = (seconds / 2.).clamp(0., 1.);
    let t = t * t * (3. - 2. * t);
    target.zoom = base.zoom + (target.zoom - base.zoom) * t;
    for axis in 0..2 {
        target.pan[axis] = base.pan[axis] + (target.pan[axis] - base.pan[axis]) * t;
    }
    target.auto_fit = false;
    target
}

/// A periodic camera path; all position derivatives match at the loop boundary.
pub fn tour(base: Camera, phase: f32, view: usize) -> Camera {
    let t = phase.rem_euclid(1.) * std::f32::consts::TAU;
    let direction = if view == 1 { -1. } else { 1. };
    Camera {
        auto_fit: true,
        yaw: base.yaw + direction * (t + 0.12 * (2. * t).sin()),
        pitch: base.pitch
            + (0.28 * t.sin() + 0.10 * (2. * t).sin())
                * ((1.55 - base.pitch.abs()).max(0.).min(0.38) / 0.38),
        zoom: (base.zoom * (1. + 0.10 * t.sin() + 0.07 * (2. * t).sin())).clamp(0.25, 3.),
        pan: [
            base.pan[0] + 0.12 * t.sin(),
            base.pan[1] + 0.08 * (2. * t).sin(),
        ],
        ..base
    }
}

/// Standard animated WebP container, with full-canvas lossless VP8L frames.
/// Frames are encoded sequentially so raw frame memory does not grow with duration.
pub struct AnimatedWebp {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    frames: u32,
}
fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(tag);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 != 0 {
        out.push(0);
    }
}
fn u24(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes()[..3]);
}
impl AnimatedWebp {
    pub fn new(width: u32, height: u32) -> anyhow::Result<Self> {
        anyhow::ensure!(
            width > 0 && height > 0 && width <= 4096 && height <= 4096,
            "Unsupported WebP canvas size"
        );
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        let mut vp8x = vec![2, 0, 0, 0];
        u24(&mut vp8x, width - 1);
        u24(&mut vp8x, height - 1);
        chunk(&mut bytes, b"VP8X", &vp8x);
        chunk(&mut bytes, b"ANIM", &[0, 0, 0, 255, 0, 0]);
        Ok(Self {
            width,
            height,
            bytes,
            frames: 0,
        })
    }
    pub fn push(&mut self, rgba: &[u8], duration_ms: u32) -> anyhow::Result<()> {
        anyhow::ensure!(
            rgba.len() == self.width as usize * self.height as usize * 4,
            "Invalid RGBA frame size"
        );
        anyhow::ensure!(
            (1..=0xffffff).contains(&duration_ms),
            "Invalid WebP frame duration"
        );
        let rgb: Vec<u8> = rgba
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut encoded = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut encoded).write_image(
            &rgb,
            self.width,
            self.height,
            ExtendedColorType::Rgb8,
        )?;
        anyhow::ensure!(
            encoded.get(..4) == Some(b"RIFF") && encoded.get(8..12) == Some(b"WEBP"),
            "Invalid frame encoding"
        );
        let mut frame = Vec::with_capacity(encoded.len() + 16);
        u24(&mut frame, 0);
        u24(&mut frame, 0);
        u24(&mut frame, self.width - 1);
        u24(&mut frame, self.height - 1);
        u24(&mut frame, duration_ms);
        frame.push(2); // no blending, no disposal
        frame.extend_from_slice(&encoded[12..]);
        chunk(&mut self.bytes, b"ANMF", &frame);
        self.frames += 1;
        anyhow::ensure!(
            self.bytes.len() < 512 * 1024 * 1024,
            "Animation exceeds 512 MB; export fewer/smaller frames"
        );
        Ok(())
    }
    pub fn finish(mut self) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(self.frames > 0, "Animation has no frames");
        let size = u32::try_from(self.bytes.len() - 8)?;
        self.bytes[4..8].copy_from_slice(&size.to_le_bytes());
        Ok(self.bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;
    use std::io::Cursor;
    #[test]
    fn cutaway_tour_visits_all_quarters_and_closes_before_switching() {
        let base = Camera::default();
        let quarters: Vec<_> = [0.,12.,24.,36.].map(|t|cutaway_tour(base,t).slice.unwrap().quarter).into();
        for quarter in brain_viewer_core::cutaway::Quarter::ALL {assert!(quarters.contains(&quarter));}
        let a=cutaway_tour(base,5.999).slice.unwrap();
        let b=cutaway_tour(base,6.001).slice.unwrap();
        assert_ne!(a.quarter,b.quarter);
        assert!(a.offset.iter().chain(b.offset.iter()).all(|v|v.abs()>0.979));
        assert_ne!(cutaway_tour(base,0.).yaw,cutaway_tour(base,12.).yaw);
    }
    #[test]
    fn resumed_tour_starts_at_manual_framing_and_eases_to_fit() {
        let base = Camera { zoom: 0.35, pan: [0.8, -0.4], ..Camera::default() };
        let target = Camera { zoom: 1.4, pan: [0., 0.], ..base };
        let start = resume_camera(base, target, 0.);
        assert_eq!(start.zoom, base.zoom);
        assert_eq!(start.pan, base.pan);
        let middle = resume_camera(base, target, 1.);
        assert!((middle.zoom - 0.875).abs() < 1e-6);
        let end = resume_camera(base, target, 2.);
        assert_eq!(end.zoom, target.zoom);
        assert_eq!(end.pan, target.pan);
    }
    #[test]
    fn animated_webp_decodes_every_frame_and_duration() {
        let mut encoder = AnimatedWebp::new(8, 6).unwrap();
        for c in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
            encoder.push(&c.repeat(48), 100).unwrap();
        }
        let bytes = encoder.finish().unwrap();
        let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
        let frames = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 3);
        for (i, f) in frames.iter().enumerate() {
            assert_eq!(f.delay().numer_denom_ms(), (100, 1));
            assert_eq!(f.buffer().get_pixel(0, 0)[i], 255);
        }
    }
    #[test]
    fn camera_tour_is_periodic_and_moves_all_camera_axes() {
        let base = Camera::default();
        let a = tour(base, 0., 0);
        let b = tour(base, 1., 0);
        let c = tour(base, 0.25, 0);
        assert_eq!(a.yaw, b.yaw);
        assert_eq!(a.pan, b.pan);
        assert_ne!(a.pitch, c.pitch);
        assert_ne!(a.zoom, c.zoom);
        assert_ne!(a.pan, c.pan);
    }
}
