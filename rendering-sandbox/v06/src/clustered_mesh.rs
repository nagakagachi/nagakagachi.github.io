use crate::geometry_pipeline::{GeometryPipelines, MaterialSidedness, ShaderEntry};
use crate::{gpu::*, profiler::GpuProfiler, scene::Settings};
use clustered_mesh::{GpuChunk, MaterialLibrary, Model};
use wgpu::{BufferUsages as B, ShaderStages as S};
const COMMON: &str = include_str!("shaders/tile-common.wgsl");
const TYPES: &str = include_str!("shaders/clustered-types.wgsl");
const GEOMETRY: &str = include_str!("shaders/clustered-geometry.wgsl");
struct View {
    cull: wgpu::BindGroup,
    draw: wgpu::BindGroup,
    args: wgpu::Buffer,
}
pub struct ClusteredMesh {
    geometry_pipelines: GeometryPipelines,
    pub wire: crate::wireframe::WireframeState,
    pub placement: crate::model_placement::ModelPlacement,
    wire_index_count: u32,
    views: Vec<View>,
    indices: wgpu::Buffer,
    config: wgpu::Buffer,
    cull: wgpu::ComputePipeline,
    debug_mode: u32,
    bounds_pipeline: wgpu::RenderPipeline,
    pub summary: String,
    pub resources: String,
    pub material_names: Vec<String>,
    pub chunks: Vec<clustered_mesh::Chunk>,
    pub bounds: ([f32; 3], [f32; 3]),
    pub attribution: String,
}
impl ClusteredMesh {
    pub fn new(
        d: &wgpu::Device,
        _q: &wgpu::Queue,
        scenes: &[&wgpu::Buffer],
        lighting: &wgpu::BindGroupLayout,
        polar: &wgpu::BindGroupLayout,
        model: Model,
        materials: MaterialLibrary,
        file_size: usize,
    ) -> Result<Self, String> {
        if model.chunks.len() > 32768 {
            return Err("頂点IDの符号付き範囲により、描画チャンク数は32768以下が必要です".into());
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut chunks = Vec::new();
        let mut minimum = [f32::INFINITY; 3];
        let mut maximum = [f32::NEG_INFINITY; 3];
        for (c, data) in model.metadata.chunks.iter().zip(&model.chunks) {
            chunks.push(GpuChunk {
                origin_step: [c.origin[0], c.origin[1], c.origin[2], c.step],
                min: [c.min[0], c.min[1], c.min[2], 0.],
                max: [c.max[0], c.max[1], c.max[2], 0.],
                geometry: [
                    vertices.len() as u32,
                    indices.len() as u32,
                    c.index_count,
                    c.material_slot,
                ],
                attributes: [
                    c.layout.attribute_mask,
                    c.layout.stride_words,
                    c.layout.uv_format,
                    0,
                ],
                offsets: [
                    c.layout.uv_offset,
                    c.layout.color_offset,
                    c.layout.tangent_offset,
                    0,
                ],
                uv_transform: [
                    c.layout.uv_origin[0],
                    c.layout.uv_origin[1],
                    c.layout.uv_scale[0],
                    c.layout.uv_scale[1],
                ],
            });
            vertices.extend_from_slice(&data.vertices);
            indices.extend_from_slice(&data.indices);
            for a in 0..3 {
                minimum[a] = minimum[a].min(c.min[a]);
                maximum[a] = maximum[a].max(c.max[a]);
            }
        }
        let bytes = vertices.len() * 4 + indices.len() * 2;
        let limits = d.limits();
        for size in [
            vertices.len() * 4,
            chunks.len() * std::mem::size_of::<GpuChunk>(),
        ] {
            if size as u64 > limits.max_storage_buffer_binding_size as u64
                || size as u64 > limits.max_buffer_size
            {
                return Err(format!(
                    "モデルのStorage Bufferがデバイス上限を超えています: {size} B"
                ));
            }
        }
        let summary = format!(
            "{} Tri / {} vertices / {} chunks | Decoded file {:.2} MiB / Geometry {:.2} MiB",
            indices.len() / 3,
            model
                .metadata
                .chunks
                .iter()
                .map(|c| c.vertex_count as usize)
                .sum::<usize>(),
            chunks.len(),
            file_size as f64 / 1048576.,
            bytes as f64 / 1048576.
        );
        let vb = upload(d, "Clustered Mesh StorageVB", &vertices, B::STORAGE);
        if indices.len() % 2 != 0 {
            indices.push(0);
        }
        let ib = upload(d, "Clustered Mesh IB", &indices, B::INDEX | B::STORAGE);
        let cb = upload(d, "Clustered Mesh チャンク", &chunks, B::STORAGE);
        let material_data: Vec<[f32; 8]> = materials
            .materials
            .iter()
            .map(|m| {
                [
                    m.albedo[0],
                    m.albedo[1],
                    m.albedo[2],
                    m.roughness,
                    m.metallic,
                    0.,
                    0.,
                    0.,
                ]
            })
            .collect();
        let mb = upload(d, "Clustered Mesh 材質定数", &material_data, B::STORAGE);
        let config = buffer(d, "Clustered Mesh 設定", 32, B::UNIFORM | B::COPY_DST);
        let placement = crate::model_placement::ModelPlacement::new(d, (minimum, maximum));
        let cl = layout(
            d,
            &[
                (0, S::COMPUTE, uniform()),
                (1, S::COMPUTE, storage(true)),
                (2, S::COMPUTE, storage(false)),
                (3, S::COMPUTE, uniform()),
                (4, S::COMPUTE, storage(true)),
            ],
        );
        let cm = shader(
            d,
            "Clustered Mesh Culling",
            &[COMMON, TYPES, include_str!("shaders/clustered-cull.wgsl")],
        );
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Clustered Mesh Culling"),
            bind_group_layouts: &[&cl],
            push_constant_ranges: &[],
        });
        let cull = compute(d, "Clustered Mesh Culling", &cm, "cullMesh", Some(&pl));
        let gl = layout(
            d,
            &[
                (0, S::VERTEX_FRAGMENT, uniform()),
                (1, S::VERTEX, storage(true)),
                (2, S::VERTEX_FRAGMENT, storage(true)),
                (3, S::VERTEX_FRAGMENT, uniform()),
                (4, S::FRAGMENT, storage(true)),
                (5, S::VERTEX, storage(true)),
            ],
        );
        let zm = shader(d, "Clustered Mesh ZOnly", &[COMMON, TYPES, GEOMETRY]);
        let shading = crate::sky::shading();
        let fm = shader(
            d,
            "Clustered Mesh Forward",
            &[
                COMMON,
                TYPES,
                GEOMETRY,
                &shading,
                include_str!("shaders/ao-common.wgsl"),
                include_str!("shaders/surface-shading.wgsl"),
                include_str!("shaders/polar-shadow-sampling.wgsl"),
                include_str!("shaders/polar-shadow-common.wgsl"),
                include_str!("shaders/wireframe-common.wgsl"),
                include_str!("shaders/clustered-forward.wgsl"),
            ],
        );
        // 全ジオメトリを不透明として描画する。ZOnlyはPS不要。
        let geometry_pipelines = GeometryPipelines::new(
            d,
            "Clustered Mesh",
            ShaderEntry {
                module: &zm,
                vertex: "meshDepth",
                fragment: None,
                layouts: &[&gl],
            },
            ShaderEntry {
                module: &fm,
                vertex: "meshVertex",
                fragment: Some("meshForward"),
                layouts: &[&gl, lighting, polar],
            },
            ShaderEntry {
                module: &fm,
                vertex: "meshWireVertex",
                fragment: Some("wireframeFragment"),
                layouts: &[&gl, lighting, polar],
            },
            MaterialSidedness::Single,
        );
        let debug_module = shader(
            d,
            "Clustered Mesh Debug Surface",
            &[
                COMMON,
                TYPES,
                GEOMETRY,
                include_str!("shaders/clustered-debug.wgsl"),
            ],
        );
        let geometry_pipelines = geometry_pipelines.with_debug(
            d,
            ShaderEntry {
                module: &debug_module,
                vertex: "meshDebugVertex",
                fragment: Some("meshDebugFragment"),
                layouts: &[&gl],
            },
            ShaderEntry {
                module: &debug_module,
                vertex: "meshDebugWireVertex",
                fragment: Some("meshDebugWire"),
                layouts: &[&gl],
            },
        );
        let bounds_module = shader(
            d,
            "Clustered Mesh AABB",
            &[
                COMMON,
                TYPES,
                GEOMETRY,
                include_str!("shaders/clustered-bounds.wgsl"),
            ],
        );
        // 全辺を確認できるよう、深度を書かず表示用LDRへ重ねる。
        let bounds_pipeline = pipeline(
            d,
            "Clustered Mesh AABB",
            &bounds_module,
            "meshBoundsVertex",
            Some("meshBoundsFragment"),
            &[&gl],
            wgpu::TextureFormat::Rgba8Unorm,
            None,
            wgpu::PrimitiveTopology::LineList,
            None,
        );
        let views = scenes
            .iter()
            .map(|scene| {
                let args = buffer(
                    d,
                    "Clustered Mesh Indirect",
                    chunks.len() as u64 * 20,
                    B::STORAGE | B::INDIRECT | B::COPY_SRC,
                );
                let cull = group(
                    d,
                    &cl,
                    &[
                        scene.as_entire_binding(),
                        cb.as_entire_binding(),
                        args.as_entire_binding(),
                        config.as_entire_binding(),
                        placement.data.as_entire_binding(),
                    ],
                );
                let draw = group(
                    d,
                    &gl,
                    &[
                        scene.as_entire_binding(),
                        vb.as_entire_binding(),
                        cb.as_entire_binding(),
                        config.as_entire_binding(),
                        mb.as_entire_binding(),
                        placement.data.as_entire_binding(),
                    ],
                );
                View { cull, draw, args }
            })
            .collect();
        Ok(Self {
            geometry_pipelines,
            placement,
            wire: Default::default(),
            wire_index_count: model.chunks.iter().map(|c| c.indices.len() as u32).sum(),
            views,
            indices: ib,
            config,
            cull,
            debug_mode: 0,
            bounds_pipeline,
            summary,
            resources: format!(
                "GPU VB {:.2} MiB · IB {:.2} MiB · クラスタ {:.1} KiB · 材質 {:.1} KiB",
                vertices.len() as f64 * 4. / 1048576.,
                indices.len() as f64 * 2. / 1048576.,
                chunks.len() as f64 * 112. / 1024.,
                material_data.len() as f64 * 32. / 1024.
            ),
            material_names: materials.materials.iter().map(|m| m.name.clone()).collect(),
            chunks: model.metadata.chunks,
            bounds: (minimum, maximum),
            attribution: model.metadata.attribution,
        })
    }
    pub fn prepare_wire(&mut self, d: &wgpu::Device, e: &mut wgpu::CommandEncoder, enabled: bool) {
        self.wire.prepare(
            d,
            e,
            enabled,
            &self.indices,
            self.wire_index_count,
            &self.views[0].args,
            self.chunks.len(),
        );
    }
    pub fn encode(
        &mut self,
        q: &wgpu::Queue,
        e: &mut wgpu::CommandEncoder,
        s: &Settings,
        timer: &mut GpuProfiler,
    ) {
        self.debug_mode = s.model_surface;
        q.write_buffer(
            &self.config,
            0,
            bytemuck::cast_slice(&[
                self.chunks.len() as u32,
                s.model_colors as u32,
                s.culling as u32,
                if s.model_isolate {
                    s.model_cluster + 1
                } else {
                    0
                },
                s.model_surface,
                0,
                0,
                0,
            ]),
        );
        // 固定スロットのinstanceCountを0/1に更新。競合するカウンターは作らない。
        let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Clustered Mesh Cull"),
            timestamp_writes: timer.compute_writes("Mesh Cull"),
        });
        pass.set_pipeline(&self.cull);
        for view in &self.views {
            pass.set_bind_group(0, &view.cull, &[]);
            pass.dispatch_workgroups((self.chunks.len() as u32).div_ceil(64), 1, 1);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn smoke_counts(&self, d: &wgpu::Device, q: &wgpu::Queue) -> Result<Vec<u32>, String> {
        // 無人GPU検証専用。対話描画のカリング結果をCPUへ戻さない。
        let size = self.chunks.len() as u64 * 20;
        let read = buffer(
            d,
            "Meshカリング検証",
            size * self.views.len() as u64,
            B::COPY_DST | B::MAP_READ,
        );
        let mut e = d.create_command_encoder(&Default::default());
        for (i, v) in self.views.iter().enumerate() {
            e.copy_buffer_to_buffer(&v.args, 0, &read, i as u64 * size, size);
        }
        q.submit([e.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        d.poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = read.slice(..).get_mapped_range();
        let counts = data
            .chunks_exact(size as usize)
            .map(|v| {
                v.chunks_exact(20)
                    .map(|a| u32::from_le_bytes(a[4..8].try_into().unwrap()))
                    .sum()
            })
            .collect();
        drop(data);
        read.unmap();
        Ok(counts)
    }
    pub fn draw_bounds(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.bounds_pipeline);
        pass.set_bind_group(0, &self.views[0].draw, &[]);
        pass.draw(0..24, 0..1);
    }
    pub fn prepare_shadow(&mut self, d: &wgpu::Device, slope: f32) {
        self.geometry_pipelines.prepare_shadow(d, slope);
    }
    pub fn draw(
        &self,
        p: &mut wgpu::RenderPass<'_>,
        view: crate::draw_pass::GeometryView,
        pass: crate::draw_pass::GeometryPass,
        lighting: &wgpu::BindGroup,
        polar: &wgpu::BindGroup,
    ) {
        use crate::draw_pass::GeometryPass;
        let view = view.index();
        if matches!(
            pass,
            GeometryPass::DebugSurface | GeometryPass::DebugWireframe
        ) && self.debug_mode == 0
        {
            return;
        }
        if !self
            .geometry_pipelines
            .bind(p, pass, &self.views[view].draw, lighting, polar)
        {
            return;
        }
        if matches!(pass, GeometryPass::Wireframe | GeometryPass::DebugWireframe) {
            if let Some(wire) = &self.wire.variant {
                wire.bind(p);
                for i in 0..self.chunks.len() {
                    wire.draw(p, i);
                }
            }
            return;
        }
        p.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        for i in 0..self.chunks.len() {
            p.draw_indexed_indirect(&self.views[view].args, i as u64 * 20);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clustered_shaders_validate() {
        let module =
            naga::front::wgsl::parse_str(include_str!("shaders/wireframe-generate.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        let shading = crate::sky::shading();
        for source in [
            vec![COMMON, TYPES, include_str!("shaders/clustered-cull.wgsl")],
            vec![COMMON, TYPES, GEOMETRY],
            vec![
                COMMON,
                TYPES,
                GEOMETRY,
                include_str!("shaders/clustered-debug.wgsl"),
            ],
            vec![
                COMMON,
                TYPES,
                GEOMETRY,
                include_str!("shaders/clustered-bounds.wgsl"),
            ],
            vec![
                COMMON,
                TYPES,
                GEOMETRY,
                &shading,
                include_str!("shaders/ao-common.wgsl"),
                include_str!("shaders/surface-shading.wgsl"),
                include_str!("shaders/polar-shadow-sampling.wgsl"),
                include_str!("shaders/polar-shadow-common.wgsl"),
                include_str!("shaders/wireframe-common.wgsl"),
                include_str!("shaders/clustered-forward.wgsl"),
            ],
        ] {
            let module =
                naga::front::wgsl::parse_str(&source.join("\n")).expect("Clustered Mesh WGSL構文");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("Clustered Mesh WGSL検証");
        }
    }
}
