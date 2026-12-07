struct WireArgs { indexCount: u32, instanceCount: u32, firstIndex: u32, baseVertex: i32, firstInstance: u32 }
@group(0) @binding(0) var<storage, read> packedIndices: array<u32>;
@group(0) @binding(1) var<storage, read_write> wireIndices: array<u32>;
@group(0) @binding(2) var<storage, read> meshArgs: array<WireArgs>;
@group(0) @binding(3) var<storage, read_write> wireArgs: array<WireArgs>;
fn readIndex(index: u32) -> u32 {
    return (packedIndices[index >> 1u] >> ((index & 1u) * 16u)) & 65535u;
}
@compute @workgroup_size(64)
fn buildWire(@builtin(global_invocation_id) id: vec3u) {
    let base = (id.x + id.y * (65535u * 64u)) * 3u;
    if (base + 2u >= arrayLength(&wireIndices)) { return; }
    let a = readIndex(base);
    let b = readIndex(base + 1u);
    let c = readIndex(base + 2u);
    // 1本の辺をu32へ詰めるため、16bitへの競合書き込みやAtomicは不要。
    wireIndices[base] = a | (b << 16u);
    wireIndices[base + 1u] = b | (c << 16u);
    wireIndices[base + 2u] = c | (a << 16u);
}
@compute @workgroup_size(64)
fn updateWireArgs(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= arrayLength(&wireArgs)) { return; }
    let source = meshArgs[id.x];
    wireArgs[id.x] = WireArgs(source.indexCount * 2u, source.instanceCount,
        source.firstIndex * 2u, source.baseVertex, 0u);
}
