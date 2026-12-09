struct Camera {
    right: vec4<f32>, up: vec4<f32>, direction: vec4<f32>, light: vec4<f32>,
    params: vec4<f32>, cuts: vec4<f32>, pan: vec4<f32>,
    slice: vec4<f32>, low: vec4<f32>, high: vec4<f32>,
    texture_x: vec4<f32>, texture_y: vec4<f32>, texture_z: vec4<f32>, models: array<mat4x4<f32>,3>, top_cuts: vec4<f32>, atlas: vec4<f32>, palette: array<vec4<f32>,256>,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var scan: texture_3d<f32>;
@group(1) @binding(1) var scan_sampler: sampler;
@group(1) @binding(2) var atlas_regions: texture_3d<u32>;
struct Out { @builtin(position) position: vec4<f32>, @location(0) world: vec3<f32> };

@vertex fn slice_vs(@builtin(vertex_index) vertex: u32) -> Out {
    let corners = array<vec2<f32>,6>(vec2(0.,0.),vec2(1.,0.),vec2(0.,1.),vec2(0.,1.),vec2(1.,0.),vec2(1.,1.));
    let uv=corners[vertex%6u];
    var world=vec3(camera.slice.x, mix(camera.low.y,camera.high.y,uv.y), mix(camera.slice.y,select(camera.low.z,camera.high.z,camera.cuts.w>0.),uv.x));
    if vertex>=6u { world=vec3(mix(camera.slice.x,select(camera.low.x,camera.high.x,camera.cuts.z>0.),uv.x),world.y,camera.slice.y); }
    if vertex>=12u {world=vec3(mix(camera.low.x,camera.high.x,uv.x),camera.low.w,mix(camera.low.z,camera.high.z,uv.y));}
    var out: Out;
    out.position=vec4((dot(world,camera.right.xyz)+camera.pan.x)/(camera.params.x*camera.params.y),
        (dot(world,camera.up.xyz)+camera.pan.y)/camera.params.y,0.5-dot(world,camera.direction.xyz)/6.,1.);
    out.world=world;
    return out;
}
// Use the depth test for clipping; discard is ineffective on the phone GPU.
struct Fragment { @location(0) color: vec4<f32>, @builtin(frag_depth) depth: f32 };
fn rejected() -> Fragment { return Fragment(vec4(0.),1.); }
@fragment fn slice_fs(input: Out) -> Fragment {
    if camera.high.w>0.5 && input.world.y>camera.low.w+0.00001 {return rejected();}
    if (input.world.x-camera.slice.x)*camera.cuts.z>0.00001 && (input.world.z-camera.slice.y)*camera.cuts.w>0.00001 {return rejected();}
    let p=vec4(input.world,1.);
    let uv=vec3(dot(camera.texture_x,p),dot(camera.texture_y,p),dot(camera.texture_z,p));
    if any(uv<vec3(0.)) || any(uv>vec3(1.)) { return rejected(); }
    let sample=textureSampleLevel(scan,scan_sampler,uv,0.);
    // Crop the MRI to the union of the three reconstructed tissues.
    if max(sample.g,max(sample.b,sample.a))<0.5 { return rejected(); }
    var model=vec3(0.72,0.43,0.32);
    if sample.b>=0.5 { model=vec3(0.92,0.80,0.51); }
    if sample.a>=0.5 { model=vec3(0.83,0.84,0.87); }
    var dicom=vec3(sample.r);
    let dims=textureDimensions(atlas_regions);
    let voxel=clamp(vec3<i32>(floor(uv*vec3<f32>(dims))),vec3<i32>(0),vec3<i32>(dims)-vec3<i32>(1));
    let region=textureLoad(atlas_regions,voxel,0).r;
    if camera.atlas.x>0.5 && region>0u {
        var tint=camera.palette[min(region,255u)].rgb;
        if camera.atlas.y>0.5 {
            if region==u32(camera.atlas.y) {tint=mix(tint,vec3(1.),0.3);} else {tint*=0.55;}
        }
        model=tint;
        if camera.slice.w>=1.5 { dicom=mix(dicom,tint,camera.atlas.z); }
    }
    var color=model;
    if camera.slice.w>0.5 && camera.slice.w<1.5 { color=dicom; }
    if camera.slice.w>=1.5 { color=mix(dicom,model,0.42); }
    return Fragment(vec4(color,1.),input.position.z);
}
