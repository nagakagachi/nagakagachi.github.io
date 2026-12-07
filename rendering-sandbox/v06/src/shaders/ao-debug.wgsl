@group(0) @binding(0) var<uniform> params: AoParameters;
@group(0) @binding(1) var raw: texture_2d<f32>;
@group(0) @binding(2) var filtered: texture_2d<f32>;
@group(0) @binding(3) var normals: texture_2d<f32>;
@vertex fn debugVertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let xy=vec2f(f32((id<<1u)&2u),f32(id&2u));
    return vec4f(xy*2.0-1.0,0,1);
}
@fragment fn debugFragment(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    if (params.flags.x==0u) { return vec4f(1); }
    let cell=min(vec2i(pixel.xy)/i32(params.flags.w),vec2i(params.extent.zw)-1);
    if (params.flags.z==3u) { return vec4f(textureLoad(normals,cell,0).xyz*0.5+0.5,1); }
    let visibility=select(textureLoad(raw,cell,0).x,textureLoad(filtered,cell,0).x,params.flags.z==2u);
    // AOは可視率の数値として表示し、Tonemappingや露出を適用しない。
    return vec4f(vec3f(visibility),1);
}
