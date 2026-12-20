//! Fixed-step Rapier simulation, cached so seeking and replay do not rebuild it.
use nalgebra_glm as glm;
use rapier3d::{na,prelude::*};
use nightshade_render::data::geometry::Mesh;

const STEPS:usize=360;
pub struct FallPiece {
    pivot:glm::Vec3,
    collider:ColliderBuilder,
    velocity:na::Vector3<f32>,
    spin:na::Vector3<f32>,
}
impl FallPiece {
    pub fn explosive(mesh:&Mesh,motion:&super::fracture::Motion)->Self {
        let mut piece=Self::new(mesh,motion);
        let direction=glm::normalize(&(motion.pivot+motion.direction*0.35+glm::vec3(0.,0.4,0.)));
        piece.velocity=na::Vector3::new(direction.x*7.,3.+direction.y.abs()*3.,direction.z*7.);
        piece.spin*=2.;piece
    }
    pub fn new(mesh:&Mesh,motion:&super::fracture::Motion)->Self {
        let mut unique=std::collections::HashSet::new();
        let points=mesh.vertices.iter().filter(|v|unique.insert(v.position.map(f32::to_bits)))
            .map(|v|na::Point3::new(v.position[0]-motion.pivot.x,v.position[1]-motion.pivot.y,v.position[2]-motion.pivot.z)).collect::<Vec<_>>();
        let collider=ColliderBuilder::round_convex_hull(&points,0.025).unwrap_or_else(|| {
            let low=std::array::from_fn::<_,3,_>(|axis|points.iter().map(|p|p[axis]).fold(f32::INFINITY,f32::min));
            let high=std::array::from_fn::<_,3,_>(|axis|points.iter().map(|p|p[axis]).fold(f32::NEG_INFINITY,f32::max));
            ColliderBuilder::cuboid(((high[0]-low[0])*0.5).max(0.025),((high[1]-low[1])*0.5).max(0.025),((high[2]-low[2])*0.5).max(0.025))
                .translation(na::Vector3::new((high[0]+low[0])*0.5,(high[1]+low[1])*0.5,(high[2]+low[2])*0.5))
        }).friction(0.85).restitution(0.18).density(0.6);
        let side=if motion.direction.x<0. {-1.}else{1.};
        Self{pivot:motion.pivot,collider,
            velocity:na::Vector3::new(side*(3.+motion.distance*0.5),1.5+motion.delay,motion.direction.z*0.35-0.3),
            spin:na::Vector3::new(motion.axis.x,motion.axis.y,motion.axis.z)*(1.3+motion.angle.abs())}
    }
}
#[derive(Clone,Copy)]
struct Pose {position:glm::Vec3,rotation:glm::Quat}
#[derive(Clone)]
pub struct SettledPiece {shape:SharedShape,position:na::Isometry3<f32>}
#[derive(Default)]
pub struct SkinFall {pivots:Vec<glm::Vec3>,poses:Vec<Vec<Pose>>,settled:Vec<SettledPiece>,hand:Option<usize>,#[cfg(test)] hand_contacts:usize}
impl SkinFall {
    pub fn bake(pieces:Vec<FallPiece>)->Self {
        Self::with_debris(pieces,&[])
    }
    pub fn with_debris(pieces:Vec<FallPiece>,debris:&[SettledPiece])->Self {
        Self::simulate(pieces,debris,0.)
    }
    pub fn with_hand(pieces:Vec<FallPiece>,debris:&[SettledPiece])->Self {
        Self::simulate(pieces,debris,1.)
    }
    pub fn with_hard_hand(pieces:Vec<FallPiece>,debris:&[SettledPiece])->Self {Self::simulate(pieces,debris,1.8)}
    pub fn explosion(pieces:Vec<FallPiece>,debris:&[SettledPiece])->Self {Self::simulate(pieces,debris,-1.)}
    fn simulate(pieces:Vec<FallPiece>,debris:&[SettledPiece],strength:f32)->Self {
        let throw_hand=strength>0.;let hard=strength>1. || strength<0.;
        let mut bodies=RigidBodySet::new();let mut colliders=ColliderSet::new();
        for (half,position) in [([8.,0.1,8.],[0.,-0.12,0.]),([0.975,0.605,0.975],[0.,0.605,0.]),([6.,3.,0.1],[0.,3.,-4.025])] {
            colliders.insert(ColliderBuilder::cuboid(half[0],half[1],half[2]).translation(na::Vector3::from(position)).friction(0.95).restitution(0.12).build());
        }
        for piece in debris {
            colliders.insert(ColliderBuilder::new(piece.shape.clone()).position(piece.position).friction(0.85).restitution(0.18).build());
        }
        let mut pivots=pieces.iter().map(|p|p.pivot).collect::<Vec<_>>();
        let mut handles=Vec::new();
        let mut collider_handles=Vec::new();
        let mut releases=Vec::new();
        for mut piece in pieces {
            if hard {piece.collider=piece.collider.collision_groups(InteractionGroups::new(Group::GROUP_1,Group::GROUP_2));}
            releases.push((piece.velocity*0.65,piece.spin*0.3));
            let builder=if throw_hand {RigidBodyBuilder::kinematic_position_based()}else{RigidBodyBuilder::dynamic()};
            let handle=bodies.insert(builder
                .translation(na::Vector3::new(piece.pivot.x,piece.pivot.y+2.5,piece.pivot.z))
                .linvel(piece.velocity).angvel(piece.spin).linear_damping(if hard {1.4}else if throw_hand {0.8}else{0.2}).angular_damping(0.65).ccd_enabled(true).build());
            collider_handles.push(colliders.insert_with_parent(piece.collider.build(),handle,&mut bodies));handles.push(handle);
        }
        let hand=if throw_hand {
            let index=handles.len();pivots.push(glm::vec3(0.,0.,0.));
            let handle=bodies.insert(RigidBodyBuilder::dynamic().translation(na::Vector3::new(2.2*strength,3.6,3.*strength))
                .linvel(na::Vector3::new(-6.*strength,-0.2,-8.*strength)).angvel(na::Vector3::new(0.2,0.4,-0.3))
                .linear_damping(if hard {0.4}else{0.08}).angular_damping(0.6).ccd_enabled(true).build());
            collider_handles.push(colliders.insert_with_parent(super::hand::collider().build(),handle,&mut bodies));
            handles.push(handle);Some(index)
        }else{None};
        let mut poses=handles.iter().map(|_|Vec::with_capacity(STEPS+1)).collect::<Vec<_>>();
        let mut pipeline=PhysicsPipeline::new();let mut islands=IslandManager::new();
        let mut broad=BroadPhaseBvh::new();let mut narrow=NarrowPhase::new();
        let mut joints=ImpulseJointSet::new();let mut multibody=MultibodyJointSet::new();let mut ccd=CCDSolver::new();
        let parameters=IntegrationParameters{dt:1./60.,..Default::default()};
        #[cfg(test)] let mut hand_contacts=0;
        for step in 0..=STEPS {
            // Fracture impulse follows the impact, pushing detached shards clear
            // of the plinth before gravity settles them into the floor pile.
            if throw_hand && step==30 {
                for (handle,(velocity,_)) in handles.iter().zip(&releases) {
                    let body=&mut bodies[*handle];let mass=body.mass();
                    body.apply_impulse(na::Vector3::new(velocity.x.signum()*2.5*strength*mass,0.3*mass,0.),true);
                }
            }
            if hard && step==60 {
                for &handle in &collider_handles[..releases.len()] {colliders[handle].set_collision_groups(InteractionGroups::default());}
            }
            if throw_hand && step==14 {
                for (handle,(velocity,spin)) in handles.iter().zip(&releases) {
                    let body=&mut bodies[*handle];body.set_body_type(RigidBodyType::Dynamic,true);
                    body.set_linvel(*velocity,true);body.set_angvel(*spin,true);
                }
            }
            for (i,handle) in handles.iter().enumerate() {
                let body=&bodies[*handle];let p=body.translation();let q=body.rotation().quaternion();
                poses[i].push(Pose{position:glm::vec3(p.x,p.y,p.z),rotation:glm::Quat::new(q.w,q.i,q.j,q.k)});
            }
            #[cfg(test)] if let Some(hand)=hand {
                for collider in &collider_handles[..hand] {
                    if narrow.contact_pair(collider_handles[hand],*collider).is_some_and(|pair|pair.has_any_active_contact) {hand_contacts+=1;}
                }
            }
            if step<STEPS {pipeline.step(&na::Vector3::new(0.,-9.81,0.),&parameters,&mut islands,&mut broad,&mut narrow,&mut bodies,&mut colliders,&mut joints,&mut multibody,&mut ccd,&(),&());}
        }
        let settled=collider_handles.into_iter().map(|handle| {
            let collider=&colliders[handle];
            SettledPiece{shape:collider.shared_shape().clone(),position:*collider.position()}
        }).collect();
        Self{pivots,poses,settled,hand,#[cfg(test)] hand_contacts}
    }
    pub fn hand_transform(&self,progress:f32)->Option<glm::Mat4> {self.hand.map(|i|self.transform(i,progress))}
    pub fn settled(&self)->&[SettledPiece] {&self.settled}
    pub fn transform(&self,index:usize,progress:f32)->glm::Mat4 {
        let frame=progress.clamp(0.,1.)*STEPS as f32;
        let a=self.poses[index][frame.floor() as usize];let b=self.poses[index][(frame.ceil() as usize).min(STEPS)];
        let t=frame.fract();let mut end=b.rotation;
        if a.rotation.coords.dot(&end.coords)<0. {end=-end;}
        let rotation=glm::quat_slerp(&a.rotation,&end,t).normalize();
        glm::translation(&(a.position+(b.position-a.position)*t))*glm::quat_to_mat4(&rotation)*glm::translation(&-self.pivots[index])
    }
}

#[cfg(test)]
mod tests {
    use super::{FallPiece,SkinFall};
    use nalgebra_glm as glm;
    #[test]
    fn simulated_pieces_fall_collide_settle_and_replay_the_same_poses() {
        let mesh=nightshade_render::data::procedural_meshes::create_cube_mesh();
        let pieces=super::super::fracture::partition_with_count(&mesh,42,2);
        let bake=||SkinFall::bake(pieces.iter().map(|p|FallPiece::new(&p.mesh,&p.motion)).collect());
        let fall=bake();let repeated=bake();
        for (i,piece) in pieces.iter().enumerate() {
            assert_eq!(fall.transform(i,0.),repeated.transform(i,0.));
            assert_eq!(fall.transform(i,1.),repeated.transform(i,1.));
            assert_eq!(fall.transform(i,1.),fall.transform(i,2.));
            let min_y=|progress|piece.mesh.vertices.iter().map(|v| {
                let p=v.position;(fall.transform(i,progress)*glm::vec4(p[0],p[1],p[2],1.)).y
            }).fold(f32::INFINITY,f32::min);
            assert!(min_y(0.1)<min_y(0.),"gravity must lower the pieces");
            assert!(min_y(1.)>=-0.08 && min_y(1.)<0.15,"pieces must settle on the actual floor");
            let a=fall.transform(i,0.9);let b=fall.transform(i,1.);
            assert!((a-b).norm()<0.15,"the final cutaway must keep settled pieces stable");
        }
    }
    #[test]
    fn thrown_hand_hits_anatomy_and_replays_a_real_collision() {
        let mesh=nightshade_render::data::procedural_meshes::create_cube_mesh();
        let pieces=super::super::fracture::partition_with_count(&mesh,42,4);
        let fall=SkinFall::with_hand(pieces.iter().map(|p|FallPiece::new(&p.mesh,&p.motion)).collect(),&[]);
        assert!(fall.hand_contacts>0,"the hand must collide with anatomy, not pass through it");
        assert_eq!(fall.settled().len(),5,"the hand is part of the accumulated physical pile");
        let start=fall.hand_transform(0.).unwrap();let impact=fall.hand_transform(0.06).unwrap();
        assert!((start-impact).norm()>2.,"the hand must visibly fly toward the head");
        for i in 0..pieces.len() {assert!(fall.transform(i,1.).iter().all(|p|p.is_finite()));}
        let hand=super::super::hand::mesh();
        let min_y=hand.vertices.iter().map(|v|(fall.hand_transform(1.).unwrap()*glm::vec4(v.position[0],v.position[1],v.position[2],1.)).y).fold(f32::INFINITY,f32::min);
        assert!(min_y>=-0.08,"hand must stay above the floor: {min_y}");
    }
    #[test]
    fn hard_throw_hits_and_clears_all_released_pieces_from_the_plinth() {
        let mesh=nightshade_render::data::procedural_meshes::create_cube_mesh();
        let pieces=super::super::fracture::partition_with_count(&mesh,42,4);
        let fall=SkinFall::with_hard_hand(pieces.iter().map(|p|FallPiece::new(&p.mesh,&p.motion)).collect(),&[]);
        assert!(fall.hand_contacts>0);assert_eq!(fall.settled().len(),5);
        for (i,piece) in pieces.iter().enumerate() {
            let minimum=piece.mesh.vertices.iter().map(|v|(fall.transform(i,1.)*glm::vec4(v.position[0],v.position[1],v.position[2],1.)).y).fold(f32::INFINITY,f32::min);
            assert!((-0.08..0.25).contains(&minimum),"hard-hit piece must settle on the floor: {minimum}");
        }
    }
    #[test]
    fn later_falls_collide_with_settled_debris_without_moving_it() {
        let mesh=nightshade_render::data::procedural_meshes::create_cube_mesh();
        let pieces=super::super::fracture::partition_with_count(&mesh,42,2);
        let inputs=||pieces.iter().map(|p|FallPiece::new(&p.mesh,&p.motion)).collect();
        let first=SkinFall::bake(inputs());let prior=first.settled().to_vec();
        let second=SkinFall::with_debris(inputs(),&prior);
        assert_eq!(second.settled().len(),2,"previous static pieces must not be archived twice");
        for (before,after) in prior.iter().zip(first.settled()) {assert_eq!(before.position,after.position);}
        assert!((0..2).any(|i|(first.transform(i,1.)-second.transform(i,1.)).norm()>0.05),"older pieces must affect subsequent collisions");
    }
}
