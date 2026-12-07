@group(1) @binding(0) var<storage,read_write> capture: CortaoCapture;
@group(1) @binding(1) var<uniform> captureToWorld: mat4x4f;
fn cortaoDebugEmpty(pixel: vec2u) {
    capture.toWorld=captureToWorld;
    capture.info=vec4u(0u);
    capture.pixel=vec4u(pixel,params.extent.zw);
}
fn cortaoDebugBegin(center: vec3f,normal: vec3f,radius: f32,tangent: vec3f,bitangent: vec3f,count: u32) {
    capture.centerRadius=vec4f(center,radius);
    capture.normalVisibility=vec4f(normal,1.0);
    capture.tangent=vec4f(tangent,0.0);
    capture.bitangent=vec4f(bitangent,0.0);
    capture.info=vec4u(count,0u,1u,16u);
}
fn cortaoDebugSample(index: u32,probe: CortaoProbe) { capture.samples[index]=probe; }
fn cortaoDebugFinish(bits: u32) {
    capture.info.y=bits;
    capture.normalVisibility.w=1.0-f32(countOneBits(bits))/16.0;
}
// 同じ評価関数を中心の1 invocationだけで実行する。全画素版との計算式の重複を作らない。
@compute @workgroup_size(1)
fn cortaoCapture() { cortaoEvaluate(vec2i(params.extent.zw/2u)); }
