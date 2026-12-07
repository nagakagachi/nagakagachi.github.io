use crate::geometry_pipeline::{GeometryPipelines, MaterialSidedness, ShaderEntry};
use crate::gpu::shader;
use crate::wireframe::WireframeState;
struct View {
    geometry: wgpu::BindGroup,
    args: wgpu::Buffer,
}
/// 地形固有のジオメトリとPSOを所有する。パスの実行順序・表示条件はRendererが管理する。
pub struct TerrainDraw {
    indices: wgpu::Buffer,
    index_count: u32,
    views: Vec<View>,
    geometry_pipelines: GeometryPipelines,
    wire: WireframeState,
}
impl TerrainDraw {
    pub fn new(
        d: &wgpu::Device,
        gl: &wgpu::BindGroupLayout,
        lighting: &wgpu::BindGroupLayout,
        polar: &wgpu::BindGroupLayout,
        indices: wgpu::Buffer,
        index_count: u32,
        views: &[(&wgpu::BindGroup, &wgpu::Buffer)],
    ) -> Self {
        let zmod = shader(
            d,
            "Terrain ZOnly",
            &[
                include_str!("shaders/tile-common.wgsl"),
                include_str!("shaders/terrain-geometry.wgsl"),
                include_str!("shaders/terrain-zonly.wgsl"),
            ],
        );
        let shading = crate::sky::shading();
        let fmod = shader(
            d,
            "Terrain Forward",
            &[
                include_str!("shaders/tile-common.wgsl"),
                include_str!("shaders/terrain-geometry.wgsl"),
                &shading,
                include_str!("shaders/wireframe-common.wgsl"),
                include_str!("shaders/terrain-forward.wgsl"),
                include_str!("shaders/ao-common.wgsl"),
                include_str!("shaders/surface-shading.wgsl"),
                include_str!("shaders/polar-shadow-common.wgsl"),
                include_str!("shaders/polar-shadow-sampling.wgsl"),
            ],
        );
        let geometry_pipelines = GeometryPipelines::new(
            d,
            "Terrain",
            ShaderEntry {
                module: &zmod,
                vertex: "depthMain",
                fragment: None,
                layouts: &[gl],
            },
            ShaderEntry {
                module: &fmod,
                vertex: "vertexMain",
                fragment: Some("fragmentMain"),
                layouts: &[gl, lighting, polar],
            },
            ShaderEntry {
                module: &fmod,
                vertex: "wireVertexMain",
                fragment: Some("wireframeFragment"),
                layouts: &[gl, lighting, polar],
            },
            MaterialSidedness::Single,
        );
        Self {
            indices,
            index_count,
            geometry_pipelines,
            wire: Default::default(),
            views: views
                .iter()
                .map(|(geometry, args)| View {
                    geometry: (*geometry).clone(),
                    args: (*args).clone(),
                })
                .collect(),
        }
    }
    pub fn prepare_wire(&mut self, d: &wgpu::Device, e: &mut wgpu::CommandEncoder, enabled: bool) {
        self.wire.prepare(
            d,
            e,
            enabled,
            &self.indices,
            self.index_count,
            &self.views[0].args,
            1,
        );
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
        if !self
            .geometry_pipelines
            .bind(p, pass, &self.views[view].geometry, lighting, polar)
        {
            return;
        }
        if matches!(pass, GeometryPass::Wireframe | GeometryPass::DebugWireframe) {
            if let Some(wire) = &self.wire.variant {
                wire.bind(p);
                wire.draw(p, 0);
            }
            return;
        }
        p.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        p.draw_indexed_indirect(&self.views[view].args, 0);
    }
}
