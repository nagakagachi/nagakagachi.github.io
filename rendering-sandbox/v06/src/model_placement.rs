use crate::{gpu::*, scene::Settings};
use std::sync::{Arc, Mutex};
use wgpu::{BufferUsages as B, ShaderStages as S};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PlacementParams {
    anchor: [f32; 4],
    shape: [f32; 4],
    flags: [u32; 4],
}

/// モデル全体の剛体配置。標高生成と同じ関数をGPUで一度だけ評価する。
/// CPUへの非同期コピーはカメラのフレーミング用で、描画・カリングの判定には使わない。
pub struct ModelPlacement {
    pub data: wgpu::Buffer,
    params: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    readback: wgpu::Buffer,
    result: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>,
    key: Option<[u32; 5]>,
    copied_key: Option<[u32; 5]>,
    copy_pending: bool,
    mapping: bool,
    dirty: bool,
    pub offset: [f32; 3],
    pub ready: bool,
    anchor: [f32; 4],
}
impl ModelPlacement {
    pub fn new(d: &wgpu::Device, bounds: ([f32; 3], [f32; 3])) -> Self {
        let data = buffer(d, "モデル配置", 16, B::STORAGE | B::COPY_SRC);
        let params = buffer(d, "モデル配置条件", 48, B::UNIFORM | B::COPY_DST);
        let readback = buffer(d, "モデル配置・カメラ用", 16, B::MAP_READ | B::COPY_DST);
        let l = layout(
            d,
            &[(0, S::COMPUTE, uniform()), (1, S::COMPUTE, storage(false))],
        );
        let group = group(
            d,
            &l,
            &[params.as_entire_binding(), data.as_entire_binding()],
        );
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("モデル配置"),
            bind_group_layouts: &[&l],
            push_constant_ranges: &[],
        });
        let module = shader(
            d,
            "モデル配置",
            &[
                include_str!("shaders/terrain-height-function.wgsl"),
                include_str!("shaders/model-placement.wgsl"),
            ],
        );
        Self {
            data,
            params,
            group,
            readback,
            pipeline: compute(d, "モデル配置", &module, "placeModel", Some(&pl)),
            result: Default::default(),
            key: None,
            copied_key: None,
            copy_pending: false,
            mapping: false,
            dirty: false,
            offset: [0.; 3],
            ready: false,
            anchor: [
                (bounds.0[0] + bounds.1[0]) * 0.5,
                bounds.0[1],
                (bounds.0[2] + bounds.1[2]) * 0.5,
                0.,
            ],
        }
    }
    pub fn encode(&mut self, q: &wgpu::Queue, e: &mut wgpu::CommandEncoder, s: &Settings) {
        let key = [
            s.model_terrain_snap as u32,
            s.seed,
            s.amplitude.to_bits(),
            s.mountain_scale.to_bits(),
            s.model_height_offset.to_bits(),
        ];
        if self.key != Some(key) {
            self.key = Some(key);
            self.ready = false;
            self.dirty = true;
            let params = PlacementParams {
                anchor: self.anchor,
                shape: [s.amplitude, s.mountain_scale, s.model_height_offset, 0.],
                flags: [s.seed, s.model_terrain_snap as u32, 0, 0],
            };
            q.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
            let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("モデル地形配置"),
                timestamp_writes: None,
            });
            p.set_pipeline(&self.pipeline);
            p.set_bind_group(0, &self.group, &[]);
            p.dispatch_workgroups(1, 1, 1);
        }
        if self.dirty && !self.mapping && !self.copy_pending {
            e.copy_buffer_to_buffer(&self.data, 0, &self.readback, 0, 16);
            self.copied_key = self.key;
            self.copy_pending = true;
            self.dirty = false;
        }
    }
    pub fn submitted(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        if self.copy_pending {
            self.copy_pending = false;
            self.mapping = true;
            let result = self.result.clone();
            self.readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |r| {
                    *result.lock().expect("モデル配置結果") = Some(r);
                    wake();
                });
        }
    }
    pub fn collect(&mut self) -> bool {
        let result = self.result.lock().expect("モデル配置結果").take();
        if let Some(result) = result {
            self.mapping = false;
            if result.is_ok() {
                let data = self.readback.slice(..).get_mapped_range();
                let v: &[f32] = bytemuck::cast_slice(&data);
                let offset = [v[0], v[1], v[2]];
                drop(data);
                self.readback.unmap();
                if self.copied_key == self.key {
                    self.offset = offset;
                    self.ready = true;
                    return true;
                }
            }
        }
        false
    }
    pub fn bounds(&self, local: ([f32; 3], [f32; 3])) -> ([f32; 3], [f32; 3]) {
        (
            std::array::from_fn(|i| local.0[i] + self.offset[i]),
            std::array::from_fn(|i| local.1[i] + self.offset[i]),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_layout_and_shared_height_shader_validate() {
        assert_eq!(std::mem::size_of::<PlacementParams>(), 48);
        assert_eq!(std::mem::offset_of!(PlacementParams, shape), 16);
        assert_eq!(std::mem::offset_of!(PlacementParams, flags), 32);
        let source = [
            include_str!("shaders/terrain-height-function.wgsl"),
            include_str!("shaders/model-placement.wgsl"),
        ]
        .join("\n");
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        let s = Settings::default();
        assert!(s.model_terrain_snap && s.terrain_enabled && s.trees);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn validate_reference(
    d: &wgpu::Device,
    q: &wgpu::Queue,
) -> Result<(), Box<dyn std::error::Error>> {
    let bounds = ([-10., -7.5, -30.], [30., 40., 50.]);
    let mut placement = ModelPlacement::new(d, bounds);
    let mut heights = crate::height::Heights::new(d);
    let read = buffer(d, "地形配置参照", 4, B::MAP_READ | B::COPY_DST);
    let mut s = Settings::default();
    for (seed, amplitude, offset, enabled) in [
        (12343725, 2000., 0., true),
        (982, 850., 3., true),
        (982, 850., 3., false),
    ] {
        s.seed = seed;
        s.amplitude = amplitude;
        s.model_height_offset = offset;
        s.model_terrain_snap = enabled;
        let mut e = d.create_command_encoder(&Default::default());
        heights.encode(q, &mut e, &s, 0., 0.);
        placement.encode(q, &mut e, &s);
        // 原点はトロイダルバッファの先頭語の下位FP16にある。
        e.copy_buffer_to_buffer(&heights.data, 0, &read, 0, 4);
        q.submit([e.finish()]);
        placement.submitted(|| {});
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        // GPU検証専用。対話描画では同期waitしない。
        d.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        assert!(placement.collect());
        let data = read.slice(..).get_mapped_range();
        let packed = u32::from_le_bytes(data[..4].try_into().unwrap());
        // fp16の値はGPU配置結果から逆算し、同じ形式のビット列として比較する。
        if enabled {
            let y = placement.offset[1] + bounds.0[1] - offset;
            let expected_bits = packed & 65535;
            let exponent = (expected_bits >> 10) & 31;
            let mantissa = expected_bits & 1023;
            let sign = if expected_bits & 32768 != 0 { -1. } else { 1. };
            let height = sign
                * if exponent == 0 {
                    mantissa as f32 * 2f32.powi(-24)
                } else {
                    (1. + mantissa as f32 / 1024.) * 2f32.powi(exponent as i32 - 15)
                };
            assert_eq!(y, height, "Height ClipmapのFP16値と剛体配置が一致");
            assert_eq!(placement.offset[0], -10.);
            assert_eq!(placement.offset[2], -10.);
        } else {
            assert_eq!(placement.offset, [0.; 3], "OFFで元モデル座標へ戻る");
        }
        drop(data);
        read.unmap();
    }
    println!(
        "PASS Terrain model placement: GPU Height Clipmap agreement, seed/height update, original-coordinate toggle"
    );
    Ok(())
}
