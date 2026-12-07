use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    pub name: String,
    pub file: String,
    pub bytes: u64,
    pub available: bool,
    pub local_only: bool,
    pub attribution: String,
    pub license: String,
}

#[cfg(target_arch = "wasm32")]
pub(super) const WEB_ROOT: &str = "/models/clustered-mesh/";
#[cfg(not(target_arch = "wasm32"))]
pub(super) const REPOSITORY_ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../site/static/models/clustered-mesh"
);

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Sample>, String> {
    let entries: Vec<Sample> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if entries.len() > 64 {
        return Err("サンプル一覧が大きすぎます".into());
    }
    for s in &entries {
        // 一覧は同一サイト内のモデルだけを指定できる。ネイティブの相対パスにも流用する。
        if !(s.file.ends_with(".cmesh") || s.file.ends_with(".cmesh.zst"))
            || s.file.contains(['/', '\\', ':'])
            || s.file.contains("..")
            || s.bytes > clustered_mesh::MAX_FILE_BYTES as u64
        {
            return Err("サンプルのパスまたは容量が不正です".into());
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_is_valid_and_paths_cannot_escape_asset_directory() {
        let bytes = include_bytes!("../../../../site/static/models/clustered-mesh/catalog.json");
        assert_eq!(parse(bytes).unwrap().len(), 2);
        let bad = String::from_utf8(bytes.to_vec())
            .unwrap()
            .replace("bistro-exterior.cmesh", "../bistro-exterior.cmesh");
        assert!(parse(bad.as_bytes()).is_err());
    }
}
