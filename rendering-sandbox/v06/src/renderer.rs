use crate::{
    draw_pass::{GeometryPass, GeometryView, ModelKind, SceneDrawList},
    gpu::*,
    height::Heights,
    profiler::GpuProfiler,
    scene::{self, Camera, Scene, Settings},
    sky::Sky,
};
use wgpu::{BufferUsages as B, ShaderStages as S, TextureUsages as T};
const COMMON: &str = include_str!("shaders/tile-common.wgsl");
struct View {
    uniform: wgpu::Buffer,
    args: wgpu::Buffer,
    cull: wgpu::BindGroup,
    geometry: wgpu::BindGroup,
    frozen: Option<Scene>,
}
pub struct Renderer {
    device: wgpu::Device,
    terrain: crate::terrain_draw::TerrainDraw,
    pub clustered: Option<crate::clustered_mesh::ClusteredMesh>,
    polar: crate::polar_shadow::PolarShadowCache,
    pub ao: crate::ambient_occlusion::AmbientOcclusion,
    fog: crate::volumetric_fog::VolumetricFog,
    pub foliage: crate::foliage::Foliage,
    primitives: crate::primitive::Primitives,
    pub shadow_projection_status: [crate::shadow_projection::ShadowProjection; 4],
    pub modeler: bool,
    pub cluster_mode: u32,
    pub skeleton: bool,
    previous_cluster: u32,
    pub preview_count: u32,
    pub wood_lod: u32,
    pub refresh_statistics: bool,
    lighting_layout: wgpu::BindGroupLayout,
    model_key: Option<crate::models::ModelSettings>,
    frozen_camera: Option<Camera>,
    pub output: wgpu::Texture,
    pub size: [u32; 2],
    hdr: wgpu::Texture,
    depth: wgpu::Texture,
    shadow: wgpu::Texture,
    views: Vec<View>,
    heights: Heights,
    sky: Sky,
    camera: wgpu::Buffer,
    lighting: wgpu::Buffer,
    lighting_group: wgpu::BindGroup,
    cull: wgpu::ComputePipeline,
    post: wgpu::RenderPipeline,
    post_group: wgpu::BindGroup,
    depth_debug: wgpu::RenderPipeline,
    linear_debug: wgpu::RenderPipeline,
    depth_group: wgpu::BindGroup,
    linear_group: wgpu::BindGroup,
    shadow_group: wgpu::BindGroup,
    depth_range: wgpu::Buffer,
    resource_debug: wgpu::RenderPipeline,
    resource_groups: Vec<wgpu::BindGroup>,
    resource_mips: Vec<wgpu::Buffer>,
    pub specular_mip: u32,
    pub samples: u32,
    pub frame: u64,
    previous_exposure: f32,
}
impl Renderer {
    pub fn new(d: &wgpu::Device) -> Self {
        let size = [960, 540];
        let heights = Heights::new(d);
        let (hdr, depth, output) = targets(d, size);
        let camera = buffer(d, "Camera PreExposure", 16, B::UNIFORM | B::COPY_DST);
        let sky = Sky::new(d, &camera);
        let lighting = buffer(
            d,
            "Lighting",
            std::mem::size_of::<scene::Lighting>() as u64,
            B::UNIFORM | B::COPY_DST,
        );
        let shadow = texture(
            d,
            "CSM Atlas",
            [2048, 2048],
            wgpu::TextureFormat::Depth32Float,
            T::RENDER_ATTACHMENT | T::TEXTURE_BINDING,
            1,
        );
        let polar = crate::polar_shadow::PolarShadowCache::new(d, &shadow, &depth);
        let ao = crate::ambient_occlusion::AmbientOcclusion::new(d, &depth, size);
        let ll = layout(
            d,
            &[
                (0, S::VERTEX_FRAGMENT | S::COMPUTE, uniform()),
                (
                    1,
                    S::FRAGMENT | S::COMPUTE,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                (
                    2,
                    S::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                ),
                (3, S::FRAGMENT, uniform()),
                (4, S::FRAGMENT, uniform()),
                (
                    5,
                    S::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                (
                    6,
                    S::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                (
                    7,
                    S::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                (8, S::FRAGMENT, uniform()),
                (9, S::FRAGMENT, crate::ambient_occlusion::sampled()),
                (10, S::FRAGMENT, crate::ambient_occlusion::sampled()),
            ],
        );
        let shadow_sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lighting_group = group(
            d,
            &ll,
            &[
                lighting.as_entire_binding(),
                wgpu::BindingResource::TextureView(&shadow.create_view(&Default::default())),
                wgpu::BindingResource::Sampler(&shadow_sampler),
                sky.sh.as_entire_binding(),
                camera.as_entire_binding(),
                wgpu::BindingResource::TextureView(&sky.specular.create_view(&Default::default())),
                wgpu::BindingResource::TextureView(&sky.lut.create_view(&Default::default())),
                wgpu::BindingResource::Sampler(&sky.sampler),
                ao.params.as_entire_binding(),
                wgpu::BindingResource::TextureView(&ao.filtered_view()),
                wgpu::BindingResource::TextureView(&ao.depth_view()),
            ],
        );
        let gl = layout(
            d,
            &[
                (0, S::VERTEX_FRAGMENT, uniform()),
                (1, S::VERTEX, storage(true)),
                (2, S::VERTEX, storage(true)),
            ],
        );
        let cl = layout(
            d,
            &[
                (0, S::COMPUTE, uniform()),
                (1, S::COMPUTE, storage(false)),
                (2, S::COMPUTE, storage(false)),
            ],
        );
        let cpl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&cl],
            push_constant_ranges: &[],
        });
        let cm = shader(
            d,
            "Terrain Cull",
            &[
                if d.features().contains(wgpu::Features::SUBGROUP) {
                    if cfg!(target_arch = "wasm32") {
                        "enable subgroups;"
                    } else {
                        ""
                    }
                } else {
                    ""
                },
                COMMON,
                include_str!("shaders/cull.wgsl"),
                if d.features().contains(wgpu::Features::SUBGROUP) {
                    include_str!("shaders/compact-subgroup.wgsl")
                } else {
                    include_str!("shaders/compact-workgroup.wgsl")
                },
            ],
        );
        let cull = compute(d, "Terrain Cull", &cm, "cullMain", Some(&cpl));
        let fog = crate::volumetric_fog::VolumetricFog::new(d, &depth, &polar.surface_layout);
        let (ib, _) = scene::indices();
        let indices = upload(d, "タイル共有IB", &ib, B::INDEX | B::STORAGE);
        let index_count = ib.len() as u32;
        let views: Vec<View> = (0..5)
            .map(|_| {
                let uniform = buffer(d, "Scene", 752, B::UNIFORM | B::COPY_DST);
                let visible = buffer(d, "可視タイルID", 1600 * 4, B::STORAGE);
                let args = upload(
                    d,
                    "Indirect",
                    &[index_count, 0u32, 0, 0, 0],
                    B::STORAGE | B::INDIRECT | B::COPY_DST | B::COPY_SRC,
                );
                let cull = group(
                    d,
                    &cl,
                    &[
                        uniform.as_entire_binding(),
                        visible.as_entire_binding(),
                        args.as_entire_binding(),
                    ],
                );
                let geometry = group(
                    d,
                    &gl,
                    &[
                        uniform.as_entire_binding(),
                        heights.data.as_entire_binding(),
                        visible.as_entire_binding(),
                    ],
                );
                View {
                    uniform,
                    args,
                    cull,
                    geometry,
                    frozen: None,
                }
            })
            .collect();
        let pm = shader(
            d,
            "ACES Tonemapping",
            &[include_str!("shaders/post-process.wgsl")],
        );
        let pl = layout(
            d,
            &[(
                0,
                S::FRAGMENT,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            )],
        );
        let post = pipeline(
            d,
            "PostProcess",
            &pm,
            "postVertex",
            Some("postFragment"),
            &[&pl],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let post_group = group(
            d,
            &pl,
            &[wgpu::BindingResource::TextureView(
                &hdr.create_view(&Default::default()),
            )],
        );
        let dm = shader(
            d,
            "Depth Debug",
            &[include_str!("shaders/depth-debug.wgsl")],
        );
        let dep = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let dl = layout(d, &[(0, S::FRAGMENT, dep)]);
        let lin = layout(d, &[(0, S::FRAGMENT, dep), (1, S::FRAGMENT, uniform())]);
        let depth_debug = pipeline(
            d,
            "RawDepth",
            &dm,
            "depthDebugVertex",
            Some("depthDebugFragment"),
            &[&dl],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let linear_debug = pipeline(
            d,
            "LinearDepth",
            &dm,
            "depthDebugVertex",
            Some("linearDepthFragment"),
            &[&lin],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let depth_range = buffer(d, "LinearDepth範囲", 16, B::UNIFORM | B::COPY_DST);
        let depth_group = group(
            d,
            &dl,
            &[wgpu::BindingResource::TextureView(
                &depth.create_view(&Default::default()),
            )],
        );
        let linear_group = group(
            d,
            &lin,
            &[
                wgpu::BindingResource::TextureView(&depth.create_view(&Default::default())),
                depth_range.as_entire_binding(),
            ],
        );
        let shadow_group = group(
            d,
            &dl,
            &[wgpu::BindingResource::TextureView(
                &shadow.create_view(&Default::default()),
            )],
        );
        let rm = shader(
            d,
            "環境マップ表示",
            &[include_str!("shaders/resource-debug.wgsl")],
        );
        let rl = layout(
            d,
            &[
                (
                    0,
                    S::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                (1, S::FRAGMENT, uniform()),
                (2, S::FRAGMENT, uniform()),
            ],
        );
        let resource_debug = pipeline(
            d,
            "環境マップ表示",
            &rm,
            "vs",
            Some("fs"),
            &[&rl],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let resource_mips = (0..2)
            .map(|_| buffer(d, "表示Mip・領域", 16, B::UNIFORM | B::COPY_DST))
            .collect::<Vec<_>>();
        let resource_groups = [&sky.map, &sky.specular]
            .iter()
            .enumerate()
            .map(|(i, t)| {
                group(
                    d,
                    &rl,
                    &[
                        wgpu::BindingResource::TextureView(&t.create_view(&Default::default())),
                        camera.as_entire_binding(),
                        resource_mips[i].as_entire_binding(),
                    ],
                )
            })
            .collect();
        let primitives = crate::primitive::Primitives::new(
            d,
            &views.iter().map(|v| &v.uniform).collect::<Vec<_>>(),
            &ll,
            &polar.surface_layout,
            crate::primitive::Mesh::cuboid(),
        );
        let foliage = crate::foliage::Foliage::new(
            d,
            &heights.data,
            &views.iter().map(|v| &v.uniform).collect::<Vec<_>>(),
            &ll,
            &polar.surface_layout,
            None,
            0,
        );
        let terrain = crate::terrain_draw::TerrainDraw::new(
            d,
            &gl,
            &ll,
            &polar.surface_layout,
            indices,
            index_count,
            &views
                .iter()
                .map(|v| (&v.geometry, &v.args))
                .collect::<Vec<_>>(),
        );
        let preview = crate::scene::PreviewSettings::default();
        Self {
            device: d.clone(),
            terrain,
            clustered: None,
            polar,
            ao,
            fog,
            resource_debug,
            resource_groups,
            resource_mips,
            specular_mip: 0,
            foliage,
            primitives,
            shadow_projection_status: [crate::shadow_projection::ShadowProjection::Uniform; 4],
            modeler: false,
            cluster_mode: preview.mode,
            skeleton: preview.skeleton,
            previous_cluster: 0,
            preview_count: preview.count,
            wood_lod: preview.wood_lod,
            refresh_statistics: true,
            lighting_layout: ll,
            model_key: None,
            frozen_camera: None,
            output,
            size,
            hdr,
            depth,
            shadow,
            views,
            heights,
            sky,
            camera,
            lighting,
            lighting_group,
            cull,
            post,
            post_group,
            depth_debug,
            linear_debug,
            depth_group,
            linear_group,
            shadow_group,
            depth_range,
            samples: 0,
            frame: 0,
            previous_exposure: 1.,
        }
    }
    pub fn load_clustered_mesh(
        &mut self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        bytes: &[u8],
        material_bytes: &[u8],
    ) -> Result<(), String> {
        let model = clustered_mesh::decode(bytes).map_err(|e| e.to_string())?;
        let materials =
            clustered_mesh::MaterialLibrary::decode(material_bytes).map_err(|e| e.to_string())?;
        materials
            .validate_model(&model)
            .map_err(|e| e.to_string())?;
        let loaded = crate::clustered_mesh::ClusteredMesh::new(
            d,
            q,
            &self.views.iter().map(|v| &v.uniform).collect::<Vec<_>>(),
            &self.lighting_layout,
            &self.polar.surface_layout,
            model,
            materials,
            bytes.len(),
        )?;
        self.clustered = Some(loaded);
        self.invalidate_session_history();
        Ok(())
    }
    pub fn invalidate_session_history(&mut self) {
        self.reset_frozen_views();
        self.polar.invalidate_history();
    }
    pub fn reset_frozen_views(&mut self) {
        self.frozen_camera = None;
        for view in &mut self.views {
            view.frozen = None;
        }
    }
    pub fn configure_model(
        &mut self,
        d: &wgpu::Device,
        model: Option<&crate::models::ModelSettings>,
    ) {
        if self.previous_cluster != self.cluster_mode
            || self.modeler != model.is_some()
            || model.is_some_and(|p| self.model_key.as_ref() != Some(p))
        {
            self.foliage = crate::foliage::Foliage::new(
                d,
                &self.heights.data,
                &self.views.iter().map(|v| &v.uniform).collect::<Vec<_>>(),
                &self.lighting_layout,
                &self.polar.surface_layout,
                model,
                self.cluster_mode,
            );
            self.previous_cluster = self.cluster_mode;
            self.modeler = model.is_some();
            self.model_key = model.cloned();
        }
    }
    pub fn resize(&mut self, d: &wgpu::Device, size: [u32; 2]) -> bool {
        let size = [size[0].clamp(1, 4096), size[1].clamp(1, 4096)];
        if size == self.size {
            return false;
        }
        self.size = size;
        let (hdr, depth, out) = targets(d, size);
        self.hdr = hdr;
        self.depth = depth;
        self.polar.rebuild_depth(d, &self.depth);
        self.ao.rebuild(d, &self.depth, size, 1);
        self.fog.rebuild(d, &self.depth, size, 4);
        self.output = out;
        self.rebuild_lighting(d);
        self.post_group = group(
            d,
            &self.post.get_bind_group_layout(0),
            &[wgpu::BindingResource::TextureView(
                &self.hdr.create_view(&Default::default()),
            )],
        );
        self.depth_group = group(
            d,
            &self.depth_debug.get_bind_group_layout(0),
            &[wgpu::BindingResource::TextureView(
                &self.depth.create_view(&Default::default()),
            )],
        );
        self.linear_group = group(
            d,
            &self.linear_debug.get_bind_group_layout(0),
            &[
                wgpu::BindingResource::TextureView(&self.depth.create_view(&Default::default())),
                self.depth_range.as_entire_binding(),
            ],
        );
        true
    }
    // 解像度変更はレイアウト完了後に行い、Forwardの参照先も必ず同時に更新する。
    pub fn prepare_screen(&mut self, d: &wgpu::Device, s: &Settings) {
        if self
            .ao
            .prepare_size(d, &self.depth, self.size, s.ao.divisor)
        {
            self.rebuild_lighting(d);
        }
        self.polar.resize_cache(d, s.polar.size);
        self.fog.prepare(d, &self.depth, self.size, s.fog.divisor);
    }
    fn rebuild_lighting(&mut self, d: &wgpu::Device) {
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        self.lighting_group = group(
            d,
            &self.lighting_layout,
            &[
                self.lighting.as_entire_binding(),
                wgpu::BindingResource::TextureView(&self.shadow.create_view(&Default::default())),
                wgpu::BindingResource::Sampler(&sampler),
                self.sky.sh.as_entire_binding(),
                self.camera.as_entire_binding(),
                wgpu::BindingResource::TextureView(
                    &self.sky.specular.create_view(&Default::default()),
                ),
                wgpu::BindingResource::TextureView(&self.sky.lut.create_view(&Default::default())),
                wgpu::BindingResource::Sampler(&self.sky.sampler),
                self.ao.params.as_entire_binding(),
                wgpu::BindingResource::TextureView(&self.ao.filtered_view()),
                wgpu::BindingResource::TextureView(&self.ao.depth_view()),
            ],
        );
    }
    fn draw_models(
        &self,
        p: &mut wgpu::RenderPass<'_>,
        list: &SceneDrawList,
        view: GeometryView,
        pass: GeometryPass,
    ) {
        assert!(
            view.supports(pass),
            "描画パスとビューの用途が一致する必要があります"
        );
        for kind in list.iter() {
            match kind {
                ModelKind::Terrain => self.terrain.draw(
                    p,
                    view,
                    pass,
                    &self.lighting_group,
                    &self.polar.surface_group,
                ),
                ModelKind::ClusteredMesh => {
                    if let Some(model) = &self.clustered {
                        model.draw(
                            p,
                            view,
                            pass,
                            &self.lighting_group,
                            &self.polar.surface_group,
                        );
                    }
                }
                ModelKind::Primitives => self.primitives.draw(
                    p,
                    view,
                    pass,
                    &self.lighting_group,
                    &self.polar.surface_group,
                ),
                ModelKind::Foliage => self.foliage.draw(
                    p,
                    view,
                    pass,
                    &self.lighting_group,
                    &self.polar.surface_group,
                ),
            }
        }
    }
    pub fn encode(
        &mut self,
        q: &wgpu::Queue,
        e: &mut wgpu::CommandEncoder,
        s: &Settings,
        c: &Camera,
        timer: &mut GpuProfiler,
        dt: f32,
    ) {
        let draw_list = SceneDrawList::new(s, self.modeler);
        self.frame += 1;
        let aspect = self.size[0] as f32 / self.size[1] as f32;
        let matrix = c.matrix(aspect, s.fov);
        if !s.freeze || self.frozen_camera.is_none() {
            self.frozen_camera = Some(c.clone());
        }
        let basis = self.frozen_camera.as_ref().expect("フレーム視点");
        self.terrain
            .prepare_shadow(&self.device, s.csm_caster_slope());
        self.primitives
            .prepare_shadow(&self.device, s.csm_caster_slope());
        self.foliage
            .prepare_shadow(&self.device, s.csm_caster_slope());
        if let Some(model) = &mut self.clustered {
            model.prepare_shadow(&self.device, s.csm_caster_slope());
        }
        if let Some(model) = &mut self.clustered {
            model.placement.encode(q, e, s);
        }
        let caster_bounds = if draw_list.contains(ModelKind::ClusteredMesh)
            && !draw_list.contains(ModelKind::Terrain)
            && !draw_list.contains(ModelKind::Primitives)
            && !draw_list.contains(ModelKind::Foliage)
        {
            self.clustered
                .as_ref()
                .filter(|m| m.placement.ready)
                .map(|m| {
                    (
                        glam::Vec3::from_array(m.placement.bounds(m.bounds).0),
                        glam::Vec3::from_array(m.placement.bounds(m.bounds).1),
                    )
                })
        } else {
            None
        };
        let cascades = scene::cascades_with_bounds(s, basis, aspect, caster_bounds);
        self.shadow_projection_status = std::array::from_fn(|i| cascades[i].projection);
        let exposure = 2f32.powf(-s.ev);
        let camera_frame = scene::CameraUniform {
            pre_exposure: exposure,
            inverse: 1. / exposure,
            previous: self.previous_exposure,
            history_to_current: exposure / self.previous_exposure,
        };
        q.write_buffer(&self.camera, 0, bytemuck::bytes_of(&camera_frame));
        self.previous_exposure = exposure;
        // 最初のマーカーからUI末尾までを計測する。CPU転送・Present待ちは含めない。
        {
            let _marker = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("GPU Frame開始"),
                timestamp_writes: timer.compute_writes("Frame開始"),
            });
        }
        self.sky.encode(q, e, s, c, aspect);
        if !self.modeler
            && (draw_list.contains(ModelKind::Terrain) || draw_list.contains(ModelKind::Foliage))
            && (!s.freeze || self.views[0].frozen.is_none())
        {
            self.samples = self.heights.encode(q, e, s, c.position.x, c.position.z);
        }
        for (i, v) in self.views.iter_mut().enumerate() {
            let projection = if i == 0 {
                matrix
            } else {
                cascades[i - 1].matrix
            };
            let mut data = scene::scene(s, basis, projection, self.heights.windows);
            if i > 0 {
                data.projection_origin = cascades[i - 1].origin.extend(0.).to_array();
                data.planes = scene::planes_with_origin(projection, cascades[i - 1].origin);
                let p = &cascades[i - 1].caster;
                for (j, plane) in p.iter().enumerate() {
                    data.caster_planes[j] = *plane;
                }
                data.caster_info = [p.len() as u32, s.caster_volume as u32, 0, 0];
            }
            if s.freeze {
                if let Some(old) = v.frozen {
                    data = old;
                    data.matrix = projection.to_cols_array_2d();
                }
            } else {
                v.frozen = Some(data);
            }
            if i > 0 {
                data.matrix = cascades[i - 1].caster_matrix(s).to_cols_array_2d();
            }
            q.write_buffer(&v.uniform, 0, bytemuck::bytes_of(&data));
        }
        let l = scene::light(s);
        let values = scene::Lighting {
            shadow_origin: basis.position.extend(0.).to_array(),
            light: l.extend(if s.direct { 20. } else { 0. }).to_array(),
            shadow: [
                u32::from(s.shadows && s.csm_apply_shadow) as f32,
                s.csm_receiver_bias()[0],
                s.csm_receiver_bias()[1],
                1. / 2048.,
            ],
            filter: [
                s.pcf.min(crate::scene::CSM_MAX_PCF_RADIUS) as f32,
                s.shadow_mask as u32 as f32,
                if s.csm_grid { s.grid_texels } else { 0. },
                0.,
            ],
            sky_diffuse: [s.albedo[0], s.albedo[1], s.albedo[2], s.sky],
            camera_position: c.position.extend(0.0).to_array(),
            atmosphere: [
                s.atmosphere_fog as u32 as f32,
                2000.,
                s.constant_albedo as u32 as f32,
                0.0,
            ],
            shadow_matrices: std::array::from_fn(|i| cascades[i].matrix.to_cols_array_2d()),
            splits: std::array::from_fn(|i| cascades[i].split),
            view_forward: basis
                .forward()
                .extend(-basis.forward().dot(basis.position))
                .to_array(),
            material: [
                s.roughness,
                s.metallic,
                s.specular as u32 as f32,
                s.csm_colors as u32 as f32,
            ],
            inverse_view_projection: matrix.inverse().to_cols_array_2d(),
        };
        q.write_buffer(&self.lighting, 0, bytemuck::bytes_of(&values));
        if draw_list.contains(ModelKind::Terrain) && (!s.freeze || self.frame == 1) {
            for v in &self.views {
                e.clear_buffer(&v.args, 4, Some(4));
            }
            {
                let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("GPU Culling"),
                    timestamp_writes: timer.compute_writes("Terrain Cull"),
                });
                p.set_pipeline(&self.cull);
                for v in &self.views {
                    p.set_bind_group(0, &v.cull, &[]);
                    p.dispatch_workgroups(scene::layout(s).1.div_ceil(64), 1, 1);
                }
            }
        }
        self.foliage.encode(
            q,
            e,
            s,
            c,
            self.size,
            timer,
            self.preview_count,
            self.wood_lod,
            self.refresh_statistics,
            draw_list.contains(ModelKind::Foliage),
        );
        let primitive_instances = crate::primitive::pillars(&s.primitives);
        self.primitives.encode(
            q,
            e,
            s,
            &primitive_instances,
            draw_list.contains(ModelKind::Primitives),
            timer,
        );
        if draw_list.contains(ModelKind::ClusteredMesh) {
            if let Some(model) = &mut self.clustered {
                model.encode(q, e, s, timer);
            }
        }
        // 線用リソースも、通常パスと同じ描画リストから準備する。
        self.terrain.prepare_wire(
            &self.device,
            e,
            s.wire && draw_list.contains(ModelKind::Terrain),
        );
        self.primitives.prepare_wire(
            &self.device,
            e,
            s.wire && draw_list.contains(ModelKind::Primitives),
        );
        self.foliage.prepare_wire(
            &self.device,
            e,
            s.wire && draw_list.contains(ModelKind::Foliage),
        );
        if let Some(model) = &mut self.clustered {
            model.prepare_wire(
                &self.device,
                e,
                s.wire && draw_list.contains(ModelKind::ClusteredMesh),
            );
        }
        let depth = self.depth.create_view(&Default::default());
        let hdr = self.hdr.create_view(&Default::default());
        let shadow = self.shadow.create_view(&Default::default());
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ZPrePass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.render_writes("ZPrePass"),
                occlusion_query_set: None,
            });
            self.draw_models(&mut p, &draw_list, GeometryView::Main, GeometryPass::ZPre);
        }
        // 深度依存のAO処理はZPreの直後。WebGPUでは同じQueueへ順序通り発行する。
        self.ao.configure_inspection(&self.device, &self.depth, s);
        self.ao.encode(q, e, s, c, timer);
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ShadowPass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &shadow,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.render_writes("CSM"),
                occlusion_query_set: None,
            });
            if s.shadows {
                for i in 0..4 {
                    p.set_viewport(
                        (i % 2) as f32 * 1024.,
                        (i / 2) as f32 * 1024.,
                        1024.,
                        1024.,
                        0.,
                        1.,
                    );
                    p.set_scissor_rect((i % 2) as u32 * 1024, (i / 2) as u32 * 1024, 1024, 1024);
                    self.draw_models(
                        &mut p,
                        &draw_list,
                        GeometryView::Shadow { cascade: i },
                        GeometryPass::Shadow,
                    );
                }
            }
        }
        self.polar.encode(
            q,
            e,
            s,
            c,
            aspect,
            self.size,
            values.shadow_matrices,
            basis.position,
            !self.modeler,
            dt,
            timer,
        );
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("BasePass HDR"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timer.render_writes("BasePass + Sky"),
                occlusion_query_set: None,
            });
            self.draw_models(&mut p, &draw_list, GeometryView::Main, GeometryPass::Base);
            if self.skeleton && self.modeler {
                self.foliage.draw_skeleton(&mut p, self.preview_count);
            }
            p.set_pipeline(&self.sky.render);
            p.set_bind_group(0, &self.sky.render_group, &[]);
            p.draw(0..3, 0..1);
            if !self.modeler {
                self.polar.draw_world(&mut p, &s.polar);
            }
        }
        // Wireframeはモデル描画のバリエーション。独自の表示対象やカリングは持たない。
        if s.wire {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WireframePass HDR"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timer.render_writes("WireframePass"),
                occlusion_query_set: None,
            });
            self.draw_models(
                &mut p,
                &draw_list,
                GeometryView::Main,
                GeometryPass::Wireframe,
            );
        }
        // サーフェイスと空のHDR出力へ合成し、その後に既存のTonemappingを行う。
        if s.fog.enabled
            && s.ao.debug == crate::ambient_occlusion::AoDebug::None
            && !self.modeler
            && s.debug == 0
            && !s.polar.surface_grid
            && !s.normals
            && !s.tile_colors
            && !s.height_colors
            && !s.height_grid
            && !s.shadow_mask
            && !s.csm_grid
            && !s.csm_colors
        {
            self.fog
                .encode(q, e, s, c, aspect, &hdr, &self.polar.surface_group, timer);
        }
        q.write_buffer(
            &self.depth_range,
            0,
            bytemuck::cast_slice(&[scene::NEAR, s.linear_distance, 0., 0.]),
        );
        let output = self.output.create_view(&Default::default());
        let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("PostProcess"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timer.render_writes("PostProcess"),
            occlusion_query_set: None,
        });
        match s.debug {
            1 => {
                p.set_pipeline(&self.depth_debug);
                p.set_bind_group(0, &self.depth_group, &[]);
            }
            2 => {
                p.set_pipeline(&self.linear_debug);
                p.set_bind_group(0, &self.linear_group, &[]);
            }
            _ if s.ao.debug != crate::ambient_occlusion::AoDebug::None => {
                self.ao.draw_debug(&mut p);
            }
            _ => {
                p.set_pipeline(&self.post);
                p.set_bind_group(0, &self.post_group, &[]);
            }
        }
        p.draw(0..3, 0..1);
        drop(p);
        // 属性色は表示用のパスで確認する。対象一覧・PSO選択・可視データは通常描画と共有する。
        if s.model_surface != 0
            && s.debug == 0
            && s.ao.debug == crate::ambient_occlusion::AoDebug::None
            && draw_list.contains(ModelKind::ClusteredMesh)
        {
            let mut debug = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("DebugSurfacePass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timer.render_writes("DebugSurfacePass"),
                occlusion_query_set: None,
            });
            self.draw_models(
                &mut debug,
                &draw_list,
                GeometryView::Main,
                GeometryPass::DebugSurface,
            );
            if s.wire {
                self.draw_models(
                    &mut debug,
                    &draw_list,
                    GeometryView::Main,
                    GeometryPass::DebugWireframe,
                );
            }
        }
        let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("DebugOverlayPass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        if s.model_enabled && s.model_isolate && !self.modeler {
            if let Some(model) = &self.clustered {
                model.draw_bounds(&mut p);
            }
        }
        self.ao.draw_inspection(&mut p);
        let mut offset = 8u32;
        for (i, enabled) in [s.sky_debug, s.specular_debug].iter().enumerate() {
            if *enabled {
                let side = 192u32
                    .min(self.size[1].saturating_sub(16))
                    .min(self.size[0].saturating_sub(offset + 8));
                if side > 0 {
                    q.write_buffer(
                        &self.resource_mips[i],
                        0,
                        bytemuck::cast_slice(&[
                            if i == 0 { 0 } else { self.specular_mip },
                            offset,
                            8,
                            side,
                        ]),
                    );
                    p.set_viewport(offset as f32, 8., side as f32, side as f32, 0., 1.);
                    p.set_pipeline(&self.resource_debug);
                    p.set_bind_group(0, &self.resource_groups[i], &[]);
                    p.draw(0..3, 0..1);
                    offset += side + 8;
                }
            }
        }
        if !self.modeler {
            self.polar.draw_overlay(&mut p, &s.polar, self.size);
        }
        if s.shadow_debug {
            p.set_viewport(
                8.,
                8.,
                256f32.min(self.size[0] as f32),
                256f32.min(self.size[1] as f32),
                0.,
                1.,
            );
            p.set_pipeline(&self.depth_debug);
            p.set_bind_group(0, &self.shadow_group, &[]);
            p.draw(0..3, 0..1);
        }
    }
}
fn targets(d: &wgpu::Device, size: [u32; 2]) -> (wgpu::Texture, wgpu::Texture, wgpu::Texture) {
    let usage = T::RENDER_ATTACHMENT | T::TEXTURE_BINDING;
    (
        texture(
            d,
            "Scene HDR Linear",
            size,
            wgpu::TextureFormat::Rgba16Float,
            usage,
            1,
        ),
        texture(
            d,
            "Infinite Reversed Z",
            size,
            wgpu::TextureFormat::Depth32Float,
            usage,
            1,
        ),
        texture(
            d,
            "Display sRGB encoded",
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            usage | T::COPY_SRC,
            1,
        ),
    )
}
