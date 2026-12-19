//! A small procedural hand: palm, wrist, articulated fingers and an angled thumb.
use nalgebra_glm as glm;
use nightshade_render::data::{geometry::Mesh,procedural_meshes::create_sphere_mesh};
use rapier3d::{na,prelude::*};

fn parts()->Vec<([f32;3],[f32;3],f32)> {
    let mut parts=vec![([0.,0.,0.],[0.43,0.5,0.15],0.),([0.,-0.55,0.],[0.28,0.35,0.13],0.)];
    for (x,length) in [(-0.32,0.68),(-0.11,0.88),(0.11,0.82),(0.32,0.62)] {
        for joint in 0..3 {
            parts.push(([x,0.43+(joint as f32+0.5)*length/3.,0.],[0.085,length/6.+0.045,0.095],-x*0.12));
        }
    }
    parts.push(([-0.48,0.02,0.],[0.12,0.28,0.12],-0.75));
    parts.push(([-0.64,0.25,0.],[0.105,0.22,0.105],-0.5));
    parts
}
fn meshes()->Vec<Mesh> {
    parts().into_iter().map(|(position,scale,angle)| {
        let mut mesh=create_sphere_mesh(1.,12);
        let rotation=glm::quat_angle_axis(angle,&glm::vec3(0.,0.,1.));
        for vertex in &mut mesh.vertices {
            let p=glm::quat_rotate_vec3(&rotation,&glm::vec3(vertex.position[0]*scale[0],vertex.position[1]*scale[1],vertex.position[2]*scale[2]))+glm::Vec3::from(position);
            let n=glm::quat_rotate_vec3(&rotation,&glm::vec3(vertex.normal[0]/scale[0],vertex.normal[1]/scale[1],vertex.normal[2]/scale[2])).normalize();
            vertex.position=p.into();vertex.normal=n.into();
        }
        mesh
    }).collect()
}
pub fn mesh()->Mesh {
    let mut result=create_sphere_mesh(1.,12);result.vertices.clear();result.indices.clear();
    for mesh in meshes() {
        let base=result.vertices.len() as u32;
        result.indices.extend(mesh.indices.into_iter().map(|i|i+base));result.vertices.extend(mesh.vertices);
    }
    result
}
pub fn collider()->ColliderBuilder {
    let parts=meshes().into_iter().map(|mesh| {
        let points=mesh.vertices.iter().map(|v|na::Point3::from(v.position)).collect::<Vec<_>>();
        (na::Isometry3::identity(),SharedShape::convex_hull(&points).expect("volumetric hand part"))
    }).collect();
    ColliderBuilder::compound(parts).density(4.).friction(0.8).restitution(0.12)
}
