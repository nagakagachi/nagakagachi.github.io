@group(0) @binding(0) var<uniform> params: AoParameters;
@group(0) @binding(1) var depths: texture_2d<f32>;
@group(0) @binding(2) var normals: texture_2d<f32>;
@group(0) @binding(3) var packedTarget: texture_storage_2d<r32uint,write>;
@group(0) @binding(4) var<uniform> levelInfo: vec4u;
@compute @workgroup_size(8,8)
fn cortaoPrepare(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy>=textureDimensions(packedTarget))) { return; }
    var pixel=id.xy;
    // 平均化ではなく、参照版のXORパターンが選ぶ1画素を各段へ保持する。
    // 逆算して基底段を直接読むので、段間の依存やStorage Texture数の制限を避けられる。
    for (var level=levelInfo.x;level>0u;level--) {
        let dither=vec2u(0x9e3779b9u) >> vec2u(level*2u,level*2u+1u);
        pixel=pixel*2u+((pixel.yx^dither)&vec2u(1u));
    }
    pixel=min(pixel,params.extent.zw-1u);
    let z=textureLoad(depths,vec2i(pixel),0).x;
    // AO共通View空間は+Z前方。参照CORTAOの-Z前方へ反転する。
    let n=textureLoad(normals,vec2i(pixel),0).xyz*vec3f(1,1,-1);
    textureStore(packedTarget,vec2i(id.xy),vec4u(cortaoPack(z,n,pixel),0,0,0));
}
