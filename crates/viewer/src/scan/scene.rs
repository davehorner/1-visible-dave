use brain_viewer_core::Model;
use super::fracture_sync::{Plan,Recipe};
use gpui_nightshade::{
    host::{SceneHost, SingleViewHost},
    presentation::{AlphaMode, readback::ReadbackRing},
    wgpu,
};
use nalgebra_glm as glm;
use nightshade_render::{
    components::render_world::*,
    data::{
        config::*,
        geometry::{Mesh, Vertex},
        material::Material,
    },
};
use std::f32::consts::TAU;

pub const DURATION: f32 = super::slicing::ANIMATION_DURATION;
pub const PHASE_STARTS:[f32;7]=[0.,8.,26.,42.,58.,78.,92.];
pub const READBACK_CAPACITY: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub time:f32,
    pub phase:usize,
    pub scan:f32,
    pub cloud:bool,
    pub brain:bool,
    pub skull:bool,
    pub skin:bool,
    pub fall:f32,
    pub cutaway:bool,
}
pub const PHASES:[&str;7]=["Empty","Point cloud","Brain","Skull","Skin","Fall","Cutaway"];
pub fn cue(time:f32)->Cue {
    let time=time.rem_euclid(DURATION);
    let phase=PHASE_STARTS.iter().rposition(|start|time>=*start).unwrap_or(0);
    Cue{time,phase,scan:((time-8.)/18.).clamp(0.,1.),cloud:phase==1,
        brain:phase>=2,skull:phase>=3,skin:phase>=4,
        fall:((time-78.)/14.).clamp(0.,1.),cutaway:phase==6}
}
pub fn chamber_cue(chamber:usize,time:f32)->Cue {
    if chamber == super::classic::CHARM {
        let time = time.rem_euclid(super::tour::duration(chamber));
        return Cue { time, phase: (time / super::classic::CHARM_STEP) as usize,
            scan: 0., cloud: false, brain: false, skull: false, skin: false,
            fall: 0., cutaway: false };
    }
    if chamber==super::classic::SUPERNOVA {
        let time=super::supernova::time(time);let phase=super::supernova::phase(time);
        return Cue{time,phase,scan:(time/12.).clamp(0.,1.),cloud:phase==1,brain:phase>=2,skull:phase>=2,skin:phase>=2,fall:super::supernova::progress(time),cutaway:false};
    }
    if chamber!=super::classic::ORIGINAL {return cue(super::tour::scene_time(chamber,time));}
    let c=super::classic::cue(time);
    Cue{time:c.time,phase:c.phase,scan:c.scan,cloud:c.cloud,brain:true,skull:true,skin:true,fall:0.,cutaway:false}
}
pub fn skull_piece_count(seed:u64)->usize {2+(seed%3) as usize}
#[derive(Clone,Copy,Default)]
struct CutawayCopy;
#[derive(Clone,Copy,Default)]
struct FloorDebris {pose:glm::Mat4,chamber:usize}
#[derive(Clone,Copy,Default)]
struct HandProjectile {chamber:usize,generation:usize}

fn cutaway_instance(scene:&mut SingleViewHost,name:String,material:u32) {
    let entity=scene.scene_world.spawn((
        MeshName(name.clone()),MeshKey(nightshade_render::data::generational_registry::registry_name_hash(&name)),
        MorphWeights::default(),CullingMask::default(),MaterialId(material),
        Transform(matrix([0.,2.5,0.],[1.;3])),Visible(false),
        Layer(nightshade_render::data::render_layer::RenderLayer::WORLD),
    ));
    scene.scene_world.set(entity,CutawayCopy);
}
fn shared_instance(scene:&mut SingleViewHost,name:&str,source:&str,material:u32,transform:glm::Mat4,cutaway:bool) {
    let index=*scene.mesh_cache.registry.name_to_index.get(source).expect("registered source mesh");
    scene.mesh_cache.registry.name_to_index.insert(name.to_owned(),index);
    let entity=scene.scene_world.spawn((MeshName(name.into()),
        MeshKey(nightshade_render::data::generational_registry::registry_name_hash(source)),
        MorphWeights::default(),CullingMask::default(),MaterialId(material),Transform(transform),Visible(false),
        Layer(nightshade_render::data::render_layer::RenderLayer::WORLD)));
    if cutaway {scene.scene_world.set(entity,CutawayCopy);}
}
fn cutaway_shell(scene:&mut SingleViewHost,chamber:usize,generation:usize,index:usize,material:u32) {
    cutaway_instance(scene,format!("shell-{chamber}-{generation}-{index}"),material);
}
#[derive(Default)]
struct ChamberVariant {
    seed:u64,fracture_count:usize,fragments:Vec<super::fracture::Motion>,
    skull_fragments:Vec<super::fracture::Motion>,skull_capacity:usize,
    atlas_fragments:Vec<super::fracture::Motion>,atlas_capacity:usize,
    fall_physics:super::physics::SkinFall,shell_capacity:usize,skin_generation:usize,
    floor_colliders:Vec<super::physics::SettledPiece>,
}

struct OriginalFall {
    generation:usize,body_count:usize,seed:u64,skin_count:usize,settled_shown:bool,physics:super::physics::SkinFall,
    debris:Vec<super::physics::SettledPiece>,
}
struct SupernovaFall {
    seed:u64,
    generation:usize,physics:super::physics::SkinFall,debris:Vec<super::physics::SettledPiece>,
    pivots:Vec<glm::Vec3>,settled_shown:bool,
}
pub struct ChamberScene {
    epoch:u64,
    charm_loaded: bool,
    charm_detail: Option<usize>,
    history:[std::sync::Arc<Vec<Recipe>>;5],
    pub(super) following:bool,
    pub host: SceneHost,
    pub ring: ReadbackRing,
    pub points: usize,
    pub triangles: usize,
    pub seed: u64,
    pub fracture_count: usize,
    pub chamber:usize,
    pub censored:bool,
    other_variant:Option<Box<ChamberVariant>>,
    atlas_sources:Option<Vec<String>>,
    atlas_fragments:Vec<super::fracture::Motion>,
    atlas_capacity:usize,
    skull_debris_material:u32,
    atlas_debris_material:u32,
    pub fragments: Vec<super::fracture::Motion>,
    skin_source: Mesh,
    skull_source:Mesh,
    skull_fragments:Vec<super::fracture::Motion>,
    skull_capacity:usize,
    fall_physics:super::physics::SkinFall,
    skin_material: u32,
    shell_capacity: usize,
    skin_generation:usize,
    floor_colliders:Vec<super::physics::SettledPiece>,
    debris_material:u32,
    hand_material:u32,
    pub inspection: Option<super::slicing::Slices>,
    pub frame_slices:Option<super::slicing::Slices>,
    pub tour_region:Option<u8>,
    pub visible_atlas: Option<u8>,
    pub label_region:Option<u8>,
    wall_name:Option<(usize, &'static str)>,
    original_fall:Option<OriginalFall>,
    original_brain_material:u32,
    supernova:Option<SupernovaFall>,
    registered_bounds: [[f32; 3]; 2],
    origin: [f32; 3],
    slice_materials: [u32; 5],
    has_cap: bool,
    sequence: u64,
    picture_mask: Option<super::picture_mask::PictureMask>,
}

/// Extend the T support from inside its base to the moving horizontal arm.
fn transverse_column(height: f32) -> glm::Mat4 {
    let bottom=0.95;
    let top=(height+0.12).max(bottom+0.24);
    matrix([2.65,(bottom+top)*0.5,0.6],[0.24,top-bottom,0.24])
}

fn matrix(position: [f32; 3], scale: [f32; 3]) -> glm::Mat4 {
    glm::translation(&glm::Vec3::from(position)) * glm::scaling(&glm::Vec3::from(scale))
}
pub(super) fn insert(scene: &mut SingleViewHost, name: &str, mesh: Mesh, material: u32, transform: glm::Mat4) {
    nightshade_render::commands::mesh_cache::mesh_cache_insert(
        &mut scene.mesh_cache,
        name.into(),
        mesh,
    );
    scene.scene_world.spawn((
        MeshName(name.into()),
        MeshKey(nightshade_render::data::generational_registry::registry_name_hash(name)),
        MorphWeights::default(),
        CullingMask::default(),
        MaterialId(material),
        Transform(transform),
        Visible(true),
        Layer(nightshade_render::data::render_layer::RenderLayer::WORLD),
    ));
}
fn box_mesh(scene: &mut SingleViewHost, name: &str, material: u32, p: [f32; 3], s: [f32; 3]) {
    insert(
        scene,
        name,
        nightshade_render::data::procedural_meshes::create_cube_mesh(),
        material,
        matrix(p, s),
    );
}
fn material(scene: &mut SingleViewHost, color: [f32; 3], metallic: f32, emissive: f32) -> u32 {
    material_with_sides(scene, color, metallic, emissive, true)
}
fn material_with_sides(scene: &mut SingleViewHost, color: [f32; 3], metallic: f32, emissive: f32, double_sided: bool) -> u32 {
    scene.state.render_materials.add(Material {
        base_color: [color[0], color[1], color[2], 1.],
        metallic,
        roughness: if metallic > 0. { 0.3 } else { 0.55 },
        emissive_factor: color.map(|v| v * emissive),
        double_sided,
        clearcoat_factor: if metallic > 0. { 0.5 } else { 0. },
        ..Default::default()
    })
}

fn single_sided_material(scene: &mut SingleViewHost, color: [f32; 3], metallic: f32, emissive: f32) -> u32 {
    material_with_sides(scene, color, metallic, emissive, false)
}

/// Give the presentation panels an inner surface and close their cut edges.
/// The original anatomical meshes and exported physical surfaces are untouched.
/// Reuse byte-identical vertices without changing any triangle or shading attribute.
fn compact_mesh(mesh: Mesh) -> Mesh {
    let mut vertices=Vec::new();
    let mut indices=Vec::with_capacity(mesh.indices.len());
    let mut remap=std::collections::HashMap::<[u32;18],u32>::new();
    for source in mesh.indices {
        let vertex=mesh.vertices[source as usize];
        let mut key=[0u32;18];
        for (slot,value) in key.iter_mut().zip(vertex.position.into_iter().chain(vertex.normal).chain(vertex.tex_coords)
            .chain(vertex.tex_coords_1).chain(vertex.tangent).chain(vertex.color)){*slot=value.to_bits();}
        let index=*remap.entry(key).or_insert_with(||{let index=vertices.len() as u32;vertices.push(vertex);index});
        indices.push(index);
    }
    Mesh::new(vertices,indices)
}
fn thicken(mesh: Mesh) -> Mesh {
    thicken_with(compact_mesh(mesh), 0.018)
}
pub(super) fn thicken_with(mut mesh: Mesh, thickness: f32) -> Mesh {
    use std::collections::HashMap;
    type Key = [i32; 3];
    let count = mesh.vertices.len() as u32;
    let key = |v: &Vertex| -> Key { v.position.map(|p| (p * 10000.).round() as i32) };
    let mut edges: HashMap<(Key, Key), (u32, u32, u32)> = HashMap::new();
    for face in mesh.indices.chunks_exact(3) {
        for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
            let ka = key(&mesh.vertices[a as usize]);
            let kb = key(&mesh.vertices[b as usize]);
            let edge = if ka < kb { (ka, kb) } else { (kb, ka) };
            edges
                .entry(edge)
                .and_modify(|entry| entry.2 += 1)
                .or_insert((a, b, 1));
        }
    }
    let inner = mesh
        .vertices
        .iter()
        .map(|v| {
            let mut inner = *v;
            for axis in 0..3 {
                inner.position[axis] -= v.normal[axis] * thickness;
                inner.normal[axis] = -v.normal[axis];
            }
            inner.color = [0.45, 0.4, 0.35, 1.];
            inner
        })
        .collect::<Vec<_>>();
    let inner_faces = mesh
        .indices
        .chunks_exact(3)
        .flat_map(|f| [f[2] + count, f[1] + count, f[0] + count])
        .collect::<Vec<_>>();
    mesh.vertices.extend(inner);
    mesh.indices.extend(inner_faces);
    for (_, (a, b, n)) in edges {
        if n == 1 {
            let base = mesh.vertices.len() as u32;
            let mut quad = [
                mesh.vertices[a as usize],
                mesh.vertices[b as usize],
                mesh.vertices[(b + count) as usize],
                mesh.vertices[(a + count) as usize],
            ];
            let p = quad.map(|v| glm::Vec3::from(v.position));
            let normal = glm::normalize(&glm::cross(&(p[1] - p[0]), &(p[3] - p[0])));
            for v in &mut quad {
                v.normal = normal.into();
                v.color = [0.6, 0.55, 0.5, 1.];
            }
            mesh.vertices.extend(quad);
            mesh.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    mesh
}

impl ChamberScene {
    pub fn new(width: u32, height: u32) -> Result<Self, Box<dyn std::error::Error>> {
        pollster::block_on(Self::new_async(width, height))
    }
    pub async fn new_async(width: u32, height: u32) -> Result<Self, Box<dyn std::error::Error>> {
        // One integrated reconstruction supplies a common origin for all three layers.
        #[cfg(not(target_family="wasm"))]
        let anatomy = brain_viewer_core::reconstruction::reconstruct_preview(Model::All, 28.)?;
        #[cfg(target_family="wasm")]
        let anatomy = crate::web_worker::reconstruct_scan_preview(28.).await.map_err(|error|error.to_string())?;
        let low = anatomy
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::INFINITY, f32::min);
        let high = anatomy
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let mut scene = SingleViewHost {
            scene_world: Default::default(),
            state: Default::default(),
            mesh_cache: Default::default(),
            texture_cache: Default::default(),
            settings: Default::default(),
            vsync: true,
            debug_draw: Default::default(),
        };
        scene.scene_world.spawn((Transform::default(),));
        scene.settings.atmosphere = Atmosphere::None;
        scene.settings.show_sky = false;
        scene.settings.clear_color = [0.009, 0.013, 0.018, 1.];
        scene.settings.anti_aliasing = AntiAliasing::Fxaa;
        scene.settings.bloom_enabled = true;
        scene.settings.bloom_intensity = 0.045;
        // SceneHost installs geometry/shading/outline, not the optional AO pass.
        scene.settings.ssao_enabled = false;
        scene.state.occlusion_culling_enabled = false;
        for (position, color, intensity) in [
            ([-3., 6., 4.], [0.7, 0.85, 1.], 120.),
            ([4., 3., -1.], [1., 0.12, 0.035], 40.),
            ([0., 5., -3.], [0.3, 0.6, 1.], 110.),
        ] {
            scene.scene_world.spawn((
                nightshade_render::components::light::RenderLightData {
                    light_type: RenderLightType::Point,
                    color: glm::Vec3::from(color),
                    intensity,
                    range: 20.,
                    ..Default::default()
                },
                Transform(glm::translation(&glm::Vec3::from(position))),
            ));
        }
        let steel = material(&mut scene, [0.16, 0.21, 0.25], 0.75, 0.015);
        let dark = material(&mut scene, [0.025, 0.038, 0.047], 0.5, 0.03);
        let floor = single_sided_material(&mut scene, [0.065, 0.082, 0.095], 0.25, 0.02);
        let wall = single_sided_material(&mut scene, [0.025, 0.038, 0.047], 0.5, 0.03);
        let surface_steel = single_sided_material(&mut scene, [0.16, 0.21, 0.25], 0.75, 0.015);
        let red = material(&mut scene, [1., 0.055, 0.018], 0.1, 4.);
        let white = material(&mut scene, [0.48, 0.72, 0.85], 0.1, 1.6);
        let skin = material(&mut scene, [0.58, 0.33, 0.21], 0.15, 0.025);
        let cutaway_skin=material(&mut scene,[0.58,0.33,0.21],0.15,0.025);
        let hand_material=material(&mut scene,[0.78,0.51,0.35],0.,0.015);
        let debris_material=material(&mut scene,[0.58,0.33,0.21],0.15,0.025);
        let skull = material(&mut scene, [0.72, 0.63, 0.41], 0.1, 0.02);
        let skull_debris_material=material(&mut scene,[0.72,0.63,0.41],0.1,0.02);
        let atlas_material=material(&mut scene,[1.;3],0.,0.025);
        let atlas_debris_material=material(&mut scene,[1.;3],0.,0.025);
        let brain = material(&mut scene, [0.65, 0.29, 0.24], 0., 0.05);
        let cloud_material = material(&mut scene, [0.55, 0.83, 0.95], 0., 1.8);
        let plane = scene.state.render_materials.add(Material {
            base_color: [1., 0.08, 0.025, 0.09],
            alpha_mode: nightshade_render::data::material::AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            emissive_factor: [0.4, 0.015, 0.005],
            ..Default::default()
        });
        let mri_material = scene.state.render_materials.add(Material {
            base_color: [1.; 4],
            unlit: true,
            double_sided: true,
            ..Default::default()
        });
        box_mesh(&mut scene, "mri-cap", mri_material, [0.; 3], [0.; 3]);
        // Open room surfaces face into the chamber; there is no solid box
        // underside or rear face to obscure the anatomy when orbiting outside.
        insert(&mut scene, "floor", nightshade_render::data::procedural_meshes::create_plane_mesh(1.), floor, matrix([0., -0.02, 0.], [16., 1., 16.]));
        insert(
            &mut scene,
            "back-wall",
            nightshade_render::data::procedural_meshes::create_quad_mesh(1.),
            wall,
            matrix([0., 3., -3.925], [12., 6., 1.]),
        );
        let censored_black=single_sided_material(&mut scene,[0.;3],0.,0.);
        let censored_white=single_sided_material(&mut scene,[1.;3],0.,1.);
        for id in [censored_black,censored_white] {scene.state.render_materials.entries[(id-1) as usize].material.unlit=true;}
        for i in 0..2 {
            insert(&mut scene,&format!("censored-picture-{i}-black"),nightshade_render::data::procedural_meshes::create_quad_mesh(1.),censored_black,matrix([if i==0 {-2.}else{2.},3.,-3.85],[3.6,2.025,1.]));
            insert(&mut scene,&format!("censored-picture-{i}-text"),super::name_picture::censored_mesh(i),censored_white,glm::Mat4::identity());
        }
        let original_brain_material=material(&mut scene,[1.;3],0.,0.025);
        let name_back=single_sided_material(&mut scene,[0.012,0.026,0.034],0.,0.1);
        let name_ink=single_sided_material(&mut scene,[1.;3],0.,0.9);
        box_mesh(&mut scene,"name-picture-back",name_back,super::name_picture::CENTER,super::name_picture::SIZE);
        insert(&mut scene,"name-picture-text",super::name_picture::mesh("Atlas tour", super::classic::ATLAS),name_ink,glm::Mat4::identity());
        // The wall videos extend from x=-3.8 to x=3.8 and end at y=1.9875.
        box_mesh(&mut scene, "description-back", name_back,
            super::name_picture::DESCRIPTION_CENTER, super::name_picture::DESCRIPTION_SIZE);
        box_mesh(&mut scene, "description-rule", name_ink, [0., 1.89, -3.77], [7.6, 0.025, 0.06]);
        insert(&mut scene, "description-text", super::name_picture::sentence_mesh(super::name_picture::description("Atlas tour").unwrap()),
            name_ink, glm::Mat4::identity());
        let [x,y,z]=super::name_picture::CENTER;
        for (name,position,scale) in [
            ("top",[x,y+0.4,z],[3.94,0.06,0.09]),("bottom",[x,y-0.4,z],[3.94,0.06,0.09]),
            ("left",[x-1.94,y,z],[0.06,0.86,0.09]),("right",[x+1.94,y,z],[0.06,0.86,0.09])
        ] {box_mesh(&mut scene,&format!("name-picture-{name}"),steel,position,scale);}
        box_mesh(
            &mut scene,
            "pedestal",
            steel,
            [0., 0.55, 0.],
            [1.7, 1.1, 1.7],
        );
        box_mesh(
            &mut scene,
            "pedestal-top",
            dark,
            [0., 1.15, 0.],
            [1.95, 0.12, 1.95],
        );
        for side in [-1., 1.] {
            box_mesh(
                &mut scene,
                &format!("rail-{side}"),
                steel,
                [side * 1.65, 2.5, -0.4],
                [0.09, 4.6, 0.12],
            );
            box_mesh(
                &mut scene,
                &format!("rail-glow-{side}"),
                red,
                [side * 1.59, 2.5, -0.32],
                [0.015, 4.3, 0.018],
            );
            box_mesh(
                &mut scene,
                &format!("top-strip-{side}"),
                white,
                [side * 2.7, 5., -1.],
                [0.035, 0.04, 5.],
            );
        }
        box_mesh(
            &mut scene,
            "gantry-top",
            steel,
            [0., 4.8, -0.4],
            [3.4, 0.12, 0.15],
        );
        for i in -5..=5 {
            insert(
                &mut scene,
                &format!("grid-x-{i}"),
                nightshade_render::data::procedural_meshes::create_plane_mesh(1.),
                surface_steel,
                matrix([i as f32, 0.004, 0.], [0.008, 1., 12.]),
            );
            insert(
                &mut scene,
                &format!("grid-z-{i}"),
                nightshade_render::data::procedural_meshes::create_plane_mesh(1.),
                surface_steel,
                matrix([0., 0.004, i as f32], [12., 1., 0.008]),
            );
            insert(
                &mut scene,
                &format!("wall-rib-{i}"),
                nightshade_render::data::procedural_meshes::create_quad_mesh(1.),
                surface_steel,
                matrix([i as f32, 3., -3.87], [0.045, 6., 1.]),
            );
        }
        box_mesh(
            &mut scene,
            "scanner-base",
            dark,
            [2.65, 0.55, 0.6],
            [0.9, 1.1, 0.9],
        );
        box_mesh(
            &mut scene,
            "scanner-column",
            steel,
            [2.65, 1.7, 0.6],
            [0.24, 1.7, 0.24],
        );
        box_mesh(
            &mut scene,
            "scanner-arm",
            steel,
            [2.15, 2.5, 0.6],
            [1.1, 0.18, 0.2],
        );
        box_mesh(
            &mut scene,
            "scanner-eye",
            dark,
            [1.62, 2.5, 0.6],
            [0.22, 0.38, 0.5],
        );
        box_mesh(
            &mut scene,
            "scan-bar",
            plane,
            [0., 2.5, 0.],
            [3.15, 0.018, 0.025],
        );
        box_mesh(
            &mut scene,
            "scan-emitter",
            red,
            [1.49, 2.5, 0.6],
            [0.025, 0.22, 0.25],
        );
        let sagittal = material(&mut scene, [0.02, 0.6, 0.45], 0., 2.);
        let coronal = material(&mut scene, [0.08, 0.2, 0.9], 0., 2.);
        box_mesh(
            &mut scene,
            "scanner-s-rail",
            steel,
            [0., 4.55, 0.65],
            [3.5, 0.1, 0.12],
        );
        box_mesh(
            &mut scene,
            "scanner-s-eye",
            dark,
            [0., 4.35, 0.65],
            [0.3, 0.3, 0.35],
        );
        box_mesh(
            &mut scene,
            "scanner-s-emitter",
            sagittal,
            [0., 4.18, 0.65],
            [0.2, 0.025, 0.25],
        );
        box_mesh(
            &mut scene,
            "scanner-c-rail",
            steel,
            [-1.6, 2.6, 0.],
            [0.1, 0.12, 3.5],
        );
        box_mesh(
            &mut scene,
            "scanner-c-eye",
            dark,
            [-1.6, 2.6, 0.],
            [0.35, 0.35, 0.3],
        );
        box_mesh(
            &mut scene,
            "scanner-c-emitter",
            coronal,
            [-1.4, 2.6, 0.],
            [0.025, 0.25, 0.2],
        );

        // Keep the unmodified surface for explicitly requested fracture changes.
        let mut skin_source = Mesh::new(Vec::new(), Vec::new());
        let mut inner: [(Vec<Vertex>, Vec<u32>); 3] = Default::default();
        for face in anatomy.indices.chunks_exact(3) {
            let vertices = [anatomy.vertices[face[0] as usize],anatomy.vertices[face[1] as usize],anatomy.vertices[face[2] as usize]];
            let layer = vertices[0].layer as usize;
            let group = if layer == 1 {
                None
            } else {
                Some(
                    &mut inner[if layer == 0 {
                        0
                    } else {
                        1 + usize::from(vertices.iter().map(|v| v.position[0]).sum::<f32>() > 0.)
                    }],
                )
            };
            if layer == 1 {
                let base = skin_source.vertices.len() as u32;
                for v in vertices {
                    skin_source.vertices.push(Vertex::new(
                        glm::Vec3::from(v.position),
                        glm::Vec3::from(v.normal),
                    ));
                }
                skin_source.indices.extend([base, base + 1, base + 2]);
                continue;
            }
            let group = group.unwrap();
            let offset = group.0.len() as u32;
            for v in vertices {
                let mut vertex =
                    Vertex::new(glm::Vec3::from(v.position), glm::Vec3::from(v.normal));
                if layer == 0 {
                    vertex.color = [v.color[0], v.color[1], v.color[2], 1.];
                }
                group.0.push(vertex);
            }
            group.1.extend([offset, offset + 1, offset + 2]);
        }
        let skin_source=compact_mesh(skin_source);
        let seed = super::fracture::fresh_seed();
        let mut fragments = Vec::new();
        let mut fall_pieces=Vec::new();
        for (i, piece) in super::fracture::partition(&skin_source, seed)
            .into_iter()
            .enumerate()
        {
            fall_pieces.push(super::physics::FallPiece::new(&piece.mesh,&piece.motion));
            insert(
                &mut scene,
                &format!("shell-0-0-{i}"),
                thicken(piece.mesh),
                skin,
                piece.motion.transform(0.),
            );
            cutaway_shell(&mut scene,0,0,i,cutaway_skin);
            fragments.push(piece.motion);
        }
        let shell_capacity = fragments.len();
        let fall_physics=super::physics::SkinFall::with_hand(fall_pieces,&[]);
        insert(&mut scene,"hand-model",super::hand::mesh(),hand_material,glm::Mat4::identity());
        let hand_entity=scene.scene_world.query_ref::<&MeshName>().iter().find(|(_,n)|n.0=="hand-model").map(|(e,_)|e).unwrap();
        scene.scene_world.set(hand_entity,HandProjectile{chamber:0,generation:0});
        let (vertices,indices)=std::mem::take(&mut inner[0]);
        insert(&mut scene,"brain",compact_mesh(Mesh::new(vertices,indices)),brain,matrix([0.,2.5,0.],[1.;3]));
        for (group,name) in [(1,"classic-skull-left"),(2,"classic-skull-right")] {
            insert(&mut scene,name,compact_mesh(Mesh::new(inner[group].0.clone(),inner[group].1.clone())),skull,matrix([0.,2.5,0.],[1.;3]));
        }
        let (mut vertices,mut indices)=std::mem::take(&mut inner[1]);
        let (right,right_indices)=std::mem::take(&mut inner[2]);
        let offset=vertices.len() as u32;vertices.extend(right);indices.extend(right_indices.into_iter().map(|i|i+offset));
        let skull_source=compact_mesh(Mesh::new(vertices,indices));
        let mut skull_fragments=Vec::new();
        for (i,mut piece) in super::fracture::partition_with_count(&skull_source,seed^0x736b756c6c,skull_piece_count(seed)).into_iter().enumerate() {
            piece.motion.distance*=3.;piece.motion.angle*=2.;
            insert(&mut scene,&format!("skull-piece-0-{i}"),compact_mesh(piece.mesh),skull,piece.motion.transform(1.));
            skull_fragments.push(piece.motion);
        }
        // Fixed, deterministic surface samples, rendered as tiny octahedra in one draw.
        let mut points = 0;
        for band in 0..12 {
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            let stride = (anatomy.vertices.iter().filter(|v| v.layer == 1.).count() / 6500).max(1);
            for v in anatomy
                .vertices
                .iter()
                .filter(|v| v.layer == 1.)
                .step_by(stride)
            {
                if v.layer != 1. {
                    continue;
                }
                let b = (((v.position[1] - low) / (high - low) * 12.).floor() as usize).min(11);
                if b != band {
                    continue;
                }
                let base = vertices.len() as u32;
                for d in [
                    [1., 0., 0.],
                    [-1., 0., 0.],
                    [0., 1., 0.],
                    [0., -1., 0.],
                    [0., 0., 1.],
                    [0., 0., -1.],
                ] {
                    vertices.push(Vertex::new(
                        glm::vec3(
                            v.position[0] + d[0] * 0.006,
                            v.position[1] + d[1] * 0.006,
                            v.position[2] + d[2] * 0.006,
                        ),
                        glm::Vec3::from(v.normal),
                    ));
                }
                indices.extend(
                    [
                        0, 2, 4, 2, 1, 4, 1, 3, 4, 3, 0, 4, 2, 0, 5, 1, 2, 5, 3, 1, 5, 0, 3, 5,
                    ]
                    .map(|i| i + base),
                );
                points += 1;
            }
            insert(
                &mut scene,
                &format!("cloud-{band}"),
                Mesh::new(vertices, indices),
                cloud_material,
                matrix([0., 2.5, 0.], [1.006; 3]),
            );
        }
        // Red diagnostic bounds appear only in the point-cloud monitor.
        for axis in 0..3 {
            for a in [-1., 1.] {
                for b in [-1., 1.] {
                    let mut center = [0., 2.5, 0.];
                    let mut scale = [0.012; 3];
                    scale[axis] = if axis == 1 { high - low + 0.25 } else { 2.6 };
                    let other = (0..3).filter(|v| *v != axis).collect::<Vec<_>>();
                    center[other[0]] += a * if other[0] == 1 {
                        (high - low) * 0.5 + 0.125
                    } else {
                        1.3
                    };
                    center[other[1]] += b * if other[1] == 1 {
                        (high - low) * 0.5 + 0.125
                    } else {
                        1.3
                    };
                    box_mesh(
                        &mut scene,
                        &format!("bounds-{axis}-{a}-{b}"),
                        red,
                        center,
                        scale,
                    );
                }
            }
        }
        let host = SceneHost::from_single_view(scene, width, height, {
            #[cfg(target_family = "wasm")]
            {
                wgpu::Backends::BROWSER_WEBGPU
            }
            #[cfg(not(target_family = "wasm"))]
            {
                gpui_nightshade::default_backends()
            }
        })
        .await?;
        let ring = ReadbackRing::new(
            &host.renderer.device,
            width,
            height,
            0,
            host.renderer.surface_format,
            AlphaMode::Opaque,
            READBACK_CAPACITY,
        )?;
        Ok(Self {
            host,
            ring,
            points,
            triangles: anatomy.indices.len() / 3,
            charm_loaded:false,charm_detail:None,epoch:seed,history:Default::default(),following:false,
            seed,
            fracture_count: super::fracture::DEFAULT_PIECES,
            chamber:0,censored:false,other_variant:None,atlas_sources:None,atlas_fragments:Vec::new(),atlas_capacity:0,skull_debris_material,atlas_debris_material,
            fragments,
            skin_source,skull_source,skull_capacity:skull_fragments.len(),skull_fragments,fall_physics,
            skin_material: skin,
            shell_capacity,skin_generation:0,floor_colliders:Vec::new(),debris_material,hand_material,
            inspection: None,frame_slices:None,tour_region:None,visible_atlas:None,label_region:None,wall_name:None,original_fall:None,original_brain_material,supernova:None,
            registered_bounds: [[-1.25, low + 2.5, -1.25], [1.25, high + 2.5, 1.25]],
            origin: [
                anatomy.center_mm[0] / 100.,
                anatomy.center_mm[2] / 100.,
                -anatomy.center_mm[1] / 100.,
            ],
            slice_materials: [skin, skull, brain, cutaway_skin,atlas_material],
            has_cap: false,
            sequence: 0,
            picture_mask: None,
        })
    }

    pub fn set_slice_bounds(&mut self, bounds: [[f32; 3]; 2]) {
        self.registered_bounds = bounds.map(|bound| {
            std::array::from_fn(|axis| {
                bound[axis] - self.origin[axis] + if axis == 1 { 2.5 } else { 0. }
            })
        });
    }
    pub fn last_sequence(&self) -> u64 {
        self.sequence.saturating_sub(1)
    }
    pub fn print_snapshot(&self) -> Result<super::printing::Snapshot, String> {
        let registry = &self.host.scene.mesh_cache.registry;
        let get = |name: &str| {
            registry
                .name_to_index
                .get(name)
                .and_then(|&i| registry.entries[i as usize].as_ref())
                .cloned()
                .ok_or_else(|| format!("Missing {name} geometry"))
        };
        let skull=self.skull_source.clone();
        let clip = self.inspection.map(|slices| {
            let p = super::slicing::world_position(self.registered_bounds, slices);
            let eye = glm::vec3(
                self.host.yaw.sin() * self.host.pitch.cos(),
                self.host.pitch.sin(),
                self.host.yaw.cos() * self.host.pitch.cos(),
            ) * self.host.distance
                + self.host.target;
            (
                slices.active,
                (p[slices.active] - if slices.active == 1 { 2.5 } else { 0. }) * 100.,
                if eye[slices.active] > p[slices.active] {
                    1.
                } else {
                    -1.
                },
            )
        });
        Ok(super::printing::Snapshot { fracture_count: self.fracture_count,
            skin_cache: Default::default(),
            center_mm: Some([
                self.origin[0] * 100.,
                -self.origin[2] * 100.,
                self.origin[1] * 100.,
            ]),
            seed: self.seed,
            skin: self.skin_source.clone(),
            skull,
            brain: get("brain")?,
            clip,
        })
    }
    fn heads(&self, slices: super::slicing::Slices) -> [[f32; 3]; 3] {
        let p = super::slicing::world_position(self.registered_bounds, slices);
        [[p[0], 4.35, 0.65], [1.62, p[1], 0.6], [-1.6, 2.6, p[2]]]
    }
    pub fn take_picture_mask(&mut self, sequence:u64) -> Option<[u64;576]> {
        self.picture_mask.as_mut()?.take(sequence)
    }
    pub fn geometry(
        &self,
        slices: super::slicing::Slices,
        visible: bool,
    ) -> super::slicing::Geometry {
        super::slicing::Geometry {
            view_projection: self.host.scene.state.view_projection.into(),
            bounds: self.registered_bounds,
            heads: self.heads(slices),
            visible,
            occlusion: [0;576],
        }
    }
    /// The cap uses the same registered reslice pixels and physical bounds as the
    /// DICOM panels, with black background excluded from its presentation mesh.
    pub fn update_cap(
        &mut self,
        image: &brain_viewer_core::dicom_view::SliceImage,
        slices: super::slicing::Slices,
    ) {
        let [u, v] = super::slicing::axes(slices.active);
        let center = super::slicing::world_position(self.registered_bounds, slices);
        let columns = 64usize;
        let rows = 64usize;
        let mut vertices = Vec::new();
        let mut values = Vec::new();
        let mut indices = Vec::new();
        for y in 0..=rows {
            for x in 0..=columns {
                let px = (x as u32 * (image.width - 1) / columns as u32) as usize;
                let py = (y as u32 * (image.height - 1) / rows as u32) as usize;
                let pixel = &image.rgba[(py * image.width as usize + px) * 4..][..4];
                let mut p = center;
                p[u] = self.registered_bounds[0][u]
                    + (self.registered_bounds[1][u] - self.registered_bounds[0][u]) * x as f32
                        / columns as f32;
                p[v] = self.registered_bounds[1][v]
                    - (self.registered_bounds[1][v] - self.registered_bounds[0][v]) * y as f32
                        / rows as f32;
                let mut normal = glm::Vec3::zeros();
                normal[slices.active] = 1.;
                let mut vertex = Vertex::new(glm::Vec3::from(p), normal);
                vertex.color = [
                    (pixel[0] as f32 / 255.).powf(2.2),
                    (pixel[1] as f32 / 255.).powf(2.2),
                    (pixel[2] as f32 / 255.).powf(2.2),
                    1.,
                ];
                vertices.push(vertex);
                values.push(pixel[0].max(pixel[1]).max(pixel[2]));
            }
        }
        for y in 0..rows {
            for x in 0..columns {
                let a = (y * (columns + 1) + x) as u32;
                let b = a + 1;
                let c = a + (columns + 1) as u32;
                let d = c + 1;
                if [a, b, c, d].iter().any(|&i| values[i as usize] > 12) {
                    indices.extend([a, c, b, b, c, d]);
                }
            }
        }
        self.has_cap = !indices.is_empty();
        if self.has_cap {
            nightshade_render::commands::mesh_cache::mesh_cache_insert(
                &mut self.host.scene.mesh_cache,
                "mri-cap".into(),
                Mesh::new(vertices, indices),
            );
        }
    }

    fn skull_prefix(&self)->String {
        if self.chamber!=1 {"skull-piece-0-".into()}else{format!("skull-piece-1-{}-",self.skin_generation)}
    }
    fn swap_variant(&mut self,other:&mut ChamberVariant) {
        macro_rules! swap {($($field:ident),*)=>{$(std::mem::swap(&mut self.$field,&mut other.$field);)*};}
        swap!(seed,fracture_count,fragments,skull_fragments,skull_capacity,atlas_fragments,atlas_capacity,fall_physics,shell_capacity,skin_generation,floor_colliders);
    }
    fn registered_mesh(&self, source: brain_viewer_core::Mesh) -> Mesh {
        let center=[source.center_mm[0]/100.,source.center_mm[2]/100.,-source.center_mm[1]/100.];
        let vertices=source.vertices.into_iter().map(|v| {
            let position=std::array::from_fn::<_,3,_>(|axis|v.position[axis]+center[axis]-self.origin[axis]);
            let mut vertex=Vertex::new(glm::Vec3::from(position),glm::Vec3::from(v.normal));
            vertex.color=[v.color[0],v.color[1],v.color[2],1.];vertex
        }).collect();
        compact_mesh(Mesh::new(vertices,source.indices))
    }

    fn load_charm(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if !self.charm_loaded {
            for i in 0..3 {
                let source = brain_viewer_core::atlas::Atlas::charm_mesh(i)?;
                let mesh = self.registered_mesh(source);
                insert(&mut self.host.scene, &format!("charm-{i}"), mesh,
                    self.slice_materials[4], matrix([0., 2.5, 0.], [1.; 3]));
            }
            self.charm_loaded = true;
        }
        Ok(())
    }

    pub fn switch_chamber(&mut self)->Result<(),Box<dyn std::error::Error>> {
        self.select_chamber(super::classic::next(self.chamber))
    }
    pub fn select_chamber(&mut self,target:usize)->Result<(),Box<dyn std::error::Error>> {
        if target==super::classic::CHARM { self.load_charm()?; }
        if target==self.chamber {return Ok(());}
        if !self.following && self.chamber==super::classic::ORIGINAL && self.original_fall.as_ref().is_some_and(|f|f.settled_shown) {self.next_loop();}
        if !self.following && self.chamber==super::classic::SUPERNOVA && self.supernova.as_ref().is_some_and(|f|f.settled_shown) {self.next_loop();}
        if target!=super::classic::ATLAS && self.chamber!=super::classic::ATLAS {
            self.chamber=target;if target==super::classic::ORIGINAL {self.ensure_original_fall();}
            if target==super::classic::SUPERNOVA && self.supernova.is_none() {self.prepare_supernova(0,Vec::new());}return Ok(());
        }
        if target==super::classic::ATLAS && self.atlas_sources.is_none() {
            use brain_viewer_core::atlas::{Atlas,TOUR_REGIONS,ALL_NO_BROAD_TISSUE,tour_selection_contains};
            let atlas=Atlas::embedded()?;
            let ids=TOUR_REGIONS.into_iter().filter(|id|tour_selection_contains(ALL_NO_BROAD_TISSUE,*id)).collect::<Vec<_>>();
            let sources=atlas.region_meshes(&ids)?.into_iter().map(|(_,source)| {
                self.registered_mesh(source)
            }).collect::<Vec<_>>();
            let mut names=Vec::with_capacity(sources.len());
            for (i,mesh) in sources.into_iter().enumerate() {
                let name=format!("atlas-shared-{i}");
                nightshade_render::commands::mesh_cache::mesh_cache_insert(&mut self.host.scene.mesh_cache,name.clone(),mesh);
                names.push(name);
            }
            self.atlas_sources=Some(names);
        }
        let first=self.other_variant.is_none();
        let mut other=self.other_variant.take().unwrap_or_else(||Box::new(ChamberVariant{fracture_count:super::fracture::DEFAULT_PIECES,..Default::default()}));
        self.swap_variant(&mut other);self.chamber=target;
        self.other_variant=Some(other);
        if first {self.reroll();}
        if target==super::classic::ORIGINAL {self.ensure_original_fall();}
        if target==super::classic::SUPERNOVA && self.supernova.is_none() {self.prepare_supernova(0,Vec::new());}
        Ok(())
    }
    pub fn physical_piece_count(&self)->usize {
        if self.chamber==super::classic::CHARM {return 0;}
        if self.chamber==super::classic::SUPERNOVA {return self.supernova.as_ref().map_or(0,|f|f.pivots.len());}
        if self.chamber==super::classic::ORIGINAL {return self.original_fall.as_ref().map_or(self.fragments.len()+3,|fall|fall.body_count);}
        self.fragments.len()+if self.chamber==1 {self.skull_fragments.len()+self.atlas_fragments.len()}else{0}
    }
    fn recipe(&self)->Recipe {
        if self.chamber==super::classic::CHARM {return Recipe{seed:0,pieces:0};}
        if self.chamber==super::classic::SUPERNOVA {
            let fall=self.supernova.as_ref().expect("selected Supernova");
            Recipe{seed:fall.seed,pieces:10+2*fall.generation}
        } else if self.chamber==super::classic::ORIGINAL {
            // A pending user reroll may already have changed fracture_count.
            // Archive the pieces that actually fell.
            let fall=self.original_fall.as_ref().expect("selected Original");
            Recipe{seed:fall.seed,pieces:fall.skin_count}
        } else {
            Recipe{seed:self.seed,pieces:self.fracture_count}
        }
    }
    pub(super) fn plan(&self)->Plan {
        Plan{epoch:self.epoch,active:self.recipe(),floor:self.history[self.chamber].clone()}
    }

    fn install_recipe(&mut self,recipe:Recipe) {
        if self.recipe()==recipe {return;}
        if self.chamber==super::classic::SUPERNOVA {
            let fall=self.supernova.take().unwrap();
            self.prepare_nova_seeded(fall.generation,fall.debris,recipe.seed);
            return;
        }
        self.fracture_count=recipe.pieces;
        // Original uses Dave's skin meshes, but keeps its own floor and hand.
        let chamber=self.chamber;
        if chamber==super::classic::ORIGINAL {self.chamber=super::classic::DAVE;}
        self.reroll_variant(recipe.seed);
        self.chamber=chamber;
        if chamber==super::classic::ORIGINAL {self.ensure_original_fall();}
    }

    /// Replay at most one completed fall per worker tick, yielding between bakes.
    /// The final transforms become fixed colliders before the next simulation.
    pub(super) fn follow_plan(&mut self,plan:&Plan)->bool {
        let n=self.history[self.chamber].len();
        self.epoch=plan.epoch;
        if let Some(&past)=plan.floor.get(n) {
            self.install_recipe(past);
            let next=plan.floor.get(n+1).copied().unwrap_or(plan.active);
            self.advance_generation(Some(next));
            n+1==plan.floor.len()
        } else {
            self.install_recipe(plan.active);
            true
        }
    }
    pub(super) fn incompatible(&self,plan:&Plan)->bool {
        self.history.iter().any(|h|!h.is_empty()) && (self.epoch!=plan.epoch ||
            !plan.floor.starts_with(&self.history[self.chamber]))
    }
    pub fn next_loop(&mut self) {if self.chamber!=super::classic::CHARM {self.advance_generation(None);}}
    fn advance_generation(&mut self,next:Option<Recipe>) {
        let recipe=self.recipe();
        std::sync::Arc::make_mut(&mut self.history[self.chamber]).push(recipe);
        if self.chamber==super::classic::SUPERNOVA {
            let Some(fall)=self.supernova.take() else{return;};
            let prefix=format!("supernova-body-{}-",fall.generation);
            let entities=self.host.scene.scene_world.query_ref::<&MeshName>().iter()
                .filter_map(|(e,n)|n.0.strip_prefix(&prefix).and_then(|i|i.parse::<usize>().ok()).map(|i|(e,i))).collect::<Vec<_>>();
            for (e,i) in entities {self.host.scene.scene_world.set(e,FloorDebris{pose:fall.physics.transform(i,1.),chamber:super::classic::SUPERNOVA});}
            let mut debris=fall.debris;debris.extend_from_slice(fall.physics.settled());
            self.prepare_nova_seeded(fall.generation+1,debris,next.map_or_else(super::fracture::fresh_seed,|r|r.seed));return;
        }
        if self.chamber==super::classic::ORIGINAL {
            let Some(fall)=self.original_fall.take() else{return;};
            let prefix=format!("original-body-{}-",fall.generation);
            let entities=self.host.scene.scene_world.query_ref::<&MeshName>().iter()
                .filter_map(|(e,n)|n.0.strip_prefix(&prefix).and_then(|i|i.parse::<usize>().ok()).filter(|i|*i<fall.body_count).map(|i|(e,i))).collect::<Vec<_>>();
            for (entity,index) in entities {self.host.scene.scene_world.set(entity,FloorDebris{pose:fall.physics.transform(index,1.),chamber:super::classic::ORIGINAL});}
            let hands=self.host.scene.scene_world.query_ref::<(&HandProjectile,Option<&FloorDebris>)>().iter()
                .filter(|(_, (h,d))|h.chamber==super::classic::ORIGINAL && h.generation==fall.generation && d.is_none()).map(|(e,_)|e).collect::<Vec<_>>();
            for entity in hands {self.host.scene.scene_world.set(entity,FloorDebris{pose:fall.physics.hand_transform(1.).unwrap(),chamber:super::classic::ORIGINAL});}
            let mut debris=fall.debris;debris.extend_from_slice(fall.physics.settled());
            if let Some(r)=next {
                if self.seed!=r.seed || self.fracture_count!=r.pieces {
                    self.fracture_count=r.pieces;
                    self.chamber=super::classic::DAVE;
                    self.reroll_variant(r.seed);
                    self.chamber=super::classic::ORIGINAL;
                }
            }
            self.prepare_original_fall(fall.generation+1,debris);return;
        }
        let skin_prefix=format!("shell-{}-{}-",self.chamber,self.skin_generation);
        let skull_prefix=self.skull_prefix();let atlas_prefix=format!("atlas-{}-{}-",self.chamber,self.skin_generation);
        let skin_count=self.fragments.len();let skull_count=self.skull_fragments.len();
        let entities=self.host.scene.scene_world.query_ref::<(&MeshName,Option<&CutawayCopy>)>().iter()
            .filter_map(|(entity,(name,cutaway))| {
                if cutaway.is_some() {return None;}
                if let Some(i)=name.0.strip_prefix(&skin_prefix).and_then(|i|i.parse::<usize>().ok()).filter(|i|*i<skin_count) {return Some((entity,i,self.debris_material));}
                if self.chamber==1 {
                    if let Some(i)=name.0.strip_prefix(&skull_prefix).and_then(|i|i.parse::<usize>().ok()).filter(|i|*i<skull_count) {return Some((entity,skin_count+i,self.skull_debris_material));}
                    if let Some(i)=name.0.strip_prefix(&atlas_prefix).and_then(|i|i.parse::<usize>().ok()) {return Some((entity,skin_count+skull_count+i,self.atlas_debris_material));}
                }
                None
            }).collect::<Vec<_>>();
        for (entity,index,material) in entities {
            self.host.scene.scene_world.set(entity,FloorDebris{pose:self.fall_physics.transform(index,1.),chamber:self.chamber});
            self.host.scene.scene_world.set(entity,MaterialId(material));
        }
        let hands=self.host.scene.scene_world.query_ref::<(&HandProjectile,Option<&FloorDebris>)>().iter()
            .filter(|(_, (h,d))|d.is_none() && h.chamber==self.chamber && h.generation==self.skin_generation).map(|(e,_)|e).collect::<Vec<_>>();
        for entity in hands {self.host.scene.scene_world.set(entity,FloorDebris{pose:self.fall_physics.hand_transform(1.).unwrap(),chamber:self.chamber});}
        self.floor_colliders.extend_from_slice(self.fall_physics.settled());
        self.skin_generation+=1;self.shell_capacity=0;
        if self.chamber==1 {self.skull_capacity=0;self.atlas_capacity=0;}
        self.fracture_count=next.map_or((self.fracture_count+2).min(self.skin_source.indices.len()/3),|r|r.pieces);
        self.reroll_variant(next.map_or_else(super::fracture::fresh_seed,|r|r.seed));
    }
    pub fn reroll(&mut self) {
        if self.chamber==super::classic::CHARM {return;}
        if self.chamber==super::classic::SUPERNOVA {self.next_loop();return;}
        if self.chamber==super::classic::ORIGINAL && self.original_fall.as_ref().is_some_and(|f|f.settled_shown) {self.next_loop();}
        let chamber=self.chamber;
        if chamber==super::classic::ORIGINAL {self.chamber=super::classic::DAVE;}
        self.reroll_variant(super::fracture::fresh_seed());self.chamber=chamber;
        if chamber==super::classic::ORIGINAL {
            let (generation,debris)=self.original_fall.as_ref().map_or((0,Vec::new()),|f|(f.generation,f.debris.clone()));
            self.prepare_original_fall(generation,debris);
        }
    }
    fn prepare_supernova(&mut self,generation:usize,debris:Vec<super::physics::SettledPiece>) {
        self.prepare_nova_seeded(generation,debris,super::fracture::fresh_seed());
    }
    fn prepare_nova_seeded(&mut self,generation:usize,debris:Vec<super::physics::SettledPiece>,seed:u64) {
        if !self.host.scene.mesh_cache.registry.name_to_index.contains_key("supernova-ring-0") {
            let cyan=material(&mut self.host.scene,[0.05,0.85,1.],0.4,2.);
            let gold=material(&mut self.host.scene,[1.,0.3,0.035],0.4,2.);
            for (i,id) in [cyan,gold,cyan,gold].into_iter().enumerate() {
                let name=format!("supernova-ring-{i}");
                if i==0 {insert(&mut self.host.scene,&name,super::supernova::ring_mesh(),id,glm::identity());}
                else {shared_instance(&mut self.host.scene,&name,"supernova-ring-0",id,glm::identity(),false);}
            }
            for i in 0..24 {
                let name=format!("supernova-spark-{i}");
                if i==0 {insert(&mut self.host.scene,&name,nightshade_render::data::procedural_meshes::create_cube_mesh(),gold,glm::identity());}
                else {shared_instance(&mut self.host.scene,&name,"supernova-spark-0",gold,glm::identity(),false);}
            }
        }
        let count=10+2*generation;
        let mut pieces=super::fracture::partition_for_animation(&self.skin_source,seed,count).into_iter()
            .map(|piece|(piece,self.debris_material,true)).collect::<Vec<_>>();
        pieces.extend(super::fracture::partition_for_animation(&self.skull_source,seed^0x534b554c4c,6)
            .into_iter().map(|piece|(piece,self.skull_debris_material,false)));
        let registry=&self.host.scene.mesh_cache.registry;
        let brain=registry.entries[*registry.name_to_index.get("brain").unwrap() as usize].as_ref().unwrap();
        pieces.extend(super::fracture::partition_for_animation(brain,seed^0x425241494e,8)
            .into_iter().map(|piece|(piece,self.original_brain_material,false)));
        let mut inputs=Vec::new();let mut pivots=Vec::new();
        for (i,(piece,material,skin)) in pieces.into_iter().enumerate() {
            inputs.push(super::physics::FallPiece::explosive(&piece.mesh,&piece.motion));pivots.push(piece.motion.pivot);
            let name=format!("supernova-body-{generation}-{i}");
            let mesh=if skin {thicken(piece.mesh)}else{compact_mesh(piece.mesh)};
            if self.host.scene.mesh_cache.registry.name_to_index.contains_key(&name) {
                nightshade_render::commands::mesh_cache::mesh_cache_insert(&mut self.host.scene.mesh_cache,name,mesh);
            } else {
                insert(&mut self.host.scene,&name,mesh,material,piece.motion.transform(0.));
            }
        }
        let physics=super::physics::SkinFall::explosion(inputs,&debris);
        self.supernova=Some(SupernovaFall{seed,generation,physics,debris,pivots,settled_shown:false});
    }
    fn ensure_original_fall(&mut self) {
        if self.original_fall.as_ref().is_some_and(|f|f.seed==self.seed && f.skin_count==self.fracture_count) {return;}
        let (generation,debris)=self.original_fall.as_ref().map_or((0,Vec::new()),|f|(f.generation,f.debris.clone()));
        self.prepare_original_fall(generation,debris);
    }
    fn prepare_original_fall(&mut self,generation:usize,debris:Vec<super::physics::SettledPiece>) {
        let mut pieces=super::fracture::partition_for_animation(&self.skin_source,self.seed,self.fracture_count)
            .into_iter().map(|p|(p,self.debris_material,true)).collect::<Vec<_>>();
        for (index,name) in ["classic-skull-left","classic-skull-right","brain"].into_iter().enumerate() {
            let registry=&self.host.scene.mesh_cache.registry;
            let source=registry.entries[*registry.name_to_index.get(name).unwrap() as usize].as_ref().unwrap();
            let piece=super::fracture::partition_for_animation(source,self.seed^(index as u64+919),1).pop().unwrap();
            pieces.push((piece,if index<2 {self.skull_debris_material}else{self.original_brain_material},false));
        }
        let count=pieces.len();let mut inputs=Vec::new();
        for (i,(piece,material,skin)) in pieces.into_iter().enumerate() {
            inputs.push(super::physics::FallPiece::new(&piece.mesh,&piece.motion));
            let name=format!("original-body-{generation}-{i}");let mesh=if skin {thicken(piece.mesh)}else{compact_mesh(piece.mesh)};
            if self.host.scene.mesh_cache.registry.name_to_index.contains_key(&name) {
                nightshade_render::commands::mesh_cache::mesh_cache_insert(&mut self.host.scene.mesh_cache,name.clone(),mesh);
                let entities=self.host.scene.scene_world.query_ref::<&MeshName>().iter().filter(|(_,n)|n.0==name).map(|(e,_)|e).collect::<Vec<_>>();
                for entity in entities {self.host.scene.scene_world.set(entity,MaterialId(material));}
            }else{insert(&mut self.host.scene,&name,mesh,material,piece.motion.transform(0.));}
        }
        let physics=super::physics::SkinFall::with_hard_hand(inputs,&debris);
        let exists=self.host.scene.scene_world.query_ref::<(&HandProjectile,Option<&FloorDebris>)>().iter()
            .any(|(_, (h,d))|h.chamber==super::classic::ORIGINAL && h.generation==generation && d.is_none());
        if !exists {
            let entity=self.host.scene.scene_world.spawn((MeshName("hand-model".into()),
                MeshKey(nightshade_render::data::generational_registry::registry_name_hash("hand-model")),MorphWeights::default(),CullingMask::default(),
                MaterialId(self.hand_material),Transform::default(),Visible(false),Layer(nightshade_render::data::render_layer::RenderLayer::WORLD)));
            self.host.scene.scene_world.set(entity,HandProjectile{chamber:super::classic::ORIGINAL,generation});
        }
        self.original_fall=Some(OriginalFall{generation,body_count:count,seed:self.seed,skin_count:self.fracture_count,settled_shown:false,physics,debris});
    }
    fn reroll_variant(&mut self,seed:u64) {
        self.seed=seed;
        let pieces=super::fracture::partition_for_animation(&self.skin_source,self.seed,self.fracture_count);
        self.fragments.clear();let mut fall_pieces=Vec::new();
        for (i,piece) in pieces.into_iter().enumerate() {
            let name=format!("shell-{}-{}-{i}",self.chamber,self.skin_generation);
            fall_pieces.push(super::physics::FallPiece::new(&piece.mesh,&piece.motion));let mesh=thicken(piece.mesh);
            if i<self.shell_capacity {nightshade_render::commands::mesh_cache::mesh_cache_insert(&mut self.host.scene.mesh_cache,name,mesh);}
            else {
                insert(&mut self.host.scene,&name,mesh,self.skin_material,piece.motion.transform(0.));
                cutaway_shell(&mut self.host.scene,self.chamber,self.skin_generation,i,self.slice_materials[3]);self.shell_capacity=i+1;
            }
            self.fragments.push(piece.motion);
        }
        self.skull_fragments.clear();let prefix=self.skull_prefix();
        for (i,mut piece) in super::fracture::partition_with_count(&self.skull_source,self.seed^0x736b756c6c,skull_piece_count(self.seed)).into_iter().enumerate() {
            if self.chamber==1 {fall_pieces.push(super::physics::FallPiece::new(&piece.mesh,&piece.motion));}
            piece.motion.distance*=3.;piece.motion.angle*=2.;let name=format!("{prefix}{i}");let mesh=compact_mesh(piece.mesh);
            if i<self.skull_capacity {nightshade_render::commands::mesh_cache::mesh_cache_insert(&mut self.host.scene.mesh_cache,name,mesh);}
            else {
                insert(&mut self.host.scene,&name,mesh,self.slice_materials[1],piece.motion.transform(1.));
                if self.chamber==1 {cutaway_instance(&mut self.host.scene,name,self.slice_materials[1]);}
                self.skull_capacity=i+1;
            }
            self.skull_fragments.push(piece.motion);
        }
        self.atlas_fragments.clear();
        if self.chamber==1 {
            let sources=self.atlas_sources.as_ref().unwrap().clone();
            for (i,source) in sources.iter().enumerate() {
                let registry=&self.host.scene.mesh_cache.registry;
                let mesh=registry.entries[*registry.name_to_index.get(source).unwrap() as usize].as_ref().unwrap();
                let piece=super::fracture::partition_for_animation(mesh,self.seed^(i as u64+1),1).pop().unwrap();
                fall_pieces.push(super::physics::FallPiece::new(&piece.mesh,&piece.motion));
                let name=format!("atlas-1-{}-{i}",self.skin_generation);
                if i>=self.atlas_capacity {
                    shared_instance(&mut self.host.scene,&name,source,self.slice_materials[4],piece.motion.transform(0.),false);
                    shared_instance(&mut self.host.scene,&name,source,self.slice_materials[4],piece.motion.transform(0.),true);
                    self.atlas_capacity=i+1;
                }
                self.atlas_fragments.push(piece.motion);
            }
        }
        self.fall_physics=super::physics::SkinFall::with_hand(fall_pieces,&self.floor_colliders);
        let exists=self.host.scene.scene_world.query_ref::<(&HandProjectile,Option<&FloorDebris>)>().iter()
            .any(|(_, (h,d))|d.is_none() && h.chamber==self.chamber && h.generation==self.skin_generation);
        if !exists {
            let entity=self.host.scene.scene_world.spawn((MeshName("hand-model".into()),
                MeshKey(nightshade_render::data::generational_registry::registry_name_hash("hand-model")),
                MorphWeights::default(),CullingMask::default(),MaterialId(self.hand_material),Transform::default(),Visible(false),
                Layer(nightshade_render::data::render_layer::RenderLayer::WORLD)));
            self.host.scene.scene_world.set(entity,HandProjectile{chamber:self.chamber,generation:self.skin_generation});
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), Box<dyn std::error::Error>> {
        if self.host.renderer.surface_config.width == width
            && self.host.renderer.surface_config.height == height
        {
            return Ok(());
        }
        self.host.renderer.set_owned_output(width, height)?;
        self.ring = ReadbackRing::new(
            &self.host.renderer.device,
            width,
            height,
            self.sequence,
            self.host.renderer.surface_format,
            AlphaMode::Opaque,
            READBACK_CAPACITY,
        )?;
        Ok(())
    }
    pub fn render(
        &mut self,
        time: f32,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        cloud_override: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let charm = self.chamber == super::classic::CHARM;
        let nova=self.chamber==super::classic::SUPERNOVA;
        if !self.following && nova && super::supernova::time(time)<32. && self.supernova.as_ref().is_some_and(|f|f.settled_shown) {self.next_loop();}
        if nova && super::supernova::progress(time)>=1. && self.inspection.is_none() {
            if let Some(fall)=&mut self.supernova {fall.settled_shown=true;}
        }
        if !self.following && self.chamber==super::classic::ORIGINAL && time.rem_euclid(super::classic::DURATION)<22.
            && self.original_fall.as_ref().is_some_and(|f|f.settled_shown) {self.next_loop();}
        let legacy=if self.chamber==super::classic::ORIGINAL {Some(super::classic::cue(time))}else{None};
        let original_hit=legacy.is_some() && time.rem_euclid(super::classic::DURATION)>=22. && self.inspection.is_none();
        if original_hit && super::classic::fall_progress(time)>=1. {
            if let Some(fall)=&mut self.original_fall {fall.settled_shown=true;}
        }
        let open=legacy.map_or(0.,|c|if self.inspection.is_some(){0.}else{c.open});
        let mut c = chamber_cue(self.chamber,time);
        let object = super::name_picture::object_name(
            self.chamber, c.phase, self.tour_region.or(self.label_region));
        if let Some(name) = object {
            let key = (self.chamber, name);
            if self.wall_name != Some(key) {
                use nightshade_render::commands::mesh_cache::mesh_cache_insert;
                let cache = &mut self.host.scene.mesh_cache;
                mesh_cache_insert(cache, "name-picture-text".into(),
                    super::name_picture::mesh(name, self.chamber));
                mesh_cache_insert(cache, "description-text".into(),
                    super::name_picture::sentence_mesh(super::name_picture::description(name).unwrap_or("")));
                self.wall_name = Some(key);
            }
        }
        if self.inspection.is_some() {
            c.cloud=false;c.brain=true;c.skull=true;c.skin=true;c.fall=0.;c.cutaway=false;
        }
        // Timeline navigation and loop restarts reuse the installed mesh buffers.
        // Only the explicit fracture revision rebuilds geometry.
        let monitor=self.inspection.is_none() && cloud_override;
        let cloud=self.inspection.is_none() && (c.cloud || monitor);
        self.host.yaw=0.3+0.18*(c.time/DURATION*TAU).sin()+yaw;
        self.host.pitch=0.12+pitch;
        self.host.distance=if c.phase>=5 {10.*zoom}else{7.5*zoom};
        self.host.target=glm::vec3(0.,if c.phase>=5 {1.7}else{2.35},0.);
        if charm {
            // One reusable mesh slot bounds memory while browsing the full catalog.
            if c.phase > 3 && self.charm_detail != Some(c.phase) {
                let mesh = self.registered_mesh(brain_viewer_core::atlas::Atlas::charm_mesh(c.phase - 1)?);
                if self.charm_detail.is_none() {
                    insert(&mut self.host.scene, "charm-3", mesh,
                        self.slice_materials[4], matrix([0., 2.5, 0.], [1.; 3]));
                } else {
                    nightshade_render::commands::mesh_cache::mesh_cache_insert(
                        &mut self.host.scene.mesh_cache, "charm-3".into(), mesh);
                }
                self.charm_detail = Some(c.phase);
            }
            // Keep the name plate above the eyes in the close view.
            self.host.yaw = 0.08 + 0.08 * (c.time / DURATION * TAU).sin() + yaw;
            self.host.pitch = if c.phase == 0 { pitch } else { pitch - 0.12 };
            self.host.distance = match c.phase { 0 => 3.25, 3 => 9., _ => 7.2 } * zoom;
            self.host.target = if c.phase == 0 {
                glm::vec3(0., 2.88, 0.7)
            } else {
                glm::vec3(0., 2.5, 0.)
            };
        }
        if let Some(original)=legacy {
            self.host.yaw=0.3+0.22*(original.time/super::classic::DURATION*TAU).sin()+yaw+if original.cloud {0.65*((original.time-16.)/6.*std::f32::consts::PI).sin()}else{0.};
            let push_in=(original.time/4.).min(1.)*(1.-((original.time-24.)/4.).clamp(0.,1.));
            self.host.distance=(7.5-0.7*push_in+original.open*0.5)*zoom;self.host.target=glm::vec3(0.,2.35,0.);
            if original_hit {self.host.distance=11.*zoom;self.host.target=glm::vec3(0.,1.7,0.);}

        }
        if nova {
            let (y,p,d,target)=super::supernova::camera(time);
            self.host.yaw=y+yaw;self.host.pitch=p+pitch;self.host.distance=d*zoom;self.host.target=target;
        }
        let slices = self.inspection.or(self.frame_slices).unwrap_or_else(||if legacy.is_some() {super::classic::slices(time)}else{super::slicing::animated_slices(super::tour::scene_time(self.chamber,time))});
        let p = super::slicing::world_position(self.registered_bounds, slices);
        let heads = self.heads(slices);
        if self.tour_region.is_some() && self.inspection.is_none() && c.phase==2 {
            self.host.target=glm::Vec3::from(p)+glm::vec3(0.,0.45,0.);self.host.distance=4.2*zoom;
        }
        let eye = glm::vec3(
            self.host.yaw.sin() * self.host.pitch.cos(),
            self.host.pitch.sin(),
            self.host.yaw.cos() * self.host.pitch.cos(),
        ) * self.host.distance
            + self.host.target;
        let section=self.inspection.is_some();
        for (layer,id) in self.slice_materials.into_iter().enumerate() {
            let material =
                &mut self.host.scene.state.render_materials.entries[(id - 1) as usize].material;
            if self.inspection.is_some() || (c.cutaway && layer!=0) {
                let sign = if c.cutaway || eye[slices.active] > p[slices.active] {
                    1.
                } else {
                    -1.
                };
                material.reveal_normal = [0.; 3];
                material.reveal_normal[slices.active] = sign;
                let layer_offset=if c.cutaway {
                    let extent=self.registered_bounds[1][slices.active]-self.registered_bounds[0][slices.active];
                    extent*match layer {3=>-0.12,2|4=>0.12,_=>0.}
                }else{0.};
                material.reveal_front = p[slices.active] * sign+layer_offset;
                material.reveal_seam_width = 0.008;
                material.reveal_seam_color = [0.06, 0.25, 0.2];
                material.reveal_seam_strength = 0.4;
            } else if !charm && legacy.is_none() && matches!((layer,c.phase),(2,2)|(4,2)|(0,4)) {
                let reveal=((c.time-PHASE_STARTS[c.phase])/6.).clamp(0.,1.);
                let reveal=reveal*reveal*(3.-2.*reveal);
                material.reveal_normal=[0.,1.,0.];
                material.reveal_front=self.registered_bounds[0][1]+(self.registered_bounds[1][1]-self.registered_bounds[0][1])*reveal;
                material.reveal_seam_width=0.008;
                material.reveal_seam_color=[0.06,0.25,0.2];
                material.reveal_seam_strength=0.4;
            } else {
                material.reveal_front = nightshade_render::data::material::REVEAL_FRONT_DISABLED;
            }
        }
        self.host.scene.state.render_materials.generation += 1;
        let entities = self
            .host
            .scene
            .scene_world
            .query_ref::<(&MeshName,Option<&CutawayCopy>,Option<&FloorDebris>,Option<&HandProjectile>)>()
            .iter()
            .map(|(e, (n,skin,debris,hand))| (e, n.0.clone(),skin.is_some(),debris.copied(),hand.copied()))
            .collect::<Vec<_>>();
        self.visible_atlas = None;
        for (entity, name,cutaway_skin,debris,hand) in entities {
            let mut visible = if legacy.is_some() {!cloud}else{!monitor};
            let mut transform = None;
            if let Some(i) = name.strip_prefix("charm-").and_then(|s| s.parse::<usize>().ok()) {
                let compare = c.phase == 3 && self.inspection.is_none();
                visible = charm && !monitor && if i == 3 { c.phase > 3 } else { i == c.phase || c.phase == 3 };
                let x = if compare && i < 3 { (i as f32 - 1.) * 2.15 } else { 0. };
                transform = Some(matrix([x, 2.5, 0.], [1.; 3]));
            } else if name.starts_with("supernova-") && debris.is_none() {
                visible=false;
                if nova && !monitor {
                    if let Some(i)=name.strip_prefix("supernova-ring-").and_then(|s|s.parse::<usize>().ok()) {
                        transform=super::supernova::ring_pose(i,time);visible=transform.is_some() && self.inspection.is_none();
                    }else if let Some(i)=name.strip_prefix("supernova-spark-").and_then(|s|s.parse::<usize>().ok()) {
                        transform=super::supernova::spark_pose(i,time);visible=transform.is_some() && self.inspection.is_none();
                    }else if let Some(fall)=&self.supernova {
                        let prefix=format!("supernova-body-{}-",fall.generation);
                        if let Some(i)=name.strip_prefix(&prefix).and_then(|s|s.parse::<usize>().ok()) {
                            visible=c.phase>=2 || self.inspection.is_some();
                            transform=Some(if self.inspection.is_some() || c.phase<4 {super::supernova::body_pose(fall.pivots[i],if self.inspection.is_some(){0.}else{time})}
                                else{fall.physics.transform(i,super::supernova::progress(time))});
                        }
                    }
                }
            } else if let Some(debris)=debris {
                visible=!monitor && debris.chamber==self.chamber;transform=Some(debris.pose);
            } else if name.starts_with("original-body-") {
                visible=false;
                if let Some(fall)=&self.original_fall {
                    let prefix=format!("original-body-{}-",fall.generation);
                    if let Some(index)=name.strip_prefix(&prefix).and_then(|i|i.parse::<usize>().ok()).filter(|i|*i<fall.body_count) {
                        visible=original_hit && !monitor;
                        if visible {transform=Some(fall.physics.transform(index,super::classic::fall_progress(time)));}
                    }
                }
            } else if name.starts_with("censored-picture-") {
                visible=self.censored;
            } else if name.starts_with("name-picture-") || name.starts_with("description-") {
                visible = object.is_some();
            } else if let Some(hand)=hand {
                visible=!monitor && self.inspection.is_none() && c.phase>=5 && hand.chamber==self.chamber && hand.generation==self.skin_generation;
                if hand.chamber==super::classic::ORIGINAL {
                    visible=original_hit && !monitor && self.original_fall.as_ref().is_some_and(|f|f.generation==hand.generation);
                    if visible {transform=self.original_fall.as_ref().unwrap().physics.hand_transform(super::classic::fall_progress(time));}
                }else if visible {transform=self.fall_physics.hand_transform(c.fall);}
            } else if name.starts_with("classic-skull-") {
                visible=legacy.is_some() && !cloud && !original_hit;
                let side=if name.ends_with("left") {-1.}else{1.};
                transform=Some(matrix([side*open*0.65,2.5+open*0.35,-open*0.25],[1.;3]));
            } else if name.starts_with("shell-") {
                let bank=if legacy.is_some() {super::classic::DAVE}else{self.chamber};
                let prefix=format!("shell-{}-{}-",bank,self.skin_generation);
                if let Some(fragment)=name.strip_prefix(&prefix).and_then(|i|i.parse::<usize>().ok()).and_then(|i|self.fragments.get(i).map(|fragment|(i,fragment))) {
                    let (i,fragment)=fragment;
                    visible=!monitor && if cutaway_skin {c.cutaway}else{c.skin};
                    transform=Some(if legacy.is_some() {fragment.transform(open)}else if cutaway_skin || self.inspection.is_some() {fragment.transform(0.)}else{self.fall_physics.transform(i,c.fall)});
                    if legacy.is_some() {visible=!cloud && !cutaway_skin && !original_hit;}
                } else {visible=false;}
            } else if name.starts_with("skull-piece-") {
                if let Some((i,fragment))=name.strip_prefix(&self.skull_prefix()).and_then(|i|i.parse::<usize>().ok()).and_then(|i|self.skull_fragments.get(i).map(|f|(i,f))) {
                    visible=legacy.is_none() && !monitor && if cutaway_skin {self.chamber==1 && c.cutaway}else{c.skull};
                    let falling=self.chamber==1 && c.phase>=5 && self.inspection.is_none();
                    if cutaway_skin {transform=Some(fragment.transform(0.));}
                    else if falling {transform=Some(self.fall_physics.transform(self.fragments.len()+i,c.fall));}
                    else {let open=if self.inspection.is_some(){0.}else{1.-((c.time-42.)/8.).clamp(0.,1.)};transform=Some(fragment.transform(open));}
                    self.host.scene.scene_world.set(entity,MaterialId(if falling && !cutaway_skin {self.skull_debris_material}else{self.slice_materials[1]}));
                }else{visible=false;}
            } else if name.starts_with("atlas-") {
                let prefix=format!("atlas-{}-{}-",self.chamber,self.skin_generation);
                if let Some((i,fragment))=name.strip_prefix(&prefix).and_then(|i|i.parse::<usize>().ok()).and_then(|i|self.atlas_fragments.get(i).map(|f|(i,f))) {
                    visible=!monitor && self.chamber==1 && if cutaway_skin {c.cutaway}else{c.brain};
                    let solo = self.tour_region.filter(|_| self.inspection.is_none() && c.phase == 2);
                    if let Some(id) = solo {
                        visible &= super::tour::ids().nth(i) == Some(id);
                    }
                    if visible {
                        self.visible_atlas = Some(solo.unwrap_or(brain_viewer_core::atlas::ALL_NO_BROAD_TISSUE));
                    }
                    let falling=c.phase>=5 && self.inspection.is_none();
                    transform=Some(if falling && !cutaway_skin {self.fall_physics.transform(self.fragments.len()+self.skull_fragments.len()+i,c.fall)}else if self.tour_region.is_some() && self.inspection.is_none() && c.phase==2 {super::tour::turntable(fragment.pivot,time)}else{fragment.transform(0.)});
                    self.host.scene.scene_world.set(entity,MaterialId(if falling && !cutaway_skin {self.atlas_debris_material}else{self.slice_materials[4]}));
                }else{visible=false;}
            } else if name=="brain" {
                visible=!monitor && c.brain && self.chamber!=1;
                if legacy.is_some() {visible=!cloud && !original_hit;}
            } else if let Some(band) = name
                .strip_prefix("cloud-")
                .and_then(|s| s.parse::<usize>().ok())
            {
                visible=if legacy.is_some() {cloud || (self.inspection.is_none() && c.phase==1 && (11-band) as f32/12.<=c.scan)}else{cloud && (monitor || (11-band) as f32/12.<=c.scan)};
            } else if name.starts_with("bounds-") {
                visible = cloud;
            } else if name == "mri-cap" {
                visible = section && self.has_cap;
                let mut shift = [0.; 3];
                shift[slices.active] = if eye[slices.active] > p[slices.active] {
                    0.002
                } else {
                    -0.002
                };
                transform = Some(matrix(shift, [1.; 3]));
            } else if name == "scan-bar" {
                visible = !charm && c.phase == 1 && !monitor && self.inspection.is_none();
                let mut center=[0.,2.5,0.];
                let mut size=[3.15,3.2,2.8];
                center[slices.active]=p[slices.active];
                size[slices.active]=0.018;
                transform = Some(matrix(center,size));
            } else if name == "scan-emitter" {
                visible = !charm && c.phase == 1 && !monitor && self.inspection.is_none();
                let (position,size)=match slices.active {
                    0 => ([p[0],4.18,0.65],[0.2,0.025,0.25]),
                    2 => ([-1.4,2.6,p[2]],[0.025,0.25,0.2]),
                    _ => ([1.49,p[1],0.6],[0.025,0.22,0.25]),
                };
                transform = Some(matrix(position,size));
            } else if name == "scanner-column" {
                transform = Some(transverse_column(p[1]));
            } else if name == "scanner-arm" {
                transform = Some(matrix([2.15, p[1], 0.6], [1.1, 0.18, 0.2]));
            } else if name == "scanner-eye" {
                transform = Some(matrix(heads[1], [0.22, 0.38, 0.5]));
            } else if name == "scanner-s-eye" {
                transform = Some(matrix(heads[0], [0.3, 0.3, 0.35]));
            } else if name == "scanner-s-emitter" {
                transform = Some(matrix([p[0], 4.18, 0.65], [0.2, 0.025, 0.25]));
            } else if name == "scanner-c-eye" {
                transform = Some(matrix(heads[2], [0.35, 0.35, 0.3]));
            } else if name == "scanner-c-emitter" {
                transform = Some(matrix([-1.4, 2.6, p[2]], [0.025, 0.25, 0.2]));
            }
            // Clear the sightline to the caption while an anatomy label is on display.
            if (charm || self.tour_region.is_some()) && !section
                && (name.starts_with("rail-") || name.starts_with("pedestal")
                    || matches!(name.as_str(), "scanner-base" | "scanner-column")) {
                visible = false;
            }
            if charm && c.phase == 3 && !section && name.starts_with("scanner-") {
                visible = false;
            }
            if nova || charm {
                // Dedicated bodies replace the other chambers' anatomy. Keep the
                // chamber, scanner heads, DICOM cap, and wall pictures interactive.
                if name.starts_with("shell-") || name.starts_with("skull-piece-") || name.starts_with("classic-skull-")
                    || name.starts_with("original-body-") || name=="brain" || name.starts_with("atlas-") || hand.is_some() {visible=false;}
                if nova && c.phase==0 && self.inspection.is_none() {visible=false;}
            }
            self.host.scene.scene_world.set(entity, Visible(visible));
            if let Some(t) = transform {
                self.host.scene.scene_world.set(entity, Transform(t));
            }
        }
        self.host.render()?;
        if self.picture_mask.is_none(){self.picture_mask=Some(super::picture_mask::PictureMask::new(&self.host.renderer.device));}
        if let Some(mask)=&mut self.picture_mask {mask.enqueue(&self.host.renderer,self.host.scene.state.view_projection.into(),self.sequence);}

        self.host.renderer.device.poll(wgpu::PollType::Poll)?;
        self.ring.enqueue(
            &self.host.renderer.device,
            &self.host.renderer.queue,
            self.host
                .renderer
                .external_output
                .as_ref()
                .ok_or("missing Nightshade output")?,
            self.sequence,
        )?;
        self.sequence += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a GPU adapter for two independent Scan scenes"]
    fn late_join_rebuilds_every_chamber() {
        use super::super::{classic,fracture_sync::Receiver};
        fn poses(scene:&ChamberScene)->Vec<[u32;16]> {
            let mut floor=scene.host.scene.scene_world.query_ref::<&FloorDebris>().iter()
                .filter(|(_,d)|d.chamber==scene.chamber)
                .map(|(_,d)|std::array::from_fn(|i|d.pose.as_slice()[i].to_bits())).collect::<Vec<_>>();
            floor.sort();
            assert!(!floor.is_empty());
            let fall=match scene.chamber {
                classic::SUPERNOVA=>&scene.supernova.as_ref().unwrap().physics,
                classic::ORIGINAL=>&scene.original_fall.as_ref().unwrap().physics,
                _=>&scene.fall_physics,
            };
            for progress in [0.1,0.45,1.] {
                for i in 0..fall.settled().len() {
                    let pose=fall.transform(i,progress);
                    floor.push(std::array::from_fn(|j|pose.as_slice()[j].to_bits()));
                }
            }
            floor
        }
        let mut host=ChamberScene::new(320,180).unwrap();
        let mut guest=ChamberScene::new(320,180).unwrap();
        guest.following=true;
        for id in [classic::ORIGINAL,classic::DAVE,classic::ATLAS,classic::SUPERNOVA,classic::ORIGINAL] {
            host.select_chamber(id).unwrap();
            if id!=classic::SUPERNOVA {
                host.fracture_count=3;
                host.reroll();
            }
            host.next_loop();
            if id==classic::DAVE {host.next_loop();}
            let data=postcard::to_allocvec(&host.plan().page(0)).unwrap();
            let plan=Receiver::default().receive(postcard::from_bytes(&data).unwrap()).unwrap();
            guest.select_chamber(id).unwrap();
            assert!(!guest.incompatible(&plan));
            while !guest.follow_plan(&plan) {}
            assert_eq!(host.recipe(),guest.recipe());
            assert_eq!(host.plan().floor,guest.plan().floor);
            assert!(poses(&host)==poses(&guest),"different debris or fall in chamber {id}");
            assert!(guest.follow_plan(&plan));
            assert_eq!(host.plan().floor,guest.plan().floor);
        }
    }
    #[test]
    fn skull_patterns_choose_two_to_four_pieces_and_assemble_to_the_original_pose() {
        let counts=(0..12).map(skull_piece_count).collect::<Vec<_>>();
        assert!(counts.iter().all(|count|(2..=4).contains(count)));
        for count in 2..=4 {assert!(counts.contains(&count));}
        let mesh=nightshade_render::data::procedural_meshes::create_cube_mesh();
        for piece in super::super::fracture::partition_with_count(&mesh,42,3) {
            for vertex in &piece.mesh.vertices {
                let p=vertex.position;
                let rest=piece.motion.transform(0.)*glm::vec4(p[0],p[1],p[2],1.);
                assert!((rest.xyz()-glm::vec3(p[0],p[1]+2.5,p[2])).norm()<1e-5);
            }
        }
    }
    #[test]
    fn compaction_preserves_triangle_attributes_and_hard_edges() {
        let a=Vertex::new(glm::vec3(0.,0.,0.),glm::vec3(0.,0.,1.));
        let b=Vertex::new(glm::vec3(1.,0.,0.),glm::vec3(0.,0.,1.));
        let c=Vertex::new(glm::vec3(0.,1.,0.),glm::vec3(0.,0.,1.));
        let mut edge=a;edge.normal=[0.,1.,0.];
        let input=Mesh::new(vec![a,b,c,a,b,c,edge,b,c],(0..9).collect());
        let output=compact_mesh(input.clone());
        assert_eq!(output.vertices.len(),4);
        assert_eq!(output.indices.len(),input.indices.len());
        for (before,after) in input.indices.iter().zip(&output.indices) {
            let a=&input.vertices[*before as usize];let b=&output.vertices[*after as usize];
            assert_eq!(a.position,b.position);assert_eq!(a.normal,b.normal);assert_eq!(a.color,b.color);
        }
    }
    #[test]
    fn transverse_support_stays_connected_to_the_moving_arm() {
        for height in [1.2,2.5,4.5] {
            let column=transverse_column(height);
            let bottom=column*glm::vec4(0.,-0.5,0.,1.);
            let top=column*glm::vec4(0.,0.5,0.,1.);
            assert!((bottom.y-0.95).abs()<1e-5);
            assert!(top.y>=height+0.09, "column must overlap the arm at every slice height");
            assert!((top.x-2.65).abs()<1e-5);
        }
    }
    #[test]
    fn panel_thickness_closes_a_cut_surface() {
        let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
            .map(|p| Vertex::new(glm::Vec3::from(p), glm::vec3(0., 0., 1.)))
            .to_vec();
        let mesh = thicken(Mesh::new(vertices, vec![0, 1, 2]));
        assert_eq!(mesh.indices.len() / 3, 8);
        let mut edges = std::collections::HashMap::new();
        for f in mesh.indices.chunks_exact(3) {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                let a = mesh.vertices[a as usize]
                    .position
                    .map(|p| (p * 10000.).round() as i32);
                let b = mesh.vertices[b as usize]
                    .position
                    .map(|p| (p * 10000.).round() as i32);
                *edges
                    .entry(if a < b { (a, b) } else { (b, a) })
                    .or_insert(0) += 1;
            }
        }
        assert!(
            edges.values().all(|&n| n == 2),
            "panel must form a closed shell"
        );
        assert_eq!(mesh.vertices[3].position[2], -0.018);
    }
    #[test]
    fn loop_closes_and_each_phase_is_reachable() {
        for (phase,time) in PHASE_STARTS.into_iter().enumerate() {assert_eq!(cue(time).phase,phase);}
        let empty=cue(0.);assert!(!empty.cloud && !empty.brain && !empty.skull && !empty.skin);
        assert!(cue(20.).cloud);assert!(!cue(20.).brain);
        let brain=cue(34.);assert!(brain.brain && !brain.skull && !brain.skin);
        let skull=cue(50.);assert!(skull.brain && skull.skull && !skull.skin);
        assert!(cue(68.).skin);assert_eq!(cue(68.).fall,0.);
        assert!(!cue(91.9).cutaway);assert!(cue(92.).cutaway);assert_eq!(cue(92.).fall,1.);
        assert_eq!(cue(DURATION).phase,0);assert_eq!(cue(26.).scan,1.);
    }
}
