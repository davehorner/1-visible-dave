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
        }
    }
}

/// CPU-only framing data, usable while the GPU renderer is processing a frame.
#[derive(Clone, Copy)]
pub struct CameraFit {
    bounds: [Vec3; 2],
}
impl CameraFit {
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
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    half_width: f32,
    camera_fit: CameraFit,
    targets: Option<RenderTargets>,
    pub adapter_name: String,
}
impl Renderer {
    pub async fn new(mesh: &Mesh) -> Result<Self> {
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
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Unorm8x4],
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
        let packed: Vec<GpuVertex> = mesh.vertices.iter().map(GpuVertex::from).collect();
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
        Ok(Self {
            targets: None,
            device,
            queue,
            pipeline,
            uniforms,
            bind,
            vertices,
            indices,
            count: mesh.indices.len() as u32,
            half_width: mesh.dimensions_mm[0] / 200.,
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
            pan: [camera.pan[0], camera.pan[1], 0., 0.],
            right: right.extend(0.).to_array(),
            up: up.extend(0.).to_array(),
            direction: dir.extend(0.).to_array(),
            light: light.extend(0.).to_array(),
            cuts: [cuts[0], cuts[1], 0., 0.],
            params: [
                width as f32 / height as f32,
                camera.zoom,
                if camera.facets { 1. } else { 0. },
                0.,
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
            pass.draw_indexed(0..self.count, 0, 0..1);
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
