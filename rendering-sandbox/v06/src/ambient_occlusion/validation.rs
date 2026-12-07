use super::*;

// 参照用CLIだけでGPU結果を読み戻す。対話版のAO処理に同期は入れない。
pub fn validate_reference(
    d: &wgpu::Device,
    q: &wgpu::Queue,
) -> Result<(), Box<dyn std::error::Error>> {
    let size = [97, 65];
    let depth = texture(
        d,
        "AO Reference Depth",
        size,
        wgpu::TextureFormat::Depth32Float,
        T::RENDER_ATTACHMENT | T::TEXTURE_BINDING,
        1,
    );
    let module = shader(
        d,
        "AO Reference Plane",
        &["
        @vertex fn plane(@builtin(vertex_index) id:u32)->@builtin(position) vec4f {
            let p=vec2f(f32((id<<1u)&2u),f32(id&2u));return vec4f(p*2.0-1.0,0.0125,1.0);
        }
        @vertex fn slanted(@builtin(vertex_index) id:u32)->@builtin(position) vec4f {
            let p=vec2f(f32((id<<1u)&2u),f32(id&2u));let xy=p*2.0-1.0;
            return vec4f(xy,0.0125+xy.x*0.004+xy.y*0.002,1.0);
        }
        @vertex fn foreground(@builtin(vertex_index) id:u32)->@builtin(position) vec4f {
            let p=vec2f(f32((id<<1u)&2u),f32(id&2u));return vec4f(p*2.0-1.0,0.016666667,1.0);
        }
    "],
    );
    let plane = pipeline(
        d,
        "AO Reference Plane",
        &module,
        "plane",
        None,
        &[],
        wgpu::TextureFormat::Depth32Float,
        Some((wgpu::CompareFunction::Greater, true)),
        wgpu::PrimitiveTopology::TriangleList,
        None,
    );
    let foreground = pipeline(
        d,
        "AO Reference Foreground",
        &module,
        "foreground",
        None,
        &[],
        wgpu::TextureFormat::Depth32Float,
        Some((wgpu::CompareFunction::Greater, true)),
        wgpu::PrimitiveTopology::TriangleList,
        None,
    );
    let slanted = pipeline(
        d,
        "AO Reference Slanted Plane",
        &module,
        "slanted",
        None,
        &[],
        wgpu::TextureFormat::Depth32Float,
        Some((wgpu::CompareFunction::Greater, true)),
        wgpu::PrimitiveTopology::TriangleList,
        None,
    );
    let mut ao = AmbientOcclusion::new(d, &depth, size);
    let mut s = Settings::default();
    s.ao.radius = 2.0;
    // 人工的な1mの段差を4m先に置くため、CORTAOの画面半径上限も広げる。
    s.ao.cortao.max_screen_radius = 0.5;
    s.ao.sampling.jitter = false;
    let c = Camera::default();
    let mut timer = GpuProfiler::new(d, q);
    validate_bitmasks(d, q)?;
    for method in AoMethod::ALL {
        s.ao.method = method;
        for divisor in [1, 2] {
            s.ao.divisor = divisor;
            ao.rebuild(d, &depth, size, divisor);
            for mode in 0..if method == AoMethod::Cortao { 4 } else { 3 } {
                let mut e = d.create_command_encoder(&Default::default());
                let view = depth.create_view(&Default::default());
                {
                    let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("AO Reference Geometry"),
                        color_attachments: &[],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(0.),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    if mode > 0 {
                        p.set_pipeline(if mode == 3 { &slanted } else { &plane });
                        p.draw(0..3, 0..1);
                    }
                    if mode == 2 {
                        p.set_scissor_rect(0, 0, size[0] / 2, size[1]);
                        p.set_pipeline(&foreground);
                        p.draw(0..3, 0..1);
                    }
                }
                ao.encode(q, &mut e, &s, &c, &mut timer);
                q.submit([e.finish()]);
                let values = read_visibility(d, q, &ao.resources.raw)?;
                assert!(
                    values
                        .iter()
                        .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
                    "AOが有限の可視率である"
                );
                let min = values.iter().copied().fold(1., f32::min);
                let mean = values.iter().sum::<f32>() / values.len() as f32;
                if mode != 2 {
                    assert!(
                        min > 0.98,
                        "空・平面が自己遮蔽しない: min={min}, mean={mean}"
                    );
                } else {
                    assert!(min < 0.9, "遮蔽物のAOが生じる: min={min}, mean={mean}");
                }
                println!(
                    "PASS AO reference {method:?} divisor={divisor} mode={mode}: min={min:.4}, mean={mean:.4}"
                );
                if mode == 2 {
                    s.ao.filter = false;
                    let mut e = d.create_command_encoder(&Default::default());
                    ao.encode(q, &mut e, &s, &c, &mut timer);
                    q.submit([e.finish()]);
                    assert_eq!(
                        read_visibility(d, q, &ao.resources.raw)?,
                        read_visibility(d, q, &ao.resources.filtered)?,
                        "フィルタOFFでRawを維持"
                    );
                    s.ao.filter = true;
                    if method == AoMethod::Cortao {
                        for samples in [1, 4, 32, 64] {
                            s.ao.cortao.samples = samples;
                            let mut e = d.create_command_encoder(&Default::default());
                            ao.encode(q, &mut e, &s, &c, &mut timer);
                            q.submit([e.finish()]);
                            let v = read_visibility(d, q, &ao.resources.raw)?;
                            assert!(v.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)));
                            // 1サンプル・ジッターOFFでは段差と平行な方向だけを探す場合がある。
                            if samples >= 4 {
                                assert!(v.iter().any(|x| *x < 1.0), "CORTAOで遮蔽物を捕捉する");
                            }
                        }
                        s.ao.cortao.samples = 16;
                        println!("PASS CORTAO sample counts 1/4/32/64 divisor={divisor}");
                        validate_inspection(
                            d, q, &mut ao, &depth, &mut s, &c, &mut timer, &values,
                        )?;
                    }
                    if method == AoMethod::VisibilityBitmask {
                        let mut previous = vec![1.0; values.len()];
                        for thickness in [0.0, 0.1, 0.5, 2.0] {
                            s.ao.visibility_bitmask.thickness = thickness;
                            let mut e = d.create_command_encoder(&Default::default());
                            ao.encode(q, &mut e, &s, &c, &mut timer);
                            q.submit([e.finish()]);
                            let current = read_visibility(d, q, &ao.resources.raw)?;
                            if thickness == 0.0 {
                                assert!(current.iter().all(|v| *v == 1.0), "厚みゼロは遮蔽なし");
                            }
                            assert!(
                                current.iter().zip(&previous).all(|(a, b)| *a <= *b + 1e-6),
                                "厚みを増すと可視率は増えない"
                            );
                            previous = current;
                        }
                        s.ao.visibility_bitmask.thickness = 0.2;
                        println!("PASS VB thickness zero and monotonic coverage divisor={divisor}");
                    }
                }
            }
        }
    }
    Ok(())
}
fn read_visibility(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    // 診断用コピーに限り、通常のサンプル・Storage用途へCOPY_SRCを追加する。
    let width = texture.width();
    let height = texture.height();
    let pitch = (width * 4).div_ceil(256) * 256;
    let read = buffer(
        d,
        "AO Reference Readback",
        pitch as u64 * height as u64,
        B::COPY_DST | B::MAP_READ,
    );
    let mut e = d.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    q.submit([e.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    d.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    let data = read.slice(..).get_mapped_range();
    let mut output = Vec::new();
    for row in data.chunks(pitch as usize) {
        for b in row[..width as usize * 4].chunks_exact(4) {
            output.push(f32::from_le_bytes(b.try_into()?));
        }
    }
    drop(data);
    read.unmap();
    Ok(output)
}

fn validate_bitmasks(d: &wgpu::Device, q: &wgpu::Queue) -> Result<(), Box<dyn std::error::Error>> {
    let functions = include_str!("../shaders/ao-visibility-bitmask.wgsl")
        .split("fn sampleMask")
        .next()
        .unwrap();
    let tests = "
        @group(0) @binding(0) var<storage,read_write> output:array<u32>;
        @compute @workgroup_size(1) fn maskTests() {
            output[0]=sectorMask(0.0,1.0,32u);
            output[1]=sectorMask(0.5,0.5,32u);
            output[2]=sectorMask(1.0,1.0,32u);
            output[3]=sectorMask(0.5,1.0,32u);
            output[4]=sectorMask(0.0,1.0,16u);
            output[5]=sectorMask(0.49999,0.50001,32u);
            output[6]=sectorMask(0.0,0.125,32u)|sectorMask(0.875,1.0,32u);
            output[7]=countOneBits(output[6]);
        }
    ";
    let pipeline = compute(
        d,
        "AO Bitmask Boundary Tests",
        &shader(d, "AO Bitmask Boundary Tests", &[functions, tests]),
        "maskTests",
        None,
    );
    let result = buffer(d, "AO Mask Test Result", 32, B::STORAGE | B::COPY_SRC);
    let read = buffer(d, "AO Mask Test Readback", 32, B::COPY_DST | B::MAP_READ);
    let group = group(
        d,
        &pipeline.get_bind_group_layout(0),
        &[result.as_entire_binding()],
    );
    let mut e = d.create_command_encoder(&Default::default());
    {
        let mut p = e.begin_compute_pass(&Default::default());
        p.set_pipeline(&pipeline);
        p.set_bind_group(0, &group, &[]);
        p.dispatch_workgroups(1, 1, 1);
    }
    e.copy_buffer_to_buffer(&result, 0, &read, 0, 32);
    q.submit([e.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    d.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    let values: Vec<u32> = read
        .slice(..)
        .get_mapped_range()
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    read.unmap();
    assert_eq!(
        values,
        [0xffffffff, 0, 0, 0xffff0000, 0xffff, 0x18000, 0xf000000f, 8]
    );
    println!("PASS AO bitmask boundaries: empty/full/32-bit endpoint/disjoint holes/popcount");
    Ok(())
}

fn read_capture(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    source: &wgpu::Buffer,
) -> Result<inspector::Snapshot, Box<dyn std::error::Error>> {
    let read = buffer(
        d,
        "CORTAO取得検証",
        source.size(),
        B::MAP_READ | B::COPY_DST,
    );
    let mut e = d.create_command_encoder(&Default::default());
    e.copy_buffer_to_buffer(source, 0, &read, 0, source.size());
    q.submit([e.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    d.poll(wgpu::PollType::wait_indefinitely())?;
    rx.recv()??;
    let data = read.slice(..).get_mapped_range();
    let result = bytemuck::pod_read_unaligned(&data);
    drop(data);
    read.unmap();
    Ok(result)
}
fn validate_inspection(
    d: &wgpu::Device,
    q: &wgpu::Queue,
    ao: &mut AmbientOcclusion,
    depth: &wgpu::Texture,
    s: &mut Settings,
    c: &Camera,
    timer: &mut GpuProfiler,
    baseline: &[f32],
) -> Result<(), Box<dyn std::error::Error>> {
    s.ao.cortao.inspection.enabled = true;
    ao.configure_inspection(d, depth, s);
    let mut e = d.create_command_encoder(&Default::default());
    ao.encode(q, &mut e, s, c, timer);
    q.submit([e.finish()]);
    ao.submitted(|| {});
    d.poll(wgpu::PollType::wait_indefinitely())?;
    ao.collect();
    assert!(
        ao.inspection_snapshot().is_some(),
        "UI用の非同期コピーが完了する"
    );
    let overlay = texture(
        d,
        "CORTAO解析表示検証",
        ao.full_size,
        wgpu::TextureFormat::Rgba8Unorm,
        T::RENDER_ATTACHMENT,
        1,
    );
    let overlay_view = overlay.create_view(&Default::default());
    let mut overlay_encoder = d.create_command_encoder(&Default::default());
    {
        let mut p = overlay_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("CORTAO解析表示検証"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &overlay_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        ao.draw_inspection(&mut p);
    }
    q.submit([overlay_encoder.finish()]);
    let captured = read_capture(d, q, &ao.inspection.as_ref().unwrap().data)?;
    assert_eq!(captured.info[2], 1);
    assert_eq!(captured.pixel[..2], [ao.size[0] / 2, ao.size[1] / 2]);
    let raw = read_visibility(d, q, &ao.resources.raw)?;
    assert_eq!(raw, baseline, "詳細取得で通常AOを変えない");
    assert_eq!(
        captured.normal_visibility[3],
        raw[(ao.size[1] / 2 * ao.size[0] + ao.size[0] / 2) as usize]
    );
    let samples = &captured.samples[..captured.info[0] as usize];
    assert_eq!(
        captured.info[1],
        samples.iter().fold(0, |bits, p| bits | p.mask[1])
    );
    assert_eq!(
        captured.info[1],
        samples.iter().fold(0, |bits, p| bits | p.mask[3])
    );
    assert!(
        samples
            .iter()
            .all(|p| p.mask[0] <= 6 && p.position_mip.iter().all(|v| v.is_finite()))
    );
    s.ao.cortao.inspection.freeze = true;
    let mut moved = c.clone();
    moved.position += glam::Vec3::new(9., 3., -7.);
    moved.yaw += 0.4;
    let mut e = d.create_command_encoder(&Default::default());
    ao.encode(q, &mut e, s, &moved, timer);
    q.submit([e.finish()]);
    let frozen = read_capture(d, q, &ao.inspection.as_ref().unwrap().data)?;
    assert_eq!(
        bytemuck::bytes_of(&captured),
        bytemuck::bytes_of(&frozen),
        "カメラ移動でも取得内容と座標が固定される"
    );
    let original_full = ao.full_size;
    let original_divisor = s.ao.divisor;
    let next_size = original_full.map(|v| v + 2);
    let next_depth = texture(
        d,
        "CORTAO固定・サイズ変更",
        next_size,
        wgpu::TextureFormat::Depth32Float,
        T::RENDER_ATTACHMENT | T::TEXTURE_BINDING,
        1,
    );
    ao.rebuild(d, &next_depth, next_size, s.ao.divisor);
    let mut e = d.create_command_encoder(&Default::default());
    ao.encode(q, &mut e, s, &moved, timer);
    q.submit([e.finish()]);
    let resized = read_capture(d, q, &ao.inspection.as_ref().unwrap().data)?;
    assert_eq!(
        bytemuck::bytes_of(&captured),
        bytemuck::bytes_of(&resized),
        "サイズ変更でも固定した内容は維持する"
    );
    ao.rebuild(d, depth, original_full, original_divisor);
    s.ao.cortao.inspection.freeze = false;
    let mut e = d.create_command_encoder(&Default::default());
    ao.encode(q, &mut e, s, &moved, timer);
    q.submit([e.finish()]);
    let live = read_capture(d, q, &ao.inspection.as_ref().unwrap().data)?;
    assert_ne!(
        live.to_world, captured.to_world,
        "ライブ復帰で取得時座標を更新する"
    );
    s.ao.cortao.inspection.enabled = false;
    ao.configure_inspection(d, depth, s);
    assert!(ao.inspection.is_none(), "OFFで専用資源を解放する");
    println!(
        "PASS CORTAO inspection: exact AO/masks; async UI; frozen capture/world transform; resume; release"
    );
    Ok(())
}
