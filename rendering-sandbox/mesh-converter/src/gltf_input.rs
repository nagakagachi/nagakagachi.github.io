use crate::{COLOR, Config, Loaded, Material, Result, SourceMesh, TANGENT, UV, Vertex};
use glam::{Mat3, Mat4, Vec3};
use std::{collections::BTreeMap, path::Path};

/// glTF/GLBの既定シーンを静的形状へ焼き込む。材質定数と割り当てを保持し、画像は読み込まない。
pub fn load(input: &Path, config: &Config) -> Result<Loaded> {
    let source = gltf::Gltf::open(input)?;
    for extension in source.document.extensions_required() {
        if extension != "KHR_texture_transform" {
            return Err(format!("必須glTF拡張は未対応です: {extension}").into());
        }
    }
    let root = input.parent().unwrap_or(Path::new("."));
    let buffers = gltf::import_buffers(&source.document, Some(root), source.blob)?;
    let mut materials: Vec<Material> = source
        .document
        .materials()
        .map(|m| {
            let p = m.pbr_metallic_roughness();
            let c = p.base_color_factor();
            Material {
                name: m.name().unwrap_or("material").into(),
                albedo: [c[0], c[1], c[2]],
                roughness: p.roughness_factor(),
                metallic: p.metallic_factor(),
            }
        })
        .collect();
    materials.push(Material::placeholder("default"));
    let mut warnings = Vec::new();
    if source.document.meshes().any(|m|m.primitives().any(|p|p.attributes().any(|(semantic,_)|matches!(semantic,gltf::Semantic::TexCoords(n)|gltf::Semantic::Colors(n) if n>0)))) {warnings.push("UVと頂点カラーはセット0だけを保持し、追加セットを省略します".into());}
    let scene = source
        .document
        .default_scene()
        .or_else(|| source.document.scenes().next())
        .ok_or("glTFにシーンがありません")?;
    if source.document.scenes().len() > 1 {
        warnings.push("既定シーンだけを変換します（既定がなければ先頭）".into());
    }
    if source.document.animations().len() > 0 {
        warnings.push("アニメーションは評価せず初期姿勢を使用します".into());
    }
    let mut sources = BTreeMap::new();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    for node in scene.nodes() {
        visit(
            node,
            Mat4::IDENTITY,
            &buffers,
            materials.len() - 1,
            &mut sources,
            config,
            &mut vertices,
            &mut triangles,
            0,
        )?;
    }
    warnings.push(
        "glTFの材質定数と割り当てを保持、画像を除外、UV0・カラー0・接線を保持。ノード変換をジオメトリへ焼き込み".into(),
    );
    Ok((sources, materials, warnings, vertices, triangles))
}

#[allow(clippy::too_many_arguments)]
fn visit(
    node: gltf::Node<'_>,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    default_material: usize,
    sources: &mut BTreeMap<(usize, u32), SourceMesh>,
    config: &Config,
    vertex_count: &mut usize,
    triangle_count: &mut usize,
    depth: usize,
) -> Result<()> {
    if depth > 128 {
        return Err("glTFノード階層が深すぎます".into());
    }
    if node.skin().is_some() {
        return Err("スキニングは未対応です".into());
    }
    let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    let normal_matrix = Mat3::from_mat4(world).inverse().transpose();
    if !world.is_finite() || !normal_matrix.is_finite() {
        return Err("glTFの変換行列が不正です".into());
    }
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            if primitive.morph_targets().len() > 0 {
                return Err("MorphTargetは未対応です".into());
            }
            let reader = primitive.reader(|b| Some(&buffers[b.index()].0));
            let positions: Vec<[f32; 3]> = reader
                .read_positions()
                .ok_or("POSITIONがありません")?
                .collect();
            let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(Iterator::collect);
            let uvs = reader
                .read_tex_coords(0)
                .map(|v| v.into_f32().collect::<Vec<_>>());
            let colors = reader
                .read_colors(0)
                .map(|v| v.into_rgba_f32().collect::<Vec<_>>());
            let tangents = reader.read_tangents().map(|v| v.collect::<Vec<_>>());
            let mask = if uvs.is_some() { UV } else { 0 }
                | if colors.is_some() { COLOR } else { 0 }
                | if tangents.is_some() { TANGENT } else { 0 };
            if uvs.as_ref().is_some_and(|v| v.len() != positions.len())
                || colors.as_ref().is_some_and(|v| v.len() != positions.len())
                || tangents
                    .as_ref()
                    .is_some_and(|v| v.len() != positions.len())
            {
                return Err("glTFの頂点属性数が一致しません".into());
            }
            let indices: Vec<u32> = reader
                .read_indices()
                .map(|i| i.into_u32().collect())
                .unwrap_or_else(|| (0..positions.len() as u32).collect());
            let tris = triangles(&indices, primitive.mode())?;
            let id = primitive.material().index().unwrap_or(default_material);
            let dst = sources.entry((id, mask)).or_default();
            for mut tri in tris {
                if tri[0] == tri[1] || tri[1] == tri[2] || tri[2] == tri[0] {
                    continue;
                }
                if tri.iter().any(|&i| i as usize >= positions.len()) {
                    return Err("glTFのインデックスが頂点範囲外です".into());
                }
                if world.determinant() < 0. {
                    tri.swap(1, 2);
                }
                let points = tri.map(|i| {
                    world.transform_point3(Vec3::from_array(positions[i as usize]))
                        * config.units_to_meters
                });
                let flat = (points[1] - points[0])
                    .cross(points[2] - points[0])
                    .normalize_or_zero();
                for corner in 0..3 {
                    let i = tri[corner] as usize;
                    let normal = if let Some(n) = &normals {
                        normal_matrix
                            .mul_vec3(Vec3::from_array(*n.get(i).ok_or("法線数が不足しています")?))
                            .normalize_or_zero()
                    } else {
                        flat
                    };
                    let position = points[corner].to_array();
                    if !points[corner].is_finite()
                        || !normal.is_finite()
                        || normal.length_squared() < 0.5
                    {
                        return Err("glTFの位置・法線が不正です（縮退三角形を含む）".into());
                    }
                    let mut tangent = [0.; 4];
                    if let Some(values) = &tangents {
                        let t = values[i];
                        let raw = world.transform_vector3(Vec3::new(t[0], t[1], t[2]));
                        let direction = (raw - normal * normal.dot(raw)).normalize_or_zero();
                        if direction.length_squared() < 0.5 || (t[3] != 1. && t[3] != -1.) {
                            return Err("glTFの接線が不正です".into());
                        }
                        tangent = [
                            direction.x,
                            direction.y,
                            direction.z,
                            t[3] * if world.determinant() < 0. { -1. } else { 1. },
                        ];
                    }
                    dst.indices.push(dst.vertices.len() as u32);
                    dst.vertices.push(Vertex {
                        position,
                        normal: normal.to_array(),
                        uv: uvs.as_ref().map(|v| v[i]).unwrap_or([0.; 2]),
                        color: colors.as_ref().map(|v| v[i]).unwrap_or([1.; 4]),
                        tangent,
                        mask,
                    });
                    *vertex_count += 1;
                }
                *triangle_count += 1;
            }
        }
    }
    for child in node.children() {
        visit(
            child,
            world,
            buffers,
            default_material,
            sources,
            config,
            vertex_count,
            triangle_count,
            depth + 1,
        )?;
    }
    Ok(())
}
fn triangles(indices: &[u32], mode: gltf::mesh::Mode) -> Result<Vec<[u32; 3]>> {
    use gltf::mesh::Mode;
    match mode {
        Mode::Triangles if indices.len() % 3 == 0 => Ok(indices
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect()),
        Mode::TriangleStrip => Ok((2..indices.len())
            .map(|i| {
                if i % 2 == 0 {
                    [indices[i - 2], indices[i - 1], indices[i]]
                } else {
                    [indices[i - 1], indices[i - 2], indices[i]]
                }
            })
            .collect()),
        Mode::TriangleFan => Ok((2..indices.len())
            .map(|i| [indices[0], indices[i - 1], indices[i]])
            .collect()),
        _ => Err("三角形以外のglTF Primitive、または不正なインデックス数は未対応です".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_winding() {
        assert_eq!(
            triangles(&[0, 1, 2, 3], gltf::mesh::Mode::TriangleStrip).unwrap(),
            vec![[0, 1, 2], [2, 1, 3]]
        );
    }
}
