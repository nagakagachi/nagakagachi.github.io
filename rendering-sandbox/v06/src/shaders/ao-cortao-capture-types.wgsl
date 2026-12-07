struct CortaoCapture {
    toWorld: mat4x4f,
    centerRadius: vec4f,
    normalVisibility: vec4f,
    tangent: vec4f,
    bitangent: vec4f,
    info: vec4u, // サンプル数、遮蔽ビット、有効、レイ数。
    pixel: vec4u, // AO画素XY、取得時のAO解像度。
    samples: array<CortaoProbe,64>,
}
