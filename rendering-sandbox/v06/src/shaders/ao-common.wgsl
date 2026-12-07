// View空間はXYが右・上、Zが前。深度はInfinity-far Reversed Zからfp32で復元する。
struct AoParameters {
    projection: vec4f, // tan半画角XY、near、ワールド半径m。
    extent: vec4u, // フル解像度XY、AO解像度ZW。
    filterSettings: vec4f, // フィルタ半径px、面距離m、法線の重み、予約。
    flags: vec4u, // 計算有効、Diffuse適用、可視化、解像度除数。
    forward: vec4f, // 実際のメインビューの前方ベクトル。カリング固定とは独立。
}
fn aoFullPixel(cell: vec2i, p: AoParameters) -> vec2i {
    return min(cell * i32(p.flags.w) + vec2i(i32(p.flags.w / 2u)), vec2i(p.extent.xy) - 1);
}
fn aoPosition(cell: vec2i, z: f32, p: AoParameters) -> vec3f {
    let uv = (vec2f(aoFullPixel(cell, p)) + 0.5) / vec2f(p.extent.xy);
    return vec3f((uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0)) * p.projection.xy * z, z);
}
fn aoSafeNormal(v: vec3f) -> vec3f { return v * inverseSqrt(max(dot(v,v), 1e-20)); }
