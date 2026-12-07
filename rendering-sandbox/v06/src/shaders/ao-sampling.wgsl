// 評価方式だけが参照するパラメータ。Surface Shaderや入力準備には公開しない。
struct AoEvaluationParameters {
    counts: vec4u, // 断面数、片側ステップ数、ジッター、方式固有の整数。
    effect: vec4f, // 方式固有の実数。GTAOは減衰、Visibility Bitmaskは厚み。
    extra: vec4f, // CORTAOの背面判定と補強。
}
@group(0) @binding(0) var<uniform> params: AoParameters;
@group(0) @binding(1) var depths: texture_2d<f32>;
@group(0) @binding(2) var normals: texture_2d<f32>;
@group(0) @binding(3) var result: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var<uniform> evaluation: AoEvaluationParameters;
struct AoFrame { center: vec3f, view: vec3f, normal: vec3f, basisX: vec3f, basisY: vec3f, noise: vec2f }
struct AoSlice { tangent: vec3f, magnitude: f32, angle: f32, cosNormal: f32, screenDirection: vec2f, radius: f32 }
fn aoIgn(pixel: vec2f) -> f32 { return fract(52.9829189*fract(dot(pixel,vec2f(0.06711056,0.00583715)))); }
fn aoFrame(cell: vec2i, z: f32) -> AoFrame {
    var f: AoFrame;
    // fp32深度の精度誤差を避ける視点方向の相対補正。GTAOとVBで同じ位置を使う。
    f.center=aoPosition(cell,z*0.99999,params);
    f.view=aoSafeNormal(-f.center);
    f.normal=textureLoad(normals,cell,0).xyz;
    let up=select(vec3f(0,1,0),vec3f(1,0,0),abs(f.view.y)>0.99);
    f.basisX=aoSafeNormal(cross(up,f.view));f.basisY=cross(f.view,f.basisX);
    f.noise=select(vec2f(0.5),vec2f(aoIgn(vec2f(cell)),aoIgn(vec2f(cell.yx)+vec2f(19,47))),evaluation.counts.z!=0u);
    return f;
}
fn aoSlice(f: AoFrame, index: u32) -> AoSlice {
    let phi=(f32(index)+f.noise.x)/f32(evaluation.counts.x)*3.14159265359;
    let direction=f.basisX*cos(phi)+f.basisY*sin(phi);
    let screen=(direction.xy-f.center.xy/f.center.z*direction.z)*vec2f(1,-1)
        *vec2f(params.extent.xy)/(2.0*params.projection.xy*f.center.z*f32(params.flags.w));
    let tangent=aoSafeNormal(direction-f.view*dot(direction,f.view));
    let axis=aoSafeNormal(cross(tangent,f.view));
    let projected=f.normal-axis*dot(f.normal,axis);
    let magnitude=length(projected);
    let cosNormal=clamp(dot(projected,f.view)/max(magnitude,1e-6),0.0,1.0);
    let angle=select(-1.0,1.0,dot(tangent,projected)>=0.0)*acos(cosNormal);
    return AoSlice(tangent,magnitude,angle,cosNormal,screen/max(length(screen),1e-8),length(screen)*params.projection.w);
}
fn aoOffset(s: AoSlice, f: AoFrame, step: u32) -> vec2i {
    let k=(f32(step)+f.noise.y)/f32(evaluation.counts.y);
    return vec2i(round(s.screenDirection*(1.3+k*k*max(s.radius-1.3,0.0))));
}
struct AoSample { delta: vec3f, valid: bool }
fn aoSample(cell: vec2i, center: vec3f) -> AoSample {
    if (any(cell<vec2i(0)) || any(cell>=vec2i(params.extent.zw))) { return AoSample(vec3f(0),false); }
    let z=textureLoad(depths,cell,0).x;
    if (z<=0.0) { return AoSample(vec3f(0),false); }
    return AoSample(aoPosition(cell,z,params)-center,true);
}
