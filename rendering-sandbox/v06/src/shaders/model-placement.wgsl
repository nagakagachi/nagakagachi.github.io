struct PlacementParams { anchor: vec4f, shape: vec4f, flags: vec4u }
@group(0) @binding(0) var<uniform> placement: PlacementParams;
@group(0) @binding(1) var<storage, read_write> modelOffset: vec4f;
@compute @workgroup_size(1)
fn placeModel() {
    modelOffset = vec4f(0.0);
    if (placement.flags.y == 0u) { return; }
    // 底面中央をワールドXZ原点に置く。最詳細Height Clipmapと同じ1m格子・FP16値を使う。
    // 原点は格子点なので補間誤差がなく、カメラ移動やClipmap更新でも配置は変化しない。
    let h = proceduralTerrainHeight(vec2f(0.0), placement.flags.x, placement.shape.x, placement.shape.y, 1.0);
    let height = unpack2x16float(pack2x16float(vec2f(h, 0.0))).x;
    modelOffset = vec4f(-placement.anchor.x, height - placement.anchor.y + placement.shape.z, -placement.anchor.z, 0.0);
}
