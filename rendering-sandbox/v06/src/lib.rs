mod ambient_occlusion;
mod clustered_mesh;
mod draw_pass;
mod foliage;
mod geometry_pipeline;
mod gpu;
mod height;
mod host;
mod model_placement;
mod models;
mod polar_shadow;
mod primitive;
mod profiler;
mod renderer;
mod scene;
mod shadow_projection;
mod sky;
mod terrain_draw;
mod volumetric_fog;
mod wireframe;

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    host::run()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start() -> Result<(), wasm_bindgen::JsValue> {
    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);
    run().map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn load_clustered_mesh(
    bytes: Vec<u8>,
    material_bytes: Vec<u8>,
    name: String,
    material_name: String,
) -> Result<(), wasm_bindgen::JsValue> {
    host::request_model_load(bytes, material_bytes, &name, &material_name)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&e))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn model_file_status(message: String, loading: bool) {
    host::model_file_status(message, loading);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn request_view_copy() {
    host::request_view_copy();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn smoke() -> Result<(), Box<dyn std::error::Error>> {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await?;
        let no_timestamps = std::env::args().any(|s| s == "--no-timestamps");
        let fallback = std::env::args().any(|s| s == "--workgroup");
        let requested = (if no_timestamps {
            wgpu::Features::empty()
        } else {
            wgpu::Features::TIMESTAMP_QUERY
        }) | (if fallback {
            wgpu::Features::empty()
        } else {
            wgpu::Features::SUBGROUP
        });
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features() & requested,
                ..Default::default()
            })
            .await?;
        if std::env::args().any(|arg| arg == "--ao-reference-only") {
            return ambient_occlusion::validate_reference(&device, &queue);
        }
        if std::env::args().any(|arg| arg == "--placement-only") {
            return model_placement::validate_reference(&device, &queue);
        }
        let cache_only = std::env::args().any(|arg| arg == "--polar-only");
        let fog_only = std::env::args().any(|arg| arg == "--fog-only");
        let primitive_only = std::env::args().any(|arg| arg == "--primitive-only");
        let mut r = renderer::Renderer::new(&device);
        let mut timer = profiler::GpuProfiler::new(&device, &queue);
        let mut s = scene::Settings::default();
        let mut c = scene::Camera::default();
        c.pitch = 0.6;
        if std::env::args().any(|arg| arg == "--csm-bias-only") {
            s.terrain_enabled = true;
            s.primitives.enabled = true;
            r.resize(&device, [640, 360]);
            s.amplitude = 0.;
            s.radius = 128.;
            s.shadow_distance = 128.;
            s.polar.enabled = false;
            s.fog.enabled = false;
            s.atmosphere_fog = false;
            s.primitives.side = 32.;
            s.primitives.height = 12.;
            s.primitives.width = 4.;
            s.trees = false;
            c.position = glam::Vec3::new(0., 18., 45.);
            c.pitch = 0.4;
            c.yaw = 0.;
            if let Some(path) = std::env::args().skip_while(|s| s != "--model").nth(1) {
                let (bytes, materials) = ::clustered_mesh::read_pair(std::path::Path::new(&path))?;
                r.load_clustered_mesh(&device, &queue, &bytes, &materials)?;
                s.model_enabled = true;
            }
            let mut reference = None;
            for mode in [
                scene::CsmBiasMode::None,
                scene::CsmBiasMode::Caster,
                scene::CsmBiasMode::Receiver,
            ] {
                s.csm_bias_mode = mode;
                s.debug = 1;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let depth = read_output(&device, &queue, &r)?;
                if let Some(old) = &reference {
                    assert_eq!(&depth, old, "CSMバイアスでメイン深度が変化しない");
                } else {
                    reference = Some(depth);
                }
                s.debug = 0;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                if let Some(path) = std::env::args().skip_while(|s| s != "--capture").nth(1) {
                    capture_ppm(
                        &device,
                        &queue,
                        &r,
                        std::path::Path::new(&path),
                        &format!("csm-{mode:?}"),
                    )?;
                }
                println!("PASS CSM {mode:?}: main depth unchanged; shadow and forward validated");
            }
            s.csm_bias_mode = scene::CsmBiasMode::Caster;
            s.pcf = 2;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            println!("PASS CSM caster PCF 5x5");
            return Ok(());
        }
        if std::env::args()
            .any(|arg| arg == "--draw-pass-only" || arg == "--geometry-pipeline-only")
        {
            use draw_pass::ModelKind;
            if let Some(path) = std::env::args().skip_while(|s| s != "--model").nth(1) {
                let (bytes, materials) = ::clustered_mesh::read_pair(std::path::Path::new(&path))?;
                r.load_clustered_mesh(&device, &queue, &bytes, &materials)?;
            }
            r.resize(&device, [640, 360]);
            s.amplitude = 0.;
            s.radius = 128.;
            s.density = 4;
            s.polar.enabled = false;
            s.fog.enabled = false;
            s.atmosphere_fog = false;
            s.shadows = false;
            s.primitives.side = 32.;
            s.primitives.height = 12.;
            s.primitives.width = 4.;
            c.position = glam::Vec3::new(0., 18., 45.);
            c.pitch = 0.4;
            c.yaw = 0.;
            let preview_model = models::ModelSettings::default();
            for kind in [
                ModelKind::Terrain,
                ModelKind::Primitives,
                ModelKind::Foliage,
                ModelKind::ClusteredMesh,
            ] {
                if kind == ModelKind::ClusteredMesh && r.clustered.is_none() {
                    continue;
                }
                r.configure_model(
                    &device,
                    if kind == ModelKind::Foliage {
                        Some(&preview_model)
                    } else {
                        None
                    },
                );
                s.terrain_enabled = kind == ModelKind::Terrain;
                s.primitives.enabled = kind == ModelKind::Primitives;
                // Modelerはシーンの樹木表示フラグから独立したプレビュー対象。
                s.trees = false;
                s.model_enabled = kind == ModelKind::ClusteredMesh;
                s.freeze = false;
                s.wire = false;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let normal = read_output(&device, &queue, &r)?;
                if std::env::args().any(|a| a == "--geometry-pipeline-only") {
                    s.shadows = true;
                    s.debug = 1;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    let main_depth = read_output(&device, &queue, &r)?;
                    for mode in [
                        scene::CsmBiasMode::None,
                        scene::CsmBiasMode::Caster,
                        scene::CsmBiasMode::Receiver,
                        scene::CsmBiasMode::Caster,
                    ] {
                        s.csm_bias_mode = mode;
                        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                        assert_eq!(
                            main_depth,
                            read_output(&device, &queue, &r)?,
                            "{kind:?}: Shadow PSOの変更がメイン深度に影響しない"
                        );
                    }
                    s.debug = 0;
                    if kind == ModelKind::ClusteredMesh {
                        let visible = r
                            .clustered
                            .as_ref()
                            .unwrap()
                            .smoke_counts(&device, &queue)?;
                        for mode in 1..=9 {
                            s.model_surface = mode;
                            s.wire = false;
                            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                            let debug = read_output(&device, &queue, &r)?;
                            assert_ne!(normal, debug, "属性表示{mode}が切り替わる");
                            assert_eq!(
                                visible,
                                r.clustered
                                    .as_ref()
                                    .unwrap()
                                    .smoke_counts(&device, &queue)?,
                                "属性表示でも可視結果は共通"
                            );
                            s.wire = true;
                            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                            assert_ne!(
                                debug,
                                read_output(&device, &queue, &r)?,
                                "属性表示{mode}にもワイヤが重なる"
                            );
                        }
                        s.model_surface = 0;
                    }
                    s.shadows = false;
                    s.wire = false;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    assert_eq!(
                        normal,
                        read_output(&device, &queue, &r)?,
                        "デバッグ切り替え後に通常表示へ復帰する"
                    );
                    println!(
                        "PASS {kind:?}: explicit ZPre/Shadow/Base variants; depth isolation; debug roundtrip"
                    );
                }
                s.wire = true;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let wire = read_output(&device, &queue, &r)?;
                let changed = normal.iter().zip(&wire).filter(|(a, b)| a != b).count();
                assert!(changed > 0, "{kind:?}: ワイヤ表示が通常表示に反映される");
                if let Some(path) = std::env::args().skip_while(|s| s != "--capture").nth(1) {
                    capture_ppm(
                        &device,
                        &queue,
                        &r,
                        std::path::Path::new(&path),
                        &format!("wire-{kind:?}"),
                    )?;
                }
                // 可視インスタンスを凍結したままOFFにする。残存する線だけを確実に検出する。
                s.freeze = true;
                s.terrain_enabled = false;
                s.primitives.enabled = false;
                s.trees = false;
                s.model_enabled = false;
                r.modeler = false;
                s.wire = false;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let hidden = read_output(&device, &queue, &r)?;
                s.wire = true;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                assert_eq!(
                    hidden,
                    read_output(&device, &queue, &r)?,
                    "{kind:?}: 非表示モデルのワイヤが残らない"
                );
                println!(
                    "PASS {kind:?}: wire changes {changed} bytes; hidden+frozen image matches exactly"
                );
            }
            return Ok(());
        }
        if let Some(path) = std::env::args().skip_while(|s| s != "--model").nth(1) {
            let (bytes, materials) = ::clustered_mesh::read_pair(std::path::Path::new(&path))?;
            r.load_clustered_mesh(&device, &queue, &bytes, &materials)?;
            let model = r.clustered.as_ref().unwrap();
            println!("{}", model.summary);
            let min = glam::Vec3::from_array(model.bounds.0);
            let max = glam::Vec3::from_array(model.bounds.1);
            let center = (min + max) * 0.5;
            println!("Bounds: {min:?} .. {max:?}");
            c.position = center + glam::Vec3::new(0.55, 0.45, 0.65) * (max - min).length();
            let direction = (center - c.position).normalize();
            c.pitch = (-direction.y).asin();
            c.yaw = (-direction.x).atan2(-direction.z);
            s.trees = false;
            s.terrain_enabled = false;
            s.model_terrain_snap = false;
            s.primitives.enabled = false;
            s.polar.enabled = false;
            s.fog.enabled = false;
            s.atmosphere_fog = false;
            r.resize(&device, [960, 540]);
            if std::env::args().any(|a| a == "--ao-only") {
                use ambient_occlusion::AoDebug;
                c.position =
                    center + glam::Vec3::new(0.55, 0.18, 0.65) * (max - min).length() * 0.4;
                let direction = (center - c.position).normalize();
                c.pitch = (-direction.y).asin();
                c.yaw = (-direction.x).atan2(-direction.z);
                s.ev = 3.;
                s.shadows = true;
                s.ao.radius = 2.;
                let capture = std::env::args().skip_while(|a| a != "--capture").nth(1);
                let mut gtao_raw = None;
                for method in ambient_occlusion::AoMethod::ALL {
                    s.ao.method = method;
                    s.ao.debug = AoDebug::None;
                    s.ao.divisor = 1;
                    s.ao.enabled = false;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    let disabled = read_output(&device, &queue, &r)?;
                    s.ao.enabled = true;
                    s.ao.apply = false;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    assert_eq!(
                        disabled,
                        read_output(&device, &queue, &r)?,
                        "計算ON・適用OFFではライティング不変"
                    );
                    s.ao.apply = true;
                    for divisor in [1, 2] {
                        s.ao.divisor = divisor;
                        for debug in [
                            AoDebug::None,
                            AoDebug::Raw,
                            AoDebug::Filtered,
                            AoDebug::Normals,
                        ] {
                            s.ao.debug = debug;
                            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                            if debug == AoDebug::None {
                                assert_ne!(
                                    disabled,
                                    read_output(&device, &queue, &r)?,
                                    "DiffuseへAO適用"
                                );
                            }
                            if let Some(path) = &capture {
                                capture_ppm(
                                    &device,
                                    &queue,
                                    &r,
                                    std::path::Path::new(path),
                                    &format!("ao-{method:?}-{divisor}-{}", debug.label()),
                                )?;
                            }
                        }
                    }
                    if method == ambient_occlusion::AoMethod::Gtao {
                        s.ao.debug = AoDebug::Raw;
                        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                        gtao_raw = Some(read_output(&device, &queue, &r)?);
                    }
                }
                s.ao.method = ambient_occlusion::AoMethod::Gtao;
                s.ao.debug = AoDebug::Raw;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                assert_eq!(
                    gtao_raw.unwrap(),
                    read_output(&device, &queue, &r)?,
                    "方式切り替え後にGTAOが同じ結果へ戻る"
                );
                s.ao.method = ambient_occlusion::AoMethod::VisibilityBitmask;
                // AO可視化は露出・直接光から独立し、RawDepthの表示も変更しない。
                s.ao.debug = AoDebug::Raw;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let raw = read_output(&device, &queue, &r)?;
                s.ev += 4.;
                s.direct = false;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                assert_eq!(raw, read_output(&device, &queue, &r)?);
                s.debug = 1;
                s.ao.enabled = false;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let depth = read_output(&device, &queue, &r)?;
                s.ao.enabled = true;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                assert_eq!(depth, read_output(&device, &queue, &r)?);
                println!(
                    "PASS AO integration: full/half; raw/filtered/normals; exposure isolation; depth unchanged; apply toggle"
                );
                return Ok(());
            }
            if std::env::args().any(|a| a == "--shadow-projection-study") {
                use shadow_projection::ShadowProjection::{LiSpsm, Uniform};
                let output = std::env::args()
                    .skip_while(|a| a != "--capture")
                    .nth(1)
                    .ok_or("--capture is required")?;
                let direction = glam::Vec3::new(0.55, 0.35, 0.75).normalize();
                c.position = glam::Vec3::new(center.x, min.y + 2., center.z) + direction * 78.;
                c.pitch = direction.y.asin();
                c.yaw = direction.x.atan2(direction.z);
                s.ev = 3.;
                let mut reference = None;
                for (name, modes) in [
                    ("uniform", [Uniform; 4]),
                    ("lispsm", [LiSpsm; 4]),
                    ("mixed", [Uniform, LiSpsm, Uniform, LiSpsm]),
                ] {
                    s.csm_projection = modes;
                    s.polar.enabled = false;
                    s.debug = 1;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    let depth = read_output(&device, &queue, &r)?;
                    if let Some(old) = &reference {
                        assert_eq!(&depth, old, "シャドウ変換でメイン深度が変化しない");
                    } else {
                        reference = Some(depth);
                    }
                    s.debug = 0;
                    for view in ["shade", "mask", "grid", "atlas"] {
                        s.shadow_mask = view == "mask";
                        s.csm_grid = view == "grid";
                        s.csm_colors = view == "grid";
                        s.shadow_debug = view == "atlas";
                        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                        capture_ppm(
                            &device,
                            &queue,
                            &r,
                            std::path::Path::new(&output),
                            &format!("{name}-{view}"),
                        )?;
                    }
                    s.csm_grid = false;
                    s.csm_colors = false;
                    s.shadow_debug = false;
                    s.shadow_mask = false;
                    s.polar.enabled = true;
                    s.polar.source_csm = true;
                    s.polar.source_main_depth = false;
                    s.polar.apply_shadow = true;
                    s.polar.preserve_cache = false;
                    s.polar.overlay = true;
                    s.polar.projected = false;
                    s.polar.size = [256; 2];
                    s.polar.inner_follow_csm = false;
                    s.polar.outer_radius = 150.;
                    smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                    capture_ppm(
                        &device,
                        &queue,
                        &r,
                        std::path::Path::new(&output),
                        &format!("{name}-psc"),
                    )?;
                    println!(
                        "PASS {name}: {:?}; main depth identical; forward, PCF, grid, atlas, PSC source validated",
                        r.shadow_projection_status
                    );
                }
                s.polar.enabled = false;
                s.csm_projection = [LiSpsm; 4];
                s.csm_bias_mode = scene::CsmBiasMode::Receiver;
                s.pcf = 2;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                capture_ppm(
                    &device,
                    &queue,
                    &r,
                    std::path::Path::new(&output),
                    "lispsm-receiver-pcf5",
                )?;
                println!("PASS LiSPSM receiver bias and PCF5x5");
                return Ok(());
            }
            if std::env::args().any(|a| a == "--bias-study") {
                s.shadow_distance = 250.;
                s.csm_split_lambda = 0.5;
                // 同じ観察点を各カスケードの中央へ置き、バイアス変更だけを比較する。
                let direction = glam::Vec3::new(0.55, 0.35, 0.75).normalize();
                let target = glam::Vec3::new(center.x, min.y + 2.0, center.z) + direction * 30.0;
                let final_check = std::env::args().any(|a| a == "--bias-final");
                s.ev = 3.0;
                s.csm_bias_mode = scene::CsmBiasMode::Caster;
                s.caster_volume = false;
                let output = std::env::args()
                    .skip_while(|a| a != "--capture")
                    .nth(1)
                    .ok_or("--capture is required")?;
                for radius in [1, 2] {
                    s.pcf = radius;
                    for (name, fixed, slope) in [
                        ("original", 1.0, 1.0),
                        ("balanced", 0.15, 0.5),
                        ("small", 0.025, 0.5),
                        ("adjusted", 0.025, 1.0),
                        ("none", 0.0, 0.0),
                    ] {
                        if final_check && name != "original" && name != "adjusted" {
                            continue;
                        }
                        s.caster_texel_bias = fixed;
                        s.caster_slope_bias = slope;
                        for (i, distance) in [18., 48., 85., 165.].into_iter().enumerate() {
                            c.position = target + direction * distance;
                            c.pitch = direction.y.asin();
                            c.yaw = direction.x.atan2(direction.z);
                            let cascades = scene::cascades(&s, &c, 16. / 9.);
                            let depth = (target - c.position).dot(c.forward());
                            assert!((depth - distance).abs() < 0.001);
                            let selected =
                                cascades.iter().position(|v| depth <= v.split).unwrap_or(3);
                            assert_eq!(selected, i);
                            println!(
                                "PCF {radius} {name} C{i}: camera={:?}; target={target:?}; split={:.2}; texel={:.4}; fixed={:.4}m",
                                c.position,
                                cascades[i].split,
                                cascades[i].world_texel,
                                fixed * cascades[i].world_texel * s.csm_filter_radius()
                            );
                            for mask in [false, true] {
                                s.shadow_mask = mask;
                                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                                capture_ppm(
                                    &device,
                                    &queue,
                                    &r,
                                    std::path::Path::new(&output),
                                    &format!(
                                        "pcf{radius}-{name}-c{i}-{}",
                                        if mask { "mask" } else { "shade" }
                                    ),
                                )?;
                            }
                            if name == "original" {
                                s.shadow_mask = false;
                                s.csm_colors = true;
                                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                                capture_ppm(
                                    &device,
                                    &queue,
                                    &r,
                                    std::path::Path::new(&output),
                                    &format!("pcf{radius}-c{i}-cascades"),
                                )?;
                                s.csm_colors = false;
                            }
                        }
                    }
                }
                return Ok(());
            }
            let mut counts = Vec::new();
            let initial_camera = c.clone();
            for mode in 0..5 {
                s.wire = mode == 4;
                if mode == 4 {
                    c = initial_camera.clone();
                }
                s.model_colors = mode == 1;
                s.model_isolate = mode == 3;
                s.model_cluster = r.clustered.as_ref().unwrap().chunks.len() as u32 / 2;
                s.culling = mode != 3;
                if mode == 3 {
                    let chunk = &r.clustered.as_ref().unwrap().chunks[s.model_cluster as usize];
                    let min = glam::Vec3::from_array(chunk.min);
                    let max = glam::Vec3::from_array(chunk.max);
                    let center = (min + max) * 0.5;
                    c.position = center - c.forward() * (max - min).length().max(0.5);
                }
                if mode == 2 {
                    c.yaw += std::f32::consts::PI;
                    c.pitch = -c.pitch;
                }
                let mut e = device.create_command_encoder(&Default::default());
                r.encode(&queue, &mut e, &s, &c, &mut timer, 0.016);
                queue.submit([e.finish()]);
                device.poll(wgpu::PollType::wait_indefinitely())?;
                let value = r
                    .clustered
                    .as_ref()
                    .unwrap()
                    .smoke_counts(&device, &queue)?;
                println!("Mode {mode}, main/CSM visible chunks: {value:?}");
                counts.push(value[0]);
                if mode < 2 || mode >= 3 {
                    if let Some(path) = std::env::args().skip_while(|s| s != "--capture").nth(1) {
                        capture_ppm(
                            &device,
                            &queue,
                            &r,
                            std::path::Path::new(&path),
                            match mode {
                                0 => "mesh",
                                1 => "mesh-clusters",
                                3 => "mesh-bounds",
                                _ => "mesh-wire",
                            },
                        )?;
                    }
                }
            }
            // 全属性モードを実GPUで描き、通常表示との切替と同じ可視結果を検証する。
            c = initial_camera.clone();
            s.model_isolate = false;
            s.culling = true;
            s.wire = false;
            s.model_colors = false;
            s.model_surface = 0;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            let normal = read_output(&device, &queue, &r)?;
            for mode in 1..=9 {
                s.model_surface = mode;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                let debug = read_output(&device, &queue, &r)?;
                assert_ne!(normal, debug, "属性モード{mode}が通常描画から切り替わる");
                let visible = r
                    .clustered
                    .as_ref()
                    .unwrap()
                    .smoke_counts(&device, &queue)?;
                assert_eq!(
                    visible[0], counts[0],
                    "属性表示も同じ可視クラスタを使用する"
                );
                if let Some(path) = std::env::args().skip_while(|s| s != "--capture").nth(1) {
                    capture_ppm(
                        &device,
                        &queue,
                        &r,
                        std::path::Path::new(&path),
                        &format!("mesh-attribute-{mode}"),
                    )?;
                }
            }
            println!("Debug Surface modes 1..9 passed");
            assert!(counts[0] > 0 && counts[2] < counts[0]);
            assert_eq!(counts[3], 1, "指定クラスタだけがIndirect描画対象になる");
            return Ok(());
        }
        if cache_only || fog_only || primitive_only {
            use polar_shadow::Mapping;
            r.resize(&device, [640, 360]);
            s.density = 4;
            s.radius = if primitive_only { 16000.0 } else { 256.0 };
            s.primitives.enabled = primitive_only;
            s.polar.enabled = true;
            s.polar.inner_follow_csm = false;
            s.polar.inner_radius = 0.0;
            s.polar.overlay = false;
            s.fog.enabled = fog_only;
            s.csm_apply_shadow = false;
            if primitive_only {
                s.trees = false;
                c.position = glam::Vec3::new(0.0, 6000.0, 6000.0);
                let direction = (-c.position).normalize();
                c.pitch = (-direction.y).asin();
                c.yaw = (-direction.x).atan2(-direction.z);
            }
            let capture = std::env::args().skip_while(|arg| arg != "--capture").nth(1);
            let preview_once = std::env::args().any(|arg| arg == "--preview-once");
            // 同じキャッシュをモード切替で再使用し、各ソースとサーフェイスを確認する。
            for (i, mode) in [Mapping::FullDisk, Mapping::ViewFitted, Mapping::FullDisk]
                .into_iter()
                .enumerate()
            {
                s.polar.mapping = mode;
                s.polar.source_csm = i != 1;
                s.polar.source_main_depth = i != 0;
                if preview_once {
                    s.polar.source_csm = false;
                    s.polar.source_main_depth = true;
                }
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
                if let Some(path) = &capture {
                    capture_ppm(
                        &device,
                        &queue,
                        &r,
                        std::path::Path::new(path),
                        &format!("psc-mode-{i}"),
                    )?;
                }
                if preview_once {
                    println!("PASS: PSC実景プレビュー");
                    return Ok(());
                }
            }
            s.polar.source_csm = false;
            s.polar.source_main_depth = false;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            s.polar.source_main_depth = true;
            for (i, size) in [[256, 512], [512, 256], [1024, 1024]]
                .into_iter()
                .enumerate()
            {
                s.polar.mapping = if i == 1 {
                    Mapping::FullDisk
                } else {
                    Mapping::ViewFitted
                };
                s.polar.size = size;
                s.polar.surface_grid = true;
                s.polar.pcf = i != 1;
                s.polar.overlay = true;
                s.polar.projected = i != 0;
                s.polar.world_debug = true;
                s.polar.xray = i == 1;
                s.polar.grid = true;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            }
            s.polar.surface_grid = false;
            s.polar.world_debug = false;
            s.fog.enabled = true;
            for mode in [Mapping::FullDisk, Mapping::ViewFitted] {
                s.polar.mapping = mode;
                smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            }
            // 履歴を保持したままカメラを動かし、中心がずれた状態のフォグも通す。
            s.polar.mapping = Mapping::FullDisk;
            s.polar.preserve_cache = true;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            c.position.x += 16.0;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            s.polar.caster_bias_constant = 128.0;
            s.polar.caster_bias_scale = 8.0;
            s.polar.caster_bias_limit = 2048.0;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            s.polar.enabled = false;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            s.fog.density = 0.0;
            s.fog.divisor = 8;
            r.resize(&device, [321, 181]);
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            s.fog.enabled = false;
            s.primitives.enabled = false;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            println!(
                "PASS: 統合PSCの両マッピング・各ソース・PCF・解像度・デバッグ・フォグ・無効化"
            );
            return Ok(());
        }
        s.wire = true;
        for _ in 0..48 {
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
        }
        assert!(!r.foliage.needs_frame, "配置生成が完了する");
        if let Some(path) = std::env::args().skip_while(|s| s != "--capture").nth(1) {
            r.resize(&device, [1280, 720]);
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            capture_ppm(&device, &queue, &r, std::path::Path::new(&path), "combined")?;
        }

        for lod in 0..4 {
            s.leaf_lod = lod;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
            let counts = r.foliage.visible_counts;
            assert_eq!(
                counts[..3].iter().sum::<u32>() * 24,
                counts[3..].iter().sum::<u32>()
            );
            for l in 0..4 {
                if l != lod as usize {
                    assert_eq!(counts[3 + l], 0);
                }
            }
        }
        s.trees = false;
        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
        assert_eq!(r.foliage.visible_counts, [0; 7]);
        s.trees = true;
        s.leaf_lod = 0;
        c.position = glam::Vec3::new(0., 6., 18.);
        c.yaw = 0.;
        c.pitch = 0.;
        r.configure_model(&device, Some(&models::ModelSettings::default()));
        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
        assert_eq!(r.foliage.visible_counts.iter().take(3).sum::<u32>(), 1);
        assert_eq!(r.foliage.visible_counts[3], 24);
        r.cluster_mode = 2;
        r.configure_model(&device, Some(&models::ModelSettings::default()));
        c.position = glam::Vec3::new(0., 1., 15.);
        smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
        assert_eq!(&r.foliage.visible_counts[3..], &[1, 1, 1, 1]);
        for debug in 0..3 {
            s.debug = debug;
            s.shadow_debug = true;
            s.sky_debug = true;
            s.specular_debug = true;
            smoke_frame(&device, &queue, &mut r, &mut timer, &s, &c)?;
        }
        if timer.supported() {
            assert!(
                timer
                    .milliseconds
                    .is_some_and(|ms| ms.is_finite() && ms >= 0.)
            );
        } else {
            assert!(timer.milliseconds.is_none());
        }
        println!(
            "PASS: DX12 / 配置完了・4LOD・OFF・Modeler・LOD比較・画像デバッグ / {:?} / GPU Frame {:?} ms",
            device.features(),
            timer.milliseconds
        );
        Ok(())
    })
}
#[cfg(not(target_arch = "wasm32"))]
fn smoke_frame(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    r: &mut renderer::Renderer,
    t: &mut profiler::GpuProfiler,
    s: &scene::Settings,
    c: &scene::Camera,
) -> Result<(), wgpu::PollError> {
    let mut e = d.create_command_encoder(&Default::default());
    t.begin(r.frame + 1, true);
    r.prepare_screen(d, s);
    r.encode(q, &mut e, s, c, t, 1.0 / 60.0);
    {
        let view = r.output.create_view(&Default::default());
        let _p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("計測終端検証"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: t.render_writes("検証終端"),
            occlusion_query_set: None,
        });
    }
    t.resolve(&mut e);
    q.submit([e.finish()]);
    t.submitted(|| {});
    r.foliage.submitted(|| {});
    // 無人検証に限って完了を待つ。対話描画では同期waitを使わない。
    d.poll(wgpu::PollType::wait_indefinitely())?;
    t.collect();
    r.foliage.collect();
    Ok(())
}

// 診断CLIだけで画像を読戻す。対話版の画面出力や通常フレームでは実行しない。
#[cfg(not(target_arch = "wasm32"))]
fn read_output(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    r: &renderer::Renderer,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let [w, h] = r.size;
    let pitch = (w * 4).div_ceil(256) * 256;
    let b = gpu::buffer(
        d,
        "画像確認用",
        pitch as u64 * h as u64,
        wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    );
    let mut e = d.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &r.output,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &b,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    q.submit([e.finish()]);
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let callback = result.clone();
    b.slice(..).map_async(wgpu::MapMode::Read, move |v| {
        *callback.lock().unwrap() = Some(v);
    });
    d.poll(wgpu::PollType::wait_indefinitely())?;
    result.lock().unwrap().take().expect("画像読戻し完了")?;
    let data = b.slice(..).get_mapped_range();
    let mut bytes = format!("P6\n{w} {h}\n255\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let offset = (y * pitch + x * 4) as usize;
            bytes.extend_from_slice(&data[offset..offset + 3]);
        }
    }
    drop(data);
    b.unmap();
    Ok(bytes)
}
#[cfg(not(target_arch = "wasm32"))]
fn capture_ppm(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    r: &renderer::Renderer,
    path: &std::path::Path,
    name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = read_output(d, q, r)?;
    std::fs::create_dir_all(path)?;
    std::fs::write(path.join(format!("{name}.ppm")), bytes)?;
    Ok(())
}

/// 配布サンプル一覧をホストのUIへ渡す。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn set_model_catalog(bytes: Vec<u8>) {
    host::set_model_catalog(bytes);
}

/// ローカル変換サービスの状態だけをUIへ通知する。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn converter_status(message: String, busy: bool, ready: bool) {
    host::converter_status(message, busy, ready);
}
