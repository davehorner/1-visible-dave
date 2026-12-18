use brain_viewer_core::Model;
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
use std::f32::consts::{PI, TAU};

pub const DURATION: f32 = 28.;
pub const READBACK_CAPACITY: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub time: f32,
    pub phase: usize,
    pub scan: f32,
    pub open: f32,
    pub cloud: bool,
}
pub const PHASES: [&str; 5] = [
    "Establish",
    "Surface scan",
    "Layer separation",
    "Point-cloud inspection",
    "Reassemble",
];
pub fn cue(time: f32) -> Cue {
    let time = time.rem_euclid(DURATION);
    let phase = if time < 4. {
        0
    } else if time < 10. {
        1
    } else if time < 16. {
        2
    } else if time < 22. {
        3
    } else {
        4
    };
    let smooth = |v: f32| {
        let v = v.clamp(0., 1.);
        v * v * (3. - 2. * v)
    };
    Cue {
        time,
        phase,
        scan: ((time - 4.) / 6.).clamp(0., 1.),
        open: smooth((time - 10.) / 4.) * (1. - smooth((time - 22.) / 5.)),
        cloud: phase == 3,
    }
}

pub struct ChamberScene {
    pub host: SceneHost,
    pub ring: ReadbackRing,
    pub points: usize,
    pub triangles: usize,
    pub seed: u64,
    pub fracture_count: usize,
    pub fragments: Vec<super::fracture::Motion>,
    skin_source: Mesh,
    skin_material: u32,
    shell_capacity: usize,
    previous_time: f32,
    pub inspection: Option<super::slicing::Slices>,
    registered_bounds: [[f32; 3]; 2],
    origin: [f32; 3],
    slice_materials: [u32; 3],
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
fn thicken(mesh: Mesh) -> Mesh {
    thicken_with(mesh, 0.018)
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
        let anatomy = brain_viewer_core::reconstruction::reconstruct_preview(Model::All, 28.)?;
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
        let skull = material(&mut scene, [0.72, 0.63, 0.41], 0.1, 0.02);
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

        // Keep the unmodified skin for a fresh irregular partition each loop.
        let mut skin_source = Mesh::new(Vec::new(), Vec::new());
        let mut inner: [(Vec<Vertex>, Vec<u32>); 3] = Default::default();
        for face in anatomy.indices.chunks_exact(3) {
            let vertices = face
                .iter()
                .map(|&i| anatomy.vertices[i as usize])
                .collect::<Vec<_>>();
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
        let seed = super::fracture::fresh_seed();
        let mut fragments = Vec::new();
        for (i, piece) in super::fracture::partition(&skin_source, seed)
            .into_iter()
            .enumerate()
        {
            insert(
                &mut scene,
                &format!("shell-{i}"),
                thicken(piece.mesh),
                skin,
                piece.motion.transform(0.),
            );
            fragments.push(piece.motion);
        }
        let shell_capacity = fragments.len();
        for ((vertices, indices), name, mat) in [
            (inner[0].clone(), "brain", brain),
            (inner[1].clone(), "skull-left", skull),
            (inner[2].clone(), "skull-right", skull),
        ] {
            insert(
                &mut scene,
                name,
                Mesh::new(vertices, indices),
                mat,
                matrix([0., 2.5, 0.], [1.; 3]),
            );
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
            seed,
            fracture_count: super::fracture::DEFAULT_PIECES,
            fragments,
            skin_source,
            skin_material: skin,
            shell_capacity,
            previous_time: 0.,
            inspection: None,
            registered_bounds: [[-1.25, low + 2.5, -1.25], [1.25, high + 2.5, 1.25]],
            origin: [
                anatomy.center_mm[0] / 100.,
                anatomy.center_mm[2] / 100.,
                -anatomy.center_mm[1] / 100.,
            ],
            slice_materials: [skin, skull, brain],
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
        let mut skull = get("skull-left")?;
        let right = get("skull-right")?;
        let offset = skull.vertices.len() as u32;
        skull.vertices.extend(right.vertices);
        skull
            .indices
            .extend(right.indices.iter().map(|i| i + offset));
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

    pub fn reroll(&mut self) {
        self.seed = super::fracture::fresh_seed();
        let pieces = super::fracture::partition_with_count(&self.skin_source, self.seed, self.fracture_count);
        self.fragments.clear();
        for (i, piece) in pieces.into_iter().enumerate() {
            let name = format!("shell-{i}");
            let mesh = thicken(piece.mesh);
            if i < self.shell_capacity {
                nightshade_render::commands::mesh_cache::mesh_cache_insert(
                    &mut self.host.scene.mesh_cache,
                    name,
                    mesh,
                );
            } else {
                insert(
                    &mut self.host.scene,
                    &name,
                    mesh,
                    self.skin_material,
                    piece.motion.transform(0.),
                );
                self.shell_capacity = i + 1;
            }
            self.fragments.push(piece.motion);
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
        let camera_cue = cue(time);
        let mut c = camera_cue;
        if self.inspection.is_some() {
            c.open = 0.;
            c.cloud = false;
        }
        if self.inspection.is_none() && c.time + 0.5 < self.previous_time {
            self.reroll();
        }
        self.previous_time = c.time;
        let cloud = self.inspection.is_none() && (c.cloud || cloud_override);
        self.host.yaw = 0.3
            + 0.22 * (c.time / DURATION * TAU).sin()
            + yaw
            + if camera_cue.cloud {
                0.65 * ((c.time - 16.) / 6. * PI).sin()
            } else {
                0.
            };
        self.host.pitch = 0.12 + pitch;
        let push_in = (c.time / 4.).min(1.) * (1. - ((c.time - 24.) / 4.).clamp(0., 1.));
        self.host.distance = (7.5 - 0.7 * push_in + camera_cue.open * 0.5) * zoom;
        self.host.target = glm::vec3(0., 2.35, 0.);
        let slices = self.inspection.unwrap_or(super::slicing::Slices {
            positions: [0., 0.8 - 1.6 * c.scan, 0.],
            active: 1,
        });
        let p = super::slicing::world_position(self.registered_bounds, slices);
        let heads = self.heads(slices);
        let eye = glm::vec3(
            self.host.yaw.sin() * self.host.pitch.cos(),
            self.host.pitch.sin(),
            self.host.yaw.cos() * self.host.pitch.cos(),
        ) * self.host.distance
            + self.host.target;
        for id in self.slice_materials {
            let material =
                &mut self.host.scene.state.render_materials.entries[(id - 1) as usize].material;
            if self.inspection.is_some() {
                let sign = if eye[slices.active] > p[slices.active] {
                    1.
                } else {
                    -1.
                };
                material.reveal_normal = [0.; 3];
                material.reveal_normal[slices.active] = sign;
                material.reveal_front = p[slices.active] * sign;
                material.reveal_seam_width = 0.008;
                material.reveal_seam_color = [0.06, 0.25, 0.2];
                material.reveal_seam_strength = 0.4;
            } else {
                material.reveal_front = nightshade_render::data::material::REVEAL_FRONT_DISABLED;
            }
        }
        self.host.scene.state.render_materials.generation += 1;
        let entities = self
            .host
            .scene
            .scene_world
            .query_ref::<&MeshName>()
            .iter()
            .map(|(e, n)| (e, n.0.clone()))
            .collect::<Vec<_>>();
        for (entity, name) in entities {
            let mut visible = !cloud;
            let mut transform = None;
            if let Some(i) = name
                .strip_prefix("shell-")
                .and_then(|s| s.parse::<usize>().ok())
            {
                if let Some(fragment) = self.fragments.get(i) {
                    visible = !cloud;
                    transform = Some(fragment.transform(c.open));
                } else {
                    visible = false;
                }
            } else if name.starts_with("skull-") {
                visible = !cloud;
                let side = if name == "skull-left" { -1. } else { 1. };
                transform = Some(matrix(
                    [side * c.open * 0.65, 2.5 + c.open * 0.35, -c.open * 0.25],
                    [1.; 3],
                ));
            } else if name == "brain" {
                visible = !cloud;
            } else if let Some(band) = name
                .strip_prefix("cloud-")
                .and_then(|s| s.parse::<usize>().ok())
            {
                visible = cloud
                    || (self.inspection.is_none()
                        && c.phase == 1
                        && (11 - band) as f32 / 12. <= c.scan);
            } else if name.starts_with("bounds-") {
                visible = cloud;
            } else if name == "mri-cap" {
                visible = self.inspection.is_some() && self.has_cap;
                let mut shift = [0.; 3];
                shift[slices.active] = if eye[slices.active] > p[slices.active] {
                    0.002
                } else {
                    -0.002
                };
                transform = Some(matrix(shift, [1.; 3]));
            } else if name == "scan-bar" {
                visible = c.phase == 1 && !cloud && self.inspection.is_none();
                transform = Some(matrix([0., p[1], 0.], [3.15, 0.018, 2.8]));
            } else if name == "scan-emitter" {
                transform = Some(matrix([1.49, p[1], 0.6], [0.025, 0.22, 0.25]));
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
        for (t, phase) in [(0., 0), (5., 1), (12., 2), (18., 3), (24., 4)] {
            assert_eq!(cue(t).phase, phase);
        }
        assert_eq!(cue(0.).open, 0.);
        assert_eq!(cue(27.999).open, 0.);
        assert_eq!(cue(28.).phase, 0);
        assert!(cue(18.).cloud);
        assert_eq!(cue(10.).scan, 1.);
    }
}
