// シェーダのBOMと不正なUTF-8は、変換せずビルド時のエラーにする。
fn main() {
    validate_font();
    let directory = std::path::Path::new("src/shaders");
    for entry in std::fs::read_dir(directory).expect("シェーダディレクトリ") {
        let path = entry.expect("シェーダ項目").path();
        if path.extension().and_then(|s| s.to_str()) != Some("wgsl") {
            continue;
        }
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            !bytes.starts_with(&[0xef, 0xbb, 0xbf]),
            "{}: WGSLへBOMを付けないでください",
            path.display()
        );
        std::str::from_utf8(&bytes)
            .unwrap_or_else(|e| panic!("{}: 不正なUTF-8: {e}", path.display()));
    }
}

// フォント更新漏れを、実行時の豆腐表示ではなくビルド失敗として知らせる。
fn validate_font() {
    use std::{collections::BTreeSet, path::Path};
    fn collect(path: &Path, text: &mut String) {
        println!("cargo:rerun-if-changed={}", path.display());
        for entry in std::fs::read_dir(path).expect("フォント検証用ソースディレクトリ")
        {
            let path = entry.expect("ソース項目").path();
            if path.is_dir() {
                collect(&path, text);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                println!("cargo:rerun-if-changed={}", path.display());
                text.push_str(&std::fs::read_to_string(&path).expect("UTF-8のRustソース"));
            }
        }
    }
    let font_path = "assets/NotoSansJP-UI.ttf";
    println!("cargo:rerun-if-changed={font_path}");
    let bytes = std::fs::read(font_path).expect("埋め込み日本語フォント");
    let font = ttf_parser::Face::parse(&bytes, 0).expect("有効なTTF");
    let mut text = String::new();
    for path in ["src", "../clustered-mesh/src", "../mesh-converter/src"] {
        collect(Path::new(path), &mut text);
    }
    let missing: BTreeSet<char> = text
        .chars()
        .filter(|c| matches!(*c as u32,0x3000..=0x30ff|0x3400..=0x9fff|0xff00..=0xffef))
        .filter(|&c| font.glyph_index(c).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "{font_path}: 日本語の字形が不足しています: {}。tools/subset_sandbox_font.pyを--version v06で実行してください",
        missing.into_iter().collect::<String>()
    );
}
