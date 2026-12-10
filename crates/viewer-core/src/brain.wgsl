struct Camera { right: vec4<f32>, up: vec4<f32>, direction: vec4<f32>, light: vec4<f32>, params: vec4<f32>, cuts: vec4<f32>, pan: vec4<f32>, slice: vec4<f32>, low: vec4<f32>, high: vec4<f32>, texture_x: vec4<f32>, texture_y: vec4<f32>, texture_z: vec4<f32>, models: array<mat4x4<f32>,3>, top_cuts: vec4<f32>, atlas: vec4<f32>, palette: array<vec4<f32>,256> };
@group(0) @binding(0) var<uniform> camera: Camera;
struct Out { @builtin(position) position: vec4<f32>, @location(0) world: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec3<f32>, @location(3) clip: vec3<f32>, @location(4) @interpolate(flat) quarter: u32, @location(5) top: f32, @location(6) ghost: f32, @location(7) @interpolate(flat) region: u32 };
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec4<i32>, @location(2) color: vec4<f32>) -> Out {
    var out: Out;
    let layer=u32(round(color.w*255.));
    let node=select(layer,u32(max(0.,camera.params.w-1.)),camera.params.w>0.5);
    let transform=camera.models[min(node,2u)];
    let world=(transform*vec4(position,1.)).xyz;
    out.position=vec4((dot(world,camera.right.xyz)+camera.pan.x)/(camera.params.x*camera.params.y),
        (dot(world,camera.up.xyz)+camera.pan.y)/camera.params.y,0.5-dot(world,camera.direction.xyz)/6.,1.);
    out.region=u32(normal.w)&255u;
    out.world=world;out.normal=(transform*vec4(vec3<f32>(normal.xyz)/127.,0.)).xyz;out.color=color.xyz;
    // Compute signed cut distances before interpolation. Keep the fragment-stage
    // decision independent of uniform-buffer reads on mobile GPU drivers.
    out.ghost=select(-100.,dot(world,camera.direction.xyz)-camera.top_cuts.x,node==1u);
    if layer==3u {out.ghost=100.;}
    if layer==4u {out.ghost=200.;}
    if layer==5u {out.ghost=300.;}
    out.top=select(-1.,position.y-camera.top_cuts.z,node==2u);
    out.quarter=0u;
    out.clip=vec3(select(-1.,position.x-camera.cuts.x,layer==1u),select(-1.,position.x-camera.cuts.y,layer==2u),-1.);
    if camera.slice.z>0.5 {
        out.quarter=1u;
        out.clip=vec3((position.x-camera.slice.x)*camera.cuts.z,
            (position.z-camera.slice.y)*camera.cuts.w,
            select(-1.,position.y-camera.low.w,camera.high.w>0.5));
    }
    return out;
}
// Use the depth test for clipping; discard is ineffective on the phone GPU.
struct Fragment { @location(0) color: vec4<f32>, @builtin(frag_depth) depth: f32 };
fn rejected() -> Fragment { return Fragment(vec4(0.),1.); }
fn shade(input: Out) -> Fragment {
    // Derivatives must execute before divergent clipping on browser WebGPU.
    let faceted=normalize(cross(dpdx(input.world),dpdy(input.world)));
    if input.top>0. {return rejected();}
    if input.quarter==1u {
        if input.clip.z>0. || (input.clip.x>0. && input.clip.y>0.) {return rejected();}
    } else if max(input.clip.x,input.clip.y)>0. {return rejected();}
    var n=normalize(input.normal);
    if camera.params.z>0.5 { n=faceted; }
    if dot(n,camera.direction.xyz)<0. {n=-n;}
    let diffuse=max(0.,dot(n,camera.light.xyz));
    let fill=max(0.,dot(n,normalize(camera.direction.xyz-camera.light.xyz*.55)));
    let spec=pow(max(0.,dot(n,normalize(camera.light.xyz+camera.direction.xyz))),32.)*.12;
    let tone=.18+.68*diffuse+.14*fill;
    var base=input.color;
    if camera.atlas.x>0.5 && input.region>0u {
        base=camera.palette[min(input.region,255u)].rgb;
        if camera.atlas.y>0.5 {
            if input.region==u32(camera.atlas.y) {base=mix(base,vec3(1.),0.3);} else {base*=0.55;}
        }
    }
    return Fragment(vec4(base*tone+vec3(spec),1.),input.position.z);
}

@fragment fn fs(input: Out) -> Fragment {
    let result=shade(input);
    if input.ghost>50. || (camera.top_cuts.w>0. && input.ghost>0.) {return rejected();}
    return result;
}
@fragment fn fs_transparent(input: Out) -> Fragment {
    var result=shade(input);
    if input.ghost>250. {result.color.a=0.04;return result;}
    if input.ghost>150. {result.color.a=0.22;return result;}
    if input.ghost>50. {result.color.a=0.14;return result;}
    if camera.top_cuts.w<=0. || input.ghost<=0. {return rejected();}
    result.color.a=1.-0.5*camera.top_cuts.w;
    return result;
}
