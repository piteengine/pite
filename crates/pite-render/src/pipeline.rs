// SPDX-License-Identifier: MIT OR Apache-2.0
//! WGPU sprite pipeline, vertex/instance layouts, WGSL shader, and GPU texture upload helpers.

use anyhow::{Context, Result};

pub(crate) const FULL_UV: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct UnitQuadVertex {
    pub(crate) pos: [f32; 2],
    pub(crate) uv: [f32; 2],
}

pub(crate) const UNIT_QUAD_VERTS: [UnitQuadVertex; 4] = [
    UnitQuadVertex {
        pos: [-0.5, -0.5],
        uv: [0.0, 0.0],
    },
    UnitQuadVertex {
        pos: [0.5, -0.5],
        uv: [1.0, 0.0],
    },
    UnitQuadVertex {
        pos: [0.5, 0.5],
        uv: [1.0, 1.0],
    },
    UnitQuadVertex {
        pos: [-0.5, 0.5],
        uv: [0.0, 1.0],
    },
];

pub(crate) const QUAD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SpriteInstance {
    pub(crate) center_ndc: [f32; 2],
    pub(crate) size_px: [f32; 2],
    pub(crate) inv_viewport: [f32; 2],
    pub(crate) uv_rect: [f32; 4],
    pub(crate) rotation: f32,
    pub(crate) color: [u8; 4],
    pub(crate) depth: f32,
    pub(crate) alpha_cutoff: f32,
}

pub(crate) struct GpuTexture {
    pub(crate) bind_group: wgpu::BindGroup,
    pub(crate) w: u32,
    pub(crate) h: u32,
}

const SPRITE_SHADER: &str = r#"
struct VertexInput {
    @location(0) quad_pos: vec2<f32>,
    @location(1) unit_uv: vec2<f32>,
};

struct InstanceInput {
    @location(2) center_ndc: vec2<f32>,
    @location(3) size_px: vec2<f32>,
    @location(4) inv_viewport: vec2<f32>,
    @location(5) uv_rect: vec4<f32>,
    @location(6) rotation: f32,
    @location(7) color: vec4<f32>,
    @location(8) depth: f32,
    @location(9) alpha_cutoff: f32,
};

struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha_cutoff: f32,
};

@group(0) @binding(0) var sprite_tex: texture_2d<f32>;
@group(0) @binding(1) var sprite_smp: sampler;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@vertex
fn vs(vert: VertexInput, inst: InstanceInput) -> VertexOut {
    var out: VertexOut;
    let d_px = vert.quad_pos * inst.size_px;
    let cos_r = cos(inst.rotation);
    let sin_r = sin(inst.rotation);
    let rot_x = d_px.x * cos_r - d_px.y * sin_r;
    let rot_y = d_px.x * sin_r + d_px.y * cos_r;
    let ndc_x = inst.center_ndc.x + rot_x * inst.inv_viewport.x;
    let ndc_y = inst.center_ndc.y - rot_y * inst.inv_viewport.y;
    out.pos = vec4<f32>(ndc_x, ndc_y, inst.depth, 1.0);
    out.uv = inst.uv_rect.xy + vert.unit_uv * (inst.uv_rect.zw - inst.uv_rect.xy);
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    out.alpha_cutoff = inst.alpha_cutoff;
    return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
    let sampled = textureSample(sprite_tex, sprite_smp, in.uv) * in.color;
    if sampled.a < in.alpha_cutoff {
        discard;
    }
    return sampled;
}

@fragment
fn fs_normal(in: VertexOut) -> @location(0) vec4<f32> {
    let sampled = textureSample(sprite_tex, sprite_smp, in.uv);
    if sampled.a < in.alpha_cutoff {
        discard;
    }
    return vec4<f32>(sampled.rgb, sampled.a);
}
"#;

/// Helper to keep the device limits describing centralized. Uses `Limits::downlevel_webgl2_defaults()` instead
/// of `Limits::default()` or `Limits::downlevel_defaults()` because we don't need **Compute Shaders** currently.
fn required_device_limits(adapter_limits: wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter_limits)
}

pub(crate) fn request_device_for(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
    force_fallback_adapter: bool,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: if force_fallback_adapter {
            wgpu::PowerPreference::LowPower
        } else {
            wgpu::PowerPreference::HighPerformance
        },
        compatible_surface,
        force_fallback_adapter,
        apply_limit_buckets: false,
    }))
    .context("no suitable GPU adapter")?;
    let info = adapter.get_info();
    tracing::debug!(
        name = %info.name,
        backend = ?info.backend,
        device_type = ?info.device_type,
        "selected GPU adapter"
    );
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: required_device_limits(adapter.limits()),
        ..Default::default()
    }))
    .context("cannot request GPU device")?;
    Ok((adapter, device, queue))
}

pub(crate) struct SpritePipelines {
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) normal: wgpu::RenderPipeline,
    pub(crate) additive: wgpu::RenderPipeline,
    pub(crate) multiply: wgpu::RenderPipeline,
    pub(crate) screen: wgpu::RenderPipeline,
    pub(crate) world_normal: wgpu::RenderPipeline,
    pub(crate) world_additive: wgpu::RenderPipeline,
    pub(crate) world_multiply: wgpu::RenderPipeline,
    pub(crate) world_screen: wgpu::RenderPipeline,
    pub(crate) normal_map: wgpu::RenderPipeline,
}

impl SpritePipelines {
    pub(crate) fn for_mode(
        &self,
        mode: crate::BlendMode,
        with_depth: bool,
    ) -> &wgpu::RenderPipeline {
        if with_depth {
            match mode {
                crate::BlendMode::Normal => &self.world_normal,
                crate::BlendMode::Additive => &self.world_additive,
                crate::BlendMode::Multiply => &self.world_multiply,
                crate::BlendMode::Screen => &self.world_screen,
            }
        } else {
            match mode {
                crate::BlendMode::Normal => &self.normal,
                crate::BlendMode::Additive => &self.additive,
                crate::BlendMode::Multiply => &self.multiply,
                crate::BlendMode::Screen => &self.screen,
            }
        }
    }
}

pub(crate) fn blend_state_for(mode: crate::BlendMode) -> wgpu::BlendState {
    match mode {
        crate::BlendMode::Normal => wgpu::BlendState::ALPHA_BLENDING,
        crate::BlendMode::Additive => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        },
        crate::BlendMode::Multiply => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        },
        crate::BlendMode::Screen => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        },
    }
}

pub(crate) fn create_sprite_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> (wgpu::BindGroupLayout, SpritePipelines, wgpu::Sampler) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pite sprite"),
        source: wgpu::ShaderSource::Wgsl(SPRITE_SHADER.into()),
    });
    let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("pite tex layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("pite pipe layout"),
        bind_group_layouts: &[Some(&tex_layout)],
        immediate_size: 0,
    });
    let make_pipeline = |mode: crate::BlendMode,
                         with_depth: bool,
                         target_format: wgpu::TextureFormat,
                         frag_entry: &str,
                         depth_write: bool,
                         label: &str| {
        let depth_stencil = if with_depth {
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            })
        } else {
            None
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<UnitQuadVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 8,
                                shader_location: 1,
                            },
                        ],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<SpriteInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 0,
                                shader_location: 2,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 8,
                                shader_location: 3,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 16,
                                shader_location: 4,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 24,
                                shader_location: 5,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32,
                                offset: 40,
                                shader_location: 6,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Unorm8x4,
                                offset: 44,
                                shader_location: 7,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32,
                                offset: 48,
                                shader_location: 8,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32,
                                offset: 52,
                                shader_location: 9,
                            },
                        ],
                    }),
                ],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(frag_entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(blend_state_for(mode)),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let pipelines = SpritePipelines {
        format,
        normal: make_pipeline(
            crate::BlendMode::Normal,
            false,
            format,
            "fs",
            false,
            "pite sprite normal",
        ),
        additive: make_pipeline(
            crate::BlendMode::Additive,
            false,
            format,
            "fs",
            false,
            "pite sprite additive",
        ),
        multiply: make_pipeline(
            crate::BlendMode::Multiply,
            false,
            format,
            "fs",
            false,
            "pite sprite multiply",
        ),
        screen: make_pipeline(
            crate::BlendMode::Screen,
            false,
            format,
            "fs",
            false,
            "pite sprite screen",
        ),
        world_normal: make_pipeline(
            crate::BlendMode::Normal,
            true,
            format,
            "fs",
            true,
            "pite sprite world normal",
        ),
        world_additive: make_pipeline(
            crate::BlendMode::Additive,
            true,
            format,
            "fs",
            false,
            "pite sprite world additive",
        ),
        world_multiply: make_pipeline(
            crate::BlendMode::Multiply,
            true,
            format,
            "fs",
            false,
            "pite sprite world multiply",
        ),
        world_screen: make_pipeline(
            crate::BlendMode::Screen,
            true,
            format,
            "fs",
            false,
            "pite sprite world screen",
        ),
        normal_map: make_pipeline(
            crate::BlendMode::Normal,
            true,
            wgpu::TextureFormat::Rgba8Unorm,
            "fs_normal",
            false,
            "pite sprite normal map",
        ),
    };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("pite sampler"),
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    (tex_layout, pipelines, sampler)
}

pub(crate) fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("pite tex bind"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

pub(crate) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: &[u8],
    w: u32,
    h: u32,
) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pite tex"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * w),
            rows_per_image: Some(h),
        },
        size,
    );
    tex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct SpriteVertex {
        pos: [f32; 2],
        uv: [f32; 2],
    }

    fn quad_for(
        center_ndc: (f32, f32),
        w_px: f32,
        h_px: f32,
        size: (u32, u32),
        uv: [f32; 4],
        rotation: f32,
    ) -> [SpriteVertex; 6] {
        // Rotation must be uniform in pixel space — rotating in NDC would
        // shear for non-square viewports. Compute corners in pixels, rotate,
        // then convert to NDC.
        let cx_px = (center_ndc.0 + 1.0) * size.0 as f32 * 0.5;
        let cy_px = (1.0 - center_ndc.1) * size.1 as f32 * 0.5;
        let hw = w_px * 0.5;
        let hh = h_px * 0.5;
        let (sin_r, cos_r) = rotation.sin_cos();

        let to_ndc = |px: f32, py: f32| -> [f32; 2] {
            [
                px / size.0 as f32 * 2.0 - 1.0,
                1.0 - py / size.1 as f32 * 2.0,
            ]
        };
        let corner = |dx: f32, dy: f32| -> [f32; 2] {
            let rx = cx_px + dx * cos_r - dy * sin_r;
            let ry = cy_px + dx * sin_r + dy * cos_r;
            to_ndc(rx, ry)
        };

        let tl = SpriteVertex {
            pos: corner(-hw, -hh),
            uv: [uv[0], uv[1]],
        };
        let tr = SpriteVertex {
            pos: corner(hw, -hh),
            uv: [uv[2], uv[1]],
        };
        let br = SpriteVertex {
            pos: corner(hw, hh),
            uv: [uv[2], uv[3]],
        };
        let bl = SpriteVertex {
            pos: corner(-hw, hh),
            uv: [uv[0], uv[3]],
        };
        [tl, tr, br, tl, br, bl]
    }

    #[test]
    fn quad_is_centered_and_textured() {
        let quad = quad_for((0.0, 0.0), 32.0, 32.0, (800, 600), FULL_UV, 0.0);
        assert_eq!(quad.len(), 6);
        let to_px = |ndc: f32, size: u32| (ndc + 1.0) / 2.0 * size as f32;
        assert!((to_px(quad[0].pos[0], 800) - 384.0).abs() < 0.01);
        assert!((to_px(quad[1].pos[0], 800) - 416.0).abs() < 0.01);
        assert!((to_px(quad[0].pos[1], 600) - 316.0).abs() < 0.01);
        assert!((to_px(quad[2].pos[1], 600) - 284.0).abs() < 0.01);
        assert_eq!(quad[0].uv, [0.0, 0.0]);
        assert_eq!(quad[2].uv, [1.0, 1.0]);
    }

    #[test]
    fn rotated_quad_has_rotated_corners() {
        // 100x50 sprite centered on a 200x200 canvas. 90° moves the
        // top-left corner from pixel (-50, -25) to (25, -50), i.e. NDC
        // (-0.5, 0.25) → (0.25, 0.5).
        let quad = quad_for(
            (0.0, 0.0),
            100.0,
            50.0,
            (200, 200),
            FULL_UV,
            std::f32::consts::FRAC_PI_2,
        );
        assert!((quad[0].pos[0] - 0.25).abs() < 0.01, "{}", quad[0].pos[0]);
        assert!((quad[0].pos[1] - 0.5).abs() < 0.01, "{}", quad[0].pos[1]);
    }

    #[test]
    fn required_device_limits_allow_no_compute_and_preserve_resolution() {
        let mut adapter_limits = wgpu::Limits::downlevel_webgl2_defaults();
        adapter_limits.max_compute_workgroups_per_dimension = 0;
        adapter_limits.max_texture_dimension_2d = 8192;

        let limits = required_device_limits(adapter_limits);
        assert_eq!(limits.max_compute_workgroups_per_dimension, 0);
        assert_eq!(limits.max_texture_dimension_2d, 8192);
    }
}
