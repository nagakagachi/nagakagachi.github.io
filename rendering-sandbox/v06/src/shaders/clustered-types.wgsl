struct MeshChunk {
    originStep: vec4f,
    minimum: vec4f,
    maximum: vec4f,
    geometry: vec4u,
    attributes: vec4u,
    offsets: vec4u,
    uvTransform: vec4f,
}
struct MeshConfig { values: vec4u, debug: vec4u }
