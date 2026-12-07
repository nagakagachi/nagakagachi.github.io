use crate::gpu::*;
use wgpu::{BufferUsages as B, ShaderStages as S};
pub struct Wire {
    indices: wgpu::Buffer,
    args: wgpu::Buffer,
    group: wgpu::BindGroup,
    build: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    pending: bool,
}

#[derive(Default)]
pub struct WireframeState {
    pub variant: Option<Wire>,
    pub error: String,
}
impl WireframeState {
    /// 線用IBはデバッグ表示中だけ保持する。元IBからGPUで一度だけ生成する。
    pub fn prepare(
        &mut self,
        d: &wgpu::Device,
        e: &mut wgpu::CommandEncoder,
        enabled: bool,
        source_indices: &wgpu::Buffer,
        index_count: u32,
        source_args: &wgpu::Buffer,
        draw_count: usize,
    ) {
        if !enabled {
            self.variant = None;
            self.error.clear();
            return;
        }
        if self.variant.is_none() && self.error.is_empty() {
            let size = index_count as u64 * 4;
            if size > d.limits().max_storage_buffer_binding_size as u64
                || size > d.limits().max_buffer_size
            {
                self.error = "線用IBがGPUのStorage Buffer上限を超えています".into();
                return;
            }
            let indices = buffer(d, "Mesh Wire IB", size, B::INDEX | B::STORAGE);
            let args = buffer(
                d,
                "Mesh Wire Indirect",
                draw_count as u64 * 20,
                B::STORAGE | B::INDIRECT,
            );
            let layout = layout(
                d,
                &[
                    (0, S::COMPUTE, storage(true)),
                    (1, S::COMPUTE, storage(false)),
                    (2, S::COMPUTE, storage(true)),
                    (3, S::COMPUTE, storage(false)),
                ],
            );
            let group = group(
                d,
                &layout,
                &[
                    source_indices.as_entire_binding(),
                    indices.as_entire_binding(),
                    source_args.as_entire_binding(),
                    args.as_entire_binding(),
                ],
            );
            let module = shader(
                d,
                "Mesh Wire Generation",
                &[include_str!("shaders/wireframe-generate.wgsl")],
            );
            let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Mesh Wire Generation"),
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
            self.variant = Some(Wire {
                indices,
                args,
                group,
                build: compute(d, "Mesh Wire Build", &module, "buildWire", Some(&pl)),
                update: compute(d, "Mesh Wire Args", &module, "updateWireArgs", Some(&pl)),
                pending: true,
            });
        }
        if let Some(wire) = &mut self.variant {
            let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Mesh Wire Prepare"),
                timestamp_writes: None,
            });
            p.set_bind_group(0, &wire.group, &[]);
            if wire.pending {
                p.set_pipeline(&wire.build);
                let groups = (index_count / 3).div_ceil(64);
                p.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
                wire.pending = false;
            }
            p.set_pipeline(&wire.update);
            p.dispatch_workgroups((draw_count as u32).div_ceil(64), 1, 1);
        }
    }
}
impl Wire {
    pub fn bind(&self, p: &mut wgpu::RenderPass<'_>) {
        p.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
    }
    pub fn draw(&self, p: &mut wgpu::RenderPass<'_>, index: usize) {
        p.draw_indexed_indirect(&self.args, index as u64 * 20);
    }
}
