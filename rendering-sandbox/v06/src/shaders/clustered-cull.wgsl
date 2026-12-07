struct MeshArgs { indexCount: u32, instanceCount: u32, firstIndex: u32, baseVertex: i32, firstInstance: u32 }
@group(0) @binding(1) var<storage, read> chunks: array<MeshChunk>;
@group(0) @binding(2) var<storage, read_write> args: array<MeshArgs>;
@group(0) @binding(3) var<uniform> config: MeshConfig;
@group(0) @binding(4) var<storage, read> modelOffset: vec4f;
@compute @workgroup_size(64)
fn cullMesh(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= arrayLength(&chunks)) { return; }
    let chunk = chunks[id.x];
    let center = (chunk.minimum.xyz + chunk.maximum.xyz) * 0.5 + modelOffset.xyz;
    let extent = (chunk.maximum.xyz - chunk.minimum.xyz) * 0.5;
    // 指定クラスタの抽出も全ビューに適用し、非表示クラスタの影を残さない。
    var visible = config.values.w == 0u || id.x + 1u == config.values.w;
    if (config.values.z != 0u) {
        for (var p = 0u; p < 6u; p++) {
            let plane = scene.planes[p];
            visible = visible && dot(plane.xyz, center) + plane.w + dot(abs(plane.xyz), extent) >= 0.0;
        }
        if (scene.shadowCasterVolumeInfo.y != 0u) {
            for (var p = 0u; p < scene.shadowCasterVolumeInfo.x; p++) {
                let plane = scene.shadowCasterVolumePlanes[p];
                visible = visible && dot(plane.xyz, center) + plane.w + dot(abs(plane.xyz), extent) >= 0.0;
            }
        }
    }
    // 各laneが専用の引数へ書くので、グローバルAtomicも可視IDリストも不要。
    args[id.x] = MeshArgs(chunk.geometry.z, select(0u, 1u, visible), chunk.geometry.y, i32(id.x << 16u), 0u);
}
