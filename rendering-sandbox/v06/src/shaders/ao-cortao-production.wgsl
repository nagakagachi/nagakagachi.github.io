// 通常の評価版では詳細記録を持たず、コンパイラが引数の生成ごと除去できる。
fn cortaoDebugEmpty(pixel: vec2u) {}
fn cortaoDebugBegin(center: vec3f,normal: vec3f,radius: f32,tangent: vec3f,bitangent: vec3f,count: u32) {}
fn cortaoDebugSample(index: u32,probe: CortaoProbe) {}
fn cortaoDebugFinish(bits: u32) {}
@compute @workgroup_size(8,8)
fn cortaoMain(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy>=params.extent.zw)) { return; }
    cortaoEvaluate(vec2i(id.xy));
}
