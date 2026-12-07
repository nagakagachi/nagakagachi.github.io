// TherrienらのVisibility Bitmask AOを参照した独立実装。間接反射光は扱わない。
// 等角セクターの占有率をpopcountで求める近似。GTAOのcos重み付き積分とは異なる。
fn lowBits(count: u32) -> u32 {
    // WGSLの32bit幅シフトは意図通りにならないため、全ビットを明示する。
    if (count>=32u) { return 0xffffffffu; }
    return (1u<<count)-1u;
}
fn sectorMask(low: f32, high: f32, sectors: u32) -> u32 {
    let lo=clamp(low,0.0,1.0);let hi=clamp(high,0.0,1.0);
    if (hi<=lo) { return 0u; }
    // 区間が触れたセクターを保守的に記録。空区間・端点・32bit全域を区別する。
    let begin=min(u32(floor(lo*f32(sectors))),sectors);
    let end=min(u32(ceil(hi*f32(sectors))),sectors);
    return lowBits(end)&~lowBits(begin);
}
fn sampleMask(cell: vec2i, f: AoFrame, s: AoSlice) -> u32 {
    let sample=aoSample(cell,f.center);
    if (!sample.valid || dot(sample.delta,sample.delta)>params.projection.w*params.projection.w) { return 0u; }
    var front=sample.delta;
    var back=front-f.view*evaluation.effect.x;
    let frontHeight=dot(f.normal,front);let backHeight=dot(f.normal,back);
    // 実際の受光半球の外にある部分を先に切り、画素丸めによる偽遮蔽を防ぐ。
    if (frontHeight<=0.0 && backHeight<=0.0) { return 0u; }
    if (frontHeight*backHeight<0.0) {
        let intersection=mix(front,back,frontHeight/(frontHeight-backHeight));
        if (frontHeight<0.0) { front=intersection; } else { back=intersection; }
    }
    // 有限厚みの前面と背面を同じ断面へ写す。符号付き角度なので両側を共通に処理できる。
    let a=atan2(dot(front,s.tangent),dot(front,f.view));
    let b=atan2(dot(back,s.tangent),dot(back,f.view));
    let low=(min(a,b)-s.angle+1.57079632679)/3.14159265359;
    let high=(max(a,b)-s.angle+1.57079632679)/3.14159265359;
    return sectorMask(low,high,evaluation.counts.w);
}
@compute @workgroup_size(8,8)
fn visibilityBitmaskMain(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy>=params.extent.zw)) { return; }
    let cell=vec2i(id.xy);let z=textureLoad(depths,cell,0).x;
    if (z<=0.0 || evaluation.effect.x<=0.0) { textureStore(result,cell,vec4f(1)); return; }
    let f=aoFrame(cell,z);
    var visibility=0.0;
    for(var slice=0u;slice<evaluation.counts.x;slice++) {
        let s=aoSlice(f,slice);
        var mask=0u;
        for(var step=0u;step<evaluation.counts.y;step++) {
            let offset=aoOffset(s,f,step);
            mask|=sampleMask(cell+offset,f,s);
            mask|=sampleMask(cell-offset,f,s);
        }
        visibility+=1.0-f32(countOneBits(mask))/f32(evaluation.counts.w);
    }
    textureStore(result,cell,vec4f(visibility/f32(evaluation.counts.x)));
}
