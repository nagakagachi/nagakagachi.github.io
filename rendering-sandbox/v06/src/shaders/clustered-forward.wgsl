struct MeshOutput {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) chunk: u32,
}
@vertex fn meshVertex(@builtin(vertex_index) vertex: u32) -> MeshOutput {
    let world = meshWorld(vertex);
    return MeshOutput(projectScene(world), world, meshNormal(vertex), vertex >> 16u);
}
fn shadeMesh(input: MeshOutput, front: bool) -> vec4f {
    // クラスタのスロットから、別ファイル由来の材質定数を参照する。
    let material = meshMaterials[meshChunks[input.chunk].geometry.w];
    var color = material.albedoRoughness.rgb;
    if (meshConfig.values.y != 0u) {
        let h = input.chunk * 1664525u + 1013904223u;
        color = vec3f(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u)) / 255.0 * 0.8 + 0.1;
    }
    // 幾何形状をそのままPBRの共通描画経路へ渡す。
    let normal = normalize(input.normal) * select(-1.0, 1.0, front);
    return shadeOpaqueSurface(input.world, normal, color, material.albedoRoughness.w, material.parameters.x, input.clip.xy);
}
@fragment fn meshForward(input: MeshOutput, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    return shadeMesh(input, front);
}
@vertex fn meshWireVertex(@builtin(vertex_index) vertex:u32)->@builtin(position) vec4f {
    return wireframeClip(projectScene(meshWorld(vertex)));
}
