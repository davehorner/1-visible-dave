//! Floating two-sided lettering rendered as ordinary depth-tested scene geometry.
//! Rasterize only when the name changes, then merge lit pixels into row quads.
use ab_glyph::{Font,FontArc,ScaleFont,point};
use nalgebra_glm as glm;
use nightshade_render::data::geometry::{Mesh,Vertex};
use std::sync::OnceLock;
const WIDTH:usize=768;
const HEIGHT:usize=144;
pub const CENTER:[f32;3]=[0.,4.35,-1.4];
pub const SIZE:[f32;3]=[3.8,0.72,0.07];
fn font()->&'static FontArc {
    static FONT:OnceLock<FontArc>=OnceLock::new();
    FONT.get_or_init(||FontArc::try_from_slice(include_bytes!("../../../../assets/Inter-Regular.ttf")).expect("embedded Inter font"))
}
fn line_width(text:&str,size:f32)->f32 {let font=font().as_scaled(size);text.chars().map(|c|font.h_advance(font.glyph_id(c))).sum()}
fn wrap(text:&str,size:f32)->Vec<String> {
    let mut lines=Vec::new();let mut line=String::new();
    for word in text.split_whitespace() {
        let next=if line.is_empty(){word.to_owned()}else{format!("{line} {word}")};
        if !line.is_empty() && line_width(&next,size)>WIDTH as f32-48. {lines.push(std::mem::take(&mut line));line=word.to_owned();}else{line=next;}
    }
    if !line.is_empty(){lines.push(line);}lines
}
pub fn mesh(name:&str)->Mesh {mesh_impl(name,false)}
pub fn censored_mesh(index:usize)->Mesh {
    let mut mesh=mesh_impl("Censored",true);
    for vertex in &mut mesh.vertices {vertex.position[0]+=if index==0 {-2.}else{2.};vertex.position[1]+=3.-CENTER[1];vertex.position[2]=-3.83;}
    mesh
}
fn mesh_impl(name:&str,censored:bool)->Mesh {
    let mut pixels=vec![false;WIDTH*HEIGHT];
    let mut draw=|text:&str,size:f32,baseline:f32| {
        let font=font().as_scaled(size);let mut x=(WIDTH as f32-line_width(text,size))*0.5;
        for c in text.chars() {
            let id=font.glyph_id(c);let glyph=id.with_scale_and_position(size,point(x,baseline));
            if let Some(outline)=font.outline_glyph(glyph) {
                let bounds=outline.px_bounds();
                outline.draw(|gx,gy,coverage| {
                    let px=bounds.min.x as i32+gx as i32;let py=bounds.min.y as i32+gy as i32;
                    if coverage>=0.35 && px>=0 && py>=0 && px<WIDTH as i32 && py<HEIGHT as i32 {pixels[py as usize*WIDTH+px as usize]=true;}
                });
            }
            x+=font.h_advance(id);
        }
    };
    if !censored {draw("CHAMBER 03 / ATLAS",20.,28.);}
    let mut size=if censored {64.}else{40.};let mut lines=wrap(name,size);
    while lines.len()>2 && size>22. {size-=2.;lines=wrap(name,size);}
    for (i,line) in lines.iter().enumerate() {draw(line,size,if lines.len()==1 {94.}else{77.+i as f32*44.});}
    let mut vertices=Vec::new();let mut indices=Vec::new();
    for y in 0..HEIGHT {
        let mut x=0;
        while x<WIDTH {
            if !pixels[y*WIDTH+x] {x+=1;continue;}
            let start=x;while x<WIDTH && pixels[y*WIDTH+x] {x+=1;}
            let base=vertices.len() as u32;
            for (px,py) in [(start,y),(start,y+1),(x,y+1),(x,y)] {
                let p=glm::vec3((px as f32/WIDTH as f32-0.5)*3.6,CENTER[1]+0.325-py as f32/HEIGHT as f32*0.65,CENTER[2]+0.05);
                let mut v=Vertex::new(p,glm::vec3(0.,0.,1.));
                v.color=if censored {[1.;4]}else if y<36 {[0.35,0.85,0.8,1.]}else{[1.,0.92,0.79,1.]};vertices.push(v);
            }
            indices.extend([base,base+1,base+2,base,base+2,base+3]);
        }
    }
    // A second, rotated copy is readable from behind rather than mirrored.
    if censored {return Mesh::new(vertices,indices);}
    let count=vertices.len() as u32;
    let back=vertices.iter().map(|v| {
        let mut v=*v;v.position[0]=-v.position[0];v.position[2]=2.*CENTER[2]-v.position[2];v.normal[2]=-1.;v
    }).collect::<Vec<_>>();
    let back_indices=indices.iter().map(|i|i+count).collect::<Vec<_>>();
    vertices.extend(back);indices.extend(back_indices);
    Mesh::new(vertices,indices)
}
#[cfg(test)]
mod tests {
    #[test]
    fn names_fit_the_floating_picture_and_rebuild_as_different_geometry() {
        let a=super::mesh("Right Hippocampus");let b=super::mesh("Cerebellar vermis lobules VIII-X (registered atlas structure)");
        assert!(!a.indices.is_empty());assert_ne!(a.vertices.len(),b.vertices.len());
        for mesh in [a,b] {
            let half=mesh.vertices.len()/2;
            for (front,back) in mesh.vertices[..half].iter().zip(&mesh.vertices[half..]) {
                assert!(front.position[0].abs()<=1.8);assert!((4.02..=4.68).contains(&front.position[1]));
                assert!((front.position[2]-(super::CENTER[2]+0.05)).abs()<1e-5);
                assert_eq!(back.position[0],-front.position[0]);assert_eq!(back.position[1],front.position[1]);
                assert!((back.position[2]-(super::CENTER[2]-0.05)).abs()<1e-5);assert_eq!(back.normal[2],-1.);
            }
        }
    }
}
