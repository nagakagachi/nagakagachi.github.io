//! 単一Zstdフレームを検証し、純Rustで展開する。
use crate::{MAX_FILE_BYTES, Result, err};
use std::io::Read;

const MAX_WINDOW: u64 = 16 * 1024 * 1024;

fn take<'a>(source: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
    if source.len() < count {
        return Err(err("Zstdフレームが途中で終了しています"));
    }
    let (part, rest) = source.split_at(count);
    *source = rest;
    Ok(part)
}

/// 確保前に容量を制限し、辞書・連結フレーム・過大ブロックを拒否する。
/// 配布用Zstdは内容サイズとチェックサムを必須にし、外部辞書を使わない。
pub(super) fn validate_frame(frame: &[u8], limit: usize) -> Result<usize> {
    if limit > MAX_FILE_BYTES || frame.len() > limit {
        return Err(err("Zstd展開後の容量上限512MiBを超えています"));
    }
    let mut r = frame;
    if take(&mut r, 4)? != [0x28, 0xb5, 0x2f, 0xfd] {
        return Err(err("単一Zstdフレームではありません"));
    }
    let descriptor = take(&mut r, 1)?[0];
    if descriptor & 0x1b != 0 || descriptor & 4 == 0 {
        return Err(err(
            "未対応のZstd辞書・予約ビット、またはチェックサム欠落です",
        ));
    }
    let single = descriptor & 32 != 0;
    let mut window = 0;
    if !single {
        let d = take(&mut r, 1)?[0];
        let base = 1u64 << (10 + (d >> 3));
        window = base + base / 8 * (d & 7) as u64;
    }
    let width = match descriptor >> 6 {
        0 if single => 1,
        0 => 0,
        1 => 2,
        2 => 4,
        _ => 8,
    };
    let mut size = [0u8; 8];
    size[..width].copy_from_slice(take(&mut r, width)?);
    let content_size = u64::from_le_bytes(size) + if width == 2 { 256 } else { 0 };
    if width == 0 || content_size == 0 || content_size > limit as u64 {
        return Err(err("Zstd内容サイズが上限を超えています"));
    }
    if single {
        window = content_size;
    }
    if window > MAX_WINDOW {
        return Err(err("Zstdウィンドウの上限16MiBを超えています"));
    }
    loop {
        let b = take(&mut r, 3)?;
        let header = u32::from_le_bytes([b[0], b[1], b[2], 0]);
        let kind = (header >> 1) & 3;
        let size = (header >> 3) as usize;
        if kind == 3 || size as u64 > window.min(128 * 1024) {
            return Err(err("Zstdブロックが不正です"));
        }
        take(&mut r, if kind == 1 { 1 } else { size })?;
        if header & 1 != 0 {
            break;
        }
    }
    take(&mut r, 4)?;
    if !r.is_empty() {
        return Err(err("Zstdフレーム末尾に未知のデータがあります"));
    }
    Ok(content_size as usize)
}

fn decode_frame(frame: &[u8], limit: usize) -> Result<Vec<u8>> {
    let expected = validate_frame(frame, limit)?;
    let mut decoder =
        ruzstd::decoding::StreamingDecoder::new_with_max_window_size(frame, MAX_WINDOW)
            .map_err(|e| err(format!("Zstdヘッダー: {e}")))?;
    let mut expanded = vec![0; expected];
    decoder
        .read_exact(&mut expanded)
        .map_err(|e| err(format!("Zstd展開: {e}")))?;
    let mut extra = [0];
    if decoder
        .read(&mut extra)
        .map_err(|e| err(format!("Zstd展開: {e}")))?
        != 0
    {
        return Err(err("Zstdの展開量が定義を超えています"));
    }
    let (remaining, decoder) = decoder.into_parts();
    if !remaining.is_empty() || !decoder.is_finished() {
        return Err(err("Zstdフレームが完結していません"));
    }
    // ruzstdは値の取得と計算を分離しているため、最後に明示的に照合する。
    if decoder.get_checksum_from_data() != decoder.get_calculated_checksum() {
        return Err(err("Zstdチェックサムが一致しません"));
    }
    Ok(expanded)
}

/// 圧縮は外側の拡張子で選択する。内容の形式検証はモデル・材質ローダーが行う。
pub fn decode_file<'a>(
    name: &str,
    bytes: &'a [u8],
    limit: usize,
) -> Result<std::borrow::Cow<'a, [u8]>> {
    if bytes.len() > limit {
        return Err(err("ファイル容量が上限を超えています"));
    }
    if name.to_ascii_lowercase().ends_with(".zst") {
        Ok(std::borrow::Cow::Owned(decode_frame(bytes, limit)?))
    } else {
        Ok(std::borrow::Cow::Borrowed(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extension_selects_decompression_for_both_resource_types() {
        let data = br#"{"materials":[]}"#;
        let mut c = zstd::bulk::Compressor::new(9).unwrap();
        c.include_checksum(true).unwrap();
        let f = c.compress(data).unwrap();
        for name in ["model.cmesh.zst", "model.cmeshmat.ZST"] {
            assert_eq!(decode_file(name, &f, 1024).unwrap().as_ref(), data);
            assert!(decode_file(name, data, 1024).is_err());
        }
        assert!(matches!(
            decode_file("model.cmesh", data, 1024).unwrap(),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(decode_file("model.cmesh", &f, 1024).unwrap().as_ref(), f);
    }
    #[test]
    fn reference_encoder_and_bounds() {
        let data: Vec<u8> = (0..400_000).map(|n| (n % 251) as u8).collect();
        let mut c = zstd::bulk::Compressor::new(9).unwrap();
        c.include_checksum(true).unwrap();
        let f = c.compress(&data).unwrap();
        assert_eq!(decode_frame(&f, data.len()).unwrap(), data);
        assert!(decode_frame(&f, data.len() - 1).is_err());
        assert!(decode_frame(&f, MAX_FILE_BYTES + 1).is_err());
        assert!(decode_frame(&f[..f.len() - 1], data.len()).is_err());
        let mut bad = f.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode_frame(&bad, data.len()).is_err());
        let mut trailing = f.clone();
        trailing.extend(&f);
        assert!(decode_frame(&trailing, data.len()).is_err());
        let mut unbounded = vec![0x28, 0xb5, 0x2f, 0xfd, 0x84, 0xff];
        unbounded.extend((data.len() as u32).to_le_bytes());
        assert!(decode_frame(&unbounded, data.len()).is_err());
    }
}
