//! Seeded, irregular surface cells. This is a presentation effect: every source
//! triangle belongs to exactly one piece, and the source mesh stays unchanged.
use nalgebra_glm as glm;
use nightshade_render::data::geometry::Mesh;

pub struct Motion {
    pub pivot: glm::Vec3,
    pub direction: glm::Vec3,
    pub axis: glm::Vec3,
    pub angle: f32,
    pub distance: f32,
    pub delay: f32,
}
pub struct Piece {
    pub mesh: Mesh,
    pub motion: Motion,
}

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut v = self.0;
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d049bb133111eb);
        v ^ (v >> 31)
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u32 << 24) as f32
    }
    fn signed(&mut self) -> f32 {
        self.unit() * 2. - 1.
    }
    fn vector(&mut self) -> glm::Vec3 {
        glm::vec3(self.signed(), self.signed(), self.signed())
    }
}

pub fn fresh_seed() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let time = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    time ^ NEXT.fetch_add(0x9e3779b97f4a7c15, std::sync::atomic::Ordering::Relaxed)
}

pub const DEFAULT_PIECES: usize = 4;
pub const MAX_PIECES: usize = 128;
pub fn partition(source: &Mesh, seed: u64) -> Vec<Piece> {
    partition_with_count(source, seed, DEFAULT_PIECES)
}
pub fn partition_with_count(source: &Mesh, seed: u64, count: usize) -> Vec<Piece> {
    partition_for_animation(source,seed,count.clamp(1,MAX_PIECES))
}
/// Animation loops can grow beyond the print preset's piece-count range.
pub fn partition_for_animation(source:&Mesh,seed:u64,count:usize)->Vec<Piece> {
    if source.indices.is_empty() {
        return Vec::new();
    }
    let mut random = Random(seed);
    let count = count.max(1).min(source.indices.len() / 3);
    // Unevenly spaced, weighted sites produce a mixture of large shards and chips.
    let mut sites: Vec<(glm::Vec3, f32)> = Vec::new();
    for _ in 0..count {
        let mut point = glm::Vec3::zeros();
        for _ in 0..64 {
            // Reduce before narrowing so wasm32 chooses the same sites as native.
            let i = (random.next() % source.vertices.len() as u64) as usize;
            point = glm::Vec3::from(source.vertices[i].position);
            if sites
                .iter()
                .all(|(p, _)| (point - p).norm_squared() > 0.045)
            {
                break;
            }
        }
        sites.push((point, 0.65 + random.unit() * 0.85));
    }
    let phase = random.vector() * 5.;
    let mut pieces: Vec<Mesh> = (0..count)
        .map(|_| Mesh::new(Vec::new(), Vec::new()))
        .collect();
    for face in source.indices.chunks_exact(3) {
        let centroid = face
            .iter()
            .map(|&i| glm::Vec3::from(source.vertices[i as usize].position))
            .sum::<glm::Vec3>()
            / 3.;
        // Shared spatial distortion bends boundaries without separating adjacent
        // triangles or introducing an obvious latitude/longitude pattern.
        let p = centroid
            + glm::vec3(
                libm::sinf(centroid.y * 4.7 + centroid.z * 2.9 + phase.x),
                libm::sinf(centroid.z * 4.1 + centroid.x * 3.3 + phase.y),
                libm::sinf(centroid.x * 4.3 + centroid.y * 3.7 + phase.z),
            ) * 0.055;
        let index = sites
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                ((p - a.0).norm_squared() / a.1).total_cmp(&((p - b.0).norm_squared() / b.1))
            })
            .unwrap()
            .0;
        let piece = &mut pieces[index];
        let base = piece.vertices.len() as u32;
        for &i in face {
            piece.vertices.push(source.vertices[i as usize]);
        }
        piece.indices.extend([base, base + 1, base + 2]);
    }
    // Weighted sites can leave a cell empty, especially on tiny meshes. Split
    // the largest occupied cell so the requested count is exact without losing
    // or duplicating any source triangles.
    for empty in 0..count {
        if !pieces[empty].indices.is_empty() { continue; }
        let donor = (0..count).max_by_key(|&i| pieces[i].indices.len()).unwrap();
        let keep = (pieces[donor].indices.len() / 3 / 2) * 3;
        let vertices = pieces[donor].vertices.split_off(keep);
        pieces[donor].indices.truncate(keep);
        let indices = (0..vertices.len() as u32).collect();
        pieces[empty] = Mesh::new(vertices, indices);
    }
    pieces
        .into_iter()
        .filter(|m| !m.indices.is_empty())
        .map(|mesh| {
            let pivot = mesh
                .vertices
                .iter()
                .map(|v| glm::Vec3::from(v.position))
                .sum::<glm::Vec3>()
                / mesh.vertices.len() as f32;
            let direction =
                glm::normalize(&(pivot + random.vector() * 0.35 + glm::vec3(0., 0.15, 0.)));
            let axis = glm::normalize(&(random.vector() + glm::vec3(0.01, 0.02, 0.03)));
            let angle=random.signed()*0.65;
            Piece {
                mesh,
                motion: Motion {
                    pivot,
                    direction,
                    axis,
                    angle,
                    distance: 0.55 + random.unit() * 0.65,
                    delay: random.unit() * 0.3,
                },
            }
        })
        .collect()
}

impl Motion {
    pub fn transform(&self, open: f32) -> glm::Mat4 {
        let progress = ((open - self.delay) / (1. - self.delay)).clamp(0., 1.);
        let progress = progress * progress * (3. - 2. * progress);
        let offset = self.direction * (self.distance * progress);
        glm::translation(&(glm::vec3(0., 2.5, 0.) + self.pivot + offset))
            * glm::rotation(self.angle * progress, &self.axis)
            * glm::translation(&-self.pivot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nightshade_render::data::geometry::Vertex;
    #[test]
    fn animation_growth_can_continue_past_the_print_presets_maximum() {
        let source=sample();let requested=MAX_PIECES+2;
        let pieces=partition_for_animation(&source,17,requested);
        assert_eq!(pieces.len(),requested);
        assert_eq!(pieces.iter().map(|p|p.mesh.indices.len()).sum::<usize>(),source.indices.len());
    }
    fn sample() -> Mesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for y in 0..20 {
            for x in 0..20 {
                let base = vertices.len() as u32;
                for p in [
                    [x as f32 / 10. - 1., y as f32 / 10. - 1., 0.],
                    [(x + 1) as f32 / 10. - 1., y as f32 / 10. - 1., 0.],
                    [x as f32 / 10. - 1., (y + 1) as f32 / 10. - 1., 0.],
                ] {
                    vertices.push(Vertex::new(glm::Vec3::from(p), glm::vec3(0., 0., 1.)));
                }
                indices.extend([base, base + 1, base + 2]);
            }
        }
        Mesh::new(vertices, indices)
    }
    #[test]
    fn requested_counts_are_exact_and_preserve_source_triangles() {
        let source = sample();
        for count in [1, 4, 7, 32, MAX_PIECES] {
            for seed in [0, 17, 18] {
                let pieces = partition_with_count(&source, seed, count);
                assert_eq!(pieces.len(), count);
                let mut faces = pieces.iter().flat_map(|p| p.mesh.vertices.chunks_exact(3))
                    .map(|face| face.iter().flat_map(|v| v.position.map(f32::to_bits)).collect::<Vec<_>>()).collect::<Vec<_>>();
                let mut original = source.indices.chunks_exact(3).map(|face| face.iter().flat_map(|&i| source.vertices[i as usize].position.map(f32::to_bits)).collect::<Vec<_>>()).collect::<Vec<_>>();
                faces.sort(); original.sort(); assert_eq!(faces, original);
            }
        }
        assert_eq!(partition(&source, 17).len(), DEFAULT_PIECES);
    }
    #[test]
    fn seeded_fractures_vary_and_preserve_every_source_triangle() {
        let source = sample();
        let a = partition(&source, 17);
        let b = partition(&source, 18);
        let repeat = partition(&source, 17);
        assert_eq!(
            a.iter().map(|p| p.mesh.indices.len()).sum::<usize>(),
            source.indices.len()
        );
        let sizes = |pieces: &[Piece]| {
            pieces
                .iter()
                .map(|p| p.mesh.indices.len())
                .collect::<Vec<_>>()
        };
        assert_eq!(sizes(&a), sizes(&repeat));
        assert_ne!(sizes(&a), sizes(&b));
        assert!(
            a.iter().map(|p| p.mesh.indices.len()).max().unwrap()
                > a.iter().map(|p| p.mesh.indices.len()).min().unwrap() * 2
        );
        for piece in &a {
            let rest = piece.motion.transform(0.);
            for vertex in &piece.mesh.vertices {
                let p = glm::Vec3::from(vertex.position);
                let actual = rest * glm::vec4(p.x, p.y, p.z, 1.);
                assert!((actual.xyz() - (p + glm::vec3(0., 2.5, 0.))).norm() < 1e-5);
            }
        }
    }
}
