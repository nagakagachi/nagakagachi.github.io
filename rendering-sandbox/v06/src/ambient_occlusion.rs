//! AO方式に共通する入力準備・結果・フィルタ・表示。方式固有の処理は評価パスに閉じる。
use crate::{
    gpu::*,
    profiler::GpuProfiler,
    scene::{Camera, NEAR, Settings},
};
use bytemuck::{Pod, Zeroable};
use wgpu::{BufferUsages as B, TextureUsages as T};
const COMMON: &str = include_str!("shaders/ao-common.wgsl");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AoMethod {
    Gtao,
    VisibilityBitmask,
    Cortao,
}
impl AoMethod {
    pub const ALL: [Self; 3] = [Self::Gtao, Self::VisibilityBitmask, Self::Cortao];
    pub fn label(self) -> &'static str {
        match self {
            Self::Gtao => "GTAO",
            Self::VisibilityBitmask => "Visibility Bitmask",
            Self::Cortao => "CORTAO",
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Gtao => 0,
            Self::VisibilityBitmask => 1,
            Self::Cortao => 2,
        }
    }
    fn profile(self) -> &'static str {
        match self {
            Self::Gtao => "AO GTAO",
            Self::VisibilityBitmask => "AO Visibility Bitmask",
            Self::Cortao => "AO CORTAO",
        }
    }
    fn support(self) -> &'static str {
        if self == Self::Cortao {
            cortao::PRODUCTION
        } else {
            ""
        }
    }
    fn shader(self) -> (&'static str, &'static str) {
        match self {
            Self::Cortao => ("cortaoMain", include_str!("shaders/ao-cortao.wgsl")),
            Self::Gtao => ("gtaoMain", include_str!("shaders/ao-gtao.wgsl")),
            Self::VisibilityBitmask => (
                "visibilityBitmaskMain",
                include_str!("shaders/ao-visibility-bitmask.wgsl"),
            ),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AoDebug {
    None,
    Raw,
    Filtered,
    Normals,
}
impl AoDebug {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "通常描画",
            Self::Raw => "Raw AO",
            Self::Filtered => "Filtered AO",
            Self::Normals => "復元法線（View空間）",
        }
    }
    fn index(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Raw => 1,
            Self::Filtered => 2,
            Self::Normals => 3,
        }
    }
}
#[derive(Clone, PartialEq)]
pub struct SamplingSettings {
    pub slices: u32,
    pub steps: u32,
    pub jitter: bool,
}
#[derive(Clone, PartialEq)]
pub struct GtaoSettings {
    pub falloff: f32,
}
#[derive(Clone, PartialEq)]
pub struct VisibilityBitmaskSettings {
    pub thickness: f32,
    pub sectors: u32,
}
#[derive(Clone, PartialEq)]
pub struct CortaoSettings {
    pub samples: u32,
    pub max_screen_radius: f32,
    pub mip_bias: f32,
    pub max_slope: f32,
    pub backface_threshold: f32,
    pub backface_boost: f32,
    pub inspection: inspector::InspectionSettings,
}
#[derive(Clone, PartialEq)]
pub struct AoSettings {
    pub enabled: bool,
    pub apply: bool,
    pub method: AoMethod,
    pub divisor: u32,
    pub radius: f32,
    pub filter: bool,
    pub filter_radius: u32,
    pub filter_distance: f32,
    pub filter_normal_power: f32,
    pub debug: AoDebug,
    pub sampling: SamplingSettings,
    pub gtao: GtaoSettings,
    pub visibility_bitmask: VisibilityBitmaskSettings,
    pub cortao: CortaoSettings,
}
impl Default for AoSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            apply: true,
            method: AoMethod::Gtao,
            divisor: 1,
            radius: 1.5,
            filter: true,
            filter_radius: 2,
            filter_distance: 0.1,
            filter_normal_power: 16.,
            debug: AoDebug::None,
            sampling: SamplingSettings {
                slices: 4,
                steps: 4,
                jitter: true,
            },
            cortao: CortaoSettings {
                samples: 16,
                max_screen_radius: 0.2,
                mip_bias: -4.,
                max_slope: 4.,
                backface_threshold: 0.5,
                backface_boost: 0.,
                inspection: Default::default(),
            },
            gtao: GtaoSettings { falloff: 0.5 },
            visibility_bitmask: VisibilityBitmaskSettings {
                thickness: 0.2,
                sectors: 32,
            },
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Parameters {
    projection: [f32; 4],
    extent: [u32; 4],
    filter: [f32; 4],
    flags: [u32; 4],
    forward: [f32; 4],
}
impl Parameters {
    fn new(s: &Settings, c: &Camera, size: [u32; 2], ao_size: [u32; 2]) -> Self {
        let o = &s.ao;
        let tan = (s.fov.to_radians() * 0.5).tan();
        Self {
            projection: [
                tan * size[0] as f32 / size[1] as f32,
                tan,
                NEAR,
                o.radius.max(0.001),
            ],
            extent: [size[0], size[1], ao_size[0], ao_size[1]],
            filter: [
                if o.filter {
                    o.filter_radius.min(3) as f32
                } else {
                    0.
                },
                o.filter_distance.max(0.001),
                o.filter_normal_power.max(1.),
                0.,
            ],
            flags: [
                u32::from(o.enabled),
                u32::from(o.apply),
                o.debug.index(),
                o.divisor.clamp(1, 2),
            ],
            forward: c.forward().extend(0.).to_array(),
        }
    }
}
/// 評価方式専用。共通のSurface ShaderがGTAOやVBの設定を知る必要はない。
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct EvaluationParameters {
    counts: [u32; 4],
    effect: [f32; 4],
    extra: [f32; 4],
}
impl EvaluationParameters {
    fn new(o: &AoSettings) -> Self {
        let (sectors, effect) = match o.method {
            AoMethod::Cortao => (16, o.cortao.max_slope.clamp(1., 16.)),
            AoMethod::Gtao => (0, o.gtao.falloff.clamp(0.01, 1.)),
            AoMethod::VisibilityBitmask => (
                o.visibility_bitmask.sectors.clamp(1, 32),
                o.visibility_bitmask.thickness.max(0.),
            ),
        };
        Self {
            counts: [
                if o.method == AoMethod::Cortao {
                    o.cortao.samples.clamp(1, 64)
                } else {
                    o.sampling.slices.clamp(1, 16)
                },
                o.sampling.steps.clamp(1, 32),
                u32::from(o.sampling.jitter),
                sectors,
            ],
            effect: [
                effect,
                o.cortao.max_screen_radius.clamp(0.01, 0.5),
                o.cortao.mip_bias.clamp(-8., 0.),
                0.,
            ],
            extra: [
                o.cortao.backface_threshold.clamp(-1., 1.),
                o.cortao.backface_boost.clamp(0., 1.),
                0.,
                0.,
            ],
        }
    }
}
mod cortao;
pub mod inspector;

struct Resources {
    cortao: cortao::PackedData,
    depth: wgpu::Texture,
    normals: wgpu::Texture,
    raw: wgpu::Texture,
    filtered: wgpu::Texture,
    prepare: wgpu::BindGroup,
    evaluate: wgpu::BindGroup,
    filter: wgpu::BindGroup,
    debug: wgpu::BindGroup,
}
pub struct AmbientOcclusion {
    pub params: wgpu::Buffer,
    prepare: wgpu::ComputePipeline,
    evaluations: [wgpu::ComputePipeline; 3],
    cortao: cortao::Cortao,
    inspection: Option<inspector::Inspector>,
    evaluation_layout: wgpu::BindGroupLayout,
    evaluation_params: wgpu::Buffer,
    filter: wgpu::ComputePipeline,
    debug: wgpu::RenderPipeline,
    resources: Resources,
    pub size: [u32; 2],
    full_size: [u32; 2],
    divisor: u32,
}
impl AmbientOcclusion {
    pub fn new(d: &wgpu::Device, depth: &wgpu::Texture, size: [u32; 2]) -> Self {
        let params = buffer(
            d,
            "AO Parameters",
            std::mem::size_of::<Parameters>() as u64,
            B::UNIFORM | B::COPY_DST,
        );
        let depth_binding = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let prepare = ao_compute(
            d,
            "AO入力準備",
            "prepareMain",
            include_str!("shaders/ao-prepare.wgsl"),
            &[
                uniform(),
                depth_binding,
                storage_texture(wgpu::TextureFormat::R32Float),
                storage_texture(wgpu::TextureFormat::Rgba16Float),
            ],
        );
        let evaluation_params = buffer(
            d,
            "AO評価パラメータ",
            std::mem::size_of::<EvaluationParameters>() as u64,
            B::UNIFORM | B::COPY_DST,
        );
        let cortao = cortao::Cortao::new(d);
        let evaluation_layout = layout(
            d,
            &[
                (0, wgpu::ShaderStages::COMPUTE, uniform()),
                (1, wgpu::ShaderStages::COMPUTE, sampled()),
                (2, wgpu::ShaderStages::COMPUTE, sampled()),
                (
                    3,
                    wgpu::ShaderStages::COMPUTE,
                    storage_texture(wgpu::TextureFormat::R32Float),
                ),
                (4, wgpu::ShaderStages::COMPUTE, uniform()),
                (5, wgpu::ShaderStages::COMPUTE, storage(true)),
                (6, wgpu::ShaderStages::COMPUTE, cortao::sampled_uint()),
            ],
        );
        let evaluation_pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AO評価共通レイアウト"),
            bind_group_layouts: &[&evaluation_layout],
            push_constant_ranges: &[],
        });
        let evaluations = AoMethod::ALL.map(|method| {
            let (entry, source) = method.shader();
            compute(
                d,
                method.profile(),
                &shader(
                    d,
                    method.label(),
                    &[
                        COMMON,
                        include_str!("shaders/ao-sampling.wgsl"),
                        cortao::COMMON,
                        source,
                        method.support(),
                    ],
                ),
                entry,
                Some(&evaluation_pl),
            )
        });
        let filter = ao_compute(
            d,
            "AO共通フィルタ",
            "filterMain",
            include_str!("shaders/ao-filter.wgsl"),
            &[
                uniform(),
                sampled(),
                sampled(),
                sampled(),
                storage_texture(wgpu::TextureFormat::R32Float),
            ],
        );
        let debug_module = shader(
            d,
            "AO Debug",
            &[COMMON, include_str!("shaders/ao-debug.wgsl")],
        );
        let debug_layout = layout(
            d,
            &[
                (0, wgpu::ShaderStages::FRAGMENT, uniform()),
                (1, wgpu::ShaderStages::FRAGMENT, sampled()),
                (2, wgpu::ShaderStages::FRAGMENT, sampled()),
                (3, wgpu::ShaderStages::FRAGMENT, sampled()),
            ],
        );
        let debug = pipeline(
            d,
            "AO Debug",
            &debug_module,
            "debugVertex",
            Some("debugFragment"),
            &[&debug_layout],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let resources = Self::resources(
            d,
            depth,
            size,
            &params,
            &prepare,
            &evaluation_layout,
            &evaluation_params,
            &filter,
            &debug,
            &cortao,
        );
        Self {
            params,
            prepare,
            evaluations,
            cortao,
            inspection: None,
            evaluation_layout,
            evaluation_params,
            filter,
            debug,
            resources,
            size,
            full_size: size,
            divisor: 1,
        }
    }
    fn resources(
        d: &wgpu::Device,
        source: &wgpu::Texture,
        size: [u32; 2],
        params: &wgpu::Buffer,
        prepare: &wgpu::ComputePipeline,
        evaluation_layout: &wgpu::BindGroupLayout,
        evaluation_params: &wgpu::Buffer,
        filter: &wgpu::ComputePipeline,
        debug: &wgpu::RenderPipeline,
        cortao: &cortao::Cortao,
    ) -> Resources {
        let usage = T::TEXTURE_BINDING | T::STORAGE_BINDING;
        #[cfg(not(target_arch = "wasm32"))]
        let usage = usage | T::COPY_SRC;
        let depth = texture(
            d,
            "AO LinearDepth fp32",
            size,
            wgpu::TextureFormat::R32Float,
            usage,
            1,
        );
        let normals = texture(
            d,
            "AO View Normal",
            size,
            wgpu::TextureFormat::Rgba16Float,
            usage,
            1,
        );
        let raw = texture(
            d,
            "AO Raw Visibility",
            size,
            wgpu::TextureFormat::R32Float,
            usage,
            1,
        );
        let filtered = texture(
            d,
            "AO Filtered Visibility",
            size,
            wgpu::TextureFormat::R32Float,
            usage,
            1,
        );
        let sd = source.create_view(&Default::default());
        let ld = depth.create_view(&Default::default());
        let n = normals.create_view(&Default::default());
        let r = raw.create_view(&Default::default());
        let f = filtered.create_view(&Default::default());
        let packed = cortao.resources(d, params, &depth, &normals, size);
        let packed_view = packed.texture.create_view(&Default::default());
        let tex = wgpu::BindingResource::TextureView;
        Resources {
            prepare: group(
                d,
                &prepare.get_bind_group_layout(0),
                &[params.as_entire_binding(), tex(&sd), tex(&ld), tex(&n)],
            ),
            evaluate: group(
                d,
                evaluation_layout,
                &[
                    params.as_entire_binding(),
                    tex(&ld),
                    tex(&n),
                    tex(&r),
                    evaluation_params.as_entire_binding(),
                    cortao.lut.as_entire_binding(),
                    tex(&packed_view),
                ],
            ),
            filter: group(
                d,
                &filter.get_bind_group_layout(0),
                &[
                    params.as_entire_binding(),
                    tex(&ld),
                    tex(&n),
                    tex(&r),
                    tex(&f),
                ],
            ),
            debug: group(
                d,
                &debug.get_bind_group_layout(0),
                &[params.as_entire_binding(), tex(&r), tex(&f), tex(&n)],
            ),
            cortao: packed,
            depth,
            normals,
            raw,
            filtered,
        }
    }
    pub fn rebuild(
        &mut self,
        d: &wgpu::Device,
        depth: &wgpu::Texture,
        full: [u32; 2],
        divisor: u32,
    ) {
        let divisor = divisor.clamp(1, 2);
        let size = full.map(|v| v.div_ceil(divisor));
        self.resources = Self::resources(
            d,
            depth,
            size,
            &self.params,
            &self.prepare,
            &self.evaluation_layout,
            &self.evaluation_params,
            &self.filter,
            &self.debug,
            &self.cortao,
        );
        if let Some(inspection) = &mut self.inspection {
            inspection.set_depth(d, depth);
        }
        self.size = size;
        self.full_size = full;
        self.divisor = divisor;
    }
    pub fn prepare_size(
        &mut self,
        d: &wgpu::Device,
        depth: &wgpu::Texture,
        full: [u32; 2],
        divisor: u32,
    ) -> bool {
        if full != self.full_size || divisor.clamp(1, 2) != self.divisor {
            self.rebuild(d, depth, full, divisor);
            true
        } else {
            false
        }
    }
    pub fn filtered_view(&self) -> wgpu::TextureView {
        self.resources.filtered.create_view(&Default::default())
    }
    pub fn depth_view(&self) -> wgpu::TextureView {
        self.resources.depth.create_view(&Default::default())
    }
    pub fn configure_inspection(&mut self, d: &wgpu::Device, depth: &wgpu::Texture, s: &Settings) {
        let enabled =
            s.ao.enabled && s.ao.method == AoMethod::Cortao && s.ao.cortao.inspection.enabled;
        if enabled && self.inspection.is_none() {
            self.inspection = Some(inspector::Inspector::new(d, depth, &self.evaluation_layout));
        }
        if !enabled {
            self.inspection = None;
        }
    }
    pub fn inspection_snapshot(&self) -> Option<&inspector::Snapshot> {
        self.inspection.as_ref().and_then(|i| i.snapshot.as_ref())
    }
    pub fn submitted(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        if let Some(i) = &mut self.inspection {
            i.submitted(wake);
        }
    }
    pub fn collect(&mut self) {
        if let Some(i) = &mut self.inspection {
            i.collect();
        }
    }
    pub fn draw_inspection(&self, p: &mut wgpu::RenderPass<'_>) {
        if let Some(i) = &self.inspection {
            i.draw(p);
        }
    }
    pub fn encode(
        &mut self,
        q: &wgpu::Queue,
        e: &mut wgpu::CommandEncoder,
        s: &Settings,
        c: &Camera,
        timer: &mut GpuProfiler,
    ) {
        q.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Parameters::new(s, c, self.full_size, self.size)),
        );
        q.write_buffer(
            &self.evaluation_params,
            0,
            bytemuck::bytes_of(&EvaluationParameters::new(&s.ao)),
        );
        if !s.ao.enabled {
            return;
        }
        self.dispatch(
            e,
            timer,
            "AO Prepare",
            &self.prepare,
            &self.resources.prepare,
        );
        if s.ao.method == AoMethod::Cortao {
            self.cortao.encode(e, timer, &self.resources.cortao);
        }
        // 方式追加時は共通入力から可視率（非遮蔽=1）をrawへ出力する評価パスだけを追加する。
        self.dispatch(
            e,
            timer,
            s.ao.method.profile(),
            &self.evaluations[s.ao.method.index()],
            &self.resources.evaluate,
        );
        if let Some(inspection) = &mut self.inspection {
            inspection.encode(q, e, s, c, self.full_size, &self.resources.evaluate, timer);
        }
        self.dispatch(e, timer, "AO Filter", &self.filter, &self.resources.filter);
    }
    fn dispatch(
        &self,
        e: &mut wgpu::CommandEncoder,
        timer: &mut GpuProfiler,
        label: &'static str,
        pipeline: &wgpu::ComputePipeline,
        group: &wgpu::BindGroup,
    ) {
        let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: timer.compute_writes(label),
        });
        p.set_pipeline(pipeline);
        p.set_bind_group(0, group, &[]);
        p.dispatch_workgroups(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
    }
    pub fn draw_debug(&self, p: &mut wgpu::RenderPass<'_>) {
        p.set_pipeline(&self.debug);
        p.set_bind_group(0, &self.resources.debug, &[]);
    }
    pub fn resource_bytes(&self) -> u64 {
        let pixels = |t: &wgpu::Texture| t.width() as u64 * t.height() as u64;
        self.inspection.as_ref().map_or(0, |i| i.resource_bytes())
            + self.resources.cortao.bytes
            + self.cortao.lut.size()
            + pixels(&self.resources.depth) * 4
            + pixels(&self.resources.normals) * 8
            + pixels(&self.resources.raw) * 4
            + pixels(&self.resources.filtered) * 4
    }
}
pub fn sampled() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: false },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_parameter_layout_and_resolution_contract() {
        assert_eq!(std::mem::size_of::<Parameters>(), 80);
        assert_eq!(std::mem::size_of::<EvaluationParameters>(), 48);
        assert_eq!(std::mem::offset_of!(Parameters, flags), 48);
        assert_eq!(std::mem::offset_of!(Parameters, forward), 64);
        let mut s = Settings::default();
        let c = Camera::default();
        s.ao.divisor = 2;
        let p = Parameters::new(&s, &c, [961, 541], [481, 271]);
        assert_eq!(p.extent, [961, 541, 481, 271]);
        assert_eq!(p.flags, [1, 1, 0, 2]);
        assert_eq!(p.filter, [2., 0.1, 16., 0.]);
        assert_eq!(EvaluationParameters::new(&s.ao).counts, [4, 4, 1, 0]);
    }
    #[test]
    fn ao_shader_stages_validate() {
        for stage in [
            include_str!("shaders/ao-prepare.wgsl"),
            include_str!("shaders/ao-filter.wgsl"),
            include_str!("shaders/ao-debug.wgsl"),
        ] {
            let module =
                naga::front::wgsl::parse_str(&format!("{COMMON}\n{stage}")).expect("AO WGSL構文");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("AO WGSL検証");
        }
    }
    #[test]
    fn evaluation_shaders_share_the_same_interface() {
        for method in AoMethod::ALL {
            let (_, source) = method.shader();
            let code = [
                COMMON,
                include_str!("shaders/ao-sampling.wgsl"),
                cortao::COMMON,
                source,
                method.support(),
            ]
            .join("\n");
            let module = naga::front::wgsl::parse_str(&code).expect("AO方式の構文");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("AO方式の検証");
        }
    }
    #[test]
    fn gtao_arc_integrates_an_unoccluded_plane() {
        let arc = |h: f32| (1. - (2. * h).cos()) * 0.25;
        assert!(
            (arc(-std::f32::consts::FRAC_PI_2) + arc(std::f32::consts::FRAC_PI_2) - 1.).abs()
                < 1e-6
        );
        assert!((arc(0.) + arc(0.)).abs() < 1e-6);
    }
}

fn storage_texture(format: wgpu::TextureFormat) -> wgpu::BindingType {
    wgpu::BindingType::StorageTexture {
        access: wgpu::StorageTextureAccess::WriteOnly,
        format,
        view_dimension: wgpu::TextureViewDimension::D2,
    }
}
fn ao_compute(
    d: &wgpu::Device,
    label: &str,
    entry: &str,
    source: &str,
    bindings: &[wgpu::BindingType],
) -> wgpu::ComputePipeline {
    let items: Vec<_> = bindings
        .iter()
        .enumerate()
        .map(|(i, b)| (i as u32, wgpu::ShaderStages::COMPUTE, *b))
        .collect();
    let layout = layout(d, &items);
    let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    compute(
        d,
        label,
        &shader(d, label, &[COMMON, source]),
        entry,
        Some(&pipeline_layout),
    )
}

#[cfg(not(target_arch = "wasm32"))]
mod validation;
#[cfg(not(target_arch = "wasm32"))]
pub use validation::validate_reference;
