use crate::mesh::{Mesh, Vertex};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub light: f32,
    pub facets: bool,
    pub cutaway_percent: f32,
    pub pan: [f32; 2],
    pub auto_fit: bool,
    #[serde(default)]
    pub slice: Option<crate::cutaway::Cutaway>,
    #[serde(default)]
    pub models:[crate::model_pose::ModelPose;3],
    #[serde(default)]
    pub model_override:Option<usize>,
    #[serde(default)]
    pub atlas: bool,
    #[serde(default)]
    pub selected_region: u8,
    #[serde(default)]
    pub show_tour_structures:bool,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 1.05,
            pitch: 0.24,
            zoom: 1.05,
            light: std::f32::consts::FRAC_PI_4,
            facets: false,
            cutaway_percent: 25.,
            pan: [0.; 2],
            auto_fit: false,
            slice: None,
            models: [Default::default();3],
            model_override: None,
            atlas: false,
            selected_region: 0,
            show_tour_structures:false,
        }
    }
}

/// CPU-only framing data, usable while the GPU renderer is processing a frame.
#[derive(Clone, Copy)]
pub struct CameraFit {
    bounds: [Vec3; 2],
}
impl CameraFit {
    pub fn bounds(self) -> [Vec3; 2] { self.bounds }
    pub fn screen_ray(self, camera: Camera, aspect: f32, anchor: [f32;2]) -> (Vec3,Vec3) {
        let camera=if camera.auto_fit {self.fit(camera,aspect)} else {camera};
        let dir=Vec3::new(camera.yaw.sin()*camera.pitch.cos(),camera.pitch.sin(),camera.yaw.cos()*camera.pitch.cos());
        let right=Vec3::new(camera.yaw.cos(),0.,-camera.yaw.sin());
        let up=dir.cross(right);
        (right*(anchor[0]*camera.zoom-camera.pan[0])+up*(anchor[1]*camera.zoom-camera.pan[1])+dir*10.,-dir)
    }
    pub fn from_mesh(mesh: &Mesh) -> Self {
        Self {
            bounds: mesh.vertices.iter().fold(
                [Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)],
                |[lo, hi], v| {
                    let p = Vec3::from_array(v.position);
                    [lo.min(p), hi.max(p)]
                },
            ),
        }
    }
    pub fn fit(self, camera: Camera, aspect: f32) -> Camera {
        fit_to_bounds(camera, aspect, self.bounds)
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    right: [f32; 4],
    up: [f32; 4],
    direction: [f32; 4],
    light: [f32; 4],
    params: [f32; 4],
    cuts: [f32; 4],
    pan: [f32; 4],
    slice: [f32; 4],
    low: [f32; 4],
    high: [f32; 4],
    texture_rows: [[f32; 4]; 3],
    models:[[[f32;4];4];3],
    top_cuts:[f32;4],
    atlas: [f32;4],
    palette: [[f32;4];256],
}

/// Keep positions at full precision; pack display-only normals, colors and layer.
/// This halves the scene's GPU vertex storage without changing STL geometry.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [i8; 4],
    color: [u8; 4],
}
impl From<&Vertex> for GpuVertex {
    fn from(v: &Vertex) -> Self {
        Self {
            position: v.position,
            normal: [v.normal[0], v.normal[1], v.normal[2], 0.]
                .map(|n| (n.clamp(-1., 1.) * 127.).round() as i8),
            color: [
                (v.color[0].clamp(0., 1.) * 255.).round() as u8,
                (v.color[1].clamp(0., 1.) * 255.).round() as u8,
                (v.color[2].clamp(0., 1.) * 255.).round() as u8,
                v.layer.clamp(0., 255.).round() as u8,
            ],
        }
    }
}

/// One offscreen framebuffer shared by every sequential view and animation frame.
/// Keep WebGPU objects alive instead of waiting for browser GC on every frame.
struct RenderTargets {
    size: [u32; 2],
    stride: u32,
    color: wgpu::Texture,
    depth: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    readback: wgpu::Buffer,
}
impl RenderTargets {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = texture(
            "Reusable scene color",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            "Reusable scene depth",
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let stride = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Reusable scene readback"),
            size: (stride * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            size: [width, height],
            stride,
            color,
            depth,
            color_view,
            depth_view,
            readback,
        }
    }
}
impl Drop for RenderTargets {
    fn drop(&mut self) {
        // Explicitly release GPU storage on resize/renderer teardown, without waiting for JS GC.
        self.readback.destroy();
        self.color.destroy();
        self.depth.destroy();
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    has_context: bool,
    count_without_tour_structures:u32,
    transparent_pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    half_width: f32,
    model_centers:[Vec3;3],
    camera_fit: CameraFit,
    targets: Option<RenderTargets>,
    pub adapter_name: String,
    slices: Option<crate::cutaway_gpu::SliceGpu>,
}
impl Renderer {
    pub async fn new(mesh: &Mesh) -> Result<Self> {
        Self::new_with_slices(mesh, None).await
    }
    pub async fn new_with_slices(
        mesh: &Mesh,
        volume: Option<&crate::cutaway::SliceVolume>,
    ) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .context("No compatible GPU adapter")?;
        let adapter_name = adapter.get_info().name;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Brain mesh renderer"),
                ..Default::default()
            })
            .await
            .context("Cannot create GPU device")?;
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Camera"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Brain surface"),
            source: wgpu::ShaderSource::Wgsl(include_str!("brain.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("STL surface"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GpuVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Sint8x4,2=>Unorm8x4],
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let transparent_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("STL surface"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GpuVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Sint8x4,2=>Unorm8x4],
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_transparent"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let atlas=crate::atlas::Atlas::embedded()?;
        let packed: Vec<GpuVertex> = mesh.vertices.iter().map(|v| {
            let mut packed=GpuVertex::from(v);
            if v.layer<0.5 {packed.normal[3]=atlas.surface_label(v.position,v.normal,mesh.center_mm) as i8;}
            packed
        }).collect();
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Vertices"),
            contents: bytemuck::cast_slice(&packed),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Triangles"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let slices = volume
            .map(|v| crate::cutaway_gpu::SliceGpu::new(&device, &queue, &layout, v))
            .transpose()?;
        if let Some(error)=validation.pop().await { anyhow::bail!("Cannot initialize 3D renderer: {error}"); }
        Ok(Self {
            slices,
            targets: None,
            device,
            queue,
            pipeline,
            count_without_tour_structures:mesh.indices.iter().position(|&i|mesh.vertices[i as usize].layer>=4.).unwrap_or(mesh.indices.len()) as u32,
            has_context:mesh.vertices.iter().any(|v|v.layer==3.),
            transparent_pipeline,
            uniforms,
            bind,
            vertices,
            indices,
            count: mesh.indices.len() as u32,
            half_width: mesh.dimensions_mm[0] / 200.,
            model_centers:std::array::from_fn(|layer| {
                let mut low=Vec3::splat(f32::INFINITY);let mut high=Vec3::splat(f32::NEG_INFINITY);
                for vertex in mesh.vertices.iter().filter(|v|v.layer==layer as f32) {
                    let p=Vec3::from_array(vertex.position);low=low.min(p);high=high.max(p);
                }
                if low.is_finite() {(low+high)*0.5} else {Vec3::ZERO}
            }),
            camera_fit: CameraFit::from_mesh(mesh),
            adapter_name,
        })
    }

    pub fn fit_camera(&self, camera: Camera, aspect: f32) -> Camera {
        self.camera_fit.fit(camera, aspect)
    }
    pub fn camera_fit(&self) -> CameraFit {
        self.camera_fit
    }
    /// GPU rasterization with a portable RGBA transfer into GPUI's image element.
    /// Render on demand; no CPU triangle rasterizer or platform-specific 3D code.
    pub async fn render(&mut self, camera: Camera, width: u32, height: u32) -> Result<Vec<u8>> {
        let mut rgba = Vec::new();
        self.render_into(camera, width, height, &mut rgba).await?;
        Ok(rgba)
    }

    /// Reuse a caller-owned CPU transfer buffer too (for sequential WebP encoding).
    pub async fn render_into(
        &mut self,
        camera: Camera,
        width: u32,
        height: u32,
        rgba: &mut Vec<u8>,
    ) -> Result<()> {
        let width = width.clamp(64, 1600);
        let height = height.clamp(64, 1600);
        let camera = if camera.auto_fit {
            self.fit_camera(camera, width as f32 / height as f32)
        } else {
            camera
        };
        let dir = Vec3::new(
            camera.yaw.sin() * camera.pitch.cos(),
            camera.pitch.sin(),
            camera.yaw.cos() * camera.pitch.cos(),
        );
        let right = Vec3::new(camera.yaw.cos(), 0., -camera.yaw.sin());
        let up = dir.cross(right);
        let light = (dir * 0.8 + right * camera.light.cos() + up * camera.light.sin()).normalize();
        let cuts = crate::reconstruction::cutaway_planes(camera.cutaway_percent, self.half_width);
        let uniform = Uniforms {
            atlas: [if camera.atlas {1.} else {0.},camera.selected_region as f32,0.42,0.],
            palette: crate::atlas::Atlas::embedded()?.palette(),
            slice: if let Some(slice) = camera.slice.filter(|_| self.slices.is_some()) {
                let [x, z] = slice.planes(self.camera_fit.bounds);
                [x, z, 1., slice.surface.number()]
            } else {
                [0.; 4]
            },
            low: self.camera_fit.bounds[0].extend(camera.slice.and_then(|s|s.height).map_or(0.,|h|self.camera_fit.bounds[0].y+(self.camera_fit.bounds[1].y-self.camera_fit.bounds[0].y)*(h.clamp(-0.98,0.98)+1.)*0.5)).to_array(),
            high: self.camera_fit.bounds[1].extend(if camera.slice.and_then(|s|s.height).is_some() {1.} else {0.}).to_array(),
            texture_rows: self.slices.as_ref().map_or([[0.; 4]; 3], |s| s.transform),
            models:std::array::from_fn(|i|camera.models[i].matrix(self.model_centers[i]).to_cols_array_2d()),
            top_cuts:[camera.models[1].matrix(self.model_centers[1]).transform_point3(self.model_centers[1]).dot(dir),0.,self.camera_fit.bounds[1].y+0.01-camera.models[2].open_top*0.65,camera.models[1].ghost],
            pan: [camera.pan[0], camera.pan[1], 0., 0.],
            right: right.extend(0.).to_array(),
            up: up.extend(0.).to_array(),
            direction: dir.extend(0.).to_array(),
            light: light.extend(0.).to_array(),
            cuts: {let signs=camera.slice.unwrap_or_default().quarter.signs(); [cuts[0],cuts[1],signs[0],signs[1]]},
            params: [
                width as f32 / height as f32,
                camera.zoom,
                if camera.facets { 1. } else { 0. },
                camera.model_override.map_or(0.,|i|(i.min(2)+1) as f32),
            ],
        };
        self.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniform));
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != [width, height])
        {
            // Release the old storage before allocating a different-sized framebuffer.
            self.targets = None;
            self.targets = Some(RenderTargets::new(&self.device, width, height));
        }
        let targets = self.targets.as_ref().unwrap();
        let buffer = &targets.readback;
        let stride = targets.stride;
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.color_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.012,
                            g: 0.018,
                            b: 0.032,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..if camera.show_tour_structures {self.count} else {self.count_without_tour_structures}, 0, 0..1);
            if camera.models[1].ghost>0. || self.has_context {
                pass.set_pipeline(&self.transparent_pipeline);
                pass.draw_indexed(0..if camera.show_tour_structures {self.count} else {self.count_without_tour_structures},0,0..1);
            }
            if camera.slice.is_some()
                && let Some(slices) = &self.slices
            {
                pass.set_pipeline(&slices.pipeline);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_bind_group(1, &slices.bind, &[]);
                pass.draw(0..if camera.slice.and_then(|s|s.height).is_some() {18} else {12}, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            targets.color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        if let Some(error)=validation.pop().await { anyhow::bail!("Cannot draw 3D frame: {error}"); }
        let (send, receive) = futures_channel::oneshot::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        #[cfg(not(target_family = "wasm"))]
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("GPU readback failed")?;
        receive
            .await
            .context("GPU readback was cancelled")?
            .context("GPU map failed")?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .context("GPU mapped range is unavailable")?;
        rgba.clear();
        rgba.reserve((width * height * 4) as usize);
        for row in mapped.chunks_exact(stride as usize) {
            rgba.extend_from_slice(&row[..width as usize * 4]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod cutaway_tests {
    use super::*;
    use crate::cutaway::{Cutaway, SliceVolume, Surface};

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn atlas_picking_matches_visible_cap_colors() {
        pollster::block_on(async {
            let mesh=crate::reconstruction::reconstruct_preview(crate::Model::All,28.).unwrap();
            let volume=crate::reconstruction::slice_volume(&mesh,28.,true).unwrap();
            let atlas=crate::atlas::Atlas::embedded().unwrap();
            let mut renderer=Renderer::new_with_slices(&mesh,Some(&volume)).await.unwrap();
            let fit=CameraFit::from_mesh(&mesh);
            let camera=fit.fit(Camera {atlas:true,cutaway_percent:0.,zoom:1.55,slice:Some(Cutaway {offset:[0.18,-0.52],height:Some(-0.14),surface:Surface::Model,..Default::default()}),..Default::default()},160./224.);
            let rgba=renderer.render(camera,160,224).await.unwrap();
            let srgb=|v:f32| {let v=if v<=0.0031308 {v*12.92} else {1.055*v.powf(1./2.4)-0.055};(v*255.).round() as u8};
            let colors:Vec<_>=(1..148).map(|id|(id,atlas.color(id,0).map(srgb))).collect();
            let mut matches=0;let mut misses=0;
            for y in 1..223 {for x in 1..159 {
                let pixel=&rgba[(y*160+x)*4..][..3];
                if let Some((expected,_))=colors.iter().find(|(_,c)|pixel.iter().zip(c).all(|(&a,&b)|a.abs_diff(b)<=1)) {
                    let anchor=[(2.*(x as f32+0.5)-160.)/224.,1.-2.*(y as f32+0.5)/224.];
                    let id=atlas.pick(&mesh,&volume,fit,camera,160./224.,anchor);
                    if id==*expected {matches+=1;} else {misses+=1;}
                }
            }}
            assert!(matches>50,"Expected visible atlas cap pixels, got {matches} matches / {misses} misses");
            assert!(matches>misses*4,"Picking mismatch: {matches} matches / {misses} misses");
        });
    }

    #[test]
    #[ignore = "requires a GPU adapter; run explicitly for cutaway renderer changes"]
    fn cutaway_caps_switch_modes_move_and_preserve_standard_rendering() {
        pollster::block_on(async {
            let positions = [
                [-1., -1., -1.],
                [1., -1., -1.],
                [1., 1., -1.],
                [-1., 1., -1.],
                [-1., -1., 1.],
                [1., -1., 1.],
                [1., 1., 1.],
                [-1., 1., 1.],
            ];
            let mesh = Mesh {
                vertices: positions
                    .into_iter()
                    .map(|position| Vertex {
                        position,
                        normal: [0., 1., 0.],
                        color: [0.7, 0.4, 0.3],
                        layer: 0.,
                    })
                    .collect(),
                indices: vec![
                    0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 3, 7, 6, 3, 6, 2, 0, 4,
                    7, 0, 7, 3, 1, 2, 6, 1, 6, 5,
                ],
                dimensions_mm: [200.; 3],
                center_mm: [0.; 3],
            };
            let volume = SliceVolume {
                dims: [8; 3],
                voxels: [128, 255, 0, 255].repeat(8 * 8 * 8),
                world_to_texture: [[0.5, 0., 0., 0.5], [0., 0.5, 0., 0.5], [0., 0., 0.5, 0.5]],
            };
            let mut renderer = Renderer::new_with_slices(&mesh, Some(&volume))
                .await
                .unwrap();
            let mut camera = Camera {
                zoom: 1.5,
                slice: Some(Cutaway {
                    surface: Surface::Model,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let model = renderer.render(camera, 320, 240).await.unwrap();
            camera.slice.as_mut().unwrap().surface = Surface::Dicom;
            let dicom = renderer.render(camera, 320, 240).await.unwrap();
            camera.slice.as_mut().unwrap().surface = Surface::Both;
            let both = renderer.render(camera, 320, 240).await.unwrap();
            let changed = |a: &[u8], b: &[u8]| {
                a.as_chunks::<4>()
                    .0
                    .iter()
                    .zip(b.as_chunks::<4>().0.iter())
                    .filter(|(x, y)| x != y)
                    .count()
            };
            assert!(changed(&model, &dicom) > 1000);
            assert!(changed(&dicom, &both) > 1000);
            camera.atlas = true;
            let regions = renderer.render(camera, 320, 240).await.unwrap();
            assert!(changed(&both, &regions) > 100, "Atlas caps must change visible pixels");
            camera.selected_region = 1;
            let selected = renderer.render(camera, 320, 240).await.unwrap();
            assert!(changed(&regions, &selected) > 100, "Selection must change atlas shading");
            camera.atlas = false;
            camera.selected_region = 0;
            assert_eq!(both, renderer.render(camera, 320, 240).await.unwrap());
            camera.slice.as_mut().unwrap().offset = [0.5, -0.3];
            let moved = renderer.render(camera, 320, 240).await.unwrap();
            assert!(changed(&both, &moved) > 1000);
            camera.slice.as_mut().unwrap().offset = [0.; 2];
            assert_eq!(both, renderer.render(camera, 320, 240).await.unwrap());
            camera.slice.as_mut().unwrap().height=Some(0.);
            let axial=renderer.render(camera,320,240).await.unwrap();
            assert!(changed(&both,&axial)>1000);
            camera.slice.as_mut().unwrap().height=Some(-0.4);
            assert!(changed(&axial,&renderer.render(camera,320,240).await.unwrap())>1000);
            camera.slice.as_mut().unwrap().height=None;
            for quarter in crate::cutaway::Quarter::ALL {
                camera.slice.as_mut().unwrap().quarter=quarter;
                camera.yaw=quarter.signs()[0].atan2(quarter.signs()[1]);
                let clipped=renderer.render(camera,320,240).await.unwrap();
                let uncut=renderer.render(Camera {slice:None,cutaway_percent:0.,..camera},320,240).await.unwrap();
                assert!(changed(&clipped,&uncut)>1000,"Quarter {quarter:?} failed to clip");
            }
            camera.slice = None;
            let standard = renderer.render(camera, 320, 240).await.unwrap();
            let mut ordinary = Renderer::new(&mesh).await.unwrap();
            assert_eq!(standard, ordinary.render(camera, 320, 240).await.unwrap());
        });
    }
    #[test]
    #[ignore = "requires a GPU adapter"]
    fn phone_scene_layers_are_clipped_by_staggered_planes() {
        pollster::block_on(async {
            let mesh=crate::reconstruction::reconstruct_preview(crate::Model::All,28.).unwrap();
            let mut renderer=Renderer::new(&mesh).await.unwrap();
            let camera=Camera {auto_fit:true,cutaway_percent:0.,..Default::default()};
            let closed=renderer.render(camera,320,240).await.unwrap();
            let cut=renderer.render(Camera {cutaway_percent:50.,..camera},320,240).await.unwrap();
            assert!(closed.chunks_exact(4).zip(cut.chunks_exact(4)).filter(|(a,b)|a!=b).count()>2000);
            let mut exploded=Camera {cutaway_percent:0.,zoom:2.8,auto_fit:false,..camera};
            let assembled=renderer.render(exploded,320,240).await.unwrap();
            exploded.models[1].position=[-90.,0.,120.];
            exploded.models[2].position=[90.,0.,-120.];
            exploded.models[2].rotation=[0.,0.25,0.];
            let moved=renderer.render(exploded,320,240).await.unwrap();
            if std::env::var_os("VISIBLE_DAVE_RENDER_PROOF").is_some() {
                let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../inspection/exploded-models.rgba");
                std::fs::write(path,&moved).unwrap();
            }
            assert!(assembled.chunks_exact(4).zip(moved.chunks_exact(4)).filter(|(a,b)|a!=b).count()>2000);
            exploded.models=[Default::default();3];
            assert_eq!(assembled,renderer.render(exploded,320,240).await.unwrap());
            exploded.models[0].scale=0.8;
            exploded.models[1]=crate::model_pose::ModelPose {position:[-45.,170.,55.],rotation:[0.,-0.25,0.],scale:0.8,open_top:0.,ghost:0.};
            exploded.models[2]=crate::model_pose::ModelPose {position:[45.,-170.,-55.],rotation:[0.,0.25,0.],scale:0.8,open_top:0.,ghost:0.};
            let portrait=renderer.render(exploded,240,400).await.unwrap();
            let mut assembly=exploded;
            assembly.yaw=0.;assembly.pitch=0.12;
            let opaque=renderer.render(assembly,240,400).await.unwrap();
            assembly.models[1].ghost=1.;
            assembly.models[2].open_top=1.;
            let open=renderer.render(assembly,240,400).await.unwrap();
            assert!(opaque.chunks_exact(4).zip(open.chunks_exact(4)).filter(|(a,b)|a!=b).count()>200,"Opening and transparency must change visible surfaces");
            assembly.models[1].ghost=0.;assembly.models[2].open_top=0.;
            assert_eq!(opaque,renderer.render(assembly,240,400).await.unwrap());
            let background=&portrait[..4];
            for y in 0..400 {for x in 0..240 {
                if x==0 || x==239 || y==0 || y==399 {
                    assert_eq!(&portrait[(y*240+x)*4..][..4],background,"Exploded phone model touches the viewport edge");
                }
            }}
        });
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.vertices.destroy();
        self.indices.destroy();
        self.uniforms.destroy();
    }
}

fn fit_to_bounds(mut camera: Camera, aspect: f32, bounds: [Vec3; 2]) -> Camera {
    let dir = Vec3::new(
        camera.yaw.sin() * camera.pitch.cos(),
        camera.pitch.sin(),
        camera.yaw.cos() * camera.pitch.cos(),
    );
    let right = Vec3::new(camera.yaw.cos(), 0., -camera.yaw.sin());
    let up = dir.cross(right);
    let mut lo = glam::Vec2::splat(f32::INFINITY);
    let mut hi = glam::Vec2::splat(f32::NEG_INFINITY);
    for x in [bounds[0].x, bounds[1].x] {
        for y in [bounds[0].y, bounds[1].y] {
            for z in [bounds[0].z, bounds[1].z] {
                let p = Vec3::new(x, y, z);
                let p = glam::Vec2::new(p.dot(right), p.dot(up));
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
    }
    let center = (lo + hi) * 0.5;
    let half = (hi - lo) * 0.5;
    camera.pan = [
        -center.x + camera.pan[0].clamp(-half.x * 0.06, half.x * 0.06),
        -center.y + camera.pan[1].clamp(-half.y * 0.06, half.y * 0.06),
    ];
    let need_x = (half.x + (camera.pan[0] + center.x).abs()) / aspect.max(0.01);
    let need_y = half.y + (camera.pan[1] + center.y).abs();
    camera.zoom = camera.zoom.max(need_x.max(need_y) * 1.035);
    camera
}
#[cfg(test)]
mod framing_tests {
    use super::*;
    #[test]
    fn packed_vertices_halve_storage_and_preserve_positions_and_layers() {
        assert_eq!(std::mem::size_of::<GpuVertex>(), 20);
        assert_eq!(std::mem::size_of::<Vertex>(), 40);
        for layer in [0., 1., 2.] {
            let v = Vertex {
                position: [0.1234567, -0.75, 1.2],
                normal: [0., -1., 1.],
                color: [0.83, 0.84, 0.87],
                layer,
            };
            let packed = GpuVertex::from(&v);
            assert_eq!(packed.position, v.position);
            assert_eq!(packed.color[3] as f32, layer);
            assert_eq!(packed.normal, [0, -127, 127, 0]);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    #[test]
    #[ignore = "requires a GPU adapter; run explicitly for renderer changes"]
    fn animation_reuses_gpu_targets_and_readback_across_frames_and_resizes() {
        pollster::block_on(async {
            let mesh = Mesh {
                vertices: [[-0.5, -0.5, 0.], [0.5, -0.5, 0.], [0., 0.5, 0.]]
                    .map(|position| Vertex {
                        position,
                        normal: [0., 0., 1.],
                        color: [1., 1., 1.],
                        layer: 0.,
                    })
                    .to_vec(),
                indices: vec![0, 1, 2],
                dimensions_mm: [100., 100., 100.],
                center_mm: [0.; 3],
            };
            let mut renderer = Renderer::new(&mesh).await.unwrap();
            let mut rgba = Vec::new();
            let camera = Camera::default();
            renderer
                .render_into(camera, 320, 240, &mut rgba)
                .await
                .unwrap();
            let first = rgba.clone();
            assert!(first.chunks_exact(4).any(|p| p[0] > 100));
            let ptr = rgba.as_ptr();
            let targets = renderer.targets.as_ref().unwrap();
            let original = (
                targets.color.clone(),
                targets.depth.clone(),
                targets.readback.clone(),
            );
            for _ in 0..120 {
                renderer
                    .render_into(camera, 320, 240, &mut rgba)
                    .await
                    .unwrap();
                let targets = renderer.targets.as_ref().unwrap();
                assert_eq!(targets.color, original.0);
                assert_eq!(targets.depth, original.1);
                assert_eq!(targets.readback, original.2);
                assert_eq!(rgba.as_ptr(), ptr);
                assert_eq!(rgba, first);
            }
            // Unaligned row width exercises padded readback after replacing the targets.
            renderer
                .render_into(camera, 321, 257, &mut rgba)
                .await
                .unwrap();
            assert_eq!(rgba.len(), 321 * 257 * 4);
            let resized = renderer.targets.as_ref().unwrap().readback.clone();
            assert_ne!(resized, original.2);
            renderer
                .render_into(camera, 321, 257, &mut rgba)
                .await
                .unwrap();
            assert_eq!(renderer.targets.as_ref().unwrap().readback, resized);
            renderer
                .render_into(camera, 320, 240, &mut rgba)
                .await
                .unwrap();
            assert_eq!(rgba, first);
        });
    }
    #[test]
    fn automatic_framing_keeps_every_corner_inside_portrait_and_landscape() {
        let bounds = [Vec3::new(-0.93, -1.22, -1.24), Vec3::new(0.93, 1.22, 1.24)];
        for aspect in [0.8, 1., 4. / 3., 3.] {
            for step in 0..72 {
                let camera = Camera {
                    yaw: step as f32 * 0.1,
                    pitch: (step as f32 * 0.2).sin() * 0.8,
                    pan: [4., -5.],
                    zoom: 0.25,
                    auto_fit: true,
                    ..Camera::default()
                };
                let camera = fit_to_bounds(camera, aspect, bounds);
                let dir = Vec3::new(
                    camera.yaw.sin() * camera.pitch.cos(),
                    camera.pitch.sin(),
                    camera.yaw.cos() * camera.pitch.cos(),
                );
                let right = Vec3::new(camera.yaw.cos(), 0., -camera.yaw.sin());
                let up = dir.cross(right);
                for x in [bounds[0].x, bounds[1].x] {
                    for y in [bounds[0].y, bounds[1].y] {
                        for z in [bounds[0].z, bounds[1].z] {
                            let p = Vec3::new(x, y, z);
                            assert!(
                                ((p.dot(right) + camera.pan[0]) / (aspect * camera.zoom)).abs()
                                    < 1.
                            );
                            assert!(((p.dot(up) + camera.pan[1]) / camera.zoom).abs() < 1.);
                        }
                    }
                }
            }
        }
    }
}
