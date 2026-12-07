//! 中心画素のCORTAO解析。詳細取得・表示・非同期UIコピーは通常のAO資源から分離する。
use super::{AoMethod, Camera, Settings, cortao};
use crate::{gpu::*, profiler::GpuProfiler};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::{Arc, Mutex};
use wgpu::{BufferUsages as B, ShaderStages as S};
const TYPES: &str = include_str!("../shaders/ao-cortao-capture-types.wgsl");
const CAPTURE: &str = include_str!("../shaders/ao-cortao-capture.wgsl");
const DRAW: &str = include_str!("../shaders/ao-cortao-inspection-draw.wgsl");

#[derive(Clone, PartialEq)]
pub struct InspectionSettings {
    pub enabled: bool,
    pub freeze: bool,
    pub sample: i32,
    pub hemisphere: bool,
    pub samples: bool,
    pub normals: bool,
    pub correction: bool,
    pub rejected: bool,
    pub caps: bool,
    pub scale: f32,
    pub hidden_alpha: f32,
}
impl Default for InspectionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            freeze: false,
            sample: -1,
            hemisphere: true,
            samples: true,
            normals: true,
            correction: true,
            rejected: true,
            caps: true,
            scale: 1.,
            hidden_alpha: 0.2,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Probe {
    pub position_mip: [f32; 4],
    pub normal_radius: [f32; 4],
    pub direction_slope: [f32; 4],
    pub before_direction: [f32; 4],
    pub mask: [u32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Snapshot {
    pub to_world: [f32; 16],
    pub center_radius: [f32; 4],
    pub normal_visibility: [f32; 4],
    pub tangent: [f32; 4],
    pub bitangent: [f32; 4],
    pub info: [u32; 4],
    pub pixel: [u32; 4],
    pub samples: [Probe; 64],
}
impl Snapshot {
    pub fn world_center(&self) -> Vec3 {
        Mat4::from_cols_array(&self.to_world)
            .transform_point3(Vec3::from_slice(&self.center_radius))
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DrawParameters {
    view_projection: [f32; 16],
    viewport: [f32; 4],
    flags: [u32; 4],
}

pub(super) struct Inspector {
    pub data: wgpu::Buffer,
    capture_transform: wgpu::Buffer,
    draw_params: wgpu::Buffer,
    capture_group: wgpu::BindGroup,
    draw_group: wgpu::BindGroup,
    capture_pipeline: wgpu::ComputePipeline,
    lines: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
    readback: wgpu::Buffer,
    result: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>,
    copy_pending: bool,
    mapping: bool,
    captured: bool,
    revision: u64,
    copied_revision: u64,
    frame: u64,
    pub snapshot: Option<Snapshot>,
}
impl Inspector {
    pub fn new(
        d: &wgpu::Device,
        depth: &wgpu::Texture,
        evaluation_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let data = buffer(
            d,
            "CORTAO中心画素",
            std::mem::size_of::<Snapshot>() as u64,
            B::STORAGE | B::COPY_SRC,
        );
        let readback = buffer(
            d,
            "CORTAO中心画素・UI",
            data.size(),
            B::MAP_READ | B::COPY_DST,
        );
        let capture_transform = buffer(d, "CORTAO取得時座標", 64, B::UNIFORM | B::COPY_DST);
        let draw_params = buffer(d, "CORTAO解析表示", 96, B::UNIFORM | B::COPY_DST);
        let cl = layout(
            d,
            &[(0, S::COMPUTE, storage(false)), (1, S::COMPUTE, uniform())],
        );
        let capture_group = group(
            d,
            &cl,
            &[
                data.as_entire_binding(),
                capture_transform.as_entire_binding(),
            ],
        );
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("CORTAO中心画素取得"),
            bind_group_layouts: &[evaluation_layout, &cl],
            push_constant_ranges: &[],
        });
        let (_, source) = AoMethod::Cortao.shader();
        let module = shader(
            d,
            "CORTAO中心画素取得",
            &[
                super::COMMON,
                include_str!("../shaders/ao-sampling.wgsl"),
                cortao::COMMON,
                TYPES,
                source,
                CAPTURE,
            ],
        );
        let capture_pipeline =
            compute(d, "CORTAO中心画素取得", &module, "cortaoCapture", Some(&pl));
        let dl = layout(
            d,
            &[
                (0, S::VERTEX, storage(true)),
                (1, S::VERTEX_FRAGMENT, uniform()),
                (
                    2,
                    S::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        );
        let depth_view = depth.create_view(&Default::default());
        let draw_group = group(
            d,
            &dl,
            &[
                data.as_entire_binding(),
                draw_params.as_entire_binding(),
                wgpu::BindingResource::TextureView(&depth_view),
            ],
        );
        let module = shader(d, "CORTAO解析表示", &[cortao::COMMON, TYPES, DRAW]);
        let lines = overlay_pipeline(
            d,
            &module,
            &dl,
            "inspectionLines",
            wgpu::PrimitiveTopology::LineList,
        );
        let fill = overlay_pipeline(
            d,
            &module,
            &dl,
            "inspectionFill",
            wgpu::PrimitiveTopology::TriangleList,
        );
        Self {
            data,
            readback,
            capture_transform,
            draw_params,
            capture_group,
            draw_group,
            capture_pipeline,
            lines,
            fill,
            result: Default::default(),
            copy_pending: false,
            mapping: false,
            captured: false,
            revision: 0,
            copied_revision: 0,
            frame: 0,
            snapshot: None,
        }
    }
    pub fn set_depth(&mut self, d: &wgpu::Device, depth: &wgpu::Texture) {
        let view = depth.create_view(&Default::default());
        self.draw_group = group(
            d,
            &self.lines.get_bind_group_layout(0),
            &[
                self.data.as_entire_binding(),
                self.draw_params.as_entire_binding(),
                wgpu::BindingResource::TextureView(&view),
            ],
        );
    }
    pub fn encode(
        &mut self,
        q: &wgpu::Queue,
        e: &mut wgpu::CommandEncoder,
        s: &Settings,
        c: &Camera,
        size: [u32; 2],
        evaluate: &wgpu::BindGroup,
        timer: &mut GpuProfiler,
    ) {
        let o = &s.ao.cortao.inspection;
        self.frame += 1;
        if !o.freeze || !self.captured {
            let to_world = Mat4::look_to_rh(c.position, c.forward(), Vec3::Y).inverse();
            q.write_buffer(
                &self.capture_transform,
                0,
                bytemuck::cast_slice(&to_world.to_cols_array()),
            );
            let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("CORTAO中心画素取得"),
                timestamp_writes: timer.compute_writes("AO CORTAO Inspect"),
            });
            p.set_pipeline(&self.capture_pipeline);
            p.set_bind_group(0, evaluate, &[]);
            p.set_bind_group(1, &self.capture_group, &[]);
            p.dispatch_workgroups(1, 1, 1);
            self.captured = true;
            self.revision += 1;
        }
        let flags = u32::from(o.hemisphere)
            | u32::from(o.samples) << 1
            | u32::from(o.normals) << 2
            | u32::from(o.correction) << 3
            | u32::from(o.rejected) << 4
            | u32::from(o.caps) << 5;
        let draw = DrawParameters {
            view_projection: c
                .matrix(size[0] as f32 / size[1] as f32, s.fov)
                .to_cols_array(),
            viewport: [
                size[0] as f32,
                size[1] as f32,
                o.scale.clamp(0.1, 8.),
                o.hidden_alpha.clamp(0., 1.),
            ],
            flags: [
                (o.sample.clamp(-1, 63) + 1) as u32,
                flags,
                o.freeze as u32,
                0,
            ],
        };
        q.write_buffer(&self.draw_params, 0, bytemuck::bytes_of(&draw));
        // UI表示用のみ約5KiBを非同期コピーする。取得中は12フレーム間隔、固定時は最新を一度だけ。
        if !self.mapping
            && !self.copy_pending
            && self.copied_revision != self.revision
            && (o.freeze || self.snapshot.is_none() || self.frame % 12 == 0)
        {
            e.copy_buffer_to_buffer(&self.data, 0, &self.readback, 0, self.data.size());
            self.copy_pending = true;
            self.copied_revision = self.revision;
        }
    }
    pub fn resource_bytes(&self) -> u64 {
        self.data.size()
            + self.readback.size()
            + self.draw_params.size()
            + self.capture_transform.size()
    }
    pub fn draw(&self, p: &mut wgpu::RenderPass<'_>) {
        if !self.captured {
            return;
        }
        p.set_bind_group(0, &self.draw_group, &[]);
        p.set_pipeline(&self.fill);
        p.draw(0..96, 0..1);
        p.set_pipeline(&self.lines);
        p.draw(0..5414, 0..1);
    }
    pub fn submitted(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        if self.copy_pending {
            self.copy_pending = false;
            self.mapping = true;
            let result = self.result.clone();
            self.readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |r| {
                    *result.lock().expect("CORTAO取得結果") = Some(r);
                    wake();
                });
        }
    }
    pub fn collect(&mut self) {
        if let Some(result) = self.result.lock().expect("CORTAO取得結果").take() {
            self.mapping = false;
            if result.is_ok() {
                let data = self.readback.slice(..).get_mapped_range();
                self.snapshot = Some(bytemuck::pod_read_unaligned(&data));
                drop(data);
                self.readback.unmap();
            }
        }
    }
}
fn overlay_pipeline(
    d: &wgpu::Device,
    module: &wgpu::ShaderModule,
    l: &wgpu::BindGroupLayout,
    vertex: &str,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    // ジオメトリのマテリアルPSOではなく、表示用LDRへ重ねる専用デバッグ描画。
    let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("CORTAO解析表示"),
        bind_group_layouts: &[l],
        push_constant_ranges: &[],
    });
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("CORTAO解析表示"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("inspectionFragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_capture_layout_and_shaders_validate() {
        assert_eq!(std::mem::size_of::<Probe>(), 80);
        assert_eq!(std::mem::offset_of!(Snapshot, samples), 160);
        assert_eq!(std::mem::size_of::<Snapshot>(), 5280);
        assert_eq!(std::mem::size_of::<DrawParameters>(), 96);
        let (_, source) = AoMethod::Cortao.shader();
        for code in [
            [
                super::super::COMMON,
                include_str!("../shaders/ao-sampling.wgsl"),
                cortao::COMMON,
                TYPES,
                source,
                CAPTURE,
            ]
            .join("\n"),
            [cortao::COMMON, TYPES, DRAW].join("\n"),
        ] {
            let module = naga::front::wgsl::parse_str(&code).expect("CORTAO解析WGSL構文");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("CORTAO解析WGSL検証");
        }
    }
    #[test]
    fn frozen_view_coordinates_reconstruct_the_same_world_position() {
        let c = Camera::default();
        let to_world = Mat4::look_to_rh(c.position, c.forward(), Vec3::Y).inverse();
        let mut snapshot = Snapshot::zeroed();
        snapshot.to_world = to_world.to_cols_array();
        snapshot.center_radius = [0., 0., -4., 1.];
        assert!((snapshot.world_center() - (c.position + c.forward() * 4.)).length() < 1e-4);
        let mut moved = c.clone();
        moved.position += Vec3::new(13., 5., 7.);
        moved.yaw += 1.;
        let expected = snapshot.world_center();
        let clip = moved.matrix(16. / 9., 60.) * expected.extend(1.);
        assert!(clip.is_finite());
        assert_eq!(snapshot.world_center(), expected);
    }
}
