struct Camera { right: vec4<f32>, up: vec4<f32>, direction: vec4<f32>, light: vec4<f32>, params: vec4<f32> };
@group(0) @binding(0) var<uniform> camera: Camera;
struct Out { @builtin(position) position: vec4<f32>, @location(0) world: vec3<f32>, @location(1) normal: vec3<f32> };
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>) -> Out {
    var out: Out;
    out.position = vec4(dot(position,camera.right.xyz)/(camera.params.x*camera.params.y),
                        dot(position,camera.up.xyz)/camera.params.y,
                        0.5-dot(position,camera.direction.xyz)/6.,1.);
    out.world=position;out.normal=normal;return out;
}
@fragment fn fs(input: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let faceted=normalize(cross(dpdx(input.world),dpdy(input.world)));
    var n=normalize(input.normal);
    if camera.params.z>0.5 { n=faceted; }
    if dot(n,camera.direction.xyz)<0. {n=-n;}
    let diffuse=max(0.,dot(n,camera.light.xyz));
    let fill=max(0.,dot(n,normalize(camera.direction.xyz-camera.light.xyz*.55)));
    let spec=pow(max(0.,dot(n,normalize(camera.light.xyz+camera.direction.xyz))),32.)*.12;
    let tone=.18+.68*diffuse+.14*fill;
    return vec4(vec3(.83,.84,.87)*tone+vec3(spec),1.);
}
