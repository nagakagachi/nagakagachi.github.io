use bytemuck::{Pod, Zeroable};
use clustered_mesh::{
    COLOR, Chunk, ChunkData, Material, MaterialLibrary, Metadata, Model, TANGENT, UV, VertexLayout,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path, time::Instant};
mod clustering;
mod fbx;
mod gltf_input;
pub use clustering::MeshletBuilder;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub units_to_meters: f32,
    pub target_meshlets: usize,
    pub meshlet_builder: MeshletBuilder,
    pub position_min_exponent: i32,
    pub simplify_ratio: f32,
    pub simplify_error_m: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            units_to_meters: 1.,
            target_meshlets: 32,
            meshlet_builder: MeshletBuilder::Spatial,
            position_min_exponent: -10,
            simplify_ratio: 1.,
            simplify_error_m: 0.005,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    tangent: [f32; 4],
    mask: u32,
}
#[derive(Default)]
struct SourceMesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}
struct Group {
    material_slot: u32,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}
#[derive(Serialize)]
pub struct Report {
    config: Config,
    input_file_bytes: u64,
    source_vertices: usize,
    unique_vertices: usize,
    referenced_vertices: usize,
    source_triangles: usize,
    output_triangles: usize,
    output_vertices: usize,
    meshlets: usize,
    chunks: usize,
    max_chunk_vertices: usize,
    max_chunk_extent_m: f32,
    shared_position_step_m: f32,
    max_position_quantization_error_m: f32,
    max_normal_error_degrees: f32,
    max_simplification_metric: f32,
    packed_geometry_bytes: usize,
    output_file_bytes: usize,
    material_file_bytes: usize,
    total_file_bytes: usize,
    material_count: usize,
    index_bits: u32,
    vertex_duplication_ratio: f64,
    triangles_per_cluster: Distribution,
    extent_per_cluster_m: Distribution,
    aabb_surface_area_sum_m2: f64,
    conversion_seconds: f64,
    warnings: Vec<String>,
}
#[derive(Serialize)]
struct Distribution {
    min: f64,
    p10: f64,
    p50: f64,
    p90: f64,
    p99: f64,
    max: f64,
    mean: f64,
    below_16: usize,
    below_128: usize,
    below_512: usize,
}
impl Distribution {
    fn new(values: impl Iterator<Item = f64>) -> Self {
        let mut v: Vec<_> = values.collect();
        v.sort_by(f64::total_cmp);
        let n = v.len();
        let percentile = |p: f64| {
            v.get(((n.saturating_sub(1)) as f64 * p).round() as usize)
                .copied()
                .unwrap_or(0.)
        };
        Self {
            min: percentile(0.),
            p10: percentile(0.1),
            p50: percentile(0.5),
            p90: percentile(0.9),
            p99: percentile(0.99),
            max: percentile(1.),
            mean: v.iter().sum::<f64>() / n.max(1) as f64,
            below_16: v.iter().filter(|&&x| x < 16.).count(),
            below_128: v.iter().filter(|&&x| x < 128.).count(),
            below_512: v.iter().filter(|&&x| x < 512.).count(),
        }
    }
}
/// CLIとローカル変換サービスから共通利用する、GPUに依存しない変換処理。
pub fn convert(
    input: &Path,
    output: &Path,
    config: Config,
    license: &str,
    overwrite: bool,
) -> Result<Report> {
    config.validate()?;
    if !is_model_path(output) {
        return Err("出力の拡張子は.cmeshまたは.cmesh.zstにしてください".into());
    }
    if !overwrite
        && (output.exists()
            || clustered_mesh::companion_path(&output, "cmeshmat").exists()
            || clustered_mesh::companion_path(&output, "report.json").exists())
    {
        return Err("出力が既にあります。別の保存先か--forceを指定してください".into());
    }
    if license.trim().is_empty() {
        return Err("出典・許諾条件を空にできません".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let start = Instant::now();
    eprintln!("モデルを読み込み: {}", input.display());
    let (sources, materials, warnings, source_vertices, source_triangles) = match input
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("obj") => load_obj(&input, &config)?,
        Some("fbx") => fbx::load(&input, &config)?,
        Some("gltf" | "glb") => gltf_input::load(&input, &config)?,
        _ => return Err("入力はOBJ、FBX、glTF、GLBを指定してください".into()),
    };
    // 同じ元材質の全形状を集約する。入力オブジェクトやセル境界では分断しない。
    let mut all_groups = Vec::new();
    let mut meshlet_total = 0;
    let mut unique_vertices = 0;
    let mut referenced_vertices = 0;
    let mut max_simplification_metric = 0f32;
    for ((slot, _mask), source) in sources {
        let (count, remap) =
            meshopt::generate_vertex_remap(&source.vertices, Some(&source.indices));
        let vertices = meshopt::remap_vertex_buffer(&source.vertices, count, &remap);
        let mut indices =
            meshopt::remap_index_buffer(Some(&source.indices), source.vertices.len(), &remap);
        drop(source);
        unique_vertices += vertices.len();
        let adapter = meshopt::VertexDataAdapter::new(
            bytemuck::cast_slice(&vertices),
            std::mem::size_of::<Vertex>(),
            0,
        )?;
        let mut simplification_metric = 0.;
        if config.simplify_ratio < 1. {
            // 保存する全属性と境界を保護する。UVシームや色・接線の境界を潰さない。
            let attributes: Vec<f32> = vertices
                .iter()
                .flat_map(|v| {
                    v.normal
                        .into_iter()
                        .chain(v.uv)
                        .chain(v.color)
                        .chain(v.tangent)
                })
                .collect();
            indices = meshopt::simplify_with_attributes_and_locks(
                &indices,
                &adapter,
                &attributes,
                &[
                    0.1, 0.1, 0.1, 1., 1., 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1,
                ],
                52,
                &vec![false; vertices.len()],
                ((indices.len() as f32 * config.simplify_ratio) as usize / 3 * 3).max(3),
                config.simplify_error_m,
                meshopt::SimplifyOptions::ErrorAbsolute | meshopt::SimplifyOptions::LockBorder,
                Some(&mut simplification_metric),
            );
        }
        let mut referenced = vec![false; vertices.len()];
        for &index in &indices {
            referenced[index as usize] = true;
        }
        referenced_vertices += referenced.into_iter().filter(|&used| used).count();
        let (mut groups, meshlets) = clustering::build(&vertices, &indices, &config)?;
        for group in &mut groups {
            group.material_slot = slot as u32;
        }
        all_groups.extend(groups);
        meshlet_total += meshlets;
        max_simplification_metric = max_simplification_metric.max(simplification_metric);
        drop(adapter);
        drop(vertices);
        drop(indices);
    }
    let groups = all_groups;
    // 全クラスタで同じUV復元格子を使い、境界の同じUVを同じ値へ復元する。
    let mut uv_min = [f32::INFINITY; 2];
    let mut uv_max = [f32::NEG_INFINITY; 2];
    for v in groups.iter().flat_map(|g| &g.vertices) {
        for x in v
            .position
            .iter()
            .chain(&v.normal)
            .chain(&v.uv)
            .chain(&v.color)
            .chain(&v.tangent)
        {
            if !x.is_finite() {
                return Err("頂点属性に非有限値があります".into());
            }
        }
        if v.mask & COLOR != 0 && v.color.iter().any(|&x| !(0.0..=1.0).contains(&x)) {
            return Err("RGBA8の頂点カラーは0〜1である必要があります（HDRカラー未対応）".into());
        }
        if v.mask & UV != 0 {
            for a in 0..2 {
                uv_min[a] = uv_min[a].min(v.uv[a]);
                uv_max[a] = uv_max[a].max(v.uv[a]);
            }
        }
    }
    if !uv_min[0].is_finite() {
        uv_min = [0.; 2];
        uv_max = [1.; 2];
    }
    let uv_scale = std::array::from_fn(|a| (uv_max[a] - uv_min[a]).max(1e-20));
    let uv_format = if uv_scale.iter().all(|&x| x <= 2.0) {
        1
    } else {
        2
    };
    // すべてのグループで同一の2進格子を使用し、境界の頂点を一致させる。
    let mut exponent = config.position_min_exponent;
    for g in &groups {
        let (min, max) = bounds(&g.vertices);
        exponent = exponent.max(meshopt::compute_position_exponent(
            min,
            max,
            config.position_min_exponent,
            16,
        ));
    }
    let step = 2f32.powi(exponent);
    let mut chunks = Vec::new();
    let mut data = Vec::new();
    let mut max_error = 0f32;
    let mut max_normal_error = 0f32;
    let mut max_extent = 0f32;
    let mut output_triangles = 0;
    let mut output_vertices = 0;
    let mut packed_bytes = 0;
    let mut max_chunk_vertices = 0;
    for mut g in groups {
        meshopt::optimize_vertex_cache_in_place(&mut g.indices, g.vertices.len());
        g.vertices = meshopt::optimize_vertex_fetch(&mut g.indices, &g.vertices);
        let (min, max) = bounds(&g.vertices);
        max_extent = max_extent.max((0..3).map(|a| max[a] - min[a]).fold(0., f32::max));
        let anchor: [i64; 3] = min.map(|v| (v as f64 / step as f64).round() as i64);
        let origin = anchor.map(|v| v as f32 * step);
        let mask = g.vertices[0].mask;
        let layout = VertexLayout::new(
            mask,
            if mask & UV != 0 { uv_format } else { 0 },
            uv_min,
            uv_scale,
        );
        let mut packed = Vec::with_capacity(g.vertices.len() * layout.stride_words as usize);
        let mut qmin = [f32::INFINITY; 3];
        let mut qmax = [f32::NEG_INFINITY; 3];
        for v in &g.vertices {
            let mut q = [0u32; 3];
            let mut square = 0.;
            for a in 0..3 {
                let delta = (v.position[a] as f64 / step as f64).round() as i64 - anchor[a];
                if !(0..=65535).contains(&delta) {
                    return Err("位置の量子化範囲を超えています".into());
                }
                q[a] = delta as u32;
                let restored = origin[a] + q[a] as f32 * step;
                square += (restored - v.position[a]).powi(2);
                qmin[a] = qmin[a].min(restored);
                qmax[a] = qmax[a].max(restored);
            }
            max_error = max_error.max(square.sqrt());
            let oct = clustered_mesh::encode_normal(v.normal);
            let decoded = decode_normal(oct);
            let dot = (0..3)
                .map(|a| decoded[a] * v.normal[a])
                .sum::<f32>()
                .clamp(-1., 1.);
            max_normal_error = max_normal_error.max(dot.acos().to_degrees());
            packed.extend([q[0] | q[1] << 16, q[2] | (oct as u32) << 16]);
            if mask & UV != 0 {
                if layout.uv_format == 1 {
                    let u: [u32; 2] = std::array::from_fn(|a| {
                        (((v.uv[a] - uv_min[a]) / uv_scale[a]).clamp(0., 1.) * 65535.).round()
                            as u32
                    });
                    packed.push(u[0] | u[1] << 16);
                } else {
                    packed.extend(v.uv.map(f32::to_bits));
                }
            }
            if mask & COLOR != 0 {
                let c = v.color.map(|x| (x * 255.).round() as u32);
                packed.push(c[0] | c[1] << 8 | c[2] << 16 | c[3] << 24);
            }
            if mask & TANGENT != 0 {
                packed.push(
                    clustered_mesh::encode_normal([v.tangent[0], v.tangent[1], v.tangent[2]])
                        as u32
                        | u32::from(v.tangent[3] < 0.) << 16,
                );
            }
        }
        output_triangles += g.indices.len() / 3;
        output_vertices += g.vertices.len();
        max_chunk_vertices = max_chunk_vertices.max(g.vertices.len());
        packed_bytes += packed.len() * 4 + g.indices.len() * 2;
        chunks.push(Chunk {
            origin,
            step,
            min: qmin,
            max: qmax,
            material_slot: g.material_slot,
            layout,
            vertex_count: g.vertices.len() as u32,
            index_count: g.indices.len() as u32,
        });
        data.push(ChunkData {
            vertices: packed,
            indices: g
                .indices
                .iter()
                .map(|&i| u16::try_from(i))
                .collect::<std::result::Result<Vec<_>, _>>()?,
        });
    }
    let metadata = Metadata {
        version: 6,
        source: input.file_name().unwrap().to_string_lossy().into(),
        attribution: license.to_owned(),
        license: license.to_owned(),
        modifications: format!(
            "画像を除外、UV0・カラー0・接線を属性マスク付きで保存、元材質ごとにmeshoptimizer {:?} Meshlet生成・目標{}個をpartitionClustersで集約、位置量子化{}m、Oct8法線、形状削減比{}・許容誤差{}m",
            config.meshlet_builder,
            config.target_meshlets,
            step,
            config.simplify_ratio,
            config.simplify_error_m
        ),
        material_count: materials.len() as u32,
        chunks,
    };
    let model = Model {
        metadata,
        chunks: data,
    };
    let raw = clustered_mesh::encode(&model)?;
    let bytes = encode_file(output, &raw)?;
    let library = MaterialLibrary {
        version: 1,
        materials,
    };
    library.validate_model(&model)?;
    let raw_materials = library.encode()?;
    let material_bytes = encode_file(
        &clustered_mesh::companion_path(&output, "cmeshmat"),
        &raw_materials,
    )?;
    // コーデックと形式の往復を実際の出力で検証してから保存する。
    let expanded = clustered_mesh::decode_file(
        &output.to_string_lossy(),
        &bytes,
        clustered_mesh::MAX_FILE_BYTES,
    )?;
    let restored = clustered_mesh::decode(&expanded)?;
    let expanded_materials = clustered_mesh::decode_file(
        &clustered_mesh::companion_path(&output, "cmeshmat").to_string_lossy(),
        &material_bytes,
        clustered_mesh::MAX_MATERIAL_BYTES,
    )?;
    MaterialLibrary::decode(&expanded_materials)?.validate_model(&restored)?;
    if restored
        .chunks
        .iter()
        .zip(&model.chunks)
        .any(|(a, b)| a.vertices != b.vertices || a.indices != b.indices)
    {
        return Err("圧縮の往復検証が失敗しました".into());
    }
    let report = Report {
        config,
        input_file_bytes: fs::metadata(&input)?.len(),
        source_vertices,
        unique_vertices,
        referenced_vertices,
        source_triangles,
        output_triangles,
        output_vertices,
        meshlets: meshlet_total,
        chunks: model.chunks.len(),
        max_chunk_vertices,
        max_chunk_extent_m: max_extent,
        shared_position_step_m: step,
        max_position_quantization_error_m: max_error,
        max_simplification_metric,
        max_normal_error_degrees: max_normal_error,
        packed_geometry_bytes: packed_bytes,
        output_file_bytes: bytes.len(),
        material_file_bytes: material_bytes.len(),
        total_file_bytes: bytes.len() + material_bytes.len(),
        material_count: library.materials.len(),
        index_bits: 16,
        vertex_duplication_ratio: output_vertices as f64 / referenced_vertices.max(1) as f64,
        triangles_per_cluster: Distribution::new(
            model
                .metadata
                .chunks
                .iter()
                .map(|c| (c.index_count / 3) as f64),
        ),
        extent_per_cluster_m: Distribution::new(model.metadata.chunks.iter().map(|c| {
            (0..3)
                .map(|a| (c.max[a] - c.min[a]) as f64)
                .fold(0., f64::max)
        })),
        aabb_surface_area_sum_m2: model
            .metadata
            .chunks
            .iter()
            .map(|c| {
                let e: [f64; 3] = std::array::from_fn(|a| (c.max[a] - c.min[a]) as f64);
                2. * (e[0] * e[1] + e[1] * e[2] + e[2] * e[0])
            })
            .sum(),
        conversion_seconds: start.elapsed().as_secs_f64(),
        warnings,
    };
    // 変換・往復検証が終わるまでは既存の成果物を変更しない。
    write_output(
        &clustered_mesh::companion_path(&output, "cmeshmat"),
        &material_bytes,
        overwrite,
    )?;
    write_output(output, &bytes, overwrite)?;
    write_output(
        &clustered_mesh::companion_path(&output, "report.json"),
        &serde_json::to_vec_pretty(&report)?,
        overwrite,
    )?;
    Ok(report)
}
pub fn is_model_path(path: &Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    name.ends_with(".cmesh") || name.ends_with(".cmesh.zst")
}

/// 配布用の圧縮は外側の拡張子だけで指定し、モデル形式と分離する。
fn encode_file(path: &Path, raw: &[u8]) -> Result<Vec<u8>> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zst"))
    {
        let mut compressor = zstd::bulk::Compressor::new(9)?;
        compressor.include_checksum(true)?;
        Ok(compressor.compress(raw)?)
    } else {
        Ok(raw.to_vec())
    }
}

fn write_output(path: &Path, bytes: &[u8], overwrite: bool) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    if overwrite {
        tmp.persist(path)?;
    } else {
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if !self.units_to_meters.is_finite()
            || self.units_to_meters <= 0.
            || !(1..=192).contains(&self.target_meshlets)
            || !(-20..=0).contains(&self.position_min_exponent)
            || !(0.01..=1.).contains(&self.simplify_ratio)
            || !self.simplify_error_m.is_finite()
            || self.simplify_error_m < 0.
        {
            return Err("変換設定の範囲が不正です".into());
        }
        Ok(())
    }
}
/// 指定された文字コードだけで読む。自動判定や不正文字の置換は行わない。
pub fn read_license(path: &Path, encoding: &str) -> Result<String> {
    let bytes = fs::read(path)?;
    match encoding {
        "utf-8" => Ok(String::from_utf8(bytes).map_err(
            |_| "ライセンスはUTF-8ではありません。--license-encodingを明示してください",
        )?),
        "windows-1252" => {
            let (text, _, invalid) = encoding_rs::WINDOWS_1252.decode(&bytes);
            if invalid {
                return Err("ライセンスにWindows-1252として不正な文字があります".into());
            }
            Ok(format!(
                "License text explicitly transcoded from Windows-1252 to UTF-8.\n\n{text}"
            ))
        }
        _ => Err("license-encodingはutf-8またはwindows-1252を指定してください".into()),
    }
}

type Loaded = (
    BTreeMap<(usize, u32), SourceMesh>,
    Vec<Material>,
    Vec<String>,
    usize,
    usize,
);
fn load_obj(input: &Path, config: &Config) -> Result<Loaded> {
    // MTL定数だけを読む。画像を開かず、同じMTLの再宣言も一度だけ扱う。
    let mut reader = std::io::BufReader::new(fs::File::open(input)?);
    let root = input.parent().unwrap_or(Path::new("."));
    let seen = std::cell::RefCell::new(std::collections::HashSet::new());
    let (models, loaded_materials) = tobj::load_obj_buf(
        &mut reader,
        &tobj::LoadOptions {
            triangulate: true,
            single_index: true,
            ..Default::default()
        },
        |p| {
            let path = root.join(p);
            if !seen.borrow_mut().insert(path.clone()) {
                return Ok((Vec::new(), Default::default()));
            }
            tobj::load_mtl(path)
        },
    )?;
    let mut materials: Vec<Material> = loaded_materials?
        .iter()
        .map(|m| Material {
            name: m.name.clone(),
            albedo: m.diffuse.unwrap_or([0.7; 3]).map(|v| v.clamp(0., 1.)),
            roughness: m
                .shininess
                .map(|ns| (2. / (ns.max(0.) + 2.)).sqrt().clamp(0., 1.))
                .unwrap_or(0.8),
            metallic: 0.,
        })
        .collect();
    materials.push(Material::placeholder("default"));
    let mut sources = BTreeMap::<(usize, u32), SourceMesh>::new();
    let mut source_vertices = 0;
    let mut source_triangles = 0;
    for model in models {
        let m = model.mesh;
        if m.indices.is_empty() {
            continue;
        }
        if m.normals.len() != m.positions.len() {
            return Err(format!("{}: 頂点法線が不足しています", model.name).into());
        }
        let has_uv = m.texcoords.len() == m.positions.len() / 3 * 2;
        let has_color = m.vertex_color.len() == m.positions.len();
        let mask = if has_uv { UV } else { 0 } | if has_color { COLOR } else { 0 };
        let dst = sources
            .entry((m.material_id.unwrap_or(materials.len() - 1), mask))
            .or_default();
        let base = dst.vertices.len() as u32;
        for i in 0..m.positions.len() / 3 {
            let p = std::array::from_fn(|a| m.positions[i * 3 + a] * config.units_to_meters);
            let mut n: [f32; 3] = std::array::from_fn(|a| m.normals[i * 3 + a]);
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            if p.iter().chain(n.iter()).any(|v| !v.is_finite()) || length < 1e-10 {
                return Err("頂点位置・法線が不正です".into());
            }
            for x in &mut n {
                *x /= length;
            }
            dst.vertices.push(Vertex {
                position: p,
                normal: n,
                uv: if has_uv {
                    [m.texcoords[i * 2], m.texcoords[i * 2 + 1]]
                } else {
                    [0.; 2]
                },
                color: if has_color {
                    [
                        m.vertex_color[i * 3],
                        m.vertex_color[i * 3 + 1],
                        m.vertex_color[i * 3 + 2],
                        1.,
                    ]
                } else {
                    [1.; 4]
                },
                mask,
                ..Default::default()
            });
        }
        source_vertices += m.positions.len() / 3;
        source_triangles += m.indices.len() / 3;
        dst.indices.extend(m.indices.into_iter().map(|i| i + base));
    }
    Ok((
        sources,
        materials,
        vec!["MTLの材質定数と割り当てを保持。画像は除外し、UV0・カラー0を保持します".into()],
        source_vertices,
        source_triangles,
    ))
}
fn bounds(v: &[Vertex]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in v {
        for a in 0..3 {
            min[a] = min[a].min(v.position[a]);
            max[a] = max[a].max(v.position[a]);
        }
    }
    (min, max)
}
fn decode_normal(o: u16) -> [f32; 3] {
    let x = (o as u8 as i8) as f32 / 127.;
    let y = ((o >> 8) as u8 as i8) as f32 / 127.;
    let mut n = [x, y, 1. - x.abs() - y.abs()];
    let t = (-n[2]).clamp(0., 1.);
    n[0] += if x >= 0. { -t } else { t };
    n[1] += if y >= 0. { -t } else { t };
    let len = n.iter().map(|x| x * x).sum::<f32>().sqrt();
    n.map(|v| v / len)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn octahedral_axes_and_oblique_normals() {
        for n in [[1., 0., 0.], [0., 1., 0.], [0., 0., -1.], [0.57735026; 3]] {
            let decoded = decode_normal(clustered_mesh::encode_normal(n));
            let dot = (0..3).map(|a| n[a] * decoded[a]).sum::<f32>();
            assert!(dot > 0.999);
        }
    }
}

#[cfg(test)]
mod conversion_tests {
    use super::*;
    use serde_json::json;
    fn fixture(root: &Path, glb: bool) -> PathBuf {
        let mut data = Vec::new();
        for v in [
            0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.,
            0., 0., 1.,
        ] {
            data.extend(v.to_le_bytes());
        }
        for i in [0u16, 1, 2] {
            data.extend(i.to_le_bytes());
        }
        let mut doc = json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
            "nodes":[{"mesh":0,"translation":[2,0,0]},{"mesh":0,"scale":[-1,1,1]}],
            "buffers":[{"uri":"mesh.bin","byteLength":data.len()}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":24},{"buffer":0,"byteOffset":96,"byteLength":6}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
                {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},
                {"bufferView":3,"componentType":5123,"count":3,"type":"SCALAR"}],
            "images":[{"uri":"mask.png"}],"textures":[{"source":0}],"materials":[{"alphaMode":"MASK","alphaCutoff":0.25,"pbrMetallicRoughness":{"metallicFactor":0,"baseColorTexture":{"index":0}}}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3,"material":0}]}]});
        if glb {
            while data.len() % 4 != 0 {
                data.push(0);
            }
            let start = data.len();
            let png = b"invalid-image-data";
            data.extend_from_slice(png);
            doc["buffers"][0].as_object_mut().unwrap().remove("uri");
            doc["buffers"][0]["byteLength"] = json!(data.len());
            doc["bufferViews"]
                .as_array_mut()
                .unwrap()
                .push(json!({"buffer":0,"byteOffset":start,"byteLength":png.len()}));
            doc["images"][0] = json!({"bufferView":4,"mimeType":"image/png"});
            let mut text = serde_json::to_vec(&doc).unwrap();
            while text.len() % 4 != 0 {
                text.push(b' ');
            }
            while data.len() % 4 != 0 {
                data.push(0);
            }
            let mut bytes = Vec::new();
            for v in [
                0x46546c67u32,
                2,
                (12 + 8 + text.len() + 8 + data.len()) as u32,
                text.len() as u32,
                0x4e4f534a,
            ] {
                bytes.extend(v.to_le_bytes());
            }
            bytes.extend(text);
            bytes.extend((data.len() as u32).to_le_bytes());
            bytes.extend(0x004e4942u32.to_le_bytes());
            bytes.extend(data);
            let path = root.join("モデル.glb");
            fs::write(&path, bytes).unwrap();
            path
        } else {
            fs::write(root.join("mesh.bin"), data).unwrap();
            let path = root.join("モデル.gltf");
            fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            path
        }
    }
    use std::path::PathBuf;
    #[test]
    fn geometry_ignores_missing_or_invalid_images_and_preserves_transforms() {
        for glb in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let input = fixture(temp.path(), glb);
            let output = temp.path().join("model.cmesh");
            let config = Config {
                units_to_meters: 2.,
                ..Default::default()
            };
            convert(
                &input,
                &output,
                config.clone(),
                "Test asset authored for this test",
                false,
            )
            .unwrap();
            let model = clustered_mesh::decode(&fs::read(&output).unwrap()).unwrap();
            assert_eq!(
                model.chunks.iter().map(|c| c.indices.len()).sum::<usize>(),
                6
            );
            let low = model
                .metadata
                .chunks
                .iter()
                .map(|c| c.min[0])
                .fold(f32::INFINITY, f32::min);
            let high = model
                .metadata
                .chunks
                .iter()
                .map(|c| c.max[0])
                .fold(f32::NEG_INFINITY, f32::max);
            assert_eq!((low, high), (-2., 6.));
            assert_eq!(model.metadata.version, 6);
            assert_eq!(model.chunks.len(), 1, "入力ノードで小クラスタを分離しない");
            let repeated = temp.path().join("repeat.cmesh");
            convert(
                &input,
                &repeated,
                config.clone(),
                "Test asset authored for this test",
                false,
            )
            .unwrap();
            assert_eq!(fs::read(&output).unwrap(), fs::read(&repeated).unwrap());
            assert_eq!(std::mem::size_of::<clustered_mesh::PackedVertex>(), 8);
            assert!(convert(&input, &output, config, "Test asset", false).is_err());
        }
    }
    #[test]
    fn optional_attributes_and_reflection_roundtrip() {
        for large_uv in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let input = fixture(temp.path(), false);
            let mut doc: serde_json::Value =
                serde_json::from_slice(&fs::read(&input).unwrap()).unwrap();
            let mut bytes = fs::read(temp.path().join("mesh.bin")).unwrap();
            if large_uv {
                bytes[80..84].copy_from_slice(&32f32.to_le_bytes());
            }
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
            for (semantic, values) in [
                (
                    "COLOR_0",
                    vec![1f32, 0., 0., 1., 0., 1., 0., 0.5, 0., 0., 1., 1.],
                ),
                (
                    "TANGENT",
                    vec![1., 0., 0., 1., 1., 0., 0., 1., 1., 0., 0., 1.],
                ),
            ] {
                let offset = bytes.len();
                for v in values {
                    bytes.extend(v.to_le_bytes());
                }
                let view = doc["bufferViews"].as_array().unwrap().len();
                let accessor = doc["accessors"].as_array().unwrap().len();
                doc["bufferViews"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"buffer":0,"byteOffset":offset,"byteLength":48}));
                doc["accessors"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"bufferView":view,"componentType":5126,"count":3,"type":"VEC4"}));
                doc["meshes"][0]["primitives"][0]["attributes"][semantic] = json!(accessor);
            }
            let mut missing = doc["meshes"][0]["primitives"][0].clone();
            missing["attributes"] = json!({"POSITION":0,"NORMAL":1});
            doc["meshes"][0]["primitives"]
                .as_array_mut()
                .unwrap()
                .push(missing);
            doc["buffers"][0]["byteLength"] = json!(bytes.len());
            fs::write(temp.path().join("mesh.bin"), bytes).unwrap();
            fs::write(&input, serde_json::to_vec(&doc).unwrap()).unwrap();
            let output = temp.path().join("attrs.cmesh");
            convert(&input, &output, Config::default(), "Test asset", false).unwrap();
            let model = clustered_mesh::decode(&fs::read(&output).unwrap()).unwrap();
            let compressed = temp.path().join("packed.cmesh.zst");
            convert(&input, &compressed, Config::default(), "Test asset", false).unwrap();
            let (vb, mat) = clustered_mesh::read_pair(&compressed).unwrap();
            assert_eq!(vb, fs::read(&output).unwrap());
            assert_eq!(mat, fs::read(output.with_extension("cmeshmat")).unwrap());
            let material_zst = clustered_mesh::companion_path(&compressed, "cmeshmat");
            fs::write(material_zst.with_extension(""), &mat).unwrap();
            fs::remove_file(&material_zst).unwrap();
            assert_eq!(clustered_mesh::read_pair(&compressed).unwrap().1, mat);
            assert_eq!(model.chunks.len(), 2);
            let mut signs = std::collections::BTreeSet::new();
            for (c, d) in model.metadata.chunks.iter().zip(&model.chunks) {
                assert_eq!(c.vertex_count, 6);
                if c.layout.attribute_mask == 0 {
                    assert_eq!(c.layout.stride_words, 2);
                    continue;
                }
                assert_eq!(c.layout.attribute_mask, UV | COLOR | TANGENT);
                assert_eq!(c.layout.uv_format, if large_uv { 2 } else { 1 });
                assert_eq!(c.layout.stride_words, if large_uv { 6 } else { 5 });
                let mut colors = std::collections::BTreeSet::new();
                for v in d.vertices.chunks_exact(c.layout.stride_words as usize) {
                    signs.insert(v[c.layout.tangent_offset as usize] >> 16);
                    colors.insert(v[c.layout.color_offset as usize]);
                    let off = c.layout.uv_offset as usize;
                    let u = if large_uv {
                        f32::from_bits(v[off])
                    } else {
                        (v[off] & 65535) as f32 / 65535. * c.layout.uv_scale[0]
                            + c.layout.uv_origin[0]
                    };
                    assert!(u == 0. || (u - if large_uv { 32. } else { 1. }).abs() < 1e-5);
                }
                assert_eq!(colors.len(), 3);
            }
            assert_eq!(signs.into_iter().collect::<Vec<_>>(), vec![0, 1]);
            let a = Vertex {
                position: [0.; 3],
                normal: [0., 0., 1.],
                mask: UV,
                uv: [0., 0.],
                ..Default::default()
            };
            let b = Vertex { uv: [1., 0.], ..a };
            assert_eq!(meshopt::generate_vertex_remap(&[a, b], None).0, 2);
        }
    }
    #[test]
    fn source_material_identity_is_preserved_even_with_equal_names() {
        let temp = tempfile::tempdir().unwrap();
        let input = fixture(temp.path(), false);
        let mut doc: serde_json::Value =
            serde_json::from_slice(&fs::read(&input).unwrap()).unwrap();
        doc["materials"][0]["name"] = json!("same");
        doc["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.2, 0.4, 0.6, 1.]);
        let copy = doc["materials"][0].clone();
        doc["materials"].as_array_mut().unwrap().push(copy);
        let mut mesh = doc["meshes"][0].clone();
        mesh["primitives"][0]["material"] = json!(1);
        doc["meshes"].as_array_mut().unwrap().push(mesh);
        doc["nodes"][1]["mesh"] = json!(1);
        fs::write(&input, serde_json::to_vec(&doc).unwrap()).unwrap();
        let output = temp.path().join("materials.cmesh");
        convert(&input, &output, Config::default(), "test", false).unwrap();
        let model = clustered_mesh::decode(&fs::read(&output).unwrap()).unwrap();
        let library = MaterialLibrary::decode(
            &fs::read(clustered_mesh::companion_path(&output, "cmeshmat")).unwrap(),
        )
        .unwrap();
        library.validate_model(&model).unwrap();
        assert_eq!(model.chunks.len(), 2);
        assert_eq!(
            model
                .metadata
                .chunks
                .iter()
                .map(|c| c.material_slot)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(library.materials[0].name, library.materials[1].name);
        assert_eq!(library.materials[0].albedo, [0.2, 0.4, 0.6]);
        let mut wrong = library.clone();
        wrong.materials.pop();
        assert!(wrong.validate_model(&model).is_err());
    }
}
