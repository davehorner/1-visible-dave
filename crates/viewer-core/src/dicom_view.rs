//! Registered orthogonal MRI reslices; axes are renderer-world X, Y, Z.
use crate::cutaway::{Cutaway, SliceVolume};
pub struct SliceImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub fn positions(cut: Cutaway) -> [f32; 3] {
    [cut.offset[0], cut.height.unwrap_or(0.), cut.offset[1]]
}
pub fn reslice(
    volume: &SliceVolume,
    bounds: [[f32; 3]; 2],
    axis: usize,
    cut: Cutaway,
) -> SliceImage {
    reslice_with_atlas(volume,bounds,axis,cut,None,0)
}
/// Registered grayscale MRI with optional crosshair guides.
pub fn reslice_with_lines(volume:&SliceVolume,bounds:[[f32;3];2],axis:usize,cut:Cutaway,show_lines:bool)->SliceImage {
    reslice_impl(volume,bounds,axis,cut,None,0,false,show_lines)
}
pub fn reslice_with_atlas(
    volume: &SliceVolume, bounds: [[f32;3];2], axis: usize, cut: Cutaway,
    atlas: Option<&crate::atlas::Atlas>, selected: u8,
) -> SliceImage {
    reslice_impl(volume,bounds,axis,cut,atlas,selected,false,true)
}
/// Color every registered region and highlight the current shared point.
pub fn reslice_atlas_with_lines(volume:&SliceVolume,bounds:[[f32;3];2],axis:usize,cut:Cutaway,atlas:&crate::atlas::Atlas,selected:u8,show_lines:bool)->SliceImage {
    reslice_impl(volume,bounds,axis,cut,Some(atlas),selected,false,show_lines)
}
/// MRI with only the selected atlas structure colored; other tissue stays grayscale.
pub fn reslice_selected(volume:&SliceVolume,bounds:[[f32;3];2],axis:usize,cut:Cutaway,atlas:&crate::atlas::Atlas,selected:u8)->SliceImage {
    reslice_selected_with_lines(volume,bounds,axis,cut,atlas,selected,true)
}
/// Registered tour slices with optional crosshair guides.
pub fn reslice_selected_with_lines(volume:&SliceVolume,bounds:[[f32;3];2],axis:usize,cut:Cutaway,atlas:&crate::atlas::Atlas,selected:u8,show_lines:bool)->SliceImage {
    reslice_impl(volume,bounds,axis,cut,Some(atlas),selected,true,show_lines)
}
fn reslice_impl(volume:&SliceVolume,bounds:[[f32;3];2],axis:usize,cut:Cutaway,atlas:Option<&crate::atlas::Atlas>,selected:u8,selected_only:bool,show_lines:bool)->SliceImage {
    let axes = match axis {
        0 => [2, 1],
        1 => [0, 2],
        _ => [0, 1],
    };
    let extent = std::array::from_fn::<_, 3, _>(|i| bounds[1][i] - bounds[0][i]);
    let height = 256;
    let width = (256. * extent[axes[0]] / extent[axes[1]].max(0.001))
        .round()
        .clamp(64., 512.) as u32;
    let fraction = positions(cut).map(|p| (p + 1.) * 0.5);
    let mut rgba = vec![0; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let mut point = [0.; 3];
            point[axis] = bounds[0][axis] + extent[axis] * fraction[axis];
            point[axes[0]] = bounds[0][axes[0]] + extent[axes[0]] * x as f32 / (width - 1) as f32;
            point[axes[1]] = bounds[1][axes[1]] - extent[axes[1]] * y as f32 / (height - 1) as f32;
            let uv = volume
                .world_to_texture
                .map(|r| r[0] * point[0] + r[1] * point[1] + r[2] * point[2] + r[3]);
            let value = if uv.iter().all(|v| (0. ..=1.).contains(v)) {
                let ijk = std::array::from_fn::<_, 3, _>(|i| {
                    (uv[i] * volume.dims[i] as f32 - 0.5)
                        .round()
                        .clamp(0., (volume.dims[i] - 1) as f32) as usize
                });
                volume.voxels[((ijk[2] * volume.dims[1] as usize + ijk[1])
                    * volume.dims[0] as usize
                    + ijk[0])
                    * 4]
            } else {
                0
            };
            let pixel = &mut rgba[((y * width + x) * 4) as usize..][..4];
            pixel.copy_from_slice(&[value, value, value, 255]);
            if let Some(atlas)=atlas {
                let id=atlas.label_at_slice_uv(volume,uv);
                if id>0 && (!selected_only || crate::atlas::tour_selection_contains(selected,id)) {
                    let color=atlas.color(id,if crate::atlas::is_combined_tour(selected) {0} else {selected});
                    for c in 0..3 {pixel[c]=(value as f32*0.58+color[c]*255.*0.42).round() as u8;}
                }
            }
            let u = x as f32 / (width - 1) as f32;
            let v = 1. - y as f32 / (height - 1) as f32;
            if show_lines && (u - fraction[axes[0]]).abs() < 1. / width as f32 {
                pixel.copy_from_slice(&[74, 220, 200, 255]);
            }
            if show_lines && (v - fraction[axes[1]]).abs() < 1. / height as f32 {
                pixel.copy_from_slice(&[245, 190, 85, 255]);
            }
        }
    }
    SliceImage {
        width,
        height,
        rgba,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tour_slice_colors_only_selected_structure_in_registered_mri() {
        let (volume,bounds)=crate::reconstruction::dicom_preview().unwrap();
        let atlas=crate::atlas::Atlas::embedded().unwrap();
        let region=atlas.region_mesh(105).unwrap();
        let p=[region.center_mm[0]/100.,region.center_mm[2]/100.,-region.center_mm[1]/100.];
        let q=std::array::from_fn::<_,3,_>(|i|(p[i]-bounds[0][i])/(bounds[1][i]-bounds[0][i])*2.-1.);
        let cut=Cutaway {offset:[q[0],q[2]],height:Some(q[1]),..Default::default()};
        for axis in 0..3 {
            let a=reslice(&volume,bounds,axis,cut);
            let b=reslice_selected(&volume,bounds,axis,cut,atlas,105);
            let hidden=reslice_selected_with_lines(&volume,bounds,axis,cut,atlas,105,false);
            let mut removed=0;
            for (with,without) in b.rgba.chunks_exact(4).zip(hidden.rgba.chunks_exact(4)) {
                if with==[74,220,200,255] || with==[245,190,85,255] {removed+=usize::from(with!=without);}
                else {assert_eq!(with,without,"Hiding guides must preserve MRI and atlas colors");}
            }
            assert!(removed>100,"Both crosshair guides must disappear");

            let different=a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)).filter(|(a,b)|a!=b).count();
            assert!(different>5,"Selected hippocampus must appear on each centered MRI plane");
            assert!(different<(b.width*b.height/10) as usize,"Other anatomy stays grayscale");
            let all=reslice_selected_with_lines(&volume,bounds,axis,cut,atlas,crate::atlas::ALL_TOUR_STRUCTURES,false);
            let selected=reslice_selected_with_lines(&volume,bounds,axis,cut,atlas,105,false);
            let filtered=reslice_selected_with_lines(&volume,bounds,axis,cut,atlas,crate::atlas::ALL_NO_BROAD_TISSUE,false);
            let count=|rgba:&[u8]|rgba.chunks_exact(4).filter(|p|p[0]!=p[1] || p[1]!=p[2]).count();
            assert!(count(&filtered.rgba)<count(&all.rgba),"Broad-tissue overlay must be removed");
            assert!(count(&filtered.rgba)>count(&selected.rgba),"Named regions remain colored");

            assert!(all.rgba.chunks_exact(4).filter(|p|p[0]!=p[1] || p[1]!=p[2]).count()>selected.rgba.chunks_exact(4).filter(|p|p[0]!=p[1] || p[1]!=p[2]).count(),"All must show multiple named atlas regions on DICOM");

        }
    }
    #[test]
    fn registered_slices_sample_each_axis_and_crosshairs_follow_cut() {
        let volume = SliceVolume {
            dims: [2; 3],
            voxels: (0..8).flat_map(|i| [i * 30, 0, 0, 0]).collect(),
            world_to_texture: [[0.5, 0., 0., 0.5], [0., 0.5, 0., 0.5], [0., 0., 0.5, 0.5]],
        };
        let bounds = [[-1.; 3], [1.; 3]];
        let cut = Cutaway {
            offset: [-0.8, -0.8],
            height: Some(-0.8),
            ..Default::default()
        };
        for axis in 0..3 {
            let a = reslice(&volume, bounds, axis, cut);
            let b = reslice(
                &volume,
                bounds,
                axis,
                Cutaway {
                    offset: [0.8, 0.8],
                    height: Some(0.8),
                    ..cut
                },
            );
            assert_eq!(a.rgba.len(), (a.width * a.height * 4) as usize);
            assert_ne!(a.rgba, b.rgba);
        }
        assert!(Cutaway::dicom_from_query("?DICOM"));
        assert!(Cutaway::dicom_from_query("?dicom&detail=phone"));
        assert!(!Cutaway::dicom_from_query("?view=dicom"));
    }
}
