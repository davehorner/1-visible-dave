use nalgebra_glm as glm;

pub const NAMES: [&str; 3] = ["Sagittal", "Transverse", "Coronal"];
pub const SHORT: [&str; 3] = ["S", "T", "C"];
pub const COLORS: [u32; 3] = [0x65d9ce, 0xffad64, 0x88aaff];
pub const DISPLAY_ORDER: [usize; 3] = [1, 0, 2];
pub const ANIMATION_DURATION: f32 = 120.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slices {
    /// Renderer-world X, Y and Z, normalized to the registered MRI bounds.
    pub positions: [f32; 3],
    pub active: usize,
}
/// T, C, then S each complete a sweep before the next scanner starts.
pub fn scanning_slices(progress:f32)->Slices {
    let step=progress.clamp(0.,1.)*3.;
    let turn=(step.floor() as usize).min(2);
    let order=[1,2,0];
    let mut positions=[0.8;3];
    for (i,axis) in order.into_iter().enumerate() {
        positions[axis]=0.8-1.6*(step-i as f32).clamp(0.,1.);
    }
    Slices{positions,active:order[turn]}
}

/// Shared timeline for the physical heads and registered DICOM reslices.
pub fn animated_slices(time:f32)->Slices {
    let time=time.rem_euclid(ANIMATION_DURATION);
    if time<26. {return scanning_slices(((time-8.)/18.).clamp(0.,1.));}
    if time>=92. {
        return scanning_slices((time-92.)/28.);
    }
    let step=(time-26.)/3.;
    let segment=step.floor() as u32;
    let fraction=step.fract();
    let blend=fraction*fraction*(3.-2.*fraction);
    let target=|point:u32,axis:usize| {
        if point==0 {return -0.8;}
        if point>=22 {return 0.8;}
        let mut bits=point.wrapping_mul(747796405).wrapping_add((axis as u32+1).wrapping_mul(2891336453));
        bits=((bits >> ((bits >> 28)+4)) ^ bits).wrapping_mul(277803737);
        bits=(bits >> 22)^bits;
        -0.75+1.5*(bits as f64/u32::MAX as f64) as f32
    };
    Slices {
        positions:std::array::from_fn(|axis| {
            let start=target(segment,axis);
            start+(target(segment+1,axis)-start)*blend
        }),
        active:[1,2,0][segment as usize%3],
    }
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
            self.positions.map(|p| (p * 4096.).round() as i16),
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

/// Dotted in-plane guides plus a diagonal handle for the slice's depth axis.
pub fn mark_plane_intersections(image:&mut brain_viewer_core::dicom_view::SliceImage,axis:usize,slices:Slices) {mark_guides(image,axis,slices,false);}
/// Published Chamber 01 crosshair: two orthogonal guides, with dotted strokes.
pub fn mark_crosshair(image:&mut brain_viewer_core::dicom_view::SliceImage,axis:usize,slices:Slices) {mark_guides(image,axis,slices,true);}
fn mark_guides(image:&mut brain_viewer_core::dicom_view::SliceImage,axis:usize,slices:Slices,classic:bool) {
    if image.width==0 || image.height==0 || !(-1. ..=1.).contains(&slices.positions[axis]) {return;}
    let [horizontal,vertical]=axes(axis);
    let color=|axis:usize| {
        if classic {return if axis==horizontal {[74,220,200,255]}else{[245,190,85,255]};}
        let value=COLORS[axis];[(value>>16) as u8,(value>>8) as u8,value as u8,255]
    };
    let point=[(slices.positions[horizontal]+1.)*0.5*(image.width-1) as f32,
        (1.-slices.positions[vertical])*0.5*(image.height-1) as f32];
    let width=image.width;let height=image.height;
    let mut paint=|x:i32,y:i32,along:f32,distance:f32,axis:usize| {
        if x<0 || y<0 || x>=width as i32 || y>=height as i32 || along.abs().rem_euclid(8.)>3.5 {return;}
        let shade=if distance<=0.9 {color(axis)} else if distance<=1.8 {[24,31,35,255]} else {return;};
        let i=((y as u32*width+x as u32)*4) as usize;
        image.rgba[i..i+4].copy_from_slice(&shade);
    };
    if (-1. ..=1.).contains(&slices.positions[horizontal]) {
        for y in 0..height {
            for x in (point[0].floor() as i32-2)..=(point[0].ceil() as i32+2) {
                paint(x,y as i32,y as f32-point[1],(x as f32-point[0]).abs(),horizontal);
            }
        }
    }
    if (-1. ..=1.).contains(&slices.positions[vertical]) {
        for x in 0..width {
            for y in (point[1].floor() as i32-2)..=(point[1].ceil() as i32+2) {
                paint(x as i32,y,x as f32-point[0],(y as f32-point[1]).abs(),vertical);
            }
        }
    }
    if classic {return;}
    for y in 0..height {
        let center=point[0]+point[1]-y as f32;
        for x in (center.floor() as i32-3)..=(center.ceil() as i32+3) {
            let dx=x as f32-point[0];let dy=y as f32-point[1];
            paint(x,y as i32,(dx-dy)*std::f32::consts::FRAC_1_SQRT_2,
                (dx+dy).abs()*std::f32::consts::FRAC_1_SQRT_2,axis);
        }
    }
}

pub fn dicom_drag_axis(view:usize,slices:Slices,uv:[f32;2],size:[f32;2])->Option<usize> {
    let [u,v]=axes(view);
    let dx=(uv[0]-(slices.positions[u]+1.)*0.5)*size[0];
    let dy=(uv[1]-(1.-slices.positions[v])*0.5)*size[1];
    // The intersection itself retains the existing two-axis crosshair drag.
    if dx*dx+dy*dy<9.*9. {return None;}
    [(u,dx.abs()),(v,dy.abs()),(view,(dx+dy).abs()*std::f32::consts::FRAC_1_SQRT_2)]
        .into_iter().filter(|(_,distance)|*distance<=10.)
        .min_by(|a,b|a.1.total_cmp(&b.1)).map(|(axis,_)|axis)
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum SliceGesture { Head(usize), Crosshair, Stack(usize) }
/// Chamber 01 picks and drags the crosshair directly, as in the published viewer.
pub fn begin_gesture(chamber:usize,view:usize,mut slices:Slices,uv:[f32;2],size:[f32;2])->(SliceGesture,Slices) {
    if chamber==super::classic::ORIGINAL {pick(&mut slices,view,uv);(SliceGesture::Crosshair,slices)}
    else {(slice_gesture(view,slices,uv,size),slices)}
}
pub fn slice_gesture(view:usize,slices:Slices,uv:[f32;2],size:[f32;2])->SliceGesture {
    if let Some(axis)=dicom_drag_axis(view,slices,uv,size) {return SliceGesture::Head(axis);}
    let [u,v]=axes(view);
    let dx=(uv[0]-(slices.positions[u]+1.)*0.5)*size[0];
    let dy=(uv[1]-(1.-slices.positions[v])*0.5)*size[1];
    if dx*dx+dy*dy<9.*9. {return SliceGesture::Crosshair;}
    // Opposite sectors select the same axis. The dotted guides are the
    // boundaries, so selection stays constant throughout each region.
    let angle=dy.atan2(dx).rem_euclid(std::f32::consts::PI);
    let axis=if angle<std::f32::consts::FRAC_PI_2 {view}
        else if angle<3.*std::f32::consts::FRAC_PI_4 {u}else{v};
    SliceGesture::Stack(axis)
}
pub fn drag_slice_stack(view:usize,initial:Slices,start:[f32;2],now:[f32;2])->Slices {
    let mut next=initial;
    next.set(view,initial.positions[view]+2.*(start[1]-now[1]));
    next.active=view;
    next
}
pub fn drag_dicom_axis(view:usize,axis:usize,initial:Slices,start:[f32;2],now:[f32;2],size:[f32;2])->Slices {
    let [u,_]=axes(view);
    let delta=if axis==view {
        let dx=(now[0]-start[0])*size[0];let dy=(now[1]-start[1])*size[1];
        2.*(dx+dy)*std::f32::consts::FRAC_1_SQRT_2/size[0].min(size[1]).max(1.)
    } else if axis==u {2.*(now[0]-start[0])}else{-2.*(now[1]-start[1])};
    let mut next=initial;next.set(axis,initial.positions[axis]+delta);next.active=axis;next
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
    fn original_crosshair_click_and_drag_move_both_in_plane_coordinates() {
        for view in 0..3 {
            let initial=Slices{positions:[0.1,0.2,0.3],active:1};
            let (gesture,mut slices)=begin_gesture(super::super::classic::ORIGINAL,view,initial,[0.73,0.27],[240.,300.]);
            assert_eq!(gesture,SliceGesture::Crosshair);assert_eq!(slices.active,view);
            let [u,v]=axes(view);assert!((slices.positions[u]-0.46).abs()<1e-5);assert!((slices.positions[v]-0.46).abs()<1e-5);
            assert_eq!(slices.positions[view],initial.positions[view]);
            pick(&mut slices,view,[0.2,0.8]);
            assert!((slices.positions[u]+0.6).abs()<1e-5);assert!((slices.positions[v]+0.6).abs()<1e-5);
            assert_eq!(slices.positions[view],initial.positions[view]);assert_eq!(slices.active,view);
        }
    }
    #[test]
    fn original_crosshair_has_two_dotted_guides_without_a_diagonal() {
        for axis in 0..3 {
            let mut image=brain_viewer_core::dicom_view::SliceImage{width:128,height:128,rgba:vec![0;128*128*4]};
            mark_crosshair(&mut image,axis,Slices::default());
            for color in [[74,220,200,255],[245,190,85,255]] {assert!(image.rgba.chunks_exact(4).filter(|p|*p==color).count()>20);}
            let pixel=|x:usize,y:usize|&image.rgba[(y*128+x)*4..][..4];
            assert_eq!(pixel(64,70),[0;4]);assert_eq!(pixel(70,64),[0;4]);
            assert_eq!(pixel(40,87),[0;4],"the published crosshair has no diagonal handle");
        }
    }
    #[test]
    fn dotted_guides_and_depth_handle_match_scanner_colors() {
        for positions in [[0.25,-0.5,0.75],[-0.98;3],[0.98;3]] {
            for axis in 0..3 {
                let slices=Slices{positions,active:axis};
                let mut image=brain_viewer_core::dicom_view::SliceImage{width:128,height:256,rgba:vec![0;128*256*4]};
                mark_plane_intersections(&mut image,axis,slices);
                let [u,v]=axes(axis);
                let x=((positions[u]+1.)*0.5*127.).round() as usize;
                let y=((1.-positions[v])*0.5*255.).round() as usize;
                let color=COLORS[axis];
                let expected=[(color>>16) as u8,(color>>8) as u8,color as u8,255];
                assert!(image.rgba.chunks_exact(4).any(|pixel|pixel==expected),"depth handle must use the displayed axis color");
                for guide_axis in [u,v] {
                    let value=COLORS[guide_axis];let color=[(value>>16) as u8,(value>>8) as u8,value as u8,255];
                    assert!(image.rgba.chunks_exact(4).filter(|pixel|*pixel==color).count()>30);
                }
                let gap_x=if x+6<128 {x+6}else{x-6};
                let gap_y=if y+6<256 {y+6}else{y-6};
                assert_eq!(&image.rgba[(gap_y*128+x)*4..][..4],&[0;4],"vertical guide needs gaps");
                assert_eq!(&image.rgba[(y*128+gap_x)*4..][..4],&[0;4],"horizontal guide needs gaps");
            }
        }
    }
    #[test]
    fn planes_outside_the_image_do_not_leave_edge_guides() {
        for axis in 0..3 {
            let mut image=brain_viewer_core::dicom_view::SliceImage{width:128,height:256,rgba:vec![0;128*256*4]};
            let mut positions=[1.001;3];positions[axis]=0.;
            mark_plane_intersections(&mut image,axis,Slices{positions,active:axis});
            for other in (0..3).filter(|other|*other!=axis) {
                let value=COLORS[other];let color=[(value>>16) as u8,(value>>8) as u8,value as u8,255];
                assert!(!image.rgba.chunks_exact(4).any(|pixel|pixel==color));
            }
        }
    }
    #[test]
    fn regions_select_all_three_stacks_and_drag_keeps_the_chosen_axis() {
        for view in 0..3 {
            let initial=Slices::default();let [u,v]=axes(view);
            for (start,axis) in [([0.7,0.6],view),([0.3,0.4],view),([0.4,0.7],u),([0.6,0.3],u),([0.3,0.6],v),([0.7,0.4],v)] {
                assert_eq!(slice_gesture(view,initial,start,[200.;2]),SliceGesture::Stack(axis));
                assert_eq!(drag_slice_stack(axis,initial,start,start).positions,initial.positions);
                let next=drag_slice_stack(axis,initial,start,[start[0]+0.1,start[1]-0.1]);
                assert!((next.positions[axis]-0.2).abs()<1e-6);
                assert_eq!(next.active,axis);
                for other in (0..3).filter(|other|*other!=axis) {assert_eq!(next.positions[other],initial.positions[other]);}
            }
        }
    }
    #[test]
    fn dragging_each_guide_moves_only_its_own_slice_axis() {
        let initial=Slices::default();
        for view in 0..3 {
            let [u,v]=axes(view);
            for (start,axis,now) in [([0.5,0.8],u,[0.7,0.8]),([0.8,0.5],v,[0.8,0.3]),([0.7,0.3],view,[0.8,0.4])] {
                assert_eq!(dicom_drag_axis(view,initial,start,[200.;2]),Some(axis));
                let next=drag_dicom_axis(view,axis,initial,start,now,[200.;2]);
                assert!(next.positions[axis]>0.2);
                assert_eq!(next.active,axis);
                for other in (0..3).filter(|i|*i!=axis) {assert_eq!(next.positions[other],0.);}
                assert_eq!(drag_dicom_axis(view,axis,initial,start,start,[200.;2]).positions,[0.;3]);
            }
            assert_eq!(dicom_drag_axis(view,initial,[0.5;2],[200.;2]),None);
            let tangent=drag_dicom_axis(view,view,initial,[0.7,0.3],[0.8,0.2],[200.;2]);
            assert!(tangent.positions[view].abs()<1e-6,"drag along the diagonal must not change its slice depth");
        }
    }
    #[test]
    fn post_scan_heads_glide_continuously_between_bounded_destinations() {
        assert_eq!(animated_slices(26.).positions,[-0.8;3]);
        for axis in 0..3 {
            assert_ne!(animated_slices(29.).positions[axis],animated_slices(32.).positions[axis]);
        }
        for tick in 2600..9200 {
            let time=tick as f32/100.;
            let current=animated_slices(time);
            let next=animated_slices(time+0.01);
            for axis in 0..3 {
                assert!(current.positions[axis].abs()<=0.801);
                assert!((current.positions[axis]-next.positions[axis]).abs()<0.02);
            }
        }
    }
    #[test]
    fn surface_scan_sweeps_all_three_slice_axes() {
        for (progress,active,expected) in [(1./6.,1,[0.8,0.,0.8]),(0.5,2,[0.8,-0.8,0.]),(5./6.,0,[0.,-0.8,-0.8]),(1.,0,[-0.8;3])] {
            let slices=scanning_slices(progress);
            assert_eq!(slices.active,active);
            for (actual,expected) in slices.positions.into_iter().zip(expected) {assert!((actual-expected).abs()<1e-6);}
        }
    }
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
