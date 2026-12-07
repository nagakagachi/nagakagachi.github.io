@group(0) @binding(0) var<uniform> params: AoParameters;
@group(0) @binding(1) var sourceDepth: texture_depth_2d;
@group(0) @binding(2) var linearDepth: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var normals: texture_storage_2d<rgba16float, write>;
fn sourceZ(pixel: vec2i) -> f32 {
    let d = textureLoad(sourceDepth, clamp(pixel, vec2i(0), vec2i(params.extent.xy)-1), 0);
    return select(0.0, params.projection.z / max(d, 1e-20), d > 0.0);
}
fn fullPosition(pixel: vec2i, z: f32) -> vec3f {
    let uv = (vec2f(pixel)+0.5)/vec2f(params.extent.xy);
    return vec3f((uv*vec2f(2,-2)+vec2f(-1,1))*params.projection.xy*z,z);
}
@compute @workgroup_size(8,8)
fn prepareMain(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= params.extent.zw)) { return; }
    let cell = vec2i(id.xy);
    let pixel = aoFullPixel(cell, params);
    let z = sourceZ(pixel);
    var n = vec3f(0.0);
    if (z > 0.0) {
        let p = fullPosition(pixel,z);
        let l = clamp(pixel+vec2i(-1,0),vec2i(0),vec2i(params.extent.xy)-1);
        let r = clamp(pixel+vec2i(1,0),vec2i(0),vec2i(params.extent.xy)-1);
        let t = clamp(pixel+vec2i(0,-1),vec2i(0),vec2i(params.extent.xy)-1);
        let b = clamp(pixel+vec2i(0,1),vec2i(0),vec2i(params.extent.xy)-1);
        let zl=sourceZ(l); let zr=sourceZ(r); let zt=sourceZ(t); let zb=sourceZ(b);
        // 深度不連続を跨がない側の差分を採用する。背景や画面端の無効差分は選ばない。
        let validL=zl>0.0 && l.x!=pixel.x; let validR=zr>0.0 && r.x!=pixel.x;
        let validT=zt>0.0 && t.y!=pixel.y; let validB=zb>0.0 && b.y!=pixel.y;
        let useL=validL && (!validR || abs(zl-z)<abs(zr-z));
        let useT=validT && (!validB || abs(zt-z)<abs(zb-z));
        let dx=select(fullPosition(r,zr)-p,p-fullPosition(l,zl),useL);
        let dy=select(p-fullPosition(b,zb),fullPosition(t,zt)-p,useT);
        n=aoSafeNormal(cross(dx,dy));
        if (dot(n,-p)<0.0) { n=-n; }
        if ((!validL && !validR) || (!validT && !validB) || dot(n,n)<0.5) { n=aoSafeNormal(-p); }
    }
    textureStore(linearDepth,cell,vec4f(z,0,0,0));
    textureStore(normals,cell,vec4f(n,0));
}
