//! Closed isosurfaces of native registered atlas labels; no runtime registration.
use super::*;

impl Atlas {
    /// CHARM labels share the native DICOM grid and the atlas LPS transform.
    pub fn charm_mesh(index: usize) -> Result<Mesh> {
        let atlas = Self::charm_for(index)?;
        ensure!(index < charm_labels().len(), "Unknown CHARM label");
        let id = (index + 1) as u8;
        atlas.mesh_matching_components(|i| atlas.labels[i] == id, atlas.color(id, 0), true)
    }

    pub fn region_mesh(&self, id: u8) -> Result<Mesh> {
        ensure!(
            id != 0 && self.region(id).is_some(),
            "Unknown atlas region {id}"
        );
        self.mesh_matching(
            |i| self.labels[i] == id,
            self.region(id).unwrap().color.map(|c| c as f32 / 255.),
        )
    }
    /// A shared, registered grey whole-brain reference, generated from the support mask.
    pub fn tour_mesh(&self, id: u8) -> Result<Mesh> {
        static CONTEXT: OnceLock<Result<Mesh, String>> = OnceLock::new();
        let context = CONTEXT
            .get_or_init(|| {
                self.mesh_matching(
                    |i| self.brain_support[i / 8] & (1 << (i % 8)) != 0,
                    [0.58; 3],
                )
                .map_err(|e| format!("{e:#}"))
            })
            .as_ref()
            .map_err(|e| anyhow::anyhow!(e.clone()))?;
        let structures = self.tour_structures()?;
        let mut layers = vec![(self.export_tour_mesh(id)?, 0.), (context.clone(), 3.)];
        if !is_combined_tour(id) {
            layers.extend(structures.iter().filter(|(other, _)| *other != id).map(
                |(other, mesh)| {
                    let mut mesh = mesh.clone();
                    for v in &mut mesh.vertices {
                        v.color = [0.80; 3];
                    }
                    let layer = if BROAD_TISSUE_LABELS.contains(other) {
                        5.
                    } else {
                        4.
                    };
                    (mesh, layer)
                },
            ));
        }
        Ok(Mesh::integrated(layers))
    }
    fn tour_structures(&self) -> Result<&'static Vec<(u8, Mesh)>> {
        static STRUCTURES: OnceLock<Result<Vec<(u8, Mesh)>, String>> = OnceLock::new();
        STRUCTURES
            .get_or_init(|| {
                TOUR_REGIONS
                    .iter()
                    .map(|&id| self.region_mesh(id).map(|m| (id, m)))
                    .collect::<Result<Vec<_>>>()
                    .map_err(|e| format!("{e:#}"))
            })
            .as_ref()
            .map_err(|e| anyhow::anyhow!(e.clone()))
    }
    /// A combined STL preserves each closed region shell and its native coordinates.
    pub fn export_tour_mesh(&self, id: u8) -> Result<Mesh> {
        if is_combined_tour(id) {
            Ok(Mesh::integrated(
                self.tour_structures()?
                    .iter()
                    .filter(|(label, _)| tour_selection_contains(id, *label))
                    .map(|(_, mesh)| (mesh.clone(), 0.))
                    .collect(),
            ))
        } else {
            self.region_mesh(id)
        }
    }
    fn mesh_matching(&self, contains: impl Fn(usize) -> bool, color: [f32; 3]) -> Result<Mesh> {
        self.mesh_matching_components(contains, color, false)
    }

    fn mesh_matching_components(&self, contains: impl Fn(usize) -> bool, color: [f32; 3], keep_all: bool) -> Result<Mesh> {
        let [nx, ny, nz] = self.meta.dims;
        let mut lo = [usize::MAX; 3];
        let mut hi = [0; 3];
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    if contains(x + nx * (y + ny * z)) {
                        for (axis, p) in [x, y, z].into_iter().enumerate() {
                            lo[axis] = lo[axis].min(p);
                            hi[axis] = hi[axis].max(p);
                        }
                    }
                }
            }
        }
        self.mesh_in_bounds(contains,color,lo,hi,keep_all)
    }
    /// Extract several registered labels with a single pass for their bounds.
    pub fn region_meshes(&self,ids:&[u8])->Result<Vec<(u8,Mesh)>> {
        let mut selected=[false;256];
        for &id in ids {ensure!(id!=0 && self.region(id).is_some(),"Unknown atlas region {id}");selected[id as usize]=true;}
        let mut low=[[usize::MAX;3];256];let mut high=[[0;3];256];
        let [nx,ny,nz]=self.meta.dims;
        for z in 0..nz {for y in 0..ny {for x in 0..nx {
            let id=self.labels[x+nx*(y+ny*z)] as usize;
            if selected[id] {for (axis,p) in [x,y,z].into_iter().enumerate() {low[id][axis]=low[id][axis].min(p);high[id][axis]=high[id][axis].max(p);}}
        }}}
        ids.iter().map(|&id|self.mesh_in_bounds(|i|self.labels[i]==id,self.region(id).unwrap().color.map(|c|c as f32/255.),low[id as usize],high[id as usize],false).map(|mesh|(id,mesh))).collect()
    }
    fn mesh_in_bounds(&self,contains:impl Fn(usize)->bool,color:[f32;3],lo:[usize;3],hi:[usize;3],keep_all:bool)->Result<Mesh> {
        let [nx,ny,_]=self.meta.dims;
        ensure!(
            lo[0] != usize::MAX,
            "This atlas region has no assigned voxels"
        );
        // A zero-valued border closes the isosurface, including at scan boundaries.
        let dims = std::array::from_fn::<_, 3, _>(|i| hi[i] - lo[i] + 3);
        let mut values = vec![0.; dims.iter().product()];
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    if contains(x + nx * (y + ny * z)) {
                        let p = [x - lo[0] + 1, y - lo[1] + 1, z - lo[2] + 1];
                        values[p[0] + dims[0] * (p[1] + dims[1] * p[2])] = 1.;
                    }
                }
            }
        }
        let [sx, sy, sz] = self.meta.spacing;
        let mc = mcubes::MarchingCubes::new(
            (dims[0], dims[1], dims[2]),
            (sx, sy, sz),
            (1., 1., 1.),
            lin_alg::f32::Vec3::new_zero(),
            values,
            0.5,
        )?;
        let surface = mc.generate(mcubes::MeshSide::OutsideOnly);
        let offset = Vec3::new(
            (lo[0] as f32 - 1.) * sx,
            (lo[1] as f32 - 1.) * sy,
            (lo[2] as f32 - 1.) * sz,
        );
        let origin = Vec3::from_array(self.meta.origin);
        let points = surface
            .vertices
            .into_iter()
            .map(|v| {
                let p = Vec3::new(v.posit.x, v.posit.y, v.posit.z) + offset;
                (origin
                    + Vec3::from_array(
                        self.meta
                            .direction
                            .map(|row| row[0] * p.x + row[1] * p.y + row[2] * p.z),
                    ))
                .to_array()
            })
            .collect();
        // CHARM masks can contain paired or disconnected structures such as both eyes.
        let mut mesh = Mesh::from_geometry_components(
            points,
            surface.indices.into_iter().map(|i| i as u32).collect(),
            keep_all,
        )?;
        for v in &mut mesh.vertices {
            v.color = color;
        }
        Ok(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batched_region_meshes_preserve_native_registration_and_geometry() {
        let atlas=Atlas::embedded().unwrap();
        for (id,batched) in atlas.region_meshes(&[105,115,100]).unwrap() {
            let original=atlas.region_mesh(id).unwrap();
            assert_eq!(batched.center_mm,original.center_mm);
            assert_eq!(batched.indices,original.indices);
            assert_eq!(batched.vertices.len(),original.vertices.len());
            for (a,b) in batched.vertices.iter().zip(&original.vertices) {assert_eq!(a.position,b.position);assert_eq!(a.color,b.color);}
        }
    }
    #[test]
    fn all_export_keeps_every_registered_shell_and_excludes_context() {
        let a = Atlas::embedded().unwrap();
        let all = a.export_tour_mesh(ALL_TOUR_STRUCTURES).unwrap();
        let mut offset = 0;
        for id in TOUR_REGIONS {
            let region = a.region_mesh(id).unwrap();
            let source = region.stl_bytes_registered();
            let first = all.vertices[all.indices[offset] as usize].position;
            let expected = [
                first[0] * 100. + all.center_mm[0],
                -first[2] * 100. + all.center_mm[1],
                first[1] * 100. + all.center_mm[2],
            ];
            for axis in 0..3 {
                let v =
                    f32::from_le_bytes(source[96 + axis * 4..100 + axis * 4].try_into().unwrap());
                assert!(
                    (expected[axis] - v).abs() < 1e-4,
                    "Region {id} registration"
                );
            }
            offset += region.indices.len();
        }
        assert_eq!(
            offset,
            all.indices.len(),
            "All region triangles must be kept"
        );
        assert!(all.vertices.iter().all(|v| v.layer == 0.));
        let bytes = all.stl_bytes_registered();
        assert_eq!(
            u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize,
            offset / 3
        );
        assert_eq!(bytes.len(), 84 + offset / 3 * 50);
        let display = a.tour_mesh(ALL_TOUR_STRUCTURES).unwrap();
        let exported = display.extract_model(crate::Model::Tissue).unwrap();
        assert_eq!(exported.indices.len(), all.indices.len());
        assert_eq!(
            crate::Model::AtlasRegion(ALL_TOUR_STRUCTURES).export_model(),
            crate::Model::AtlasRegion(ALL_TOUR_STRUCTURES)
        );
    }
    #[test]
    fn no_broad_export_removes_only_six_tissue_labels() {
        let a = Atlas::embedded().unwrap();
        let all = a.export_tour_mesh(ALL_TOUR_STRUCTURES).unwrap();
        let filtered = a.export_tour_mesh(ALL_NO_BROAD_TISSUE).unwrap();
        let omitted: [u8; 6] = [97, 98, 108, 109, 146, 147];
        assert_eq!(tour_selection_count(ALL_TOUR_STRUCTURES), 147);
        assert_eq!(tour_selection_count(ALL_NO_BROAD_TISSUE), 141);
        assert!(
            tour_selection_contains(ALL_NO_BROAD_TISSUE, 126),
            "Tiny cerebellar region stays included"
        );
        let removed = omitted
            .iter()
            .map(|&id| a.region_mesh(id).unwrap().indices.len())
            .sum::<usize>();
        assert_eq!(all.indices.len(), filtered.indices.len() + removed);
        let mut offset = 0;
        for id in TOUR_REGIONS.into_iter().filter(|id| !omitted.contains(id)) {
            let region = a.region_mesh(id).unwrap();
            let p = filtered.vertices[filtered.indices[offset] as usize].position;
            let native = [
                p[0] * 100. + filtered.center_mm[0],
                -p[2] * 100. + filtered.center_mm[1],
                p[1] * 100. + filtered.center_mm[2],
            ];
            let source = region.stl_bytes_registered();
            for axis in 0..3 {
                assert!(
                    (native[axis]
                        - f32::from_le_bytes(
                            source[96 + axis * 4..100 + axis * 4].try_into().unwrap()
                        ))
                    .abs()
                        < 1e-4
                );
            }
            offset += region.indices.len();
        }
        assert_eq!(offset, filtered.indices.len());
        let display = a.tour_mesh(ALL_NO_BROAD_TISSUE).unwrap();
        assert_eq!(
            display
                .extract_model(crate::Model::Tissue)
                .unwrap()
                .indices
                .len(),
            filtered.indices.len()
        );
        assert!(
            !display.vertices.iter().any(|v| v.layer >= 4.),
            "Broad tissues cannot leak back through Show all"
        );
    }
    #[test]
    fn context_keeps_native_registration_and_is_excluded_from_region_export() {
        let a = Atlas::embedded().unwrap();
        let region = a.region_mesh(105).unwrap();
        let tour = a.tour_mesh(105).unwrap();
        assert!(
            tour.vertices
                .iter()
                .any(|v| v.layer == 3. && v.color == [0.58; 3])
        );
        assert!(
            tour.dimensions_mm
                .iter()
                .zip(region.dimensions_mm)
                .all(|(a, b)| *a > b)
        );
        let exported = tour.extract_model(crate::Model::Tissue).unwrap();
        assert_eq!(region.indices.len(), exported.indices.len());
        for axis in 0..3 {
            assert!((region.center_mm[axis] - exported.center_mm[axis]).abs() < 1e-4);
        }
        let original = region.stl_bytes_registered();
        let recovered = exported.stl_bytes_registered();
        for face in 0..region.indices.len() / 3 {
            for component in 3..12 {
                let k = 84 + face * 50 + component * 4;
                let a = f32::from_le_bytes(original[k..k + 4].try_into().unwrap());
                let b = f32::from_le_bytes(recovered[k..k + 4].try_into().unwrap());
                assert!((a - b).abs() < 1e-4);
            }
        }
    }
    #[cfg(not(target_family = "wasm"))]
    #[test]
    #[ignore = "requires GPU adapter"]
    fn translucent_context_renders_without_hiding_highlighted_region() {
        pollster::block_on(async {
            let tour = Atlas::embedded().unwrap().tour_mesh(105).unwrap();
            let mut r = crate::Renderer::new(&tour).await.unwrap();
            for yaw in [0., 1.5, 3.] {
                let camera = r.fit_camera(
                    Camera {
                        yaw,
                        zoom: 0.25,
                        ..Default::default()
                    },
                    1.,
                );
                let rgba = r.render(camera, 256, 256).await.unwrap();
                let all = r
                    .render(
                        Camera {
                            show_tour_structures: true,
                            ..camera
                        },
                        256,
                        256,
                    )
                    .await
                    .unwrap();
                assert_ne!(all, rgba, "Show all must reveal the other grey structures");
                assert!(
                    all.chunks_exact(4)
                        .filter(|p| p[0] as i32 - p[1] as i32 > 15)
                        .count()
                        > 10,
                    "Selection remains distinguishable with all structures shown"
                );
                let colored = rgba
                    .chunks_exact(4)
                    .filter(|p| p[0] as i32 - p[1] as i32 > 20 && p[2] as i32 - p[1] as i32 > 10)
                    .count();
                assert!(
                    colored > 10,
                    "Hippocampus must remain visible through the grey context"
                );
                let grey = rgba
                    .chunks_exact(4)
                    .filter(|p| p[0] > 45 && p[0].abs_diff(p[1]) < 8 && p[1].abs_diff(p[2]) < 8)
                    .count();
                assert!(grey > 500, "Whole-brain reference must be visible");
            }
        });
    }
    #[test]
    fn native_region_surface_is_closed_colored_and_exports_registered_mm() {
        let atlas = Atlas::embedded().unwrap();
        let ids = TOUR_REGIONS
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), atlas.meta.regions.len() - 1);
        assert!(
            (1..atlas.meta.regions.len()).all(|id| ids.contains(&(id as u8))),
            "Every nonzero atlas label must be offered"
        );
        for id in TOUR_REGIONS {
            let mesh = atlas
                .region_mesh(id)
                .unwrap_or_else(|e| panic!("Region {id}: {e:#}"));
            if id == 126 {
                assert_eq!(
                    mesh.indices.len(),
                    24,
                    "A single voxel must produce its closed eight-triangle surface"
                );
            } else {
                assert!(
                    mesh.indices.len() > 300,
                    "Region {id} must have a substantial surface"
                );
            }
            assert!(
                mesh.dimensions_mm
                    .iter()
                    .all(|v| v.is_finite() && *v >= 1. && *v < 220.)
            );
            assert_eq!(
                mesh.vertices[0].color,
                atlas.region(id).unwrap().color.map(|c| c as f32 / 255.)
            );
            let mut edges = std::collections::HashMap::new();
            for face in mesh.indices.chunks_exact(3) {
                for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
                    *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            assert!(
                edges.values().all(|&n| n == 2),
                "Region {id}: every surface edge must have two faces"
            );
            let bytes = mesh.stl_bytes_registered();
            let p = mesh.vertices[mesh.indices[0] as usize].position;
            let expected = [
                p[0] * 100. + mesh.center_mm[0],
                -p[2] * 100. + mesh.center_mm[1],
                p[1] * 100. + mesh.center_mm[2],
            ];
            for axis in 0..3 {
                assert!(
                    (f32::from_le_bytes(bytes[96 + axis * 4..100 + axis * 4].try_into().unwrap())
                        - expected[axis])
                        .abs()
                        < 1e-4
                );
            }
            let model = crate::Model::AtlasRegion(id);
            assert_eq!(
                serde_json::from_str::<crate::Model>(&serde_json::to_string(&model).unwrap())
                    .unwrap(),
                model
            );
            assert!(model.export_filename(28.).contains("native-patient-mm"));
        }
        assert_eq!(
            crate::Model::from_query("?tour"),
            crate::Model::AtlasRegion(ALL_NO_BROAD_TISSUE)
        );
        assert!(atlas.region_mesh(0).is_err());
    }
}
