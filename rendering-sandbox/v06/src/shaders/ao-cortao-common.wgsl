// CORTAO v1.0.3（Daniel Isheden、MIT）のWGSL移植。通知全文はTHIRD_PARTY.md。
// 参照版と同じ10bit法線をfp32深度の仮数下位へ格納する。
fn cortaoHash(n: u32) -> u32 { return n * (n ^ (n >> 15u)); }
fn cortaoSeed(p: vec2u) -> u32 { let q=p*vec2u(1597334677u,3812015801u); return q.x^q.y; }
fn cortaoPack(z: f32, normal: vec3f, pixel: vec2u) -> u32 {
    if (z<=0.0) { return 0u; }
    let seed=cortaoHash(cortaoSeed(pixel)+0x9e3779b9u);
    let dither=vec2f(vec2u(seed&65535u,seed>>16u))/65535.0;
    let e=normal.xy*inverseSqrt(max(2.0*normal.z+2.0,1e-8));
    let v=vec2i(floor(e*15.0+dither));
    return (bitcast<u32>(z)&~1023u)|(u32(v.x)&31u)|((u32(v.y)&31u)<<5u);
}
fn cortaoNormal(packed: u32) -> vec3f {
    let v=vec2i(bitcast<i32>(packed<<27u)>>27,bitcast<i32>(packed<<22u)>>27);
    let e=vec2f(v)/15.0;
    let z=max(1.0-dot(e,e),0.0);
    return vec3f(e*(2.0*sqrt(z)),2.0*z-1.0);
}
// Frisvadの基底。参照実装の極での特異点も明示的に処理する。
fn cortaoBasis(n: vec3f) -> mat3x3f {
    if (n.z < -0.99999) { return mat3x3f(vec3f(0,-1,0),vec3f(-1,0,0),n); }
    let a=1.0/(1.0+n.z);let b=n.x*n.y*a;
    return mat3x3f(vec3f(n.x*n.x*a-1.0,b,n.x),vec3f(b,n.y*n.y*a-1.0,n.y),n);
}

// 通常版では記録関数が空になり、詳細取得版だけがこの値をStorageへ出力する。
struct CortaoProbe {
    positionMip: vec4f,
    normalRadius: vec4f,
    directionSlope: vec4f,
    beforeDirection: vec4f,
    mask: vec4u, // 棄却理由、遮蔽ビット、累積、新規に追加したビット。
}
