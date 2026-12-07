//! クラスタ化した静的メッシュの配布形式。シーン配置やGPU APIには依存しない。
use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
mod attributes;
mod compression;
pub use compression::decode_file;
mod materials;
pub use attributes::{COLOR, TANGENT, UV, VertexLayout};
#[cfg(not(target_arch = "wasm32"))]
pub use materials::read_pair;
pub use materials::{MAX_MATERIAL_BYTES, Material, MaterialLibrary, companion_path};
use std::fmt;

pub const MAGIC: &[u8; 8] = b"CLMESH06";
pub const MAX_FILE_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_VERTICES: usize = 16_000_000;
pub const MAX_INDICES: usize = 48_000_000;

#[derive(Debug)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
fn err(s: impl Into<String>) -> Error {
    Error(s.into())
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct PackedVertex {
    pub words: [u32; 2],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chunk {
    pub origin: [f32; 3],
    pub step: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub material_slot: u32,
    pub layout: VertexLayout,
    pub vertex_count: u32,
    pub index_count: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub version: u32,
    pub source: String,
    pub attribution: String,
    pub license: String,
    pub modifications: String,
    pub material_count: u32,
    pub chunks: Vec<Chunk>,
}
#[derive(Default)]
pub struct ChunkData {
    pub vertices: Vec<u32>,
    pub indices: Vec<u16>,
}
pub struct Model {
    pub metadata: Metadata,
    pub chunks: Vec<ChunkData>,
}

// 実行時だけのGPU構造体。ファイルには構造体のメモリを直接書き出さない。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GpuChunk {
    pub origin_step: [f32; 4],
    pub min: [f32; 4],
    pub max: [f32; 4],
    pub geometry: [u32; 4],
    pub attributes: [u32; 4],
    pub offsets: [u32; 4],
    pub uv_transform: [f32; 4],
}

pub fn unpack_position(v: PackedVertex, c: &Chunk) -> [f32; 3] {
    let q = [v.words[0] & 65535, v.words[0] >> 16, v.words[1] & 65535];
    std::array::from_fn(|a| c.origin[a] + q[a] as f32 * c.step)
}
pub fn encode_normal(n: [f32; 3]) -> u16 {
    let sum = n.iter().map(|x| x.abs()).sum::<f32>().max(1e-20);
    let mut p = [n[0] / sum, n[1] / sum];
    if n[2] < 0.0 {
        p = [
            (1.0 - p[1].abs()) * if p[0] >= 0.0 { 1.0 } else { -1.0 },
            (1.0 - p[0].abs()) * if p[1] >= 0.0 { 1.0 } else { -1.0 },
        ];
    }
    let q = p.map(|x| (x.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8);
    q[0] as u16 | ((q[1] as u16) << 8)
}

fn write_u32(out: &mut Vec<u8>, n: usize) -> Result<()> {
    out.extend(
        u32::try_from(n)
            .map_err(|_| err("データが4GiBを超えています"))?
            .to_le_bytes(),
    );
    Ok(())
}
fn blob(out: &mut Vec<u8>, data: &[u8]) -> Result<()> {
    write_u32(out, data.len())?;
    out.extend(data);
    Ok(())
}

/// 量子化済みジオメトリを可逆な未圧縮のLittle Endianファイルへまとめる。
/// Zstdエンコードはオフラインツールの責務とし、実行時へC実装を持ち込まない。
pub fn encode(model: &Model) -> Result<Vec<u8>> {
    validate(model)?;
    let mut out = MAGIC.to_vec();
    blob(
        &mut out,
        &serde_json::to_vec(&model.metadata).map_err(|e| err(e.to_string()))?,
    )?;
    for c in &model.chunks {
        write_u32(&mut out, c.vertices.len() * 4)?;
        for v in &c.vertices {
            out.extend(v.to_le_bytes());
        }
        write_u32(&mut out, c.indices.len() * 2)?;
        for i in &c.indices {
            out.extend(i.to_le_bytes());
        }
    }
    if out.len() > MAX_FILE_BYTES {
        return Err(err("展開後の容量上限512MiBを超えています"));
    }
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| err("ファイルが途中で終了しています"))?;
        let r = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(r)
    }
    fn blob(&mut self) -> Result<&'a [u8]> {
        let n = u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize;
        self.take(n)
    }
}
pub fn decode(bytes: &[u8]) -> Result<Model> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(err("cmeshの容量上限512MiBを超えています"));
    }
    if !bytes.starts_with(MAGIC) {
        if bytes.starts_with(b"CLMESH01")
            || bytes.starts_with(b"CLMESH02")
            || bytes.starts_with(b"CLMESH03")
            || bytes.starts_with(b"CLMESH04")
            || bytes.starts_with(b"CLMESH05")
        {
            let version = bytes[7] - b'0';
            return Err(err(format!(
                "旧形式cmesh v{version}です。cmesh v6対応の変換ツールで元モデルを再変換し、生成された.cmeshと.cmeshmatを読み込んでください"
            )));
        }
        return Err(err(
            "cmesh v6のジオメトリ形式ではありません。.cmeshファイルを指定してください",
        ));
    }
    let mut r = Reader { bytes, pos: 8 };
    let header = r.blob()?;
    if header.len() > 16 * 1024 * 1024 {
        return Err(err("メタデータが16MiBを超えています"));
    }
    let metadata: Metadata = serde_json::from_slice(header).map_err(|e| err(e.to_string()))?;
    validate_metadata(&metadata)?;
    let mut chunks = Vec::with_capacity(metadata.chunks.len());
    for c in &metadata.chunks {
        let vb = r.blob()?;
        if vb.len() != c.vertex_count as usize * c.layout.stride_words as usize * 4 {
            return Err(err("頂点バッファのサイズが定義と異なります"));
        }
        let vertices = vb
            .chunks_exact(4)
            .map(|v| u32::from_le_bytes(v.try_into().unwrap()))
            .collect();
        let ib = r.blob()?;
        if ib.len() != c.index_count as usize * 2 {
            return Err(err("インデックスバッファのサイズが定義と異なります"));
        }
        let indices = ib
            .chunks_exact(2)
            .map(|i| u16::from_le_bytes(i.try_into().unwrap()))
            .collect();
        chunks.push(ChunkData { vertices, indices });
    }
    if r.pos != bytes.len() {
        return Err(err("ファイル末尾に未知のデータがあります"));
    }
    let model = Model { metadata, chunks };
    validate(&model)?;
    Ok(model)
}
fn validate_metadata(m: &Metadata) -> Result<()> {
    if m.version != 6
        || m.material_count == 0
        || m.material_count > 4096
        || m.chunks.is_empty()
        || m.chunks.len() > 100_000
    {
        return Err(err("未対応の版または不正な要素数です"));
    }
    let mut v = 0usize;
    let mut i = 0usize;
    let mut expanded_bytes = 0usize;
    for c in &m.chunks {
        c.layout.validate()?;
        if c.vertex_count == 0
            || c.vertex_count > 65536
            || c.material_slot >= m.material_count
            || c.index_count == 0
            || c.index_count as usize > MAX_INDICES
            || c.index_count % 3 != 0
            || !c.step.is_finite()
            || c.step <= 0.0
            || c.origin
                .iter()
                .chain(c.min.iter())
                .chain(c.max.iter())
                .any(|v| !v.is_finite())
            || (0..3).any(|a| c.min[a] > c.max[a])
        {
            return Err(err("チャンク定義が不正です"));
        }
        // 各要素の上限を確認してから集計する。
        v += c.vertex_count as usize;
        i += c.index_count as usize;
        expanded_bytes += c.vertex_count as usize * c.layout.stride_words as usize * 4
            + c.index_count as usize * 2;
        if v > MAX_VERTICES || i > MAX_INDICES || expanded_bytes > MAX_FILE_BYTES {
            return Err(err("展開後の頂点・インデックス数が上限を超えています"));
        }
    }
    Ok(())
}
fn validate(m: &Model) -> Result<()> {
    validate_metadata(&m.metadata)?;
    if m.chunks.len() != m.metadata.chunks.len() {
        return Err(err("実データの個数が定義と異なります"));
    }
    for (c, d) in m.metadata.chunks.iter().zip(&m.chunks) {
        if d.vertices.len() != c.vertex_count as usize * c.layout.stride_words as usize
            || d.indices.len() != c.index_count as usize
            || d.indices.iter().any(|i| *i as u32 >= c.vertex_count)
        {
            return Err(err("VB/IBの範囲が不正です"));
        }
        for v in d.vertices.chunks_exact(c.layout.stride_words as usize) {
            let p = unpack_position(
                PackedVertex {
                    words: [v[0], v[1]],
                },
                c,
            );
            if c.layout.uv_format == 2
                && v[c.layout.uv_offset as usize..c.layout.uv_offset as usize + 2]
                    .iter()
                    .any(|&x| !f32::from_bits(x).is_finite())
            {
                return Err(err("UVに非有限値があります"));
            }
            if (0..3)
                .any(|a| !p[a].is_finite() || p[a] < c.min[a] - c.step || p[a] > c.max[a] + c.step)
            {
                return Err(err("頂点がAABBの範囲外です"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;
    #[test]
    fn gpu_layout() {
        assert_eq!(mem::size_of::<PackedVertex>(), 8);
        assert_eq!(mem::size_of::<GpuChunk>(), 112);
        assert_eq!(mem::offset_of!(GpuChunk, geometry), 48);
        assert_eq!(mem::offset_of!(GpuChunk, attributes), 64);
        assert_eq!(mem::offset_of!(GpuChunk, offsets), 80);
        assert_eq!(mem::offset_of!(GpuChunk, uv_transform), 96);
    }
    #[test]
    fn roundtrip_and_reject_corruption() {
        let m = Model {
            metadata: Metadata {
                version: 6,
                source: "test".into(),
                attribution: "作者".into(),
                license: "CC0（テスト用形状）".into(),
                modifications: "test".into(),
                material_count: 1,
                chunks: vec![Chunk {
                    origin: [0.; 3],
                    step: 1.,
                    min: [0.; 3],
                    max: [1.; 3],
                    material_slot: 0,
                    layout: VertexLayout::default(),
                    vertex_count: 3,
                    index_count: 3,
                }],
            },
            chunks: vec![ChunkData {
                vertices: vec![0, 0, 1, 0, 65536, 0],
                indices: vec![0, 1, 2],
            }],
        };
        let b = encode(&m).unwrap();
        let mut d = decode(&b).unwrap();
        assert_eq!(d.chunks[0].vertices, m.chunks[0].vertices);
        assert_eq!(d.chunks[0].indices, m.chunks[0].indices);
        d.chunks[0].indices[0] = 65535;
        assert!(encode(&d).is_err());
        d.chunks[0].indices[0] = 0;
        d.metadata.chunks[0].step = f32::NAN;
        assert!(encode(&d).is_err());
        assert!(decode(&b[..b.len() - 1]).is_err());
        let mut old = b.clone();
        old[..8].copy_from_slice(b"CLMESH01");
        assert!(decode(&old).is_err());
        let mut header = serde_json::to_value(&m.metadata).unwrap();
        assert!(header.get("materials").is_none());
        assert!(header.get("atlas_size").is_none());
        header["materials"] = serde_json::json!([]);
        assert!(serde_json::from_value::<Metadata>(header).is_err());
        let mut b = b;
        b.push(0);
        assert!(decode(&b).is_err());
    }
}
