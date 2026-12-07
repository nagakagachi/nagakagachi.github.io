use crate::{COLOR, Config, Loaded, Material, Result, SourceMesh, TANGENT, UV, Vertex};
use std::{collections::BTreeMap, path::Path};

/// 静的FBXをY-up・メートルへ変換し、ノードごとの配置を頂点へ焼き込む。
pub fn load(input: &Path, config: &Config) -> Result<Loaded> {
    let scene = ufbx::load_file(
        input.to_str().ok_or("FBXのパスをUTF-8で表現できません")?,
        ufbx::LoadOpts {
            target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
            target_unit_meters: 1.,
            generate_missing_normals: true,
            ignore_animation: true,
            ..Default::default()
        },
    )
    .map_err(|e| format!("FBXの読み込みに失敗: {e:?}"))?;
    let mut materials: Vec<Material> = scene
        .materials
        .iter()
        .map(|m| {
            let c = if m.pbr.base_color.has_value {
                &m.pbr.base_color
            } else {
                &m.fbx.diffuse_color
            };
            Material {
                name: m.element.name.to_string(),
                albedo: if c.has_value {
                    [
                        c.value_vec4.x as f32,
                        c.value_vec4.y as f32,
                        c.value_vec4.z as f32,
                    ]
                    .map(|v| v.clamp(0., 1.))
                } else {
                    [0.7; 3]
                },
                roughness: if m.pbr.roughness.has_value {
                    (m.pbr.roughness.value_vec4.x as f32).clamp(0., 1.)
                } else {
                    0.8
                },
                metallic: if m.pbr.metalness.has_value {
                    (m.pbr.metalness.value_vec4.x as f32).clamp(0., 1.)
                } else {
                    0.
                },
            }
        })
        .collect();
    materials.push(Material::placeholder("default"));
    let mut warnings = Vec::new();
    if scene
        .meshes
        .iter()
        .any(|m| m.uv_sets.len() > 1 || m.color_sets.len() > 1)
    {
        warnings.push("FBXのUV・カラーは先頭セットだけを保持します".into());
    }
    let mut sources = BTreeMap::<(usize, u32), SourceMesh>::new();
    let mut triangles = 0;
    let mut vertex_count = 0;
    for node in &scene.nodes {
        let Some(mesh) = &node.mesh else { continue };
        if !mesh.skin_deformers.is_empty() || !mesh.blend_deformers.is_empty() {
            return Err(
                format!("{}: スキニング・BlendShapeは未対応です", node.element.name).into(),
            );
        }
        let matrix = &node.geometry_to_world;
        let normal_matrix = ufbx::matrix_for_normals(matrix);
        let reflected = ufbx::matrix_determinant(matrix) < 0.;
        let mut corners = vec![0; mesh.max_face_triangles * 3];
        for (face_index, &face) in mesh.faces.iter().enumerate() {
            let count = ufbx::triangulate_face(&mut corners, mesh, face) as usize * 3;
            if !mesh.vertex_normal.exists {
                return Err(format!("{}: 法線がありません", node.element.name).into());
            }
            let slot = mesh.face_material.get(face_index).copied().unwrap_or(0) as usize;
            let id = node
                .materials
                .get(slot)
                .map(|m| m.element.typed_id as usize)
                .unwrap_or(materials.len() - 1);
            let mask = if mesh.vertex_uv.exists { UV } else { 0 }
                | if mesh.vertex_color.exists { COLOR } else { 0 }
                | if mesh.vertex_tangent.exists && mesh.vertex_bitangent.exists {
                    TANGENT
                } else {
                    0
                };
            let dst = sources.entry((id, mask)).or_default();
            for tri in corners[..count].chunks_exact(3) {
                let order = if reflected {
                    [tri[0], tri[2], tri[1]]
                } else {
                    [tri[0], tri[1], tri[2]]
                };
                for i in order {
                    let p = ufbx::transform_position(matrix, mesh.vertex_position[i as usize]);
                    let n =
                        ufbx::transform_direction(&normal_matrix, mesh.vertex_normal[i as usize]);
                    let length = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
                    let position =
                        [p.x as f32, p.y as f32, p.z as f32].map(|v| v * config.units_to_meters);
                    let normal = [n.x / length, n.y / length, n.z / length].map(|v| v as f32);
                    if position.iter().chain(normal.iter()).any(|v| !v.is_finite()) {
                        return Err("FBXの位置・法線が不正です".into());
                    }
                    dst.indices.push(dst.vertices.len() as u32);
                    let uv = if mask & UV != 0 {
                        let v = mesh.vertex_uv[i as usize];
                        [v.x as f32, v.y as f32]
                    } else {
                        [0.; 2]
                    };
                    let color = if mask & COLOR != 0 {
                        let v = mesh.vertex_color[i as usize];
                        [v.x as f32, v.y as f32, v.z as f32, v.w as f32]
                    } else {
                        [1.; 4]
                    };
                    let mut tangent = [0.; 4];
                    if mask & TANGENT != 0 {
                        let t = ufbx::transform_direction(matrix, mesh.vertex_tangent[i as usize]);
                        let b =
                            ufbx::transform_direction(matrix, mesh.vertex_bitangent[i as usize]);
                        let n = glam::Vec3::from_array(normal);
                        let raw = glam::Vec3::new(t.x as f32, t.y as f32, t.z as f32);
                        let t = (raw - n * n.dot(raw)).normalize_or_zero();
                        let b = glam::Vec3::new(b.x as f32, b.y as f32, b.z as f32);
                        if t.length_squared() < 0.5 || !b.is_finite() || b.length_squared() < 1e-20
                        {
                            return Err("FBXの接線が不正です".into());
                        }
                        tangent = [t.x, t.y, t.z, if n.cross(t).dot(b) < 0. { -1. } else { 1. }];
                    }
                    dst.vertices.push(Vertex {
                        position,
                        normal,
                        uv,
                        color,
                        tangent,
                        mask,
                    });
                    vertex_count += 1;
                }
                triangles += 1;
            }
        }
    }
    warnings.push("FBXの静的形状をY-up・メートルへ変換し、配置を焼き込み。材質定数と割り当てを保持。UV0・カラー0・接線を保持。画像・アニメーションは省略".into());
    Ok((sources, materials, warnings, vertex_count, triangles))
}
