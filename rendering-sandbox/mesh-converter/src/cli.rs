use mesh_converter::{Config, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

const HELP: &str = "Mesh Converter — 静的モデルをクラスタ化・量子化・圧縮\n\nmesh-converter convert INPUT OUTPUT.cmesh[.zst] --license LICENSE [OPTIONS]\nmesh-converter inspect MODEL.cmesh\nmesh-converter config-default OUTPUT.json\nmesh-converter dialog [OPTIONS]\nmesh-converter serve [--port 8797]\n\n入力: OBJ、FBX、glTF、GLB\nオプション（JSON設定より優先）:\n  --config FILE.json\n  --license FILE  --license-encoding utf-8|windows-1252\n  --meshlet-builder spatial|flex  --target-meshlets COUNT  --units-to-meters SCALE\n  --simplify-ratio RATIO  --simplify-error METERS\n  --force （既存出力の上書きを許可）\n\n出力と同じ場所に.report.jsonを生成します。dialogはWindowsのファイル選択、serveはブラウザのデバッグメニュー用です。";

pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    if args == ["--version"] {
        println!(
            "mesh-converter {} / cmesh v6 + cmeshmat v1",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    match args[0].as_str() {
        "serve" => {
            let port = if args.len() == 1 {
                8797
            } else if args.len() == 3 && args[1] == "--port" {
                args[2].parse()?
            } else {
                return Err("serve [--port PORT]を指定してください".into());
            };
            crate::service::run(port)
        }
        "inspect" if args.len() == 2 => {
            let path = Path::new(&args[1]);
            if fs::metadata(path)?.len() > clustered_mesh::MAX_FILE_BYTES as u64 {
                return Err("ファイルの上限は512MiBです".into());
            }
            let (bytes, material_bytes) = clustered_mesh::read_pair(path)?;
            let m = clustered_mesh::decode(&bytes)?;
            let materials = clustered_mesh::MaterialLibrary::decode(&material_bytes)?;
            materials.validate_model(&m)?;
            let metadata = &m.metadata;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"file_bytes":fs::metadata(path)?.len(),"decoded_file_bytes":bytes.len(),"material_file_bytes":material_bytes.len(),"materials":materials.materials,"triangles":metadata.chunks.iter().map(|c| c.index_count as u64/3).sum::<u64>(),"vertices":metadata.chunks.iter().map(|c| c.vertex_count as u64).sum::<u64>(),"chunks":m.chunks.len(),"metadata":metadata})
                )?
            );
            Ok(())
        }
        "config-default" if args.len() == 2 => {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[1])?;
            file.write_all(&serde_json::to_vec_pretty(&Config::default())?)?;
            Ok(())
        }
        "dialog" => {
            let options = Options::parse(&args[1..], false)?;
            if let Some(path) = crate::service::dialog_convert(
                options.config,
                &options.encoding,
                options.license.as_deref(),
            )? {
                println!("{}", serde_json::json!({"output":path}));
            } else {
                println!("{}", serde_json::json!({"cancelled":true}));
            }
            Ok(())
        }
        "convert" => convert(&args[1..]),
        "inspect" | "config-default" => Err("引数の数が不正です。--helpを参照してください".into()),
        _ => convert(&args),
    }
}
fn convert(args: &[String]) -> Result<()> {
    let options = Options::parse(args, true)?;
    let input = options.input.unwrap();
    let output = options.output.unwrap();
    let license = options
        .license
        .unwrap_or_else(|| input.with_file_name("license.txt"));
    let license = mesh_converter::read_license(&license, &options.encoding)?;
    let report = mesh_converter::convert(&input, &output, options.config, &license, options.force)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
struct Options {
    config: Config,
    input: Option<PathBuf>,
    output: Option<PathBuf>,
    license: Option<PathBuf>,
    encoding: String,
    force: bool,
}
impl Options {
    fn parse(args: &[String], files: bool) -> Result<Self> {
        let mut pairs = Vec::new();
        let mut paths = Vec::new();
        let mut force = false;
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            if arg == "--force" {
                force = true;
                i += 1;
                continue;
            }
            if arg.starts_with("--") {
                if ![
                    "--config",
                    "--license",
                    "--license-encoding",
                    "--meshlet-builder",
                    "--target-meshlets",
                    "--units-to-meters",
                    "--simplify-ratio",
                    "--simplify-error",
                ]
                .contains(&arg.as_str())
                {
                    return Err(format!("不明なオプション: {arg}").into());
                }
                let value = args
                    .get(i + 1)
                    .filter(|s| !s.starts_with("--"))
                    .ok_or_else(|| format!("{arg}の値がありません"))?;
                if pairs.iter().any(|(key, _)| key == arg) {
                    return Err(format!("オプションが重複: {arg}").into());
                }
                pairs.push((arg.clone(), value.clone()));
                i += 2;
            } else {
                paths.push(PathBuf::from(arg));
                i += 1;
            }
        }
        if paths.len() != if files { 2 } else { 0 } {
            return Err("入力と出力を指定してください。--helpを参照してください".into());
        }
        let mut config = if let Some((_, file)) = pairs.iter().find(|(key, _)| key == "--config") {
            serde_json::from_slice(&fs::read(file)?)?
        } else {
            Config::default()
        };
        let mut license = None;
        let mut encoding = "utf-8".to_owned();
        for (key, value) in pairs {
            match key.as_str() {
                "--config" => {}
                "--license" => license = Some(PathBuf::from(value)),
                "--license-encoding" => encoding = value,
                "--meshlet-builder" => {
                    config.meshlet_builder =
                        serde_json::from_value(serde_json::Value::String(value))?
                }
                "--target-meshlets" => config.target_meshlets = value.parse()?,
                "--units-to-meters" => config.units_to_meters = value.parse()?,
                "--simplify-ratio" => config.simplify_ratio = value.parse()?,
                "--simplify-error" => config.simplify_error_m = value.parse()?,
                _ => unreachable!(),
            }
        }
        config.validate()?;
        if !["utf-8", "windows-1252"].contains(&encoding.as_str()) {
            return Err("未対応のlicense-encodingです".into());
        }
        Ok(Self {
            config,
            input: paths.first().cloned(),
            output: paths.get(1).cloned(),
            license,
            encoding,
            force,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn strict_options_and_overrides() {
        assert!(Options::parse(&args(&["a.obj", "b.cmesh", "--typo", "4"]), true).is_err());
        assert!(Options::parse(&args(&["a.obj", "b.cmesh", "--meshlet-builder"]), true).is_err());
        assert!(
            Options::parse(&args(&["a.obj", "b.cmesh", "--target-meshlets", "0"]), true).is_err()
        );
        let o = Options::parse(
            &args(&["a.obj", "b.cmesh", "--target-meshlets", "8", "--force"]),
            true,
        )
        .unwrap();
        assert_eq!(o.config.target_meshlets, 8);
        assert!(o.force);
    }
}
