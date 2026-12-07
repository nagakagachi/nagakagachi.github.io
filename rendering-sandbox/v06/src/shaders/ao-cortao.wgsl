// CORTAOの円形遮蔽物・面積保存半径・法線補正と16レイLUTを移植する。
// Bent Normalは生成せず、共通AO経路と同じ可視率だけを出力する。
@group(0) @binding(5) var<storage,read> cortaoLut: array<u32>;
@group(0) @binding(6) var packedDepthNormal: texture_2d<u32>;
fn cortaoLookup(direction: vec3f, radius: f32) -> u32 {
    if (direction.z<=-0.99) { return 0u; }
    let uv=direction.xy*inverseSqrt(8.0*direction.z+8.0)+0.5;
    let coord=min(vec3u(clamp(vec3f(uv,radius*sqrt(0.5)),vec3f(0),vec3f(1))*vec3f(24,24,16)),vec3u(23,23,15));
    let index=(coord.z*24u+coord.y)*24u+coord.x;
    return (cortaoLut[index/2u]>>((index&1u)*16u))&65535u;
}
fn cortaoPacked(uv: vec2f, mip: f32) -> u32 {
    if (any(uv<vec2f(0)) || any(uv>=vec2f(1))) { return 0u; }
    // 参照版のPoint/MipPointと同じ最近傍選択。整数ビット列を補間しない。
    let level=i32(clamp(floor(mip+0.5),0.0,f32(textureNumLevels(packedDepthNormal)-1u)));
    let cell=min(vec2u(uv*vec2f(textureDimensions(packedDepthNormal,level))),textureDimensions(packedDepthNormal,level)-1u);
    return textureLoad(packedDepthNormal,vec2i(cell),level).x;
}
fn cortaoPosition(uv: vec2f, z: f32) -> vec3f {
    return vec3f((uv*vec2f(2,-2)+vec2f(-1,1))*params.projection.xy*z,-z);
}
fn cortaoEvaluate(cell: vec2i) {
    cortaoDebugEmpty(vec2u(cell));
    let uv=(vec2f(cell)+0.5)/vec2f(params.extent.zw);
    let data=cortaoPacked(uv,0.0);
    if (data==0u) { textureStore(result,cell,vec4f(1)); return; }
    let z=bitcast<f32>(data);
    let normal=textureLoad(normals,cell,0).xyz*vec3f(1,1,-1);
    var center=cortaoPosition(uv,z);
    let view=normalize(-center);
    let screenRadius=2.0*params.projection.y*evaluation.effect.y;
    let maxRadius=min(params.projection.w,z*screenRadius/sqrt(screenRadius*screenRadius+1.0));
    let apparent=maxRadius*inverseSqrt(max(z*z-maxRadius*maxRadius,1e-12));
    let circleRadius=apparent*z;
    let baseMip=log2(max(apparent*inverseSqrt(view.z),1e-12))
        +log2(f32(params.extent.w)/(2.0*params.projection.y))+evaluation.effect.z;
    // 参照版の受光法線方向の1画素相当バイアス。
    center+=normal*(params.projection.x/f32(params.extent.z)*sqrt(2.0)*z);
    let seed=cortaoSeed(vec2u(cell));
    let random=vec2u(cortaoHash(seed+0x79b9u),cortaoHash(seed+0x9e37u));
    // 参照のハッシュ系列を固定シードで使う。時間蓄積がないためフレームごとには変えない。
    let angle=select(0.0,f32(random.x)*6.28318530718/4294967295.0,evaluation.counts.z!=0u);
    let dither=select(0.5,f32(random.y)/4294967295.0,evaluation.counts.z!=0u);
    let tangentAngle=select(0.0,f32(random.x^random.y^0x9e3779b9u)*6.28318530718/4294967295.0,evaluation.counts.z!=0u);
    let sampling=cortaoBasis(view);
    var right=sampling[0];let up=sampling[1];
    if ((random.x&1u)==0u && evaluation.counts.z!=0u) { right=-right; }
    let basis=cortaoBasis(normal);
    let tangent=cos(tangentAngle)*basis[0]+sin(tangentAngle)*basis[1];
    let bitangent=cos(tangentAngle)*basis[1]-sin(tangentAngle)*basis[0];
    let worldToTangent=transpose(mat3x3f(tangent,bitangent,normal));
    var rayBits=0u;
    let count=evaluation.counts.x;
    cortaoDebugBegin(center,normal,maxRadius,tangent,bitangent,count);
    for (var i=0u;i<count;i++) {
        let a=f32(i)*2.39996322973;
        let inner=pow(f32(i)/f32(count),1.75);
        let outer=pow(f32(i+1u)/f32(count),1.75);
        let radius=mix(inner,outer,dither);
        let spiral=vec2f(cos(a),sin(a))*radius;
        // sin/cosの並びも参照版のsampleRotationに合わせる。
        let offset=vec2f(sin(angle)*spiral.x+cos(angle)*spiral.y,-cos(angle)*spiral.x+sin(angle)*spiral.y)*circleRadius;
        let projected=center+right*offset.x+up*offset.y;
        var probe: CortaoProbe;
        let mip=clamp(floor(baseMip+log2(outer)+0.5),0.0,f32(textureNumLevels(packedDepthNormal)-1u));
        probe.positionMip=vec4f(projected,mip);
        probe.mask=vec4u(5u,0u,rayBits,0u);
        if (projected.z>=0.0) { cortaoDebugSample(i,probe); continue; }
        let sampleUV=projected.xy/(-projected.z)/params.projection.xy*vec2f(0.5,-0.5)+0.5;
        let packed=cortaoPacked(sampleUV,baseMip+log2(outer));
        if (packed==0u) {
            probe.mask.x=select(2u,1u,any(sampleUV<vec2f(0)) || any(sampleUV>=vec2f(1)));
            cortaoDebugSample(i,probe); continue;
        }
        let samplePosition=cortaoPosition(sampleUV,bitcast<f32>(packed));
        probe.positionMip=vec4f(samplePosition,mip);
        probe.normalRadius=vec4f(cortaoNormal(packed),0.0);
        let delta=samplePosition-center;
        let distanceSquared=dot(delta,delta);
        if (distanceSquared>=maxRadius*maxRadius || distanceSquared<1e-12 || dot(delta,normal)<=0.0) {
            probe.mask.x=select(3u,4u,dot(delta,normal)<=0.0);
            if (distanceSquared<1e-12) { probe.mask.x=6u; }
            cortaoDebugSample(i,probe); continue;
        }
        let inverseLength=inverseSqrt(distanceSquared);
        var direction=delta*inverseLength;
        probe.beforeDirection=vec4f(direction,0.0);
        let sampleNormal=cortaoNormal(packed);
        let slope=inverseSqrt(max(dot(sampleNormal,view),1.0/evaluation.effect.x));
        var occluderRadius=maxRadius*sqrt(outer*outer-inner*inner)*slope*inverseLength;
        if (dot(sampleNormal,direction)<evaluation.extra.x) {
            let adjustment=-occluderRadius/max(1.0-occluderRadius*occluderRadius*0.5,0.000001);
            direction=normalize(sampleNormal*adjustment+direction);
        } else {
            occluderRadius*=mix(1.0,slope,evaluation.extra.y);
        }
        let bits=cortaoLookup(worldToTangent*direction,occluderRadius);
        probe.mask=vec4u(0u,bits,rayBits|bits,bits&~rayBits);
        probe.normalRadius=vec4f(sampleNormal,occluderRadius);
        probe.directionSlope=vec4f(direction,slope);
        cortaoDebugSample(i,probe);
        rayBits|=bits;
    }
    cortaoDebugFinish(rayBits);
    textureStore(result,cell,vec4f(1.0-f32(countOneBits(rayBits))/16.0));
}
