use nalgebra_glm as glm;

pub const NAMES: [&str; 3] = ["Sagittal", "Transverse", "Coronal"];
pub const SHORT: [&str; 3] = ["S", "T", "C"];
pub const COLORS: [u32; 3] = [0x65d9ce, 0xffad64, 0x88aaff];
pub const DISPLAY_ORDER: [usize; 3] = [1, 0, 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slices {
    /// Renderer-world X, Y and Z, normalized to the registered MRI bounds.
    pub positions: [f32; 3],
    pub active: usize,
}
impl Default for Slices {
    fn default() -> Self {
        Self {
            positions: [0.; 3],
            active: 1,
        }
    }
}
impl Slices {
    pub fn cut(self) -> brain_viewer_core::cutaway::Cutaway {
        brain_viewer_core::cutaway::Cutaway {
            offset: [self.positions[0], self.positions[2]],
            height: Some(self.positions[1]),
            ..Default::default()
        }
    }
    pub fn key(self) -> ([i16; 3], usize) {
        (
            self.positions.map(|p| (p * 256.).round() as i16),
            self.active,
        )
    }
    pub fn set(&mut self, axis: usize, value: f32) {
        self.positions[axis] = value.clamp(-0.98, 0.98);
    }
}
pub fn axes(axis: usize) -> [usize; 2] {
    match axis {
        0 => [2, 1],
        1 => [0, 2],
        _ => [0, 1],
    }
}

/// Contained image rectangle, in the same logical coordinates as pointer events.
pub fn image_rect(bounds: [f32; 4], size: [u32; 2]) -> [f32; 4] {
    if size.contains(&0) || bounds[2] <= 0. || bounds[3] <= 0. {
        return [bounds[0], bounds[1], 0., 0.];
    }
    let scale = (bounds[2] / size[0] as f32).min(bounds[3] / size[1] as f32);
    let width = size[0] as f32 * scale;
    let height = size[1] as f32 * scale;
    [
        bounds[0] + (bounds[2] - width) * 0.5,
        bounds[1] + (bounds[3] - height) * 0.5,
        width,
        height,
    ]
}
pub fn uv(point: [f32; 2], rect: [f32; 4], clamp: bool) -> Option<[f32; 2]> {
    if rect[2] <= 0. || rect[3] <= 0. {
        return None;
    }
    let u = (point[0] - rect[0]) / rect[2];
    let v = (point[1] - rect[1]) / rect[3];
    if !clamp && (!(0. ..=1.).contains(&u) || !(0. ..=1.).contains(&v)) {
        return None;
    }
    Some([u.clamp(0., 1.), v.clamp(0., 1.)])
}
pub fn pick(slices: &mut Slices, axis: usize, uv: [f32; 2]) {
    let [horizontal, vertical] = axes(axis);
    slices.set(horizontal, uv[0] * 2. - 1.);
    slices.set(vertical, 1. - uv[1] * 2.);
    slices.active = axis;
}
pub fn world_position(bounds: [[f32; 3]; 2], slices: Slices) -> [f32; 3] {
    std::array::from_fn(|axis| {
        bounds[0][axis] + (bounds[1][axis] - bounds[0][axis]) * (slices.positions[axis] + 1.) * 0.5
    })
}

#[derive(Clone, Copy)]
pub struct Geometry {
    pub view_projection: glm::Mat4,
    pub bounds: [[f32; 3]; 2],
    pub heads: [[f32; 3]; 3],
    pub visible: bool,
    pub occlusion: [u64; 576],
}
impl Geometry {
    pub fn occlusion_svg(&self) -> String {
        let mut path=String::new();
        for y in 0..144 { let mut x=0; while x<256 {
            let set=|x:usize| self.occlusion[(y*256+x)/64] & (1u64<<((y*256+x)%64)) != 0;
            if !set(x) {x+=1;continue;}
            let start=x;while x<256&&set(x){x+=1;}
            use std::fmt::Write;
            let _=write!(path,"M{start} {y}h{}v1H{start}z",x-start);
        }}
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 144' preserveAspectRatio='none'><rect width='256' height='144' fill='white'/><path d='{path}' fill='black'/></svg>")
    }

    /// Two 16:9 pictures, centered together on the back wall with a small gap.
    pub fn wall_picture(&self, index: usize) -> Option<[[f32; 4]; 3]> {
        let origin = self.view_projection * glm::vec4(-3.8 + index.min(1) as f32 * 4., 4.0125, -3.89, 1.);
        let right = self.view_projection * glm::vec4(3.6, 0., 0., 0.);
        let down = self.view_projection * glm::vec4(0., -2.025, 0., 0.);
        let corners = [origin, origin+right, origin+right+down, origin+down];
        if corners.iter().any(|p| p.w <= 0.01 || !p.iter().all(|v| v.is_finite())) { return None; }
        let a=corners[0].xy()/corners[0].w;
        let b=corners[1].xy()/corners[1].w;
        let c=corners[3].xy()/corners[3].w;
        if (b.x-a.x)*(c.y-a.y)-(b.y-a.y)*(c.x-a.x) >= 0. { return None; }
        Some([origin.into(),right.into(),down.into()])
    }
    pub fn project(&self, point: [f32; 3]) -> Option<[f32; 2]> {
        let p = self.view_projection * glm::vec4(point[0], point[1], point[2], 1.);
        if p.w <= 0. {
            return None;
        }
        Some([p.x / p.w * 0.5 + 0.5, 0.5 - p.y / p.w * 0.5])
    }
    fn line_parameter(&self, uv: [f32; 2], axis: usize) -> Option<f32> {
        let inverse = self.view_projection.try_inverse()?;
        let near = inverse * glm::vec4(uv[0] * 2. - 1., 1. - uv[1] * 2., 0., 1.);
        let far = inverse * glm::vec4(uv[0] * 2. - 1., 1. - uv[1] * 2., 0.9, 1.);
        let origin = near.xyz() / near.w;
        let direction = glm::normalize(&(far.xyz() / far.w - origin));
        let mut unit = glm::Vec3::zeros();
        unit[axis] = 1.;
        let b = glm::dot(&unit, &direction);
        let denominator = 1. - b * b;
        if denominator < 0.015 {
            return None;
        }
        let delta = origin - glm::Vec3::from(self.heads[axis]);
        Some((glm::dot(&unit, &delta) - b * glm::dot(&direction, &delta)) / denominator)
    }
    /// Closest points between the mouse ray and the scanner's translation axis.
    /// Subtracting the grab parameter avoids a jump when grabbing off-center.
    pub fn drag(&self, axis: usize, start: [f32; 2], now: [f32; 2], initial: f32) -> f32 {
        let span = (self.bounds[1][axis] - self.bounds[0][axis]).max(0.001);
        let delta = match (
            self.line_parameter(start, axis),
            self.line_parameter(now, axis),
        ) {
            (Some(a), Some(b)) => (b - a) / span * 2.,
            _ => (start[1] - now[1]) * 2.5,
        };
        (initial + delta).clamp(-0.98, 0.98)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dicom_clicks_account_for_letterboxing_and_link_the_other_axes() {
        let rect = image_rect([10., 20., 200., 100.], [100, 100]);
        assert_eq!(rect, [60., 20., 100., 100.]);
        assert!(uv([20., 50.], rect, false).is_none());
        let mut slices = Slices {
            positions: [0.1, 0.2, 0.3],
            active: 1,
        };
        pick(&mut slices, 1, uv([135., 45.], rect, false).unwrap());
        assert_eq!(slices.positions, [0.5, 0.2, 0.5]);
        pick(&mut slices, 0, [0.25, 0.75]);
        assert_eq!(slices.positions, [0.5, -0.5, -0.5]);
    }
    #[test]
    fn picture_mask_preserves_background_and_cuts_foreground_runs() {
        let mut geometry=Geometry {view_projection:glm::identity(),bounds:[[0.;3];2],heads:[[0.;3];3],visible:true,occlusion:[0;576]};
        geometry.occlusion[0]=0b11100;
        let svg=geometry.occlusion_svg();
        assert!(svg.contains("fill='white'"));
        assert!(svg.contains("M2 0h3v1H2z"));
        assert!(svg.contains("fill='black'"));
    }
    #[test]
    fn wall_picture_tracks_camera_and_rejects_backside() {
        for x in [-4., 0., 5.] {
            let make = |z| Geometry { view_projection: glm::perspective(1.5, 0.8, 0.1, 100.) * glm::look_at(&glm::vec3(x,3.,z), &glm::vec3(3.4,3.5,-3.89), &glm::vec3(0.,1.,0.)), bounds:[[0.;3];2], heads:[[0.;3];3], visible:true, occlusion:[0;576] };
            let g=make(7.);
            let [o,u,v]=g.wall_picture(0).unwrap();
            for (a,b,world) in [(0.,0.,[-3.8,4.0125,-3.89]),(1.,0.,[-0.2,4.0125,-3.89]),(1.,1.,[-0.2,1.9875,-3.89])] {
                let p=glm::Vec4::from(o)+glm::Vec4::from(u)*a+glm::Vec4::from(v)*b;
                let expected=g.project(world).unwrap();
                assert!((expected[0]-(p.x/p.w*0.5+0.5)).abs()<1e-5);
                assert!((expected[1]-(0.5-p.y/p.w*0.5)).abs()<1e-5);
            }
            assert!(make(-8.).wall_picture(0).is_none());
        }
    }
    #[test]
    fn scanner_axis_drag_tracks_projection_without_jumps() {
        let position = glm::vec3(4., 3., 7.);
        let geometry = Geometry {
            view_projection: glm::perspective(1.5, std::f32::consts::FRAC_PI_4, 0.1, 100.)
                * glm::look_at(&position, &glm::vec3(0., 0., 0.), &glm::vec3(0., 1., 0.)),
            bounds: [[-1.; 3], [1.; 3]],
            heads: [[0.; 3]; 3],
            visible: true,
            occlusion: [0;576],
        };
        for axis in 0..3 {
            let start = geometry.project([0.; 3]).unwrap();
            let mut end = [0.; 3];
            end[axis] = 0.4;
            let uv = geometry.project(end).unwrap();
            assert!((geometry.drag(axis, start, uv, 0.) - 0.4).abs() < 0.002);
            assert!(geometry.drag(axis, start, start, 0.3) - 0.3 < 1e-5);
        }
    }
}
