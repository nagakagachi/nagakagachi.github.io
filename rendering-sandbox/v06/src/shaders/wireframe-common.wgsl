// 全モデルの線表示で共通の深度補正とHDR出力を使う。深度バッファには書き込まない。
fn wireframeClip(position:vec4f)->vec4f {
    var clip=position;
    clip.z += clip.w * 0.000001;
    return clip;
}
@fragment fn wireframeFragment()->@location(0) vec4f {
    return vec4f(preExposeRadiance(vec3f(0.04,0.055,0.065),cameraFrame),1.0);
}
