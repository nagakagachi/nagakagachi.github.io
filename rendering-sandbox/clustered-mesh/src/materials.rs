use crate::{Error, Model, Result};
use serde::{Deserialize, Serialize};

pub const MAX_MATERIAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub name: String,
    pub albedo: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
}
impl Material {
    pub fn placeholder(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            albedo: [0.7; 3],
            roughness: 0.8,
            metallic: 0.,
        }
    }
}

/// 同名のcmeshに対応する材質スロット一覧。画像・参照先・UVは持たない。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialLibrary {
    pub version: u32,
    pub materials: Vec<Material>,
}
impl MaterialLibrary {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 || self.materials.is_empty() || self.materials.len() > 4096 {
            return Err(Error("cmeshmatの版または材質数が不正です".into()));
        }
        for m in &self.materials {
            if m.name.len() > 4096
                || m.albedo
                    .iter()
                    .chain([&m.roughness, &m.metallic])
                    .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            {
                return Err(Error("cmeshmatの材質名・PBR定数が不正です".into()));
            }
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        serde_json::to_vec_pretty(self).map_err(|e| Error(e.to_string()))
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_MATERIAL_BYTES {
            return Err(Error("cmeshmatは16MiB以下が必要です".into()));
        }
        let m: Self = serde_json::from_slice(bytes).map_err(|e| Error(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }
    pub fn validate_model(&self, model: &Model) -> Result<()> {
        self.validate()?;
        if self.materials.len() != model.metadata.material_count as usize {
            return Err(Error(
                "cmeshとcmeshmatの材質スロット数が一致しません".into(),
            ));
        }
        Ok(())
    }
}

/// 圧縮拡張子を除いて対応する材質・レポート名を作る。
pub fn companion_path(path: &std::path::Path, extension: &str) -> std::path::PathBuf {
    let compressed = path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zst"));
    let raw = if compressed {
        path.with_extension("")
    } else {
        path.to_owned()
    };
    let related = raw.with_extension(extension);
    if compressed && extension == "cmeshmat" {
        related.with_extension("cmeshmat.zst")
    } else {
        related
    }
}

/// ネイティブの各読込経路で、拡張子に応じて展開してから共通ローダーへ渡す。
#[cfg(not(target_arch = "wasm32"))]
pub fn read_pair(path: &std::path::Path) -> std::result::Result<(Vec<u8>, Vec<u8>), String> {
    fn read(path: &std::path::Path, max: usize) -> std::result::Result<Vec<u8>, String> {
        if std::fs::metadata(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .len()
            > max as u64
        {
            return Err(format!(
                "{}: ファイル容量が上限を超えています",
                path.display()
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        crate::decode_file(&path.to_string_lossy(), &bytes, max)
            .map(|b| b.into_owned())
            .map_err(|e| e.to_string())
    }
    let mut material = companion_path(path, "cmeshmat");
    // 同じ圧縮形式を優先し、なければ反対の形式も許可する。
    if !material.exists() {
        material = if material.extension().is_some_and(|s| s == "zst") {
            material.with_extension("")
        } else {
            material.with_extension("cmeshmat.zst")
        };
    }
    Ok((
        read(path, crate::MAX_FILE_BYTES)?,
        read(&material, MAX_MATERIAL_BYTES)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_constants_roundtrip_and_reject_invalid_data() {
        let m = MaterialLibrary {
            version: 1,
            materials: vec![Material::placeholder("同名"), Material::placeholder("同名")],
        };
        let bytes = m.encode().unwrap();
        assert_eq!(MaterialLibrary::decode(&bytes).unwrap().materials.len(), 2);
        let mut invalid = m.clone();
        invalid.materials[0].roughness = f32::NAN;
        assert!(invalid.encode().is_err());
        let mut json = serde_json::to_value(&m).unwrap();
        json["textures"] = serde_json::json!([]);
        assert!(MaterialLibrary::decode(&serde_json::to_vec(&json).unwrap()).is_err());
    }
}
