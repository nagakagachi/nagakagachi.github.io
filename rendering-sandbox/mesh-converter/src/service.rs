use mesh_converter::{Config, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

#[derive(Default, Serialize)]
struct State {
    protocol: &'static str,
    busy: bool,
    phase: String,
    message: String,
    output_name: String,
    result_ready: bool,
    #[serde(skip)]
    output: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConvertRequest {
    config: Config,
    license_encoding: String,
}

/// パスをHTTPから受け取らず、ユーザーがネイティブダイアログで選択したファイルだけを扱う。
#[cfg(windows)]
pub fn dialog_convert(
    config: Config,
    encoding: &str,
    license: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let Some(input) = rfd::FileDialog::new()
        .set_title("変換する静的モデルを選択")
        .add_filter("静的モデル", &["obj", "fbx", "gltf", "glb"])
        .pick_file()
    else {
        return Ok(None);
    };
    let parent = input.parent().unwrap_or(Path::new("."));
    let license = if let Some(p) = license {
        p.to_owned()
    } else {
        let Some(p) = rfd::FileDialog::new()
            .set_title("モデルの出典・ライセンスファイルを選択")
            .set_directory(parent)
            .pick_file()
        else {
            return Ok(None);
        };
        p
    };
    let text = mesh_converter::read_license(&license, encoding)?;
    let Some(output) = rfd::FileDialog::new()
        .set_title("cmeshの保存先を指定")
        .set_directory(parent)
        .set_file_name(format!(
            "{}.cmesh.zst",
            input.file_stem().unwrap_or_default().to_string_lossy()
        ))
        .add_filter("Clustered Mesh", &["cmesh.zst", "cmesh"])
        .save_file()
    else {
        return Ok(None);
    };
    if !mesh_converter::is_model_path(&output) {
        return Err("保存先は.cmeshまたは.cmesh.zstにしてください".into());
    }
    let overwrite = output.exists()
        || clustered_mesh::companion_path(&output, "cmeshmat").exists()
        || clustered_mesh::companion_path(&output, "report.json").exists();
    if overwrite
        && rfd::MessageDialog::new()
            .set_title("出力の上書き確認")
            .set_description("cmeshまたは変換レポートが存在します。上書きしますか？")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
    {
        return Ok(None);
    }
    mesh_converter::convert(&input, &output, config, &text, overwrite)?;
    Ok(Some(output))
}
#[cfg(not(windows))]
pub fn dialog_convert(
    _config: Config,
    _encoding: &str,
    _license: Option<&Path>,
) -> Result<Option<PathBuf>> {
    Err("OSのファイル選択はWindows版で対応しています。CLIのconvertを使用してください".into())
}
fn origin_allowed(origin: &str) -> bool {
    if origin == "https://nagakagachi.github.io" {
        return true;
    }
    ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|prefix| {
            origin
                .strip_prefix(prefix)
                .is_some_and(|port| !port.is_empty() && port.parse::<u16>().is_ok())
        })
}
fn header(request: &Request, name: &'static str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_owned())
}
fn respond(request: Request, code: u16, value: serde_json::Value, origin: Option<&str>) {
    let mut response = Response::from_string(value.to_string())
        .with_status_code(StatusCode(code))
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
    if let Some(origin) = origin {
        response.add_header(Header::from_bytes("Access-Control-Allow-Origin", origin).unwrap());
        response.add_header(Header::from_bytes("Vary", "Origin").unwrap());
        response.add_header(
            Header::from_bytes("Access-Control-Allow-Methods", "GET, POST, OPTIONS").unwrap(),
        );
        response.add_header(
            Header::from_bytes(
                "Access-Control-Allow-Headers",
                "Content-Type, X-Cmesh-Request",
            )
            .unwrap(),
        );
        response.add_header(
            Header::from_bytes("Access-Control-Allow-Private-Network", "true").unwrap(),
        );
    }
    let _ = request.respond(response);
}

pub fn run(port: u16) -> Result<()> {
    let server = Server::http(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let state = Arc::new(Mutex::new(State {
        protocol: "cmesh-converter-7",
        phase: "idle".into(),
        message: "変換サービスに接続しました".into(),
        ..Default::default()
    }));
    println!("変換サービス: http://127.0.0.1:{port}（このPC専用、終了はCtrl+C）");
    for mut request in server.incoming_requests() {
        let origin = header(&request, "Origin");
        if origin.as_ref().is_some_and(|o| !origin_allowed(o)) {
            respond(
                request,
                403,
                serde_json::json!({"error":"Origin is not allowed"}),
                None,
            );
            continue;
        }
        let origin = origin.as_deref();
        if request.method() == &Method::Options {
            respond(request, 204, serde_json::Value::Null, origin);
            continue;
        }
        match (request.method(), request.url()) {
            (&Method::Get, "/status") => {
                let value = serde_json::to_value(&*state.lock().unwrap())?;
                respond(request, 200, value, origin);
            }
            (&Method::Post, "/convert") => {
                // カスタムヘッダーとOriginを必須にし、外部サイトからの単純POSTを拒否する。
                if origin.is_none() || header(&request, "X-Cmesh-Request").as_deref() != Some("1") {
                    respond(
                        request,
                        403,
                        serde_json::json!({"error":"OriginとX-Cmesh-Requestが必要です"}),
                        origin,
                    );
                    continue;
                }
                let mut body = String::new();
                if request
                    .as_reader()
                    .take(4097)
                    .read_to_string(&mut body)
                    .is_err()
                    || body.len() > 4096
                {
                    respond(
                        request,
                        400,
                        serde_json::json!({"error":"リクエストが不正です"}),
                        origin,
                    );
                    continue;
                }
                let options: ConvertRequest = match serde_json::from_str(&body) {
                    Ok(o) => o,
                    Err(e) => {
                        respond(
                            request,
                            400,
                            serde_json::json!({"error":e.to_string()}),
                            origin,
                        );
                        continue;
                    }
                };
                if options.config.validate().is_err()
                    || !["utf-8", "windows-1252"].contains(&options.license_encoding.as_str())
                {
                    respond(
                        request,
                        400,
                        serde_json::json!({"error":"変換設定が不正です"}),
                        origin,
                    );
                    continue;
                }
                {
                    let mut s = state.lock().unwrap();
                    if s.busy {
                        drop(s);
                        respond(
                            request,
                            409,
                            serde_json::json!({"error":"既に変換中です"}),
                            origin,
                        );
                        continue;
                    }
                    s.busy = true;
                    s.phase = "running".into();
                    s.message =
                        "入力・ライセンス・保存先を選択してください。選択後に変換します".into();
                    s.result_ready = false;
                    s.output = None;
                    s.output_name.clear();
                }
                let job = state.clone();
                std::thread::spawn(move || {
                    let result = std::panic::catch_unwind(|| {
                        dialog_convert(options.config, &options.license_encoding, None)
                            .map_err(|e| e.to_string())
                    });
                    let mut s = job.lock().unwrap();
                    s.busy = false;
                    match result {
                        Ok(Ok(Some(path))) => {
                            s.output_name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into();
                            s.message = format!("変換完了: {}", s.output_name);
                            s.phase = "done".into();
                            s.result_ready = true;
                            s.output = Some(path);
                        }
                        Ok(Ok(None)) => {
                            s.phase = "cancelled".into();
                            s.message = "変換をキャンセルしました".into();
                        }
                        Ok(Err(e)) => {
                            s.phase = "error".into();
                            s.message = e;
                        }
                        Err(_) => {
                            s.phase = "error".into();
                            s.message =
                                "変換処理が異常終了しました。元データと形式を確認してください"
                                    .into();
                        }
                    }
                });
                respond(request, 202, serde_json::json!({"accepted":true}), origin);
            }
            (&Method::Get, path) if path == "/result" || path == "/result-materials" => {
                // 最後にユーザーが生成した2ファイルだけを配信する。任意パスは受け取らない。
                let material_result = path == "/result-materials";
                let path = state.lock().unwrap().output.clone();
                let Some(path) = path else {
                    respond(
                        request,
                        404,
                        serde_json::json!({"error":"変換済みファイルがありません"}),
                        origin,
                    );
                    continue;
                };
                let path = if material_result {
                    clustered_mesh::companion_path(&path, "cmeshmat")
                } else {
                    path
                };
                match fs::File::open(path) {
                    Ok(file) if file.metadata()?.len() <= clustered_mesh::MAX_FILE_BYTES as u64 => {
                        let mut response = Response::from_file(file)
                            .with_header(
                                Header::from_bytes("Content-Type", "application/octet-stream")
                                    .unwrap(),
                            )
                            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                        if let Some(o) = origin {
                            response.add_header(
                                Header::from_bytes("Access-Control-Allow-Origin", o).unwrap(),
                            );
                        }
                        let _ = request.respond(response);
                    }
                    _ => respond(
                        request,
                        400,
                        serde_json::json!({"error":"成果物を読み込めません（512MiB上限）"}),
                        origin,
                    ),
                }
            }
            _ => respond(
                request,
                404,
                serde_json::json!({"error":"Not found"}),
                origin,
            ),
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origins_are_explicit() {
        assert!(origin_allowed("http://127.0.0.1:8786"));
        assert!(origin_allowed("https://nagakagachi.github.io"));
        for o in [
            "null",
            "https://evil.example",
            "http://127.0.0.1.evil:8786",
            "http://localhost:80@evil.example",
            "http://localhost:",
        ] {
            assert!(!origin_allowed(o));
        }
    }
}
