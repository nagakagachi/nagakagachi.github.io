@group(0) @binding(1) var<storage, read> meshVertices: array<u32>;
@group(0) @binding(2) var<storage, read> meshChunks: array<MeshChunk>;
@group(0) @binding(3) var<uniform> meshConfig: MeshConfig;
struct MeshMaterial { albedoRoughness: vec4f, parameters: vec4f }
@group(0) @binding(4) var<storage, read> meshMaterials: array<MeshMaterial>;

@group(0) @binding(5) var<storage, read> modelOffset: vec4f;

// baseVertexは実アドレスではなく、上位16bitにチャンクIDを持つ整数トークン。
// これによりIndirect firstInstanceや頂点属性を使わず、通常のIBで頂点を再利用できる。
fn meshWorld(vertex: u32) -> vec3f {
    let chunk = meshChunks[vertex >> 16u];
    let address = chunk.geometry.x + (vertex & 65535u) * chunk.attributes.y;
    let packed = vec2u(meshVertices[address],meshVertices[address+1u]);
    let q = vec3u(packed.x & 65535u, packed.x >> 16u, packed.y & 65535u);
    return chunk.originStep.xyz + vec3f(q) * chunk.originStep.w + modelOffset.xyz;
}
fn meshNormal(vertex: u32) -> vec3f {
    let chunk = meshChunks[vertex >> 16u];
    let value = meshVertices[chunk.geometry.x + (vertex & 65535u) * chunk.attributes.y + 1u];
    let x = f32(bitcast<i32>(((value >> 16u) & 255u) << 24u) >> 24) / 127.0;
    let y = f32(bitcast<i32>((value >> 24u) << 24u) >> 24) / 127.0;
    var n = vec3f(x, y, 1.0 - abs(x) - abs(y));
    let t = clamp(-n.z, 0.0, 1.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}
// ZPrePassとShadowPassは同じジオメトリをPSなしで描く。
@vertex fn meshDepth(@builtin(vertex_index) vertex: u32) -> @builtin(position) @invariant vec4f {
    return projectScene(meshWorld(vertex));
}
