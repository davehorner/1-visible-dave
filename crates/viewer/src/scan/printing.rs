//! Millimeter print geometry, capped cuts, bed packing and binary STL output.
#[path = "atlas_print.rs"]
mod atlas_print;
#[path = "three_mf.rs"]
mod three_mf;
use nalgebra_glm as glm;
use nightshade_render::data::geometry::Mesh as RenderMesh;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub struct Snapshot {
    pub skin_cache: SkinCache,
    pub center_mm: Option<[f32; 3]>,
    pub seed: u64,
    pub fracture_count: usize,
    pub skin: RenderMesh,
    pub skull: RenderMesh,
    pub brain: RenderMesh,
    pub clip: Option<(usize, f32, f32)>,
}
#[derive(Clone, Default)]
pub struct SkinCache(std::sync::Arc<std::sync::Mutex<Option<CachedSkin>>>);
#[derive(Clone)]
struct CachedSkin {
    key: Vec<u32>,
    meshes: Vec<(String, Mesh)>,
    removed: usize,
}
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub atlas_regions: Vec<u8>,
    #[serde(default)]
    pub atlas_together: bool,
    pub bed: [f32; 3],
    pub wall: f32,
    pub scale: f32,
    pub gap: f32,
    pub margin: f32,
    pub nozzle: f32,
    pub skin: bool,
    pub skull: bool,
    pub brain: bool,
    pub split_brain: bool,
    pub auto_orient: bool,
    pub excluded: HashSet<String>,
    pub rotations: HashMap<String, [u8; 3]>,
    pub heads: HashMap<String, u8>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            atlas_regions: Vec::new(),
            atlas_together: false,
            bed: [330., 320., 325.],
            wall: 1.8,
            scale: 1.,
            gap: 5.,
            margin: 5.,
            nozzle: 0.4,
            skin: true,
            skull: true,
            brain: true,
            split_brain: false,
            auto_orient: true,
            excluded: HashSet::new(),
            rotations: HashMap::new(),
            heads: HashMap::new(),
        }
    }
}
impl Settings {
    pub fn h3c(&mut self) { self.bed = [330., 320., 325.]; }
    /// Common printable volume for both H2D nozzles.
    pub fn h2d(&mut self) { self.bed = [300., 320., 325.]; }
    pub fn h2d_single_nozzle(&mut self) { self.bed = [325., 320., 325.]; }
    pub fn validate(&self) -> Result<(), String> {
        if !self
            .bed
            .iter()
            .all(|v| v.is_finite() && (10. ..=2000.).contains(v))
        {
            return Err("Bed dimensions must be 10–2000 mm.".into());
        }
        if !self.wall.is_finite() || !(0.05..=30.).contains(&self.wall) {
            return Err("Skin thickness must be 0.05–30 mm.".into());
        }
        if !self.scale.is_finite() || !(0.001..=10.).contains(&self.scale) {
            return Err("Scale must be 0.1–1000%.".into());
        }
        if !self.gap.is_finite()
            || self.gap < 0.
            || !self.margin.is_finite()
            || self.margin < 0.
            || self.margin * 2. >= self.bed[0].min(self.bed[1])
        {
            return Err("Spacing and edge margin must leave usable bed space.".into());
        }
        if !self.nozzle.is_finite() || !(0.1..=2.).contains(&self.nozzle) {
            return Err("Nozzle must be 0.1–2 mm.".into());
        }
        Ok(())
    }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}
impl Mesh {
    fn signed_volume(&self) -> f64 {
        self.indices
            .chunks_exact(3)
            .map(|f| {
                let a = glam_point(self.vertices[f[0] as usize]);
                let b = glam_point(self.vertices[f[1] as usize]);
                let c = glam_point(self.vertices[f[2] as usize]);
                a.dot(&b.cross(&c)) / 6.
            })
            .sum()
    }
    /// Split separate bodies for independent bed placement, retaining nested
    /// cavity surfaces with their enclosing body rather than filling them.
    fn bodies(self, minimum_volume: f64) -> Result<(Vec<Self>, usize), String> {
        let mut parent = (0..self.vertices.len()).collect::<Vec<_>>();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for f in self.indices.chunks_exact(3) {
            let a = root(&mut parent, f[0] as usize);
            for &i in &f[1..] {
                let b = root(&mut parent, i as usize);
                parent[b] = a;
            }
        }
        let mut faces: HashMap<usize, Vec<[u32; 3]>> = HashMap::new();
        for f in self.indices.chunks_exact(3) {
            let owner = root(&mut parent, f[0] as usize);
            faces.entry(owner).or_default().push([f[0], f[1], f[2]]);
        }
        let mut bodies = Vec::new();
        let mut cavities = Vec::new();
        for group in faces.into_values() {
            let mut remap = HashMap::new();
            let mut mesh = Self::default();
            for face in group {
                for i in face {
                    let id = *remap.entry(i).or_insert_with(|| {
                        let id = mesh.vertices.len() as u32;
                        mesh.vertices.push(self.vertices[i as usize]);
                        id
                    });
                    mesh.indices.push(id);
                }
            }
            let volume = mesh.signed_volume();
            if volume < 0. {
                cavities.push((mesh, volume));
            } else {
                bodies.push((mesh, volume));
            }
        }
        for (cavity, negative_volume) in cavities {
            let c = cavity.bounds();
            let owner = bodies
                .iter()
                .enumerate()
                .filter(|(_, (body, _))| {
                    let b = body.bounds();
                    (0..3).all(|a| b[0][a] <= c[0][a] + 0.001 && b[1][a] >= c[1][a] - 0.001)
                })
                .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
                .map(|(i, _)| i)
                .ok_or("Skin cavity has no enclosing solid")?;
            let (body, volume) = &mut bodies[owner];
            let offset = body.vertices.len() as u32;
            body.vertices.extend(cavity.vertices);
            body.indices
                .extend(cavity.indices.iter().map(|i| i + offset));
            *volume += negative_volume;
        }
        let removed = bodies
            .iter()
            .filter(|(_, volume)| *volume < minimum_volume)
            .count();
        bodies.retain(|(_, volume)| *volume >= minimum_volume);
        bodies.sort_by(|a, b| b.1.total_cmp(&a.1));
        Ok((bodies.into_iter().map(|(mesh, _)| mesh).collect(), removed))
    }
    /// Validate the topology that survives STL-coordinate welding: closed edges,
    /// opposite winding, one connected fan per vertex, nondegenerate faces and
    /// positive solid volume. Rejecting failures is part of the export contract.
    pub fn validate_solid(&self) -> Result<(), String> {
        brain_viewer_core::print_shell::validate_mesh(&self.vertices, &self.indices)
    }

    pub fn from_render(mesh: &RenderMesh) -> Self {
        Self {
            vertices: mesh
                .vertices
                .iter()
                .map(|v| v.position.map(|p| p * 100.))
                .collect(),
            indices: mesh.indices.clone(),
        }
    }
    pub fn bounds(&self) -> [[f32; 3]; 2] {
        self.vertices
            .iter()
            .fold([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], |mut b, p| {
                for i in 0..3 {
                    b[0][i] = b[0][i].min(p[i]);
                    b[1][i] = b[1][i].max(p[i]);
                }
                b
            })
    }
    pub fn normalize(&mut self) -> [f32; 3] {
        let b = self.bounds();
        for p in &mut self.vertices {
            for i in 0..3 {
                p[i] -= b[0][i];
            }
        }
        std::array::from_fn(|i| b[1][i] - b[0][i])
    }
    pub fn rotate(&mut self, axis: usize) {
        for p in &mut self.vertices {
            let a = (axis + 1) % 3;
            let b = (axis + 2) % 3;
            let old = p[a];
            p[a] = -p[b];
            p[b] = old;
        }
    }
    pub fn stl(&self) -> Vec<u8> {
        let mut out = vec![0u8; 80];
        let title = b"Visible Dave print layout - coordinates in millimeters";
        out[..title.len()].copy_from_slice(title);
        out.extend_from_slice(&(self.indices.len() as u32 / 3).to_le_bytes());
        for face in self.indices.chunks_exact(3) {
            let p = face
                .iter()
                .map(|&i| glm::Vec3::from(self.vertices[i as usize]))
                .collect::<Vec<_>>();
            let n = glm::cross(&(p[1] - p[0]), &(p[2] - p[0]));
            let n = if n.norm_squared() > 1e-12 {
                n.normalize()
            } else {
                glm::Vec3::zeros()
            };
            for v in [n, p[0], p[1], p[2]] {
                for value in v.iter() {
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
        out
    }
    pub fn bad_edges(&self) -> usize {
        let mut weld = HashMap::new();
        let mut remap = Vec::with_capacity(self.vertices.len());
        for p in &self.vertices {
            let next = weld.len() as u32;
            let key = p.map(|v| (v * 1000.).round() as i32);
            remap.push(*weld.entry(key).or_insert(next));
        }
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for face in self.indices.chunks_exact(3) {
            for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
                let a = remap[a as usize];
                let b = remap[b as usize];
                if a == b {
                    continue;
                }
                *edges
                    .entry(if a < b { (a, b) } else { (b, a) })
                    .or_default() += 1;
            }
        }
        edges.values().filter(|&&n| n != 2).count()
    }
}

fn glam_point(p: [f32; 3]) -> nalgebra_glm::DVec3 {
    nalgebra_glm::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

fn inside(point: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let mut hit = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[j];
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            hit = !hit;
        }
        j = i;
    }
    hit
}
/// Clip a closed mesh and tessellate its cross-section, including nested holes.
pub fn clip(source: &Mesh, axis: usize, limit: f32, sign: f32) -> Mesh {
    // Canonical micrometer coordinates keep shared cut edges identical even
    // when adjacent triangle winding evaluates interpolation in reverse.
    let limit = (limit * 1000.).round() / 1000.;
    let mut out = Mesh::default();
    let mut segments = Vec::new();
    for face in source.indices.chunks_exact(3) {
        let input = face
            .iter()
            .map(|&i| source.vertices[i as usize].map(|v| (v * 1000.).round() / 1000.))
            .collect::<Vec<_>>();
        let mut polygon = Vec::new();
        let mut cuts = Vec::new();
        for i in 0..3 {
            let a = input[i];
            let b = input[(i + 1) % 3];
            let da = (a[axis] - limit) * sign;
            let db = (b[axis] - limit) * sign;
            if da <= 0. {
                polygon.push(a);
            }
            if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                let (a, b) = if a.partial_cmp(&b) == Some(std::cmp::Ordering::Greater) {
                    (b, a)
                } else {
                    (a, b)
                };
                let t = (limit - a[axis]) / (b[axis] - a[axis]);
                let mut p =
                    std::array::from_fn(|j| ((a[j] + (b[j] - a[j]) * t) * 1000.).round() / 1000.);
                p[axis] = limit;
                polygon.push(p);
                cuts.push(p);
            } else if da == 0. {
                cuts.push(a);
            }
        }
        polygon.dedup();
        if polygon.len() > 1 && polygon.first() == polygon.last() {
            polygon.pop();
        }
        if polygon.len() >= 3 {
            let offset = out.vertices.len() as u32;
            out.vertices.extend(polygon.iter().copied());
            for i in 1..polygon.len() - 1 {
                out.indices
                    .extend([offset, offset + i as u32, offset + i as u32 + 1]);
            }
        }
        if cuts.len() == 2
            && cuts[0] != cuts[1]
            && input.iter().any(|p| (p[axis] - limit) * sign > 0.)
        {
            segments.push((cuts[0], cuts[1]));
        }
    }
    let axes = super::slicing::axes(axis);
    let mut nodes = Vec::new();
    let mut lookup = HashMap::new();
    let mut adjacency: HashMap<usize, Vec<usize>> = HashMap::new();
    for (a, b) in segments {
        let mut ids = [0; 2];
        for (i, p) in [a, b].into_iter().enumerate() {
            let key = [
                (p[axes[0]] * 10000.).round() as i64,
                (p[axes[1]] * 10000.).round() as i64,
            ];
            ids[i] = *lookup.entry(key).or_insert_with(|| {
                nodes.push(p);
                nodes.len() - 1
            });
        }
        if ids[0] != ids[1] {
            for (a, b) in [(ids[0], ids[1]), (ids[1], ids[0])] {
                let neighbors = adjacency.entry(a).or_default();
                if !neighbors.contains(&b) {
                    neighbors.push(b);
                }
            }
        }
    }
    // Walk planar half-edges, so contours touching at a vertex form separate
    // bounded faces instead of abandoning the entire branched component.
    for (&id, neighbors) in &mut adjacency {
        neighbors.sort_by(|&a, &b| {
            let angle = |i: usize| {
                (nodes[i][axes[1]] - nodes[id][axes[1]])
                    .atan2(nodes[i][axes[0]] - nodes[id][axes[0]])
            };
            angle(a).total_cmp(&angle(b))
        });
    }
    let mut visited = HashSet::new();
    let mut loops = Vec::new();
    for (&start, neighbors) in &adjacency {
        for &next in neighbors {
            if visited.contains(&(start, next)) {
                continue;
            }
            let first = (start, next);
            let mut edge = first;
            let mut ring = Vec::new();
            loop {
                if !visited.insert(edge) {
                    break;
                }
                ring.push(edge.0);
                let outgoing = &adjacency[&edge.1];
                let incoming = outgoing.iter().position(|&id| id == edge.0).unwrap();
                let next = outgoing[(incoming + outgoing.len() - 1) % outgoing.len()];
                edge = (edge.1, next);
                if edge == first {
                    break;
                }
            }
            if ring.len() >= 3 {
                let area = ring
                    .iter()
                    .enumerate()
                    .map(|(i, &a)| {
                        let b = ring[(i + 1) % ring.len()];
                        nodes[a][axes[0]] as f64 * nodes[b][axes[1]] as f64
                            - nodes[b][axes[0]] as f64 * nodes[a][axes[1]] as f64
                    })
                    .sum::<f64>();
                if area > 1e-8 {
                    loops.push(ring);
                }
            }
        }
    }
    let rings = loops
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&i| [nodes[i][axes[0]] as f64, nodes[i][axes[1]] as f64])
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let probes = rings
        .iter()
        .map(|ring| {
            let a = ring[0];
            let b = ring[1];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let length = (dx * dx + dy * dy).sqrt().max(1e-12);
            [
                (a[0] + b[0]) * 0.5 - dy / length * 1e-5,
                (a[1] + b[1]) * 0.5 + dx / length * 1e-5,
            ]
        })
        .collect::<Vec<_>>();
    let depths = rings
        .iter()
        .enumerate()
        .map(|(i, _ring)| {
            rings
                .iter()
                .enumerate()
                .filter(|(j, other)| *j != i && inside(probes[i], other))
                .count()
        })
        .collect::<Vec<_>>();
    for outer in 0..rings.len() {
        if depths[outer] % 2 != 0 {
            continue;
        }
        let mut coordinates: Vec<f64> = Vec::new();
        let mut positions = Vec::new();
        let mut holes = Vec::new();
        for i in std::iter::once(outer).chain(
            (0..rings.len())
                .filter(|&i| depths[i] == depths[outer] + 1 && inside(probes[i], &rings[outer])),
        ) {
            if i != outer {
                holes.push(positions.len());
            }
            for (&id, p) in loops[i].iter().zip(&rings[i]) {
                positions.push(nodes[id]);
                coordinates.extend(p);
            }
        }
        if let Ok(triangles) = earcutr::earcut(&coordinates, &holes, 2) {
            // Earcut may omit collinear boundary vertices. Restore those edge
            // subdivisions so caps share exact edges with the clipped surface.
            let used = triangles.iter().copied().collect::<HashSet<_>>();
            let starts = std::iter::once(0)
                .chain(holes.iter().copied())
                .chain(std::iter::once(positions.len()))
                .collect::<Vec<_>>();
            let mut subdivisions = HashMap::new();
            for range in starts.windows(2) {
                let length = range[1] - range[0];
                for a in range[0]..range[1] {
                    if !used.contains(&a) {
                        continue;
                    }
                    let mut chain = vec![a];
                    let mut b = range[0] + (a - range[0] + 1) % length;
                    while b != a && !used.contains(&b) {
                        chain.push(b);
                        b = range[0] + (b - range[0] + 1) % length;
                    }
                    if chain.len() > 1 && b != a {
                        chain.push(b);
                        subdivisions.insert(if a < b { (a, b) } else { (b, a) }, chain);
                    }
                }
            }
            let mut refined = Vec::new();
            let mut pending = triangles
                .chunks_exact(3)
                .map(|f| [f[0], f[1], f[2]])
                .collect::<Vec<_>>();
            while let Some(face) = pending.pop() {
                let mut split = false;
                for i in 0..3 {
                    let a = face[i];
                    let b = face[(i + 1) % 3];
                    let c = face[(i + 2) % 3];
                    if let Some(chain) = subdivisions.get(&if a < b { (a, b) } else { (b, a) }) {
                        let mut chain = chain.clone();
                        if chain[0] != a {
                            chain.reverse();
                        }
                        for edge in chain.windows(2) {
                            pending.push([edge[0], edge[1], c]);
                        }
                        split = true;
                        break;
                    }
                }
                if !split {
                    refined.push(face);
                }
            }
            let base = out.vertices.len() as u32;
            out.vertices.extend(positions.iter().copied());
            for mut f in refined {
                let p = f.map(|i| glm::Vec3::from(positions[i]));
                if glm::cross(&(p[1] - p[0]), &(p[2] - p[0]))[axis] * sign < 0. {
                    f.swap(1, 2);
                }
                out.indices.extend(f.map(|i| i as u32 + base));
            }
        }
    }
    out
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Part {
    #[serde(default)]
    pub regions: Vec<atlas_print::RegionRange>,
    pub scale: f32,
    pub head: u8,
    pub name: String,
    pub mesh: Mesh,
    pub size: [f32; 3],
    pub plate: usize,
    pub position: [f32; 2],
    pub bad_edges: usize,
    pub fits: bool,
}
impl Part {
    pub fn component_mesh(&self, start: usize, count: usize) -> Result<Mesh,String> { three_mf::submesh(&self.mesh,start,count) }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Plan {
    #[serde(default = "default_fracture_count")]
    pub fracture_count: usize,
    pub requested_scale: f32,
    pub shell_pitch: Option<f32>,
    pub removed_specks: usize,
    pub parts: Vec<Part>,
    pub plates: usize,
    pub warnings: Vec<String>,
    pub settings: Settings,
    pub seed: u64,
}
pub fn prepare(snapshot: &Snapshot, settings: Settings) -> Result<Plan, String> {
    let scale = settings.scale;
    prepare_scaled(snapshot, settings, scale, 0)
}
fn fit_factor(size: [f32; 3], settings: &Settings) -> f32 {
    let usable = [
        settings.bed[0] - 2. * settings.margin,
        settings.bed[1] - 2. * settings.margin,
        settings.bed[2],
    ];
    let ratio = |w: f32, d: f32| {
        (usable[0] / w.max(0.0001))
            .min(usable[1] / d.max(0.0001))
            .min(usable[2] / size[2].max(0.0001))
            .min(1.)
    };
    ratio(size[0], size[1]).max(ratio(size[1], size[0]))
}
fn prepare_scaled(
    snapshot: &Snapshot,
    settings: Settings,
    requested_scale: f32,
    attempt: u8,
) -> Result<Plan, String> {
    let skin_scale = settings.scale;
    settings.validate()?;
    let mut raw = Vec::new();
    let mut already_cut = HashSet::new();
    let mut already_scaled = HashSet::new();
    let mut removed_specks = 0;
    let shell_pitch = settings.skin.then_some((settings.wall / 3.).min(0.6));
    if settings.skin {
        let mut key = vec![
            settings.wall.to_bits(),
            skin_scale.to_bits(),
            settings.nozzle.to_bits(),
            snapshot.fracture_count as u32,
            snapshot.seed as u32,
            (snapshot.seed >> 32) as u32,
        ];
        if let Some((axis, limit, sign)) = snapshot.clip {
            key.extend([axis as u32, limit.to_bits(), sign.to_bits()]);
        }
        let cached = snapshot
            .skin_cache
            .0
            .lock()
            .map_err(|_| "Skin cache unavailable")?
            .clone()
            .filter(|c| c.key == key);
        let cached = if let Some(cached) = cached {
            cached
        } else {
            let mut meshes = Vec::new();
            let mut removed_specks = 0;
            let pieces = super::fracture::partition_with_count(&snapshot.skin, snapshot.seed, snapshot.fracture_count);
            let triangles = pieces
                .iter()
                .enumerate()
                .flat_map(|(patch, piece)| {
                    piece.mesh.indices.chunks_exact(3).map(move |f| {
                        let vertices = [
                            piece.mesh.vertices[f[0] as usize],
                            piece.mesh.vertices[f[1] as usize],
                            piece.mesh.vertices[f[2] as usize],
                        ];
                        brain_viewer_core::print_shell::Triangle {
                            points: vertices.map(|v| v.position.map(|p| p * 100. * skin_scale)),
                            normals: vertices.map(|v| v.normal),
                            patch,
                        }
                    })
                })
                .collect::<Vec<_>>();
            let clip = snapshot
                .clip
                .map(|(axis, limit, sign)| (axis, limit * skin_scale, sign));
            let solids = brain_viewer_core::print_shell::solidify(
                &triangles,
                pieces.len(),
                settings.wall,
                shell_pitch.unwrap(),
                clip,
            )
            .map_err(|e| e.to_string())?;
            for solid in solids {
                let mesh = Mesh {
                    vertices: solid.vertices,
                    indices: solid.indices,
                };
                let (bodies, removed) = mesh.bodies((settings.nozzle as f64).powi(3) * 0.1)?;
                removed_specks += removed;
                let multiple = bodies.len() > 1;
                for (component, mesh) in bodies.into_iter().enumerate() {
                    let parent = format!("skin-{:02}", solid.patch + 1);
                    let name = if multiple {
                        format!("{parent}-{:02}", component + 1)
                    } else {
                        parent
                    };
                    mesh.validate_solid()
                        .map_err(|e| format!("{name}: {e}. Export blocked."))?;
                    meshes.push((name, mesh));
                }
            }
            let result = CachedSkin {
                key,
                meshes,
                removed: removed_specks,
            };
            #[cfg(not(any(target_family="wasm", target_os="android")))]
            { *snapshot
                .skin_cache
                .0
                .lock()
                .map_err(|_| "Skin cache unavailable")? = Some(result.clone()); }
            result
        };
        removed_specks = cached.removed;
        for (name, mesh) in cached.meshes {
            already_cut.insert(name.clone());
            already_scaled.insert(name.clone());
            raw.push((name, mesh));
        }
    }
    for (enabled, model, prefix, split) in [
        (
            settings.skull,
            brain_viewer_core::Model::Skull,
            "skull",
            true,
        ),
        (
            settings.brain,
            brain_viewer_core::Model::Tissue,
            "brain",
            settings.split_brain,
        ),
    ] {
        if !enabled {
            continue;
        }
        let source = if prefix == "skull" {
            &snapshot.skull
        } else {
            &snapshot.brain
        };
        let names = if split {
            vec![
                (format!("{prefix}-left"), Some(1.)),
                (format!("{prefix}-right"), Some(-1.)),
            ]
        } else {
            vec![(prefix.to_owned(), None)]
        };
        for (name, side) in names {
            let mut planes = Vec::new();
            if let Some(sign) = side {
                planes.push((0, 0., sign));
            }
            if let Some(cut) = snapshot.clip {
                planes.push(cut);
            }
            if let Some(center) = snapshot.center_mm.filter(|_| !planes.is_empty()) {
                // Capping the original scalar field preserves thin, porous bone
                // that can produce ambiguous touching mesh contours.
                if let Some(mesh) = brain_viewer_core::reconstruction::reconstruct_planar(
                    model, 28., center, &planes, true,
                )
                .map_err(|e| e.to_string())?
                {
                    let geometry = Mesh {
                        vertices: mesh
                            .vertices
                            .iter()
                            .map(|v| v.position.map(|p| p * 100.))
                            .collect(),
                        indices: mesh.indices,
                    };
                    already_cut.insert(name.clone());
                    raw.push((name, geometry));
                }
            } else {
                let mut mesh = Mesh::from_render(source);
                if let Some(sign) = side {
                    mesh = clip(&mesh, 0, 0., sign);
                }
                raw.push((name, mesh));
            }
        }
    }
    let (atlas_raw, mut atlas_ranges) = atlas_print::meshes(&settings)?;
    for (name, mesh) in atlas_raw { already_cut.insert(name.clone()); raw.push((name, mesh)); }
    let mut parts = Vec::new();
    let mut warnings = Vec::new();
    let mut skin_fit = 1f32;
    for (name, mut mesh) in raw {
        let parent = if name.starts_with("skin-") && name.len() > 7 {
            &name[..7]
        } else {
            &name
        };
        if settings.excluded.contains(&name) || settings.excluded.contains(parent) {
            continue;
        }
        if !already_cut.contains(&name) {
            if let Some((axis, limit, sign)) = snapshot.clip {
                mesh = clip(&mesh, axis, limit, sign);
            }
        }
        if mesh.indices.is_empty() {
            continue;
        }
        if !already_scaled.contains(&name) {
            for p in &mut mesh.vertices {
                for v in p {
                    *v *= settings.scale;
                }
            }
        }
        if settings.auto_orient {
            let b = mesh.bounds();
            let size: [f32; 3] = std::array::from_fn(|i| b[1][i] - b[0][i]);
            let axis = (0..3).min_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap();
            if axis == 0 {
                mesh.rotate(1);
            } else if axis == 1 {
                mesh.rotate(0);
            }
        }
        if let Some(rotations) = settings
            .rotations
            .get(&name)
            .or_else(|| settings.rotations.get(parent))
        {
            for (axis, &turns) in rotations.iter().enumerate() {
                for _ in 0..turns % 4 {
                    mesh.rotate(axis);
                }
            }
        }
        if mesh.signed_volume() < 0. {
            for face in mesh.indices.chunks_exact_mut(3) { face.swap(1,2); }
        }
        let size = mesh.normalize();
        skin_fit = skin_fit.min(fit_factor(size, &settings));
        let scale = settings.scale;
        let bad_edges = if name.starts_with("skin-") || atlas_ranges.contains_key(&name) {
            0
        } else {
            mesh.bad_edges()
        };
        if name.starts_with("skin-") {
            mesh.validate_solid()
                .map_err(|e| format!("{name}: {e}. Export blocked."))?;
        }
        if bad_edges > 0 {
            warnings.push(format!(
                "{name}: {bad_edges} open/nonmanifold edges; repair before printing."
            ));
        }
        let head = settings
            .heads
            .get(&name)
            .or_else(|| settings.heads.get(parent))
            .copied()
            .or_else(|| atlas_ranges.get(&name).and_then(|ranges|ranges.first()).map(|r|r.head))
            .unwrap_or(if name.starts_with("skin-") {
                1
            } else if name.starts_with("skull-") {
                2
            } else {
                3
            })
            .clamp(1, 9);
        parts.push(Part {
            regions: atlas_ranges.remove(&name).unwrap_or_default(),
            scale,
            head,
            name,
            mesh,
            size,
            plate: 0,
            position: [0.; 2],
            bad_edges,
            fits: true,
        });
    }
    if skin_fit < 1. {
        if attempt >= 4 || skin_scale * skin_fit < 0.00001 {
            return Err("The skin wall cannot fit this bed. Increase the bed dimensions or reduce the wall thickness.".into());
        }
        // Rebuild the skin at a smaller anatomical scale; never shrink the requested wall.
        let mut fitted = settings;
        fitted.scale *= skin_fit * 0.995;
        drop(parts);
        return prepare_scaled(snapshot, fitted, requested_scale, attempt + 1);
    }
    if settings.scale < requested_scale {
        warnings.push(format!("Print set auto-scaled from {:.1}% to {:.1}% to fit the bed; {:.2} mm skin wall preserved.",requested_scale*100.,settings.scale*100.,settings.wall));
    }
    if parts.is_empty() {
        return Err("No printable parts selected or the current slice removes them all.".into());
    }
    parts.sort_by(|a, b| {
        b.size[0]
            .max(b.size[1])
            .total_cmp(&a.size[0].max(a.size[1]))
    });
    let usable = [
        settings.bed[0] - settings.margin * 2.,
        settings.bed[1] - settings.margin * 2.,
    ];
    let mut shelves: Vec<Vec<(f32, f32, f32)>> = Vec::new(); // y, row depth, next x
    for part in &mut parts {
        let mut placed = None;
        for plate in 0..=shelves.len() {
            if plate == shelves.len() {
                shelves.push(Vec::new());
            }
            for rotated in [false, true] {
                let [w, d] = if rotated {
                    [part.size[1], part.size[0]]
                } else {
                    [part.size[0], part.size[1]]
                };
                if w > usable[0] + 0.001
                    || d > usable[1] + 0.001
                    || part.size[2] > settings.bed[2] + 0.001
                {
                    continue;
                }
                for row in &mut shelves[plate] {
                    if d <= row.1 + 0.001 && row.2 + w <= usable[0] + 0.001 {
                        placed = Some((plate, [row.2, row.0], rotated));
                        row.2 += w + settings.gap;
                        break;
                    }
                }
                if placed.is_none() {
                    let y = shelves[plate]
                        .last()
                        .map_or(0., |r| r.0 + r.1 + settings.gap);
                    if y + d <= usable[1] + 0.001 {
                        shelves[plate].push((y, d, w + settings.gap));
                        placed = Some((plate, [0., y], rotated));
                    }
                }
                if placed.is_some() {
                    break;
                }
            }
            if placed.is_some() {
                break;
            }
        }
        if let Some((plate, position, rotated)) = placed {
            if rotated {
                part.mesh.rotate(2);
                part.size = part.mesh.normalize();
            }
            part.plate = plate;
            part.position = position.map(|v| v + settings.margin);
        } else {
            part.fits = false;
            warnings.push(format!(
                "{} exceeds bed dimensions; reduce scale or change orientation.",
                part.name
            ));
        }
    }
    if settings.wall < settings.nozzle * 2. {
        warnings.push("Skin wall is below two nozzle widths.".into());
    }
    let plates = parts
        .iter()
        .filter(|p| p.fits)
        .map(|p| p.plate + 1)
        .max()
        .unwrap_or(0);
    Ok(Plan {
        fracture_count: snapshot.fracture_count,
        requested_scale,
        shell_pitch,
        removed_specks,
        parts,
        plates,
        warnings,
        settings,
        seed: snapshot.seed,
    })
}

fn validate_export(plan: &Plan) -> Result<(), String> {
    if plan.parts.iter().any(|p| !p.fits) {
        return Err("Some parts exceed the bed. Adjust scale or orientation before export.".into());
    }
    for part in &plan.parts {
        if part.name.starts_with("skin-") {
            let mut placed = part.mesh.clone();
            for v in &mut placed.vertices {
                v[0] += part.position[0];
                v[1] += part.position[1];
            }
            placed
                .validate_solid()
                .map_err(|e| format!("{}: {e}. Export blocked.", part.name))?;
        }
    }
    Ok(())
}
fn placed_mesh(part: &Part) -> Mesh {
    let mut mesh = part.mesh.clone();
    for p in &mut mesh.vertices {
        p[0] += part.position[0];
        p[1] += part.position[1];
    }
    mesh
}
fn write_files(
    plan: &Plan,
    mut write: impl FnMut(&str, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    for part in &plan.parts {
        let mesh = placed_mesh(part);
        write(
            &format!("parts/head-{:02}-{}-mm.stl", part.head, part.name),
            &mesh.stl(),
        )?;
    }
    // Assemble only one plate at a time to bound export memory on phones.
    for i in 0..plan.plates {
        let mut plate = Mesh::default();
        for part in plan.parts.iter().filter(|p| p.plate == i) {
            let mesh = placed_mesh(part);
            let offset = plate.vertices.len() as u32;
            plate.vertices.extend(mesh.vertices);
            plate
                .indices
                .extend(mesh.indices.iter().map(|v| v + offset));
        }
        write(&format!("plate-{:02}-mm.stl", i + 1), &plate.stl())?;
        write(&format!("plate-{:02}.3mf", i + 1), &three_mf::plate(plan, i)?)?;
    }
    let s = &plan.settings;
    let manifest = serde_json::json!({"units":"mm","print_heads":9,"head_assignment_format":"3MF part extruder metadata; verify mapping in Bambu Studio","atlas_regions":s.atlas_regions,"atlas_together":s.atlas_together,"fracture_seed":plan.seed,"fracture_pieces":plan.fracture_count,"bed_mm":s.bed,"skin_wall_mm":s.wall,"skin_remesh_pitch_mm":plan.shell_pitch,"removed_sub_nozzle_specks":plan.removed_specks,"skin_validation":"closed oriented manifold with positive volume","scale":s.scale,"requested_scale":plan.requested_scale,"gap_mm":s.gap,"edge_margin_mm":s.margin,"nozzle_mm":s.nozzle,"warnings":plan.warnings,
        "parts":plan.parts.iter().map(|p|serde_json::json!({"name":p.name,"regions":p.regions,"scale":p.scale,"head":p.head,"plate":p.plate+1,"position_mm":p.position,"size_mm":p.size,"open_or_nonmanifold_edges":p.bad_edges})).collect::<Vec<_>>()});
    write(
        "manifest.json",
        &serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )?;
    write("README.txt","Each plate includes a 3MF with named parts, millimeter units, colors and requested extruder numbers. Select the matching printer/nozzle profile and verify filament/tool mapping in Bambu Studio before slicing. Atlas Together preserves registration as a multipart assembly, not a fused solid. Separate arranges each region independently. STL coordinates are millimeters. Each plate contains separate shells at their arranged bed positions; no bed or support geometry is exported. Import into your slicer without auto-arrange or automatic rescaling. Check supports, infill and adhesion for your printer. Skin shards are remeshed closed solids and pass manifold, winding and volume checks before export. Anatomical parts can retain thin features. Review manifest.json warnings before printing. MRI skull segmentation is unvalidated.\n".as_bytes())?;
    Ok(())
}
#[cfg(not(target_family = "wasm"))]
pub fn export(plan: &Plan, parent: &std::path::Path) -> Result<std::path::PathBuf, String> {
    validate_export(plan)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    let root = parent.join(format!("dave-print-{:08X}-{timestamp}", plan.seed as u32));
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    std::fs::create_dir(root.join("parts")).map_err(|e| e.to_string())?;
    write_files(plan, |name, bytes| {
        std::fs::write(root.join(name), bytes).map_err(|e| e.to_string())
    })?;
    Ok(root)
}
pub fn three_mf(plan: &Plan, plate: usize) -> Result<Vec<u8>, String> { three_mf::plate(plan, plate) }

pub fn archive(plan: &Plan) -> Result<Vec<u8>, String> {
    use std::io::Write;
    validate_export(plan)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    write_files(plan, |name, bytes| {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())
    })?;
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_fit_preserves_uniform_scale_margins_and_skin_wall() {
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let snapshot = Snapshot { fracture_count: super::super::fracture::DEFAULT_PIECES,
            skin_cache: Default::default(),
            center_mm: None,
            seed: 17,
            skin: cube.clone(),
            skull: cube.clone(),
            brain: cube,
            clip: None,
        };
        let settings = Settings {
            skin: false,
            bed: [50., 70., 40.],
            margin: 5.,
            ..Settings::default()
        };
        let plan = prepare(&snapshot, settings).unwrap();
        assert!(plan.settings.scale < 1.);
        assert_eq!(plan.requested_scale, 1.);
        assert!(
            plan.parts
                .iter()
                .all(|p| p.fits && p.scale == plan.settings.scale)
        );
        for part in &plan.parts {
            assert!(part.position[0] + part.size[0] <= 45.001);
            assert!(part.position[1] + part.size[1] <= 65.001);
            assert!(part.size[2] <= 40.001);
        }
        let mut small = snapshot.clone();
        for vertex in &mut small.skin.vertices {
            for v in &mut vertex.position {
                *v *= 0.2;
            }
        }
        let settings = Settings {
            skin: true,
            skull: false,
            brain: false,
            bed: [10.; 3],
            margin: 1.,
            wall: 0.6,
            nozzle: 0.2,
            ..Settings::default()
        };
        let plan = prepare(&small, settings).unwrap();
        assert!(plan.parts.iter().all(|p| p.fits));
        assert!(plan.settings.scale < 1.);
        assert_eq!(plan.settings.wall, 0.6);
        assert_eq!(plan.shell_pitch, Some(0.6 / 3.));
        for p in &plan.parts {
            p.mesh.validate_solid().unwrap();
        }
    }
    #[test]
    fn portable_snapshot_and_archive_preserve_plates_heads_and_validation() {
        use std::io::Read;
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let source = Snapshot { fracture_count: 7,
            skin_cache: Default::default(),
            center_mm: Some([1., 2., 3.]),
            seed: 17,
            skin: cube.clone(),
            skull: cube.clone(),
            brain: cube,
            clip: None,
        };
        let bytes = snapshot_bytes(&source).unwrap();
        assert!(bytes.starts_with(b"VDP1"));
        assert!(snapshot_from_bytes(&bytes[..bytes.len()-1]).is_err());
        let restored = snapshot_from_bytes(&bytes).unwrap();
        assert_eq!(restored.seed, source.seed);
        assert_eq!(restored.fracture_count, source.fracture_count);
        assert_eq!(restored.center_mm, source.center_mm);
        assert_eq!(restored.skin.indices, source.skin.indices);
        let settings = Settings {
            skin: false,
            skull: false,
            bed: [300.; 3],
            heads: HashMap::from([("brain".into(), 9)]),
            ..Default::default()
        };
        let plan = prepare(&restored, settings).unwrap();
        let wire = serde_json::to_vec(&plan).unwrap();
        let mut plan: Plan = serde_json::from_slice(&wire).unwrap();
        let bytes = archive(&plan).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut manifest = String::new();
        zip.by_name("manifest.json")
            .unwrap()
            .read_to_string(&mut manifest)
            .unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(manifest["parts"][0]["head"], 9);
        assert_eq!(manifest["parts"][0]["plate"], 1);
        assert!(zip.by_name("parts/head-09-brain-mm.stl").unwrap().size() > 84);
        assert!(zip.by_name("plate-01-mm.stl").unwrap().size() > 84);
        plan.parts[0].fits = false;
        assert!(archive(&plan).is_err());
        plan.parts[0].fits = true;
        plan.parts[0].name = "skin-invalid".into();
        plan.parts[0].mesh.indices.truncate(3);
        assert!(archive(&plan).is_err());
    }
    #[test]
    fn invalid_skin_export_is_blocked_before_creating_files() {
        let settings = Settings {
            skin: false,
            ..Settings::default()
        };
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let snapshot = Snapshot { fracture_count: super::super::fracture::DEFAULT_PIECES,
            skin_cache: Default::default(),
            center_mm: None,
            seed: 1,
            skin: cube.clone(),
            skull: cube.clone(),
            brain: cube,
            clip: None,
        };
        let mut plan = prepare(&snapshot, settings).unwrap();
        plan.parts[0].name = "skin-broken".into();
        plan.parts[0].mesh.indices.truncate(3);
        let path = std::path::Path::new("../../inspection/rejected-skin-export");
        assert!(export(&plan, path).unwrap_err().contains("Export blocked"));
        assert!(!path.exists());
    }
    #[test]
    #[ignore = "Full MRI remeshing; run explicitly for print geometry changes"]
    fn real_skin_is_watertight_across_seeds_walls_and_slice_axes() {
        use nightshade_render::data::geometry::Vertex;
        let anatomy = brain_viewer_core::reconstruction::reconstruct_preview(
            brain_viewer_core::Model::All,
            28.,
        )
        .unwrap();
        let mut skin = RenderMesh::new(Vec::new(), Vec::new());
        for face in anatomy.indices.chunks_exact(3) {
            if anatomy.vertices[face[0] as usize].layer != 1. {
                continue;
            }
            for &i in face {
                let v = anatomy.vertices[i as usize];
                skin.indices.push(skin.vertices.len() as u32);
                skin.vertices.push(Vertex::new(
                    glm::Vec3::from(v.position),
                    glm::Vec3::from(v.normal),
                ));
            }
        }
        for (seed, wall, scale, clip) in [
            (17, 1.8, 1., None),
            (18, 0.8, 0.7, Some((0, 0., 1.))),
            (239, 3., 1.1, Some((1, 0., -1.))),
            (8491, 1.8, 1., Some((2, 0., 1.))),
        ] {
            let start = std::time::Instant::now();
            let snapshot = Snapshot { fracture_count: super::super::fracture::DEFAULT_PIECES,
                skin_cache: Default::default(),
                center_mm: None,
                seed,
                skin: skin.clone(),
                skull: RenderMesh::new(vec![], vec![]),
                brain: RenderMesh::new(vec![], vec![]),
                clip,
            };
            let settings = Settings {
                skin: true,
                skull: false,
                brain: false,
                wall,
                scale,
                bed: [350.; 3],
                ..Settings::default()
            };
            let plan = prepare(&snapshot, settings.clone()).unwrap();
            assert!(!plan.parts.is_empty());
            assert!(snapshot.skin_cache.0.lock().unwrap().is_some());
            if seed == 17 {
                let mut layout = settings;
                layout.heads.insert(plan.parts[0].name.clone(), 9);
                let reused = prepare(&snapshot, layout).unwrap();
                assert_eq!(reused.parts[0].head, 9);
                assert_eq!(reused.parts[0].mesh.indices, plan.parts[0].mesh.indices);
            }
            for p in &plan.parts {
                p.mesh.validate_solid().unwrap();
                assert_eq!(p.bad_edges, 0);
            }
            eprintln!(
                "seed {seed}: {} solids, {:?}",
                plan.parts.len(),
                start.elapsed()
            );
            if seed == 17 {
                let path = export(&plan, std::path::Path::new("../../inspection")).unwrap();
                eprintln!("validated export: {}", path.display());
            }
        }
    }
    #[test]
    fn capped_cut_and_stl_preserve_closed_geometry_and_millimeter_size() {
        let cube = RenderMesh::new(
            nightshade_render::data::procedural_meshes::create_cube_mesh().vertices,
            nightshade_render::data::procedural_meshes::create_cube_mesh().indices,
        );
        let source = Mesh::from_render(&cube);
        let cut = clip(&source, 0, 7.5, 1.);
        assert_eq!(cut.bad_edges(), 0);
        assert!((cut.bounds()[1][0] - 7.5).abs() < 1e-5);
        let bytes = cut.stl();
        assert_eq!(bytes.len(), 84 + cut.indices.len() / 3 * 50);
    }
    #[test]
    fn layout_respects_margins_spacing_height_and_nine_head_assignments() {
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let snapshot = Snapshot { fracture_count: super::super::fracture::DEFAULT_PIECES,
            skin_cache: Default::default(),
            center_mm: None,
            seed: 17,
            skin: cube.clone(),
            skull: cube.clone(),
            brain: cube,
            clip: None,
        };
        let mut settings = Settings::default();
        settings.bed = [300.; 3];
        settings.heads.insert("brain".into(), 9);
        let plan = prepare(&snapshot, settings).unwrap();
        assert!(plan.parts.iter().all(|p| p.fits));
        assert_eq!(
            plan.parts.iter().find(|p| p.name == "brain").unwrap().head,
            9
        );
        for part in &plan.parts {
            assert!(
                part.position[0] >= plan.settings.margin
                    && part.position[1] >= plan.settings.margin
            );
            assert!(
                part.position[0] + part.size[0]
                    <= plan.settings.bed[0] - plan.settings.margin + 0.001
            );
            assert!(
                part.position[1] + part.size[1]
                    <= plan.settings.bed[1] - plan.settings.margin + 0.001
            );
            assert!(part.size[2] <= plan.settings.bed[2]);
            for other in plan
                .parts
                .iter()
                .filter(|p| p.plate == part.plate && p.name != part.name)
            {
                let g = plan.settings.gap - 0.001;
                assert!(
                    part.position[0] + part.size[0] + g <= other.position[0]
                        || other.position[0] + other.size[0] + g <= part.position[0]
                        || part.position[1] + part.size[1] + g <= other.position[1]
                        || other.position[1] + other.size[1] + g <= part.position[1]
                );
            }
        }
    }
    #[test]
    fn capped_hollow_shell_retains_its_hole() {
        let cube = nightshade_render::data::procedural_meshes::create_cube_mesh();
        let mut shell = Mesh::from_render(&cube);
        let mut inner = Mesh::from_render(&cube);
        for p in &mut inner.vertices {
            for v in p {
                *v *= 0.5;
            }
        }
        let offset = shell.vertices.len() as u32;
        shell.vertices.extend(inner.vertices);
        for face in inner.indices.chunks_exact(3) {
            shell
                .indices
                .extend([face[2] + offset, face[1] + offset, face[0] + offset]);
        }
        let cut = clip(&shell, 0, 7.5, 1.);
        assert_eq!(cut.bad_edges(), 0);
        let cap_area = cut
            .indices
            .chunks_exact(3)
            .filter_map(|f| {
                let p = f
                    .iter()
                    .map(|&i| glm::Vec3::from(cut.vertices[i as usize]))
                    .collect::<Vec<_>>();
                p.iter()
                    .all(|p| (p.x - 7.5).abs() < 1e-4)
                    .then(|| glm::cross(&(p[1] - p[0]), &(p[2] - p[0])).norm() * 0.5)
            })
            .sum::<f32>();
        assert!((cap_area - 7500.).abs() < 0.1);
    }
}

fn default_fracture_count() -> usize { super::fracture::DEFAULT_PIECES }

#[derive(serde::Serialize, serde::Deserialize)]
struct WireSnapshot {
    #[serde(default = "default_fracture_count")]
    fracture_count: usize,
    center_mm: Option<[f32; 3]>,
    seed: u64,
    clip: Option<(usize, f32, f32)>,
    skin: (Vec<[[f32; 3]; 2]>, Vec<u32>),
    skull: (Vec<[[f32; 3]; 2]>, Vec<u32>),
    brain: (Vec<[[f32; 3]; 2]>, Vec<u32>),
}
// Compact geometry transfer avoids allocating cloned meshes and large JSON arrays.
pub fn snapshot_bytes(s: &Snapshot) -> Result<Vec<u8>, String> {
    let metadata = serde_json::to_vec(&(s.fracture_count, s.center_mm, s.seed, s.clip)).map_err(|e|e.to_string())?;
    let capacity = 8 + metadata.len() + [&s.skin, &s.skull, &s.brain].iter()
        .map(|mesh| 8 + mesh.vertices.len() * 24 + mesh.indices.len() * 4).sum::<usize>();
    let mut out = Vec::with_capacity(capacity);
    out.extend_from_slice(b"VDP1");
    out.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    out.extend_from_slice(&metadata);
    for mesh in [&s.skin, &s.skull, &s.brain] {
        out.extend_from_slice(&(mesh.vertices.len() as u32).to_le_bytes());
        out.extend_from_slice(&(mesh.indices.len() as u32).to_le_bytes());
        for vertex in &mesh.vertices {
            for value in vertex.position.into_iter().chain(vertex.normal) { out.extend_from_slice(&value.to_le_bytes()); }
        }
        for index in &mesh.indices { out.extend_from_slice(&index.to_le_bytes()); }
    }
    Ok(out)
}
fn binary_snapshot(mut bytes: &[u8]) -> Result<Snapshot, String> {
    fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8], String> {
        if len > bytes.len() { return Err("Truncated print geometry".into()); }
        let (head, tail) = bytes.split_at(len); *bytes = tail; Ok(head)
    }
    fn word(bytes: &mut &[u8]) -> Result<u32, String> { Ok(u32::from_le_bytes(take(bytes,4)?.try_into().unwrap())) }
    let len = word(&mut bytes)? as usize;
    let (fracture_count, center_mm, seed, clip) = serde_json::from_slice(take(&mut bytes,len)?).map_err(|e|e.to_string())?;
    let mut mesh = || -> Result<RenderMesh,String> {
        let vertices = word(&mut bytes)? as usize;
        let indices = word(&mut bytes)? as usize;
        let length = vertices.checked_mul(24).and_then(|n| indices.checked_mul(4).and_then(|i|n.checked_add(i))).ok_or("Print geometry size overflow")?;
        let mut data = take(&mut bytes,length)?;
        let mut points = Vec::with_capacity(vertices);
        for _ in 0..vertices {
            let mut values = [0.;6];
            for value in &mut values { *value = f32::from_bits(word(&mut data)?); }
            points.push(nightshade_render::data::geometry::Vertex::new(glm::vec3(values[0],values[1],values[2]),glm::vec3(values[3],values[4],values[5])));
        }
        let mut faces = Vec::with_capacity(indices);
        for _ in 0..indices {
            let index = word(&mut data)?;
            if index as usize >= vertices { return Err("Invalid print geometry index".into()); }
            faces.push(index);
        }
        Ok(RenderMesh::new(points,faces))
    };
    let (skin,skull,brain) = (mesh()?,mesh()?,mesh()?);
    if !bytes.is_empty() { return Err("Unexpected trailing print geometry".into()); }
    Ok(Snapshot { fracture_count, center_mm, seed, clip, skin_cache: Default::default(), skin, skull, brain })
}
pub fn snapshot_from_bytes(bytes: &[u8]) -> Result<Snapshot, String> {
    if let Some(data) = bytes.strip_prefix(b"VDP1") { return binary_snapshot(data); }
    let s: WireSnapshot = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mesh = |(vertices, indices): (Vec<[[f32; 3]; 2]>, Vec<u32>)| {
        RenderMesh::new(
            vertices
                .into_iter()
                .map(|v| {
                    nightshade_render::data::geometry::Vertex::new(
                        glm::Vec3::from(v[0]),
                        glm::Vec3::from(v[1]),
                    )
                })
                .collect(),
            indices,
        )
    };
    Ok(Snapshot { fracture_count: s.fracture_count,
        skin_cache: Default::default(),
        center_mm: s.center_mm,
        seed: s.seed,
        clip: s.clip,
        skin: mesh(s.skin),
        skull: mesh(s.skull),
        brain: mesh(s.brain),
    })
}
