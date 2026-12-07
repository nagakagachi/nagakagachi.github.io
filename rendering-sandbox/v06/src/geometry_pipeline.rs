use crate::{draw_pass::GeometryPass, gpu::pipeline_with_bias};

/// ジオメトリごとの頂点取得と材質特性。パスの深度・出力規則はここへ持ち込まない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialSidedness {
    Single,
    Double,
}

pub struct ShaderEntry<'a> {
    pub module: &'a wgpu::ShaderModule,
    pub vertex: &'static str,
    pub fragment: Option<&'static str>,
    pub layouts: &'a [&'a wgpu::BindGroupLayout],
}

/// 全モデルが共有するパス契約。深度専用パスにはPSもカラー出力も不要。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassState {
    pub format: wgpu::TextureFormat,
    pub compare: wgpu::CompareFunction,
    pub write_depth: bool,
    pub topology: wgpu::PrimitiveTopology,
}
impl GeometryPass {
    pub fn state(self) -> PassState {
        use wgpu::{CompareFunction as C, PrimitiveTopology as T, TextureFormat as F};
        match self {
            Self::ZPre | Self::Shadow => PassState {
                format: F::Depth32Float,
                compare: C::Greater,
                write_depth: true,
                topology: T::TriangleList,
            },
            Self::Base => PassState {
                format: F::Rgba16Float,
                compare: C::Equal,
                write_depth: false,
                topology: T::TriangleList,
            },
            Self::Wireframe => PassState {
                format: F::Rgba16Float,
                compare: C::GreaterEqual,
                write_depth: false,
                topology: T::LineList,
            },
            Self::DebugSurface => PassState {
                format: F::Rgba8Unorm,
                compare: C::Equal,
                write_depth: false,
                topology: T::TriangleList,
            },
            Self::DebugWireframe => PassState {
                format: F::Rgba8Unorm,
                compare: C::GreaterEqual,
                write_depth: false,
                topology: T::LineList,
            },
        }
    }
}
fn create(
    d: &wgpu::Device,
    label: &str,
    pass: GeometryPass,
    entry: &ShaderEntry<'_>,
    sidedness: MaterialSidedness,
    slope: f32,
) -> wgpu::RenderPipeline {
    let state = pass.state();
    let depth_only = matches!(pass, GeometryPass::ZPre | GeometryPass::Shadow);
    assert_eq!(entry.fragment.is_none(), depth_only);
    let cull = if sidedness == MaterialSidedness::Single
        && state.topology == wgpu::PrimitiveTopology::TriangleList
    {
        Some(wgpu::Face::Back)
    } else {
        None
    };
    pipeline_with_bias(
        d,
        &format!("{label} {pass:?}"),
        entry.module,
        entry.vertex,
        entry.fragment,
        entry.layouts,
        state.format,
        Some((state.compare, state.write_depth)),
        state.topology,
        cull,
        wgpu::DepthBiasState {
            constant: 0,
            slope_scale: slope,
            clamp: 0.,
        },
    )
}

/// ジオメトリ・材質ごとのPSOファミリー。全パスを同じ契約で生成・選択する。
/// Shadowのキーはこのファミリー内では勾配バイアスだけ。その他の状態は生成後不変。
pub struct GeometryPipelines {
    zpre: wgpu::RenderPipeline,
    base: wgpu::RenderPipeline,
    wire: wgpu::RenderPipeline,
    debug: Option<wgpu::RenderPipeline>,
    debug_wire: Option<wgpu::RenderPipeline>,
    shadow: Vec<(u32, wgpu::RenderPipeline)>,
    current_shadow: usize,
    depth_module: wgpu::ShaderModule,
    depth_layouts: Vec<wgpu::BindGroupLayout>,
    depth_vertex: &'static str,
    sidedness: MaterialSidedness,
    label: String,
}
impl GeometryPipelines {
    pub fn new(
        d: &wgpu::Device,
        label: &str,
        depth: ShaderEntry<'_>,
        base: ShaderEntry<'_>,
        wire: ShaderEntry<'_>,
        sidedness: MaterialSidedness,
    ) -> Self {
        Self {
            zpre: create(d, label, GeometryPass::ZPre, &depth, sidedness, 0.),
            base: create(d, label, GeometryPass::Base, &base, sidedness, 0.),
            wire: create(d, label, GeometryPass::Wireframe, &wire, sidedness, 0.),
            debug: None,
            debug_wire: None,
            shadow: vec![(
                0f32.to_bits(),
                create(d, label, GeometryPass::Shadow, &depth, sidedness, 0.),
            )],
            current_shadow: 0,
            depth_module: depth.module.clone(),
            depth_layouts: depth.layouts.iter().map(|x| (*x).clone()).collect(),
            depth_vertex: depth.vertex,
            sidedness,
            label: label.into(),
        }
    }
    pub fn with_debug(
        mut self,
        d: &wgpu::Device,
        surface: ShaderEntry<'_>,
        wire: ShaderEntry<'_>,
    ) -> Self {
        self.debug = Some(create(
            d,
            &self.label,
            GeometryPass::DebugSurface,
            &surface,
            self.sidedness,
            0.,
        ));
        self.debug_wire = Some(create(
            d,
            &self.label,
            GeometryPass::DebugWireframe,
            &wire,
            self.sidedness,
            0.,
        ));
        self
    }
    pub fn prepare_shadow(&mut self, d: &wgpu::Device, slope: f32) {
        let key = slope.to_bits();
        if let Some(i) = self.shadow.iter().position(|(k, _)| *k == key) {
            self.current_shadow = i;
            return;
        }
        let layouts: Vec<_> = self.depth_layouts.iter().collect();
        let entry = ShaderEntry {
            module: &self.depth_module,
            vertex: self.depth_vertex,
            fragment: None,
            layouts: &layouts,
        };
        let p = create(
            d,
            &self.label,
            GeometryPass::Shadow,
            &entry,
            self.sidedness,
            slope,
        );
        // スライダ操作でPSOが無制限に残らないよう、直近8種類に制限する。
        if self.shadow.len() == 8 {
            self.shadow.remove(0);
        }
        self.shadow.push((key, p));
        self.current_shadow = self.shadow.len() - 1;
    }
    /// PSOと共通バインド規則を一緒に選ぶ。未対応バリエーションは描画しない。
    pub fn bind(
        &self,
        render: &mut wgpu::RenderPass<'_>,
        pass: GeometryPass,
        geometry: &wgpu::BindGroup,
        lighting: &wgpu::BindGroup,
        polar: &wgpu::BindGroup,
    ) -> bool {
        let Some(pipeline) = self.get(pass) else {
            return false;
        };
        render.set_pipeline(pipeline);
        render.set_bind_group(0, geometry, &[]);
        if pass.uses_lighting() {
            render.set_bind_group(1, lighting, &[]);
            render.set_bind_group(2, polar, &[]);
        }
        true
    }
    fn get(&self, pass: GeometryPass) -> Option<&wgpu::RenderPipeline> {
        match pass {
            GeometryPass::ZPre => Some(&self.zpre),
            GeometryPass::Shadow => Some(&self.shadow[self.current_shadow].1),
            GeometryPass::Base => Some(&self.base),
            GeometryPass::Wireframe => Some(&self.wire),
            GeometryPass::DebugSurface => self.debug.as_ref(),
            GeometryPass::DebugWireframe => self.debug_wire.as_ref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn geometry_pass_contracts_preserve_reversed_z_and_hdr() {
        for pass in [GeometryPass::ZPre, GeometryPass::Shadow] {
            let s = pass.state();
            assert_eq!(s.format, wgpu::TextureFormat::Depth32Float);
            assert!(s.write_depth);
            assert_eq!(s.compare, wgpu::CompareFunction::Greater);
            assert!(!pass.uses_lighting());
        }
        let s = GeometryPass::Base.state();
        assert_eq!(s.format, wgpu::TextureFormat::Rgba16Float);
        assert_eq!(s.compare, wgpu::CompareFunction::Equal);
        assert!(!s.write_depth);
        for pass in [GeometryPass::Wireframe, GeometryPass::DebugWireframe] {
            assert_eq!(pass.state().topology, wgpu::PrimitiveTopology::LineList);
            assert!(!pass.state().write_depth);
        }
        assert_eq!(
            GeometryPass::DebugSurface.state().format,
            wgpu::TextureFormat::Rgba8Unorm
        );
    }
}
