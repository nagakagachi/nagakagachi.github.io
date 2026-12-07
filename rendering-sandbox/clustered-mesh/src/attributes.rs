use crate::{Result, err};
use serde::{Deserialize, Serialize};

pub const UV: u32 = 1;
pub const COLOR: u32 = 2;
pub const TANGENT: u32 = 4;

/// 位置XYZ16と法線Oct8x2に、存在する属性だけを32bit単位で追加する。
/// オフセットの単位はu32。uv_formatは0=なし、1=UNORM16x2、2=Float32x2。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VertexLayout {
    pub attribute_mask: u32,
    pub uv_format: u32,
    pub stride_words: u32,
    pub uv_offset: u32,
    pub color_offset: u32,
    pub tangent_offset: u32,
    pub uv_origin: [f32; 2],
    pub uv_scale: [f32; 2],
}
impl Default for VertexLayout {
    fn default() -> Self {
        Self::new(0, 0, [0.; 2], [1.; 2])
    }
}
impl VertexLayout {
    pub fn new(mask: u32, uv_format: u32, uv_origin: [f32; 2], uv_scale: [f32; 2]) -> Self {
        let mut offset = 2;
        let mut next = |size| {
            let p = offset;
            offset += size;
            p
        };
        let uv_offset = if mask & UV != 0 {
            next(if uv_format == 2 { 2 } else { 1 })
        } else {
            0
        };
        let color_offset = if mask & COLOR != 0 { next(1) } else { 0 };
        let tangent_offset = if mask & TANGENT != 0 { next(1) } else { 0 };
        Self {
            attribute_mask: mask,
            uv_format,
            stride_words: offset,
            uv_offset,
            color_offset,
            tangent_offset,
            uv_origin,
            uv_scale,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let mask = self.attribute_mask;
        if mask & !7 != 0
            || (mask & UV == 0 && self.uv_format != 0)
            || (mask & UV != 0 && !(1..=2).contains(&self.uv_format))
            || self
                .uv_origin
                .iter()
                .chain(&self.uv_scale)
                .any(|v| !v.is_finite())
            || self.uv_scale.iter().any(|&v| v <= 0.)
        {
            return Err(err("頂点属性のマスク・形式・UV復元範囲が不正です"));
        }
        let c = Self::new(mask, self.uv_format, self.uv_origin, self.uv_scale);
        if [
            self.stride_words,
            self.uv_offset,
            self.color_offset,
            self.tangent_offset,
        ] != [
            c.stride_words,
            c.uv_offset,
            c.color_offset,
            c.tangent_offset,
        ] {
            return Err(err("頂点属性のストライド・オフセットが形式と一致しません"));
        }
        Ok(())
    }
    pub fn describe(&self) -> String {
        format!(
            "位置 XYZ16 · 法線 Oct8×2 · UV {} · 色 {} · 接線 {} · {} B/頂点",
            match self.uv_format {
                1 => "UNORM16×2",
                2 => "Float32×2",
                _ => "なし",
            },
            if self.attribute_mask & COLOR != 0 {
                "RGBA8"
            } else {
                "なし"
            },
            if self.attribute_mask & TANGENT != 0 {
                "Oct8×2 + 符号"
            } else {
                "なし"
            },
            self.stride_words * 4
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_all_attribute_layouts() {
        for mask in 0..8 {
            for uv in if mask & UV != 0 { vec![1, 2] } else { vec![0] } {
                let mut l = VertexLayout::new(mask, uv, [-2., -1.], [4., 2.]);
                l.validate().unwrap();
                l.stride_words += 1;
                assert!(l.validate().is_err());
                l.stride_words -= 1;
                l.attribute_mask |= 8;
                assert!(l.validate().is_err());
            }
        }
    }
}
