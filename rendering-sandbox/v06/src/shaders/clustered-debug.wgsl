// 属性可視化は表示用LDRへ直接描く。PreExposure・照明・フォグ・トーンマップを通さない。
struct MeshDebugOutput {
    @builtin(position) @invariant clip: vec4f,
    @location(0) normal: vec3f,
    @location(1) tangent: vec4f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) @interpolate(flat) chunk: u32,
    @location(5) world: vec3f,
}
fn unpackOct(value:u32)->vec3f {
    let x=f32(bitcast<i32>((value&255u)<<24u)>>24)/127.0;
    let y=f32(bitcast<i32>(((value>>8u)&255u)<<24u)>>24)/127.0;
    var n=vec3f(x,y,1.0-abs(x)-abs(y));
    let t=clamp(-n.z,0.0,1.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}
@vertex fn meshDebugVertex(@builtin(vertex_index) vertex:u32)->MeshDebugOutput {
    let id=vertex>>16u;
    let chunk=meshChunks[id];
    let address=chunk.geometry.x+(vertex&65535u)*chunk.attributes.y;
    let mode=meshConfig.debug.x;
    let mask=chunk.attributes.x;
    var uv = vec2f(0.0);
    var color = vec4f(1.0);
    var tangent = vec4f(0.0);
    // 選択したモードの属性だけを追加ロードする。分岐条件はDraw内で共通。
    if (mode==4u && (mask&1u)!=0u) {
        let value=meshVertices[address+chunk.offsets.x];
        if (chunk.attributes.z==1u) {
            uv=vec2f(f32(value&65535u),f32(value>>16u))/65535.0*chunk.uvTransform.zw+chunk.uvTransform.xy;
        } else {
            uv = vec2f(bitcast<f32>(value), bitcast<f32>(meshVertices[address + chunk.offsets.x + 1u]));
        }
    }
    if (mode == 5u && (mask & 2u) != 0u) {
        color = unpack4x8unorm(meshVertices[address + chunk.offsets.y]);
    }
    if (mode==3u && (mask&4u)!=0u) {
        let value=meshVertices[address+chunk.offsets.z];
        tangent=vec4f(unpackOct(value&65535u),select(1.0,-1.0,(value&65536u)!=0u));
    }
    let world=meshWorld(vertex);
    return MeshDebugOutput(projectScene(world),meshNormal(vertex),tangent,uv,color,id,world);
}
fn debugHash(value:u32)->vec3f {
    let h=value*1664525u+1013904223u;
    return vec3f(f32(h&255u),f32((h>>8u)&255u),f32((h>>16u)&255u))/255.0*0.8+0.1;
}
fn debugSrgb(value:vec3f)->vec3f {
    return select(1.055*pow(max(value,vec3f(0.0)),vec3f(1.0/2.4))-0.055,12.92*value,value<=vec3f(0.0031308));
}
@fragment fn meshDebugFragment(input:MeshDebugOutput)->@location(0) vec4f {
    let mode=meshConfig.debug.x;
    let chunk=meshChunks[input.chunk];
    let mask=chunk.attributes.x;
    var color=vec3f(0.0);
    var missing=false;
    switch mode {
        case 1u: {
            color = normalize(input.normal) * 0.5 + 0.5;
        }
        case 2u: {
            let n = normalize(cross(dpdx(input.world), dpdy(input.world)));
            color = select(-n, n, dot(n, input.normal) >= 0.0) * 0.5 + 0.5;
        }
        case 3u: {
            color = normalize(input.tangent.xyz + vec3f(1e-20)) * 0.5 + 0.5;
            missing = (mask & 4u) == 0u;
        }
        case 4u: {
            let cells=input.uv*16.0;
            let check=(i32(floor(cells.x))+i32(floor(cells.y)))&1;
            let edge=min(fract(cells),1.0-fract(cells))/max(fwidth(cells),vec2f(1e-5));
            color=mix(vec3f(0.05,0.5,0.8),vec3f(select(0.2,0.8,check==0)),clamp(min(edge.x,edge.y),0.0,1.0));
            missing=(mask&1u)==0u;
        }
        case 5u: {
            color = debugSrgb(input.color.rgb);
            missing = (mask & 2u) == 0u;
        }
        case 6u: {
            color = debugHash(mask);
        }
        case 7u: {
            let t = clamp((f32(chunk.attributes.y) * 4.0 - 8.0) / 16.0, 0.0, 1.0);
            color = vec3f(t, 1.0 - abs(t * 2.0 - 1.0), 1.0 - t);
        }
        case 8u: {
            color = debugHash(input.chunk);
        }
        case 9u: {
            color = debugHash(chunk.geometry.w);
        }
        default: {
            color = vec3f(1.0, 0.0, 1.0);
        }
    }
    // 欠落属性は黒や白の有効データと混同しないよう紫のスクリーン格子にする。
    if (missing) {
        let check = (u32(input.clip.x / 8.0) + u32(input.clip.y / 8.0)) & 1u;
        color = select(vec3f(0.15, 0.0, 0.15), vec3f(1.0, 0.0, 1.0), check == 0u);
    }
    return vec4f(color,1.0);
}
@fragment fn meshDebugWire() -> @location(0) vec4f {
    return vec4f(0.0, 0.0, 0.0, 1.0);
}

@vertex fn meshDebugWireVertex(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    var clip = projectScene(meshWorld(vertex));
    clip.z += clip.w * 0.000001;
    return clip;
}
