use super::{COMMON as AO_COMMON, sampled};
use crate::{gpu::*, profiler::GpuProfiler};
use wgpu::{BufferUsages as B, TextureUsages as T};
pub(super) const COMMON: &str = include_str!("../shaders/ao-cortao-common.wgsl");
pub(super) const PRODUCTION: &str = include_str!("../shaders/ao-cortao-production.wgsl");
pub(super) const LUT: &[u8] = include_bytes!("../../assets/cortao-24x24x16-16rays.bin");
pub(super) struct Cortao {
    pub lut: wgpu::Buffer,
    prepare: wgpu::ComputePipeline,
}
pub(super) struct PackedData {
    pub texture: wgpu::Texture,
    groups: Vec<wgpu::BindGroup>,
    sizes: Vec<[u32; 2]>,
    pub bytes: u64,
}
pub(super) fn sampled_uint() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Uint,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}
impl Cortao {
    pub fn new(d: &wgpu::Device) -> Self {
        // 公式LUTのR16_UINTを2要素/語として保持する。補間せず最近傍のビット列を取得する。
        let words: Vec<u32> = LUT
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let lut = upload(d, "CORTAO 16-ray occluder LUT", &words, B::STORAGE);
        let l = layout(
            d,
            &[
                (0, wgpu::ShaderStages::COMPUTE, uniform()),
                (1, wgpu::ShaderStages::COMPUTE, sampled()),
                (2, wgpu::ShaderStages::COMPUTE, sampled()),
                (
                    3,
                    wgpu::ShaderStages::COMPUTE,
                    super::storage_texture(wgpu::TextureFormat::R32Uint),
                ),
                (4, wgpu::ShaderStages::COMPUTE, uniform()),
            ],
        );
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("CORTAO Pack"),
            bind_group_layouts: &[&l],
            push_constant_ranges: &[],
        });
        let module = shader(
            d,
            "CORTAO Pack",
            &[
                AO_COMMON,
                COMMON,
                include_str!("../shaders/ao-cortao-prepare.wgsl"),
            ],
        );
        Self {
            lut,
            prepare: compute(d, "CORTAO Pack", &module, "cortaoPrepare", Some(&pl)),
        }
    }
    pub fn resources(
        &self,
        d: &wgpu::Device,
        params: &wgpu::Buffer,
        depth: &wgpu::Texture,
        normal: &wgpu::Texture,
        size: [u32; 2],
    ) -> PackedData {
        let count = (32 - size[0].max(size[1]).leading_zeros()).min(8);
        let texture = texture(
            d,
            "CORTAO Packed Depth Normal",
            size,
            wgpu::TextureFormat::R32Uint,
            T::STORAGE_BINDING | T::TEXTURE_BINDING,
            count,
        );
        let mut groups = Vec::new();
        let mut sizes = Vec::new();
        let mut bytes = 0;
        let depth = depth.create_view(&Default::default());
        let normal = normal.create_view(&Default::default());
        for mip in 0..count {
            let info = upload(d, "CORTAO Mip", &[mip, 0, 0, 0], B::UNIFORM);
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..Default::default()
            });
            groups.push(group(
                d,
                &self.prepare.get_bind_group_layout(0),
                &[
                    params.as_entire_binding(),
                    wgpu::BindingResource::TextureView(&depth),
                    wgpu::BindingResource::TextureView(&normal),
                    wgpu::BindingResource::TextureView(&view),
                    info.as_entire_binding(),
                ],
            ));
            let extent = size.map(|v| (v >> mip).max(1));
            bytes += extent[0] as u64 * extent[1] as u64 * 4;
            sizes.push(extent);
        }
        PackedData {
            texture,
            groups,
            sizes,
            bytes,
        }
    }
    pub fn encode(&self, e: &mut wgpu::CommandEncoder, timer: &mut GpuProfiler, data: &PackedData) {
        let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("CORTAO Pack Mips"),
            timestamp_writes: timer.compute_writes("AO CORTAO Pack"),
        });
        p.set_pipeline(&self.prepare);
        for (group, size) in data.groups.iter().zip(&data.sizes) {
            p.set_bind_group(0, group, &[]);
            p.dispatch_workgroups(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_prepass_validates() {
        let code = [
            AO_COMMON,
            COMMON,
            include_str!("../shaders/ao-cortao-prepare.wgsl"),
        ]
        .join("\n");
        let module = naga::front::wgsl::parse_str(&code).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
    #[test]
    fn official_lut_matches_analytic_rays_at_every_texel() {
        assert_eq!(LUT.len(), 24 * 24 * 16 * 2);
        let rays: Vec<glam::DVec3> = (0..16)
            .map(|i| {
                let a = i as f64 * std::f64::consts::PI * (3. - 5f64.sqrt());
                let r = ((i as f64 + 0.5) / 16.).sqrt();
                glam::DVec3::new(a.cos() * r, a.sin() * r, (1. - r * r).sqrt())
            })
            .collect();
        for z in 0..16 {
            let radius = 2f64.sqrt() * (z as f64 + 0.5) / 16.;
            let cos_angle = 1. - radius * radius * 0.5;
            let mut expected = [0u16; 24 * 24];
            let mut closest = [(0usize, -1f64); 16];
            for y in 0..24 {
                for x in 0..24 {
                    let ex = (x as f64 + 0.5) / 12. - 1.;
                    let ey = (y as f64 + 0.5) / 12. - 1.;
                    let h = (1. - ex * ex - ey * ey).max(0.);
                    let direction =
                        glam::DVec3::new(ex * 2. * h.sqrt(), ey * 2. * h.sqrt(), 2. * h - 1.);
                    if direction.z == -1. {
                        continue;
                    }
                    let index = y * 24 + x;
                    for (ray, r) in rays.iter().enumerate() {
                        let dot = direction.dot(*r);
                        if dot > closest[ray].1 {
                            closest[ray] = (index, dot);
                        }
                        if dot > cos_angle {
                            expected[index] |= 1 << ray;
                        }
                    }
                }
            }
            // 参照ジェネレータは小半径でも各レイの最近傍テクセルを必ず含める。
            for (ray, (index, _)) in closest.iter().enumerate() {
                expected[*index] |= 1 << ray;
            }
            for (i, bits) in expected.iter().enumerate() {
                let address = (z * 24 * 24 + i) * 2;
                let actual = u16::from_le_bytes([LUT[address], LUT[address + 1]]);
                assert_eq!(actual, *bits, "LUT texel z={z} index={i}");
            }
        }
    }
}
