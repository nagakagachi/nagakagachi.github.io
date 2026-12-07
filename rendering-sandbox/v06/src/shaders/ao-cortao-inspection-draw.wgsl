// 深度はメインビューのReversed Z。隠れたデバッグ線を薄くし、立体関係を残す。
struct InspectionDraw { viewProjection: mat4x4f, viewport: vec4f, flags: vec4u }
@group(0) @binding(0) var<storage,read> capture: CortaoCapture;
@group(0) @binding(1) var<uniform> draw: InspectionDraw;
@group(0) @binding(2) var sceneDepth: texture_depth_2d;
struct InspectionVertex {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
    @location(1) @interpolate(flat) screenSpace: u32,
}
fn inspectionVertex(p: vec3f,color: vec4f) -> InspectionVertex {
    return InspectionVertex(draw.viewProjection*capture.toWorld*vec4f(p,1.0),color,0u);
}
fn invisibleVertex() -> InspectionVertex { return InspectionVertex(vec4f(2,2,2,1),vec4f(0),1u); }
fn selectedSample(index: u32) -> bool { return draw.flags.x==0u || draw.flags.x==index+1u; }
fn sampleColor(index: u32) -> vec4f {
    let status=capture.samples[index].mask.x;
    var color=vec4f(0.05,0.75,1.0,0.85);
    if (status!=0u) { color=vec4f(1.0,0.45,0.1,0.65); }
    if (!selectedSample(index)) { color.a*=0.15; }
    return color;
}
fn hemispherePoint(phi: f32,theta: f32) -> vec3f {
    return (capture.tangent.xyz*cos(phi)+capture.bitangent.xyz*sin(phi))*sin(theta)+capture.normalVisibility.xyz*cos(theta);
}
fn capPoint(sample: CortaoProbe,phi: f32) -> vec3f {
    let direction=sample.directionSlope.xyz;
    let basis=cortaoBasis(direction);
    let cosine=max(0.0,1.0-sample.normalRadius.w*sample.normalRadius.w*0.5);
    return direction*cosine+(basis[0]*cos(phi)+basis[1]*sin(phi))*sqrt(max(0.0,1.0-cosine*cosine));
}
@vertex fn inspectionLines(@builtin(vertex_index) vertex: u32) -> InspectionVertex {
    let center=capture.centerRadius.xyz;
    let radius=capture.centerRadius.w*draw.viewport.z;
    // ライブ取得中だけ画面中央へ照準を表示する。フリーズ後の目印は3Dの受光点。
    if (vertex<4u) {
        if (draw.flags.z!=0u) { return invisibleVertex(); }
        let axis=vertex/2u;let sign=select(-1.0,1.0,(vertex&1u)!=0u);
        let offset=select(vec2f(sign*7.0,0),vec2f(0,sign*7.0),axis==1u)*2.0/draw.viewport.xy;
        return InspectionVertex(vec4f(offset,0.5,1),vec4f(1,0,0.7,1),1u);
    }
    if (capture.info.z==0u) { return invisibleVertex(); }
    let endpoint=f32(vertex&1u);
    if (vertex<36u) {
        let ray=(vertex-4u)/2u;
        let a=f32(ray)*2.39996322973;let r=sqrt((f32(ray)+0.5)/16.0);
        let direction=capture.tangent.xyz*(cos(a)*r)+capture.bitangent.xyz*(sin(a)*r)+capture.normalVisibility.xyz*sqrt(1.0-r*r);
        var color=select(vec4f(0.05,0.9,0.15,1),vec4f(1,0.1,0.05,1),(capture.info.y&(1u<<ray))!=0u);
        if (draw.flags.x!=0u) {
            let bits=capture.samples[draw.flags.x-1u].mask.y;
            if ((bits&(1u<<ray))!=0u) { color=vec4f(1,0.8,0,1); } else { color.a=0.2; }
        }
        return inspectionVertex(center+direction*radius*endpoint,color);
    }
    if (vertex<38u) { return inspectionVertex(center+capture.normalVisibility.xyz*radius*1.2*endpoint,vec4f(1,0.5,0,1)); }
    if (vertex<550u) {
        if ((draw.flags.y&1u)==0u) { return invisibleVertex(); }
        let k=vertex-38u;var phi=0.0;var theta=0.0;
        if (k<256u) {
            let ring=k/64u;phi=f32((k%64u)/2u+(k&1u))*6.28318530718/32.0;
            theta=f32(ring+1u)*1.57079632679/4.0;
        } else {
            let j=k-256u;phi=f32(j/32u)*6.28318530718/8.0;
            theta=f32((j%32u)/2u+(j&1u))*1.57079632679/16.0;
        }
        return inspectionVertex(center+hemispherePoint(phi,theta)*radius,vec4f(0.2,0.7,1,0.35));
    }
    if (vertex<934u) {
        if ((draw.flags.y&2u)==0u) { return invisibleVertex(); }
        let k=vertex-550u;let index=k/6u;
        if (index>=capture.info.x) { return invisibleVertex(); }
        let sample=capture.samples[index];let status=sample.mask.x;
        if (status==1u || status==2u || status==5u || (status!=0u && (draw.flags.y&16u)==0u)) { return invisibleVertex(); }
        let axis=(k%6u)/2u;
        let offset=vec3f(select(0.0,1.0,axis==0u),select(0.0,1.0,axis==1u),select(0.0,1.0,axis==2u))*select(-1.0,1.0,(k&1u)!=0u)*radius*0.025;
        return inspectionVertex(sample.positionMip.xyz+offset,sampleColor(index));
    }
    if (vertex<1318u) {
        let k=vertex-934u;let category=k/128u;let index=(k%128u)/2u;
        if (index>=capture.info.x || !selectedSample(index)) { return invisibleVertex(); }
        let sample=capture.samples[index];
        if (sample.mask.x!=0u) { return invisibleVertex(); }
        if (category==0u) {
            if ((draw.flags.y&2u)==0u) { return invisibleVertex(); }
            return inspectionVertex(mix(center,sample.positionMip.xyz,endpoint),vec4f(0.1,0.65,1,0.25));
        }
        if (category==1u) {
            if ((draw.flags.y&4u)==0u) { return invisibleVertex(); }
            return inspectionVertex(sample.positionMip.xyz+sample.normalRadius.xyz*radius*0.15*endpoint,vec4f(1,0.5,0,0.7));
        }
        if ((draw.flags.y&8u)==0u) { return invisibleVertex(); }
        return inspectionVertex(center+mix(sample.beforeDirection.xyz,sample.directionSlope.xyz,endpoint)*radius,vec4f(0.85,0.1,1,0.85));
    }
    let k=vertex-1318u;let index=k/64u;
    if ((draw.flags.y&32u)==0u || index>=capture.info.x || !selectedSample(index) || capture.samples[index].mask.x!=0u) { return invisibleVertex(); }
    let phi=f32((k%64u)/2u+(k&1u))*6.28318530718/32.0;
    let direction=capPoint(capture.samples[index],phi);
    // 半球の水色と区別し、遮蔽円盤の輪郭を鮮明な黄色で強調する。
    var output=inspectionVertex(center+direction*radius,vec4f(1.0,0.8,0.05,1.0));
    output.screenSpace=2u;
    return output;
}
@vertex fn inspectionFill(@builtin(vertex_index) vertex: u32) -> InspectionVertex {
    if (capture.info.z==0u || draw.flags.x==0u || (draw.flags.y&32u)==0u) { return invisibleVertex(); }
    let index=draw.flags.x-1u;let sample=capture.samples[index];
    if (index>=capture.info.x || sample.mask.x!=0u) { return invisibleVertex(); }
    let corner=vertex%3u;let phi=f32(vertex/3u+select(0u,1u,corner==2u))*6.28318530718/32.0;
    let direction=select(sample.directionSlope.xyz,capPoint(sample,phi),corner!=0u);
    // 塗りは輪郭より控えめにしつつ、明るいサーフェイス上でも円盤を読み取れる濃さにする。
    var output=inspectionVertex(capture.centerRadius.xyz+direction*capture.centerRadius.w*draw.viewport.z,vec4f(1.0,0.55,0.02,0.42));
    output.screenSpace=2u;
    return output;
}
@fragment fn inspectionFragment(input: InspectionVertex) -> @location(0) vec4f {
    var color=input.color;
    if (input.screenSpace!=1u) {
        let pixel=clamp(vec2i(input.position.xy),vec2i(0),vec2i(textureDimensions(sceneDepth))-1);
        let depth=textureLoad(sceneDepth,pixel,0);
        if (input.position.z<depth-max(depth*0.00001,1e-10)) {
            // 円盤は隠れた部分も識別できる下限を設け、通常の線より強く残す。
            color.a*=select(draw.viewport.w,max(draw.viewport.w,0.5),input.screenSpace==2u);
        }
    }
    return color;
}
