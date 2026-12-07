// バッファを追加せず、12辺の端点をvertex_indexから生成する。
@vertex fn meshBoundsVertex(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let chunkID = min(meshConfig.values.w - 1u, arrayLength(&meshChunks) - 1u);
    let chunk = meshChunks[chunkID];
    let edge = vertex / 2u;
    let axis = edge / 4u;
    let side = edge % 4u;
    let endpoint = vertex % 2u;
    var corner = vec3u(endpoint, side & 1u, side >> 1u);
    if (axis == 1u) { corner = vec3u(side & 1u, endpoint, side >> 1u); }
    if (axis == 2u) { corner = vec3u(side & 1u, side >> 1u, endpoint); }
    let world = mix(chunk.minimum.xyz, chunk.maximum.xyz, vec3f(corner));
    return projectScene(world + modelOffset.xyz);
}
@fragment fn meshBoundsFragment() -> @location(0) vec4f {
    // 表示用LDRへのデバッグ描画。露出やトーンマップの影響を受けない。
    return vec4f(1.0, 0.7, 0.1, 1.0);
}
