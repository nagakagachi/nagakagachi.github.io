use crate::{Config, Group, Result, Vertex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_VERTICES: usize = 256;
const MIN_TRIANGLES: usize = 64;
const MAX_TRIANGLES: usize = 256;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshletBuilder {
    #[default]
    Spatial,
    Flex,
}

/// Meshoptimizerで小クラスタ生成とグループ化を行う。独自の空間分割・併合はしない。
pub fn build(vertices: &[Vertex], indices: &[u32], config: &Config) -> Result<(Vec<Group>, usize)> {
    config.validate()?;
    if indices.is_empty()
        || indices.len() % 3 != 0
        || indices.iter().any(|&i| i as usize >= vertices.len())
    {
        return Err("クラスタ化する三角形の範囲が不正です".into());
    }
    let adapter = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(vertices),
        std::mem::size_of::<Vertex>(),
        0,
    )?;
    let meshlets = match config.meshlet_builder {
        MeshletBuilder::Spatial => meshopt::build_meshlets_spatial(
            indices,
            &adapter,
            MAX_VERTICES,
            MIN_TRIANGLES,
            MAX_TRIANGLES,
            0.5,
        ),
        MeshletBuilder::Flex => meshopt::build_meshlets_flex(
            indices,
            &adapter,
            MAX_VERTICES,
            MIN_TRIANGLES,
            MAX_TRIANGLES,
            0.,
            2.,
        ),
    };
    let references: Vec<u32> = meshlets
        .iter()
        .flat_map(|m| m.vertices.iter().copied())
        .collect();
    let counts: Vec<u32> = meshlets.iter().map(|m| m.vertices.len() as u32).collect();
    let mut partition = vec![0; meshlets.len()];
    let count = meshopt::partition_clusters_with_positions(
        &mut partition,
        &references,
        &counts,
        &adapter,
        config.target_meshlets,
    );
    let mut groups: Vec<Group> = (0..count)
        .map(|_| Group {
            material_slot: 0,
            vertices: Vec::new(),
            indices: Vec::new(),
        })
        .collect();
    let mut maps: Vec<HashMap<u32, u32>> = (0..count).map(|_| HashMap::new()).collect();
    for (id, meshlet) in meshlets.iter().enumerate() {
        let group = &mut groups[partition[id] as usize];
        let map = &mut maps[partition[id] as usize];
        for &local in meshlet.triangles {
            let index = meshlet.vertices[local as usize];
            let next = group.vertices.len() as u32;
            let value = *map.entry(index).or_insert_with(|| {
                group.vertices.push(vertices[index as usize]);
                next
            });
            group.indices.push(value);
        }
    }
    // target + target/3個、各256頂点。target<=192なら理論上も65536頂点以下。
    // 実際の個数も再確認し、ライブラリの変更時にもu16への切り詰めを許さない。
    if groups
        .iter()
        .any(|g| g.vertices.len() > 65536 || g.indices.iter().any(|&i| i > u16::MAX as u32))
    {
        return Err("グループ化の結果が16bitインデックスの範囲を超えています".into());
    }
    if groups.iter().map(|g| g.indices.len()).sum::<usize>() != indices.len() {
        return Err("グループ化の前後で三角形数が一致しません".into());
    }
    Ok((groups, meshlets.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_triangles_are_grouped_without_losing_geometry() {
        let mut vertices = Vec::new();
        for i in 0..1000 {
            let x = (i % 50) as f32;
            let y = (i / 50) as f32;
            for p in [[x, y, 0.], [x + 0.4, y, 0.], [x, y + 0.4, 0.]] {
                vertices.push(Vertex {
                    position: p,
                    normal: [0., 0., 1.],
                    ..Default::default()
                });
            }
        }
        let indices: Vec<u32> = (0..vertices.len() as u32).collect();
        for builder in [MeshletBuilder::Spatial, MeshletBuilder::Flex] {
            let config = Config {
                meshlet_builder: builder,
                ..Default::default()
            };
            let (groups, _) = build(&vertices, &indices, &config).unwrap();
            assert!(groups.len() < 10);
            let mut actual = Vec::new();
            for group in &groups {
                assert!(group.vertices.len() <= 65536);
                for tri in group.indices.chunks_exact(3) {
                    actual.push(
                        [tri[0], tri[1], tri[2]]
                            .map(|i| group.vertices[i as usize].position.map(f32::to_bits)),
                    );
                }
            }
            let mut expected: Vec<_> = indices
                .chunks_exact(3)
                .map(|tri| {
                    [tri[0], tri[1], tri[2]]
                        .map(|i| vertices[i as usize].position.map(f32::to_bits))
                })
                .collect();
            actual.sort();
            expected.sort();
            assert_eq!(actual, expected);
        }
    }
    #[test]
    fn rejects_partition_targets_that_cannot_guarantee_u16() {
        assert!(
            Config {
                target_meshlets: 192,
                ..Default::default()
            }
            .validate()
            .is_ok()
        );
        assert!(
            Config {
                target_meshlets: 193,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
}
