//! Printable surface patches reconstructed as closed implicit solids.
//!
//! The original patch labels extend inward from the nearest point on the skin.
//! A signed-distance shell and optional clipping plane define the solid. A
//! conforming tetrahedral grid avoids ambiguous marching-cubes saddle cases;
//! its nonzero samples produce closed, consistently oriented manifold surfaces.
use anyhow::{Result, bail, ensure};
use glam::Vec3;
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone)]
pub struct Triangle {
    pub points: [[f32; 3]; 3],
    pub normals: [[f32; 3]; 3],
    pub patch: usize,
}
pub struct Solid {
    pub patch: usize,
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

struct Face {
    p: [Vec3; 3],
    n: [Vec3; 3],
    lo: Vec3,
    hi: Vec3,
    patch: usize,
}
struct Node {
    lo: Vec3,
    hi: Vec3,
    mask: u128,
    start: usize,
    len: usize,
    children: Option<[usize; 2]>,
}
struct Surface {
    faces: Vec<Face>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}
struct Hit {
    point: Vec3,
    normal: Vec3,
    distance: f32,
    patch: usize,
}

fn box_distance(p: Vec3, lo: Vec3, hi: Vec3) -> f32 {
    (lo - p).max(p - hi).max(Vec3::ZERO).length_squared()
}
fn boxes_distance(a: Vec3, b: Vec3, lo: Vec3, hi: Vec3) -> f32 {
    (lo - b).max(a - hi).max(Vec3::ZERO).length_squared()
}

/// Closest point and barycentric coordinates, including edge/vertex regions.
fn closest(p: Vec3, t: [Vec3; 3]) -> (Vec3, Vec3) {
    let [a, b, c] = t;
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0. && d2 <= 0. {
        return (a, Vec3::X);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0. && d4 <= d3 {
        return (b, Vec3::Y);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        let v = d1 / (d1 - d3);
        return (a + ab * v, Vec3::new(1. - v, v, 0.));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0. && d5 <= d6 {
        return (c, Vec3::Z);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        let w = d2 / (d2 - d6);
        return (a + ac * w, Vec3::new(1. - w, 0., w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && (d4 - d3) >= 0. && (d5 - d6) >= 0. {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, Vec3::new(0., 1. - w, w));
    }
    let denom = 1. / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    (a + ab * v + ac * w, Vec3::new(1. - v - w, v, w))
}

impl Surface {
    fn new(input: &[Triangle]) -> Result<Self> {
        ensure!(!input.is_empty(), "Skin surface is empty");
        let volume = input
            .iter()
            .map(|t| {
                let p = t.points.map(|p| glam::DVec3::from_array(p.map(f64::from)));
                p[0].dot(p[1].cross(p[2])) / 6.
            })
            .sum::<f64>();
        let sign = if volume < 0. { -1. } else { 1. };
        let faces = input
            .iter()
            .filter_map(|t| {
                let p = t.points.map(Vec3::from_array);
                let face = (p[1] - p[0]).cross(p[2] - p[0]);
                if face.length_squared() < 1e-14 {
                    return None;
                }
                let n = t.normals.map(|n| {
                    let n = Vec3::from_array(n);
                    if n.length_squared() > 1e-10 {
                        n.normalize() * sign
                    } else {
                        face.normalize() * sign
                    }
                });
                Some(Face {
                    p,
                    n,
                    lo: p[0].min(p[1]).min(p[2]),
                    hi: p[0].max(p[1]).max(p[2]),
                    patch: t.patch,
                })
            })
            .collect::<Vec<_>>();
        ensure!(
            !faces.is_empty(),
            "Skin surface has no nondegenerate triangles"
        );
        let mut surface = Self {
            order: (0..faces.len()).collect(),
            faces,
            nodes: Vec::new(),
        };
        surface.build(0, surface.order.len());
        Ok(surface)
    }
    fn build(&mut self, start: usize, len: usize) -> usize {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let mut mask = 0;
        for &i in &self.order[start..start + len] {
            let f = &self.faces[i];
            lo = lo.min(f.lo);
            hi = hi.max(f.hi);
            mask |= 1u128 << f.patch;
        }
        let id = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            mask,
            start,
            len,
            children: None,
        });
        if len > 8 {
            let size = hi - lo;
            let axis = if size.x > size.y && size.x > size.z {
                0
            } else if size.y > size.z {
                1
            } else {
                2
            };
            let faces = &self.faces;
            self.order[start..start + len].sort_unstable_by(|&a, &b| {
                (faces[a].lo[axis] + faces[a].hi[axis])
                    .total_cmp(&(faces[b].lo[axis] + faces[b].hi[axis]))
            });
            let half = len / 2;
            let left = self.build(start, half);
            let right = self.build(start + half, len - half);
            self.nodes[id].children = Some([left, right]);
        }
        id
    }
    fn nearest(&self, p: Vec3, range: f32) -> Option<Hit> {
        let mut best = range * range;
        let mut hit = None;
        let mut stack = [0usize; 64];
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let node = &self.nodes[stack[count]];
            if box_distance(p, node.lo, node.hi) > best {
                continue;
            }
            if let Some([a, b]) = node.children {
                let da = box_distance(p, self.nodes[a].lo, self.nodes[a].hi);
                let db = box_distance(p, self.nodes[b].lo, self.nodes[b].hi);
                let (near, far) = if da < db { (a, b) } else { (b, a) };
                stack[count] = far;
                stack[count + 1] = near;
                count += 2;
            } else {
                for &i in &self.order[node.start..node.start + node.len] {
                    let f = &self.faces[i];
                    let (q, w) = closest(p, f.p);
                    let d = p.distance_squared(q);
                    if d < best
                        || (d == best && hit.as_ref().is_none_or(|h: &Hit| f.patch < h.patch))
                    {
                        let n = f.n[0] * w.x + f.n[1] * w.y + f.n[2] * w.z;
                        let n = if n.length_squared() > 1e-10 {
                            n.normalize()
                        } else {
                            (f.p[1] - f.p[0]).cross(f.p[2] - f.p[0]).normalize()
                        };
                        best = d;
                        hit = Some(Hit {
                            point: q,
                            normal: n,
                            distance: d.sqrt(),
                            patch: f.patch,
                        });
                    }
                }
            }
        }
        hit
    }
    fn near_patch(&self, lo: Vec3, hi: Vec3, patch: usize, range: f32) -> bool {
        let mut stack = [0usize; 64];
        let mut count = 1;
        let range = range * range;
        while count > 0 {
            count -= 1;
            let node = &self.nodes[stack[count]];
            if node.mask & (1u128 << patch) == 0 || boxes_distance(lo, hi, node.lo, node.hi) > range
            {
                continue;
            }
            if let Some([a, b]) = node.children {
                stack[count] = a;
                stack[count + 1] = b;
                count += 2;
            } else if self.order[node.start..node.start + node.len]
                .iter()
                .any(|&i| {
                    let f = &self.faces[i];
                    f.patch == patch && boxes_distance(lo, hi, f.lo, f.hi) <= range
                })
            {
                return true;
            }
        }
        false
    }
    fn field(
        &self,
        p: Vec3,
        patch: usize,
        wall: f32,
        pitch: f32,
        clip: Option<(usize, f32, f32)>,
    ) -> f32 {
        let Some(hit) = self.nearest(p, wall + pitch * 2.) else {
            return -pitch;
        };
        let inward = if (p - hit.point).dot(hit.normal) <= 0. {
            hit.distance
        } else {
            -hit.distance
        };
        let mut field =
            inward
                .min(wall - inward)
                .min(if hit.patch == patch { pitch } else { -pitch });
        if let Some((axis, limit, sign)) = clip {
            field = field.min((limit - p[axis]) * sign);
        }
        // No zero grid vertices: a regular tetrahedral level set cannot pinch
        // at a lattice vertex. This also survives micrometer STL welding.
        let epsilon = pitch * 0.125;
        if field >= 0. {
            field.clamp(epsilon, pitch)
        } else {
            field.clamp(-pitch, -epsilon)
        }
    }
}

struct Builder {
    vertices: Vec<[f32; 3]>,
    indices: Vec<u32>,
    edges: HashMap<(u64, u64), u32>,
}
impl Builder {
    fn edge(&mut self, a: usize, b: usize, ids: [u64; 4], p: [Vec3; 4], values: [f32; 4]) -> u32 {
        let (a, b) = if ids[a] < ids[b] { (a, b) } else { (b, a) };
        let key = (ids[a], ids[b]);
        *self.edges.entry(key).or_insert_with(|| {
            let t = values[a] / (values[a] - values[b]);
            let point = p[a] + (p[b] - p[a]) * t;
            let id = self.vertices.len() as u32;
            self.vertices.push(point.to_array());
            id
        })
    }
    fn face(&mut self, mut face: [u32; 3], out: Vec3) {
        let p = face.map(|i| Vec3::from_array(self.vertices[i as usize]));
        if (p[1] - p[0]).cross(p[2] - p[0]).dot(out) < 0. {
            face.swap(1, 2);
        }
        self.indices.extend(face);
    }
    fn tetra(&mut self, ids: [u64; 4], p: [Vec3; 4], values: [f32; 4]) {
        let inside = (0..4).filter(|&i| values[i] > 0.).collect::<Vec<_>>();
        if inside.is_empty() || inside.len() == 4 {
            return;
        }
        let outside = (0..4).filter(|&i| values[i] < 0.).collect::<Vec<_>>();
        let center =
            |nodes: &[usize]| nodes.iter().map(|&i| p[i]).sum::<Vec3>() / nodes.len() as f32;
        let out = center(&outside) - center(&inside);
        if inside.len() == 2 {
            let [a, b] = [inside[0], inside[1]];
            let [c, d] = [outside[0], outside[1]];
            let ac = self.edge(a, c, ids, p, values);
            let ad = self.edge(a, d, ids, p, values);
            let bc = self.edge(b, c, ids, p, values);
            let bd = self.edge(b, d, ids, p, values);
            self.face([ac, ad, bd], out);
            self.face([ac, bd, bc], out);
        } else {
            let (one, three) = if inside.len() == 1 {
                (inside[0], outside)
            } else {
                (outside[0], inside)
            };
            let face = std::array::from_fn(|i| self.edge(one, three[i], ids, p, values));
            self.face(face, out);
        }
    }
}

fn patch(
    surface: &Surface,
    patch: usize,
    wall: f32,
    pitch: f32,
    clip: Option<(usize, f32, f32)>,
) -> Result<Solid> {
    const BLOCK: i32 = 8;
    const SIDE: usize = 9;
    const CORNERS: [[i32; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    const TETS: [[usize; 4]; 6] = [
        [0, 5, 1, 6],
        [0, 1, 2, 6],
        [0, 2, 3, 6],
        [0, 3, 7, 6],
        [0, 7, 4, 6],
        [0, 4, 5, 6],
    ];
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for face in surface.faces.iter().filter(|f| f.patch == patch) {
        lo = lo.min(face.lo);
        hi = hi.max(face.hi);
    }
    if !lo.is_finite() {
        return Ok(Solid {
            patch,
            vertices: Vec::new(),
            indices: Vec::new(),
        });
    }
    let padding = wall + pitch * 3.;
    let lower = ((lo - Vec3::splat(padding)) / (pitch * BLOCK as f32))
        .floor()
        .as_ivec3()
        * BLOCK;
    let upper = ((hi + Vec3::splat(padding)) / (pitch * BLOCK as f32))
        .ceil()
        .as_ivec3()
        * BLOCK;
    let dimensions = (upper - lower + glam::IVec3::ONE).as_uvec3();
    ensure!(
        dimensions.as_vec3().element_product().is_finite(),
        "Printable skin bounds overflow"
    );
    let id = |v: glam::IVec3| {
        let v = (v - lower).as_uvec3();
        v.x as u64 + dimensions.x as u64 * (v.y as u64 + dimensions.y as u64 * v.z as u64)
    };
    let mut builder = Builder {
        vertices: Vec::new(),
        indices: Vec::new(),
        edges: HashMap::new(),
    };
    let mut sampled = 0u64;
    for z in (lower.z..upper.z).step_by(BLOCK as usize) {
        for y in (lower.y..upper.y).step_by(BLOCK as usize) {
            for x in (lower.x..upper.x).step_by(BLOCK as usize) {
                let start = glam::IVec3::new(x, y, z);
                if let Some((axis, limit, sign)) = clip {
                    let low = start[axis] as f32 * pitch;
                    let high = (start[axis] + BLOCK) as f32 * pitch;
                    if (sign > 0. && low > limit + pitch) || (sign < 0. && high < limit - pitch) {
                        continue;
                    }
                }
                if !surface.near_patch(
                    start.as_vec3() * pitch,
                    (start + glam::IVec3::splat(BLOCK)).as_vec3() * pitch,
                    patch,
                    wall + pitch * 2.,
                ) {
                    continue;
                }
                sampled += (SIDE * SIDE * SIDE) as u64;
                if sampled > 60_000_000 {
                    bail!(
                        "Skin shard {} is too large for this wall thickness; increase the wall or reduce scale",
                        patch + 1
                    );
                }
                let mut values = [0f32; SIDE * SIDE * SIDE];
                for k in 0..SIDE {
                    for j in 0..SIDE {
                        for i in 0..SIDE {
                            let p = (start + glam::IVec3::new(i as i32, j as i32, k as i32))
                                .as_vec3()
                                * pitch;
                            values[i + SIDE * (j + SIDE * k)] =
                                surface.field(p, patch, wall, pitch, clip);
                        }
                    }
                }
                for k in 0..BLOCK {
                    for j in 0..BLOCK {
                        for i in 0..BLOCK {
                            let lattice = CORNERS
                                .map(|c| start + glam::IVec3::new(i + c[0], j + c[1], k + c[2]));
                            let samples = CORNERS.map(|c| {
                                values[(i + c[0]) as usize
                                    + SIDE * ((j + c[1]) as usize + SIDE * (k + c[2]) as usize)]
                            });
                            if samples.iter().all(|v| *v < 0.) || samples.iter().all(|v| *v > 0.) {
                                continue;
                            }
                            let points = lattice.map(|p| p.as_vec3() * pitch);
                            let ids = lattice.map(id);
                            for t in TETS {
                                builder.tetra(
                                    t.map(|i| ids[i]),
                                    t.map(|i| points[i]),
                                    t.map(|i| samples[i]),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(Solid {
        patch,
        vertices: builder.vertices,
        indices: builder.indices,
    })
}

/// Inputs and outputs use final printed millimeters. The grid is shared across
/// all shards, so remeshed interfaces align, independent of per-shard bounds.
pub fn solidify(
    triangles: &[Triangle],
    patches: usize,
    wall: f32,
    pitch: f32,
    clip: Option<(usize, f32, f32)>,
) -> Result<Vec<Solid>> {
    ensure!(patches > 0 && patches <= 128, "Expected 1–128 skin shards");
    ensure!(
        wall.is_finite() && pitch.is_finite() && wall > 0. && pitch > 0. && pitch <= wall / 2.5,
        "Shell grid cannot resolve the selected wall thickness"
    );
    ensure!(
        triangles.iter().all(|t| t.patch < patches
            && t.points
                .iter()
                .flatten()
                .chain(t.normals.iter().flatten())
                .all(|v| v.is_finite())),
        "Invalid skin surface coordinates"
    );
    ensure!(
        clip.is_none_or(|(axis, limit, sign)| axis < 3
            && limit.is_finite()
            && (sign == 1. || sign == -1.)),
        "Invalid skin clipping plane"
    );
    let surface = Surface::new(triangles)?;
    #[cfg(any(target_family = "wasm", target_os = "android"))]
    {
        (0..patches)
            .map(|owner| patch(&surface, owner, wall, pitch, clip))
            .collect()
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    {
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(4);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()?
            .install(|| {
                (0..patches)
                    .into_par_iter()
                    .map(|owner| patch(&surface, owner, wall, pitch, clip))
                    .collect()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cube_triangles() -> Vec<Triangle> {
        let mut triangles = Vec::new();
        for axis in 0..3 {
            for sign in [-1f32, 1.] {
                let a = (axis + 1) % 3;
                let b = (axis + 2) % 3;
                let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|uv| {
                    let mut p = [0.; 3];
                    p[axis] = sign * 3.;
                    p[a] = uv[0] * 3.;
                    p[b] = uv[1] * 3.;
                    p
                });
                let mut normal = [0.; 3];
                normal[axis] = sign;
                for mut f in [[0, 1, 2], [0, 2, 3]] {
                    if sign < 0. {
                        f.swap(1, 2);
                    }
                    triangles.push(Triangle {
                        points: f.map(|i| corners[i]),
                        normals: [normal; 3],
                        patch: usize::from(axis == 0 && sign > 0.),
                    });
                }
            }
        }
        triangles
    }
    #[test]
    fn all_128_ui_shards_preserve_distinct_patch_membership() {
        let triangles = cube_triangles();
        let expected = solidify(&triangles, 2, 1., 0.3, None).unwrap();
        let high = triangles.into_iter().map(|mut t| {
            t.patch = if t.patch == 0 { 64 } else { 127 };
            t
        }).collect::<Vec<_>>();
        let actual = solidify(&high, 128, 1., 0.3, None).unwrap();
        assert_eq!(actual.iter().filter(|s| !s.indices.is_empty()).count(), 2);
        for (index, shard) in [(0, 64), (1, 127)] {
            assert_eq!(actual[shard].vertices, expected[index].vertices);
            assert_eq!(actual[shard].indices, expected[index].indices);
            validate_mesh(&actual[shard].vertices, &actual[shard].indices).unwrap();
        }
    }
    #[test]
    fn tetrahedra_preserve_closed_winding_across_blocks_and_a_clip() {
        let triangles = cube_triangles();
        let solids = solidify(&triangles, 2, 1., 0.3, Some((1, 1.23, 1.))).unwrap();
        for solid in solids {
            validate_mesh(&solid.vertices, &solid.indices).unwrap();
            assert!(!solid.indices.is_empty());
            let mut edges: HashMap<(u32, u32), (u32, i32)> = HashMap::new();
            let mut volume = 0f64;
            for f in solid.indices.chunks_exact(3) {
                let p = f
                    .iter()
                    .map(|&i| glam::DVec3::from_array(solid.vertices[i as usize].map(f64::from)))
                    .collect::<Vec<_>>();
                volume += p[0].dot(p[1].cross(p[2])) / 6.;
                for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                    let e = edges
                        .entry(if a < b { (a, b) } else { (b, a) })
                        .or_default();
                    e.0 += 1;
                    e.1 += if a < b { 1 } else { -1 };
                }
            }
            assert!(
                edges
                    .values()
                    .all(|&(count, winding)| count == 2 && winding == 0)
            );
            assert!(volume > 0.);
            assert!(solid.vertices.iter().all(|p| p[1] <= 1.23 + 0.3));
        }
    }
}

/// Validate geometry after welding coordinates to one micrometer, as for STL.
pub fn validate_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> std::result::Result<(), String> {
    if indices.is_empty() || vertices.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Empty or non-finite skin solid".into());
    }
    if indices.len() % 3 != 0 || indices.iter().any(|&i| i as usize >= vertices.len()) {
        return Err("Invalid skin triangle indices".into());
    }
    for f in indices.chunks_exact(3) {
        let p: [glam::DVec3; 3] = std::array::from_fn(|a| {
            glam::DVec3::from_array(vertices[f[a] as usize].map(f64::from))
        });
        if (p[1] - p[0]).cross(p[2] - p[0]).length_squared() < 1e-20 {
            return Err("Skin solid has a degenerate triangle".into());
        }
    }
    let mut weld = HashMap::new();
    let mut remap = Vec::with_capacity(vertices.len());
    for p in vertices {
        let next = weld.len() as u32;
        let key = p.map(|v| (v as f64 * 1000.).round() as i64);
        remap.push(*weld.entry(key).or_insert(next));
    }
    let faces = indices
        .chunks_exact(3)
        .map(|f| {
            [
                remap[f[0] as usize],
                remap[f[1] as usize],
                remap[f[2] as usize],
            ]
        })
        .collect::<Vec<_>>();
    let mut edges: HashMap<(u32, u32), (usize, usize, u32, i32)> = HashMap::new();
    let mut first = vec![usize::MAX; weld.len()];
    let mut counts = vec![0usize; weld.len()];
    for (id, f) in faces.iter().enumerate() {
        if f[0] == f[1] || f[1] == f[2] || f[2] == f[0] {
            return Err("Skin solid has a collapsed triangle after STL welding".into());
        }
        for &v in f {
            first[v as usize] = id;
            counts[v as usize] += 1;
        }
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            let edge = edges
                .entry(if a < b { (a, b) } else { (b, a) })
                .or_insert((id, id, 0, 0));
            edge.1 = id;
            edge.2 += 1;
            edge.3 += if a < b { 1 } else { -1 };
        }
    }
    let bad = edges.values().filter(|e| e.2 != 2 || e.3 != 0).count();
    if bad > 0 {
        return Err(format!(
            "Skin solid has {bad} open, nonmanifold or inconsistently wound edges"
        ));
    }
    let mut marked = vec![usize::MAX; faces.len()];
    let mut stack = Vec::new();
    for v in 0..first.len() {
        if first[v] == usize::MAX {
            continue;
        }
        let mut seen = 0;
        stack.push(first[v]);
        while let Some(face) = stack.pop() {
            if marked[face] == v {
                continue;
            }
            marked[face] = v;
            seen += 1;
            let f = faces[face];
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                if a as usize != v && b as usize != v {
                    continue;
                }
                let edge = edges[&if a < b { (a, b) } else { (b, a) }];
                let other = if edge.0 == face { edge.1 } else { edge.0 };
                if marked[other] != v {
                    stack.push(other);
                }
            }
        }
        if seen != counts[v] {
            return Err("Skin solid has a pinched vertex with disconnected surface fans".into());
        }
    }
    if signed_volume(vertices, indices) <= 1e-8 {
        return Err("Skin solid has zero or inverted volume".into());
    }
    Ok(())
}
fn signed_volume(vertices: &[[f32; 3]], indices: &[u32]) -> f64 {
    indices
        .chunks_exact(3)
        .map(|f| {
            let a = glam::DVec3::from_array(vertices[f[0] as usize].map(f64::from));
            let b = glam::DVec3::from_array(vertices[f[1] as usize].map(f64::from));
            let c = glam::DVec3::from_array(vertices[f[2] as usize].map(f64::from));
            a.dot(b.cross(c)) / 6.
        })
        .sum()
}
