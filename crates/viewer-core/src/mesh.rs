use anyhow::{Context, Result, bail, ensure};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::{collections::HashMap, io::Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Model {
    All,
    Skin,
    Skull,
    Tissue,
    BrainMask,
    AtlasRegion(u8),
}
impl Model {
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "Skin + skull + brain (cutaway)",
            Self::Skin => "MRI-derived skin surface",
            Self::Skull => "MRI skull segmentation",
            Self::Tissue => "Detailed intensity-derived surface",
            Self::BrainMask => "Coarse extraction mask",
            Self::AtlasRegion(_) => "Registered atlas structure",
        }
    }
    /// Query flags select a standalone layer; no flag selects the integrated view.
    pub fn from_query(query: &str) -> Self {
        let flags: Vec<_> = query
            .trim_start_matches('?')
            .split('&')
            .map(|part| part.split('=').next().unwrap_or(""))
            .collect();
        if flags.contains(&"tour") {return Self::AtlasRegion(crate::atlas::ALL_NO_BROAD_TISSUE);}
        if flags.contains(&"mask") && !flags.iter().any(|f| matches!(*f,"skin" | "skull" | "brain")) { return Self::BrainMask; }
        match (
            flags.contains(&"skin"),
            flags.contains(&"skull"),
            flags.contains(&"brain"),
        ) {
            (true, false, false) => Self::Skin,
            (false, true, false) => Self::Skull,
            (false, false, true) => Self::Tissue,
            _ => Self::All,
        }
    }
    pub fn export_model(self) -> Self {
        match self {
            Self::All | Self::Skin | Self::Skull | Self::AtlasRegion(_) => self,
            _ => Self::Tissue,
        }
    }
    pub fn export_filename(self, threshold: f32) -> String {
        match self.export_model() {
            Self::All => "scene-life-size-mm.stl".into(),
            Self::Skin => "skin-mri-derived-life-size-mm.stl".into(),
            Self::Skull => "skull-mri-life-size-mm.stl".into(),
            Self::AtlasRegion(id) if id==crate::atlas::ALL_NO_BROAD_TISSUE => format!("atlas-all-no-broad-tissue-{}-structures-native-patient-mm.stl",crate::atlas::tour_selection_count(id)),
            Self::AtlasRegion(id) if id==crate::atlas::ALL_TOUR_STRUCTURES => format!("atlas-all-{}-structures-native-patient-mm.stl",crate::atlas::TOUR_REGIONS.len()),
            Self::AtlasRegion(id) => {
                let name=crate::atlas::Atlas::embedded().ok().and_then(|a|a.region(id)).map_or("region",|r|r.name.as_str());
                let slug=name.to_ascii_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-");
                format!("atlas-{id:03}-{slug}-native-patient-mm.stl")
            }
            _ => format!("brain-intensity-derived-threshold-{threshold:02.0}-life-size-mm.stl"),
        }
    }
    pub fn load(self) -> Result<Mesh> {
        self.reconstruct(28.)
    }
    pub fn reconstruct(self, threshold_percent: f32) -> Result<Mesh> {
        crate::reconstruction::reconstruct(self, threshold_percent)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub layer: f32,
}

#[derive(Clone)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub dimensions_mm: [f32; 3],
    pub center_mm: [f32; 3],
}

impl Mesh {
    /// Construct from physical patient coordinates; discard disconnected islands.
    pub fn from_geometry(points: Vec<[f32; 3]>, faces: Vec<u32>) -> Result<Self> {
        Self::from_geometry_components(points, faces, false)
    }
    pub(crate) fn from_geometry_components(
        points: Vec<[f32; 3]>,
        faces: Vec<u32>,
        keep_all: bool,
    ) -> Result<Self> {
        Self::from_geometry_chunks(std::iter::once((points, faces)), keep_all)
    }

    /// Weld a stream of small MC slabs without retaining triangle-soup vertices.
    pub(crate) fn from_geometry_chunks(
        chunks: impl Iterator<Item = (Vec<[f32; 3]>, Vec<u32>)>,
        keep_all: bool,
    ) -> Result<Self> {
        let mut vertices = Vec::<Vertex>::new();
        let mut lookup = HashMap::new();
        let mut indices = Vec::new();
        for (points, faces) in chunks {
            let mut remap = Vec::with_capacity(points.len());
            for p in points {
                let key = p.map(|v| (v * 10000.).round() as i32);
                let existing = lookup.get(&key).copied().or_else(|| {
                    // Coincident MC vertices can straddle a quantization-cell boundary.
                    // Check adjacent cells as well so those pairs do not leave hairline cracks.
                    for dx in -1..=1 {
                        for dy in -1..=1 {
                            for dz in -1..=1 {
                                if let Some(&i) =
                                    lookup.get(&[key[0] + dx, key[1] + dy, key[2] + dz])
                                {
                                    let delta = Vec3::from_array(vertices[i as usize].position)
                                        - Vec3::from_array(p);
                                    if delta.length_squared() <= 1e-8 {
                                        return Some(i);
                                    }
                                }
                            }
                        }
                    }
                    None
                });
                let i = existing.unwrap_or_else(|| {
                    let i = vertices.len() as u32;
                    vertices.push(Vertex {
                        position: p,
                        normal: [0.; 3],
                        color: [0.83, 0.84, 0.87],
                        layer: 0.,
                    });
                    i
                });
                lookup.insert(key, i);
                remap.push(i);
            }
            for f in faces.as_chunks::<3>().0.iter() {
                let t = [
                    remap[f[0] as usize],
                    remap[f[1] as usize],
                    remap[f[2] as usize],
                ];
                let [a, b, c] = t.map(|i| Vec3::from_array(vertices[i as usize].position));
                if (b - a).cross(c - a).length_squared() > 1e-14 {
                    indices.extend_from_slice(&t);
                }
            }
        }
        drop(lookup);
        ensure!(!indices.is_empty(), "No tissue surface at this threshold");
        let mut parent: Vec<usize> = (0..vertices.len()).collect();
        let mut counts = vec![1usize; vertices.len()];
        fn find(parent: &mut [usize], mut a: usize) -> usize {
            while parent[a] != a {
                parent[a] = parent[parent[a]];
                a = parent[a];
            }
            a
        }
        for face in indices.as_chunks::<3>().0.iter() {
            for b in [face[1], face[2]] {
                let mut a = find(&mut parent, face[0] as usize);
                let mut b = find(&mut parent, b as usize);
                if a != b {
                    if counts[a] < counts[b] {
                        std::mem::swap(&mut a, &mut b);
                    }
                    parent[b] = a;
                    counts[a] += counts[b];
                }
            }
        }
        let root = (0..vertices.len()).max_by_key(|&i| counts[i]).unwrap();
        let mut kept = Vec::with_capacity(vertices.len());
        let mut mapping = vec![u32::MAX; vertices.len()];
        let mut output = Vec::with_capacity(indices.len());
        for face in indices.as_chunks::<3>().0.iter() {
            if !keep_all && find(&mut parent, face[0] as usize) != root {
                continue;
            }
            for &i in face {
                let k = &mut mapping[i as usize];
                if *k == u32::MAX {
                    *k = kept.len() as u32;
                    kept.push(vertices[i as usize]);
                }
                output.push(*k);
            }
        }
        drop(vertices);
        drop(indices);
        drop(parent);
        drop(counts);
        drop(mapping);
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for face in output.as_chunks::<3>().0.iter() {
            let [a, b, c] =
                [face[0], face[1], face[2]].map(|i| Vec3::from_array(kept[i as usize].position));
            let n = (b - a).cross(c - a);
            for &i in face {
                let v = &mut kept[i as usize];
                v.normal = (Vec3::from_array(v.normal) + n).to_array();
            }
        }
        for v in &kept {
            let p = Vec3::from_array(v.position);
            low = low.min(p);
            high = high.max(p);
        }
        let center = (low + high) * 0.5;
        for v in &mut kept {
            let p = (Vec3::from_array(v.position) - center) / 100.;
            let n = Vec3::from_array(v.normal).normalize_or_zero();
            v.position = [p.x, p.z, -p.y];
            v.normal = [n.x, n.z, -n.y];
        }
        Ok(Self {
            vertices: kept,
            indices: output,
            dimensions_mm: (high - low).to_array(),
            center_mm: center.to_array(),
        })
    }

    pub(crate) fn integrated(layers: Vec<(Mesh, f32)>) -> Self {
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for (mesh, _) in &layers {
            let center = Vec3::from_array(mesh.center_mm);
            let half = Vec3::from_array(mesh.dimensions_mm) * 0.5;
            low = low.min(center - half);
            high = high.max(center + half);
        }
        let center = (low + high) * 0.5;
        let mut vertices = Vec::with_capacity(layers.iter().map(|(m, _)| m.vertices.len()).sum());
        let mut indices = Vec::with_capacity(layers.iter().map(|(m, _)| m.indices.len()).sum());
        for (mut mesh, layer) in layers {
            let delta = (Vec3::from_array(mesh.center_mm) - center) / 100.;
            let offset = vertices.len() as u32;
            for vertex in &mut mesh.vertices {
                vertex.position[0] += delta.x;
                vertex.position[1] += delta.z;
                vertex.position[2] -= delta.y;
                vertex.layer = layer;
            }
            indices.extend(mesh.indices.iter().map(|i| i + offset));
            vertices.append(&mut mesh.vertices);
        }
        Self {
            vertices,
            indices,
            dimensions_mm: (high - low).to_array(),
            center_mm: center.to_array(),
        }
    }

    /// Reuse one registered scene layer as a centered standalone model.
    pub fn extract_model(&self, model: Model) -> Option<Self> {
        let layer=match model {Model::Tissue=>0.,Model::Skin=>1.,Model::Skull=>2.,_=>return None};
        let mut remap=vec![u32::MAX;self.vertices.len()];
        let mut vertices=Vec::new();let mut indices=Vec::new();
        let mut low=Vec3::splat(f32::INFINITY);let mut high=Vec3::splat(f32::NEG_INFINITY);
        for face in self.indices.chunks_exact(3).filter(|face|self.vertices[face[0] as usize].layer==layer) {
            for &index in face {
                let mapped=&mut remap[index as usize];
                if *mapped==u32::MAX {
                    *mapped=vertices.len() as u32;
                    let mut vertex=self.vertices[index as usize];
                    let p=Vec3::from_array(vertex.position);low=low.min(p);high=high.max(p);
                    vertex.layer=0.;vertices.push(vertex);
                }
                indices.push(*mapped);
            }
        }
        if vertices.is_empty() {return None;}
        let center=(low+high)*0.5;let extent=(high-low)*100.;
        for vertex in &mut vertices {vertex.position=(Vec3::from_array(vertex.position)-center).to_array();}
        vertices.shrink_to_fit();indices.shrink_to_fit();
        Some(Self {vertices,indices,dimensions_mm:[extent.x,extent.z,extent.y],center_mm:[self.center_mm[0]+center.x*100.,self.center_mm[1]-center.z*100.,self.center_mm[2]+center.y*100.]})
    }

    /// Serialize the currently calculated mesh as life-size binary STL in mm.
    pub fn stl_bytes(&self) -> Vec<u8> {
        self.stl_bytes_at([0.,0.,self.dimensions_mm[2]/2.])
    }
    /// Patient coordinates in millimeters: independently exported regions align.
    pub fn stl_bytes_registered(&self)->Vec<u8> {self.stl_bytes_at(self.center_mm)}
    fn stl_bytes_at(&self, origin:[f32;3]) -> Vec<u8> {
        let mut out = Vec::with_capacity(84 + self.indices.len() / 3 * 50);
        out.resize(84, 0u8);
        let label = b"Locally reconstructed MRI surface; units: millimeters";
        out[..label.len()].copy_from_slice(label);
        out[80..84].copy_from_slice(&((self.indices.len() / 3) as u32).to_le_bytes());
        for face in self.indices.as_chunks::<3>().0.iter() {
            let p: [Vec3; 3] = [face[0], face[1], face[2]].map(|i| {
                let v = self.vertices[i as usize].position;
                Vec3::new(
                    v[0] * 100. + origin[0],
                    -v[2] * 100. + origin[1],
                    v[1] * 100. + origin[2],
                )
            });
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for v in [n, p[0], p[1], p[2]] {
                for c in v.to_array() {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        out
    }
    pub fn from_gzip(bytes: &[u8]) -> Result<Self> {
        let mut data = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .take(512 * 1024 * 1024 + 1)
            .read_to_end(&mut data)
            .context("Cannot decompress model")?;
        Self::from_stl(&data)
    }

    /// Strict binary STL parser. Vertex positions and face winding are preserved.
    pub fn from_stl(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 84, "STL header is truncated");
        let count = u32::from_le_bytes(bytes[80..84].try_into()?) as usize;
        ensure!(
            (1..=5_000_000).contains(&count),
            "Unsupported STL triangle count"
        );
        ensure!(
            84usize.checked_add(count.checked_mul(50).context("STL size overflow")?)
                == Some(bytes.len()),
            "STL length does not match triangle count"
        );
        let mut vertices = Vec::<Vertex>::new();
        let mut indices = Vec::with_capacity(count * 3);
        let mut lookup = HashMap::<[u32; 3], u32>::new();
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = Vec3::splat(f32::NEG_INFINITY);
        for triangle in bytes[84..].as_chunks::<50>().0.iter() {
            let mut face = [0; 3];
            for (corner, index) in face.iter_mut().enumerate() {
                let offset = 12 + corner * 12;
                let mut p = [0.; 3];
                for (axis, value) in p.iter_mut().enumerate() {
                    *value = f32::from_le_bytes(
                        triangle[offset + axis * 4..offset + axis * 4 + 4].try_into()?,
                    );
                    ensure!(
                        value.is_finite() && value.abs() <= 1e7,
                        "Invalid STL vertex"
                    );
                    if *value == 0. {
                        *value = 0.;
                    }
                }
                low = low.min(Vec3::from_array(p));
                high = high.max(Vec3::from_array(p));
                let key = p.map(f32::to_bits);
                *index = *lookup.entry(key).or_insert_with(|| {
                    let index = vertices.len() as u32;
                    vertices.push(Vertex {
                        position: p,
                        normal: [0.; 3],
                        color: [0.83, 0.84, 0.87],
                        layer: 0.,
                    });
                    index
                });
            }
            let [a, b, c] = face.map(|i| Vec3::from_array(vertices[i as usize].position));
            let normal = (b - a).cross(c - a);
            if normal.length_squared() <= 1e-16 {
                bail!("STL contains a degenerate triangle");
            }
            for i in face {
                let v = &mut vertices[i as usize];
                v.normal = (Vec3::from_array(v.normal) + normal).to_array();
            }
            indices.extend_from_slice(&face);
        }
        let center = (low + high) * 0.5;
        for vertex in &mut vertices {
            let p = (Vec3::from_array(vertex.position) - center) / 100.;
            let n = Vec3::from_array(vertex.normal).normalize_or_zero();
            // DICOM XYZ -> viewer X/up/back, a rotation that preserves handedness.
            vertex.position = [p.x, p.z, -p.y];
            vertex.normal = [n.x, n.z, -n.y];
        }
        Ok(Self {
            vertices,
            indices,
            dimensions_mm: (high - low).to_array(),
            center_mm: center.to_array(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_or_inconsistent_stl() {
        assert!(Mesh::from_stl(&[]).is_err());
        let mut b = vec![0; 84];
        b[80..84].copy_from_slice(&1u32.to_le_bytes());
        assert!(Mesh::from_stl(&b).is_err());
    }
}
