//! Small asynchronous GPU depth mask; never walks or rasterizes model triangles on the CPU.
use gpui_nightshade::{wgpu,host::{WgpuRenderer,presentation_depth}};
use nalgebra_glm as glm;
use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
pub struct PictureMask {
 pipeline:wgpu::ComputePipeline, uniform:wgpu::Buffer,
 slots:Vec<(wgpu::Buffer,wgpu::Buffer,Arc<AtomicBool>)>,
 ready:Arc<Mutex<std::collections::BTreeMap<u64,[u64;576]>>>,
}
impl PictureMask {
 pub fn new(device:&wgpu::Device)->Self {
  let shader=device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("wall picture depth mask"),source:wgpu::ShaderSource::Wgsl(r#"
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var<uniform> inverse: mat4x4<f32>;
@group(0) @binding(2) var<storage,read_write> result: array<u32>;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3<u32>) {
 if(id.x>=256u || id.y>=144u){return;}
 let uv=(vec2<f32>(id.xy)+0.5)/vec2<f32>(256.,144.);
 let size=textureDimensions(depth);
 let pixel=clamp(vec2<i32>(uv*vec2<f32>(size)),vec2<i32>(0),vec2<i32>(size)-1);
 let d=textureLoad(depth,pixel,0);
 let world=inverse*vec4<f32>(uv.x*2.-1.,1.-uv.y*2.,d,1.);
 result[id.y*256u+id.x]=select(0u,1u,d>0. && abs(world.w)>0.00001 && world.z/world.w > -3.885);
}
"#.into())});
  let pipeline=device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{label:Some("wall depth mask"),layout:None,module:&shader,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
  let uniform=device.create_buffer(&wgpu::BufferDescriptor{label:Some("wall inverse camera"),size:64,usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false});
  let slots=(0..3).map(|_|{
   let buffer=|usage|device.create_buffer(&wgpu::BufferDescriptor{label:Some("wall mask ring"),size:256*144*4,usage,mapped_at_creation:false});
   (buffer(wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_SRC),buffer(wgpu::BufferUsages::MAP_READ|wgpu::BufferUsages::COPY_DST),Arc::new(AtomicBool::new(false)))
  }).collect();
  Self{pipeline,uniform,slots,ready:Default::default()}
 }
 pub fn enqueue(&mut self,renderer:&WgpuRenderer,vp:glm::Mat4,sequence:u64){
  let Some(depth)=presentation_depth(renderer) else{return;};
  let Some(inverse)=vp.try_inverse() else{return;};
  let Some((output,staging,busy))=self.slots.iter().find(|(_,_,b)|!b.load(Ordering::Acquire)) else{return;};
  let bytes:Vec<u8>=inverse.as_slice().iter().flat_map(|v|v.to_le_bytes()).collect();
  renderer.queue.write_buffer(&self.uniform,0,&bytes);
  let group=renderer.device.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("wall depth inputs"),layout:&self.pipeline.get_bind_group_layout(0),entries:&[
   wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&depth)},
   wgpu::BindGroupEntry{binding:1,resource:self.uniform.as_entire_binding()},
   wgpu::BindGroupEntry{binding:2,resource:output.as_entire_binding()},
  ]});
  let mut encoder=renderer.device.create_command_encoder(&Default::default());
  {let mut pass=encoder.begin_compute_pass(&Default::default());pass.set_pipeline(&self.pipeline);pass.set_bind_group(0,&group,&[]);pass.dispatch_workgroups(32,18,1);}
  encoder.copy_buffer_to_buffer(output,0,staging,0,256*144*4);
  renderer.queue.submit([encoder.finish()]);
  busy.store(true,Ordering::Release);
  let (buffer,busy,ready)=(staging.clone(),busy.clone(),self.ready.clone());
  staging.slice(..).map_async(wgpu::MapMode::Read,move|status|{
   if status.is_ok(){let Ok(data)=buffer.slice(..).get_mapped_range() else {buffer.unmap();busy.store(false,Ordering::Release);return;};let mut bits=[0u64;576];
    for (i,pixel) in data.chunks_exact(4).enumerate(){if pixel[0]!=0 {bits[i/64]|=1u64<<(i%64);}}
    drop(data);buffer.unmap();let mut ready=ready.lock().unwrap();ready.insert(sequence,bits);while ready.len()>6{ready.pop_first();}
   }
   busy.store(false,Ordering::Release);
  });
 }
 pub fn take(&mut self,sequence:u64)->Option<[u64;576]>{self.ready.lock().unwrap().remove(&sequence)}
}
