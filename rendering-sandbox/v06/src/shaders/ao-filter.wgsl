@group(0) @binding(0) var<uniform> params: AoParameters;
@group(0) @binding(1) var depths: texture_2d<f32>;
@group(0) @binding(2) var normals: texture_2d<f32>;
@group(0) @binding(3) var raw: texture_2d<f32>;
@group(0) @binding(4) var result: texture_storage_2d<r32float,write>;
@compute @workgroup_size(8,8)
fn filterMain(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy>=params.extent.zw)) { return; }
    let cell=vec2i(id.xy);
    let z=textureLoad(depths,cell,0).x;
    let radius=i32(params.filterSettings.x);
    if (radius==0 || z<=0.0) { textureStore(result,cell,vec4f(textureLoad(raw,cell,0).x)); return; }
    let p=aoPosition(cell,z,params);
    let n=textureLoad(normals,cell,0).xyz;
    var sum=0.0;var total=0.0;
    for (var y=-radius;y<=radius;y++) { for (var x=-radius;x<=radius;x++) {
        let sampleCell=cell+vec2i(x,y);
        if (any(sampleCell<vec2i(0)) || any(sampleCell>=vec2i(params.extent.zw))) { continue; }
        let sampleZ=textureLoad(depths,sampleCell,0).x;
        if (sampleZ<=0.0) { continue; }
        let sampleN=textureLoad(normals,sampleCell,0).xyz;
        // 面上の距離で判定し、斜面を単なるZ差として切らない。
        let planeDistance=abs(dot(aoPosition(sampleCell,sampleZ,params)-p,n));
        let weight=exp(-f32(x*x+y*y)/max(f32(radius*radius),1.0))*exp(-planeDistance/max(params.filterSettings.y,0.001))*pow(max(dot(n,sampleN),0.0),params.filterSettings.z);
        sum+=textureLoad(raw,sampleCell,0).x*weight; total+=weight;
    }}
    textureStore(result,cell,vec4f(sum/max(total,1e-8)));
}
