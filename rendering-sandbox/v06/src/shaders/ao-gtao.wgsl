// GTAOの解析積分。原論文とXeGTAOの参照・通知はTHIRD_PARTY.md。
fn horizon(cell: vec2i, f: AoFrame, low: f32) -> f32 {
    let sample=aoSample(cell,f.center);
    if (!sample.valid || dot(f.normal,sample.delta)<=0.0) { return low; }
    let distance=length(sample.delta);
    if (distance<1e-6) { return low; }
    let radius=params.projection.w;
    let weight=1.0-smoothstep(radius*(1.0-evaluation.effect.x),radius,distance);
    return mix(low,clamp(dot(sample.delta/distance,f.view),-1.0,1.0),weight);
}
fn arc(h: f32, n: f32, cosN: f32) -> f32 { return (cosN+2.0*h*sin(n)-cos(2.0*h-n))*0.25; }
@compute @workgroup_size(8,8)
fn gtaoMain(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy>=params.extent.zw)) { return; }
    let cell=vec2i(id.xy);let z=textureLoad(depths,cell,0).x;
    if (z<=0.0) { textureStore(result,cell,vec4f(1)); return; }
    let f=aoFrame(cell,z);
    let pixelSize=2.0*params.projection.x*z/f32(params.extent.x)*f32(params.flags.w);
    if (params.projection.w/max(pixelSize,1e-6)<1.0) { textureStore(result,cell,vec4f(1)); return; }
    var visibility=0.0;
    for (var slice=0u;slice<evaluation.counts.x;slice++) {
        let s=aoSlice(f,slice);
        if (s.magnitude<1e-6) { continue; }
        let lowPositive=cos(s.angle+1.57079632679);let lowNegative=cos(s.angle-1.57079632679);
        var positive=lowPositive;var negative=lowNegative;
        for (var step=0u;step<evaluation.counts.y;step++) {
            let offset=aoOffset(s,f,step);
            positive=max(positive,horizon(cell+offset,f,lowPositive));
            negative=max(negative,horizon(cell-offset,f,lowNegative));
        }
        let h0=s.angle+clamp(-acos(clamp(negative,-1.0,1.0))-s.angle,-1.57079632679,1.57079632679);
        let h1=s.angle+clamp(acos(clamp(positive,-1.0,1.0))-s.angle,-1.57079632679,1.57079632679);
        visibility+=s.magnitude*(arc(h0,s.angle,s.cosNormal)+arc(h1,s.angle,s.cosNormal));
    }
    textureStore(result,cell,vec4f(clamp(visibility/f32(evaluation.counts.x),0.0,1.0)));
}
