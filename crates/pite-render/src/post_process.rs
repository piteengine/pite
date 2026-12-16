// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fullscreen post-processing pass: ambient tint, ordered Bayer dithering, bloom, vignette, CRT, and viewport stretch.

use wgpu::util::DeviceExt;

use crate::{DitherMode, RenderEnvironment, StretchMode};

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PostUniforms {
    pub(crate) scene_size: [f32; 2],
    pub(crate) target_size: [f32; 2],
    pub(crate) ambient_linear: [f32; 4],
    pub(crate) dither_mode: u32,
    pub(crate) dither_levels: f32,
    pub(crate) dither_strength: f32,
    pub(crate) bloom_intensity: f32,
    pub(crate) vignette: f32,
    pub(crate) crt: f32,
    pub(crate) stretch_mode: u32,
    pub(crate) pixel_snap: u32,
    pub(crate) has_lightmap: u32,
    pub(crate) _pad: [u32; 3],
}

const POST_SHADER: &str = r#"
struct PostUniforms {
    scene_size: vec2<f32>,
    target_size: vec2<f32>,
    ambient_linear: vec4<f32>,
    dither_mode: u32,
    dither_levels: f32,
    dither_strength: f32,
    bloom_intensity: f32,
    vignette: f32,
    crt: f32,
    stretch_mode: u32,
    pixel_snap: u32,
    has_lightmap: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var scene_smp: sampler;
@group(0) @binding(2) var<uniform> u: PostUniforms;
@group(0) @binding(3) var light_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    var out: VsOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn bayer4(p: vec2<u32>) -> f32 {
    let idx = (p.y & 3u) * 4u + (p.x & 3u);
    let m = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0
    );
    return (m[idx] + 0.5) / 16.0 - 0.5;
}

fn bayer8(p: vec2<u32>) -> f32 {
    let q = vec2<u32>((p.x >> 1u) & 3u, (p.y >> 1u) & 3u);
    let r = vec2<u32>(p.x & 1u, p.y & 1u);
    let fine = bayer4(r) + 0.5;
    let coarse = bayer4(q) + 0.5;
    return (coarse * 4.0 + fine) / 16.0 - 0.5;
}

fn srgb_to_linear_ch(c: f32) -> f32 {
    if c <= 0.04045 { return c / 12.92; }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb_vec(v: vec3<f32>) -> vec3<f32> {
    let lo = v * 12.92;
    let hi = 1.055 * pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(hi, lo, v <= vec3<f32>(0.0031308));
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    var uv = in.uv;

    // Aspect-preserving letterbox/pillarbox when StretchMode::Viewport (2) is active.
    if u.stretch_mode == 2u {
        let sx = u.target_size.x / max(u.scene_size.x, 1.0);
        let sy = u.target_size.y / max(u.scene_size.y, 1.0);
        var scale = min(sx, sy);
        if u.pixel_snap != 0u && scale >= 1.0 {
            scale = floor(scale);
        }
        let drawn = u.scene_size * scale;
        let offset = (u.target_size - drawn) * 0.5;
        let px = uv * u.target_size - offset;
        if px.x < 0.0 || px.y < 0.0 || px.x >= drawn.x || px.y >= drawn.y {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
        uv = px / drawn;
    }

    if u.crt > 0.0 {
        let c = uv * 2.0 - 1.0;
        let bend = c * (1.0 + u.crt * 0.08 * dot(c, c));
        uv = bend * 0.5 + 0.5;
        if uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0 {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
    }

    var color = textureSample(scene_tex, scene_smp, uv);

    if u.bloom_intensity > 0.0 {
        let texel = 2.0 / max(u.scene_size, vec2<f32>(1.0));
        var glow = vec3<f32>(0.0);
        glow += max(textureSample(scene_tex, scene_smp, uv + vec2<f32>(texel.x, 0.0)).rgb - 0.65, vec3<f32>(0.0));
        glow += max(textureSample(scene_tex, scene_smp, uv - vec2<f32>(texel.x, 0.0)).rgb - 0.65, vec3<f32>(0.0));
        glow += max(textureSample(scene_tex, scene_smp, uv + vec2<f32>(0.0, texel.y)).rgb - 0.65, vec3<f32>(0.0));
        glow += max(textureSample(scene_tex, scene_smp, uv - vec2<f32>(0.0, texel.y)).rgb - 0.65, vec3<f32>(0.0));
        color = vec4<f32>(color.rgb + glow * 0.25 * u.bloom_intensity, color.a);
    }

    if u.has_lightmap != 0u {
        let light = textureSample(light_tex, scene_smp, uv).rgb * 2.0;
        color = vec4<f32>(color.rgb * light, color.a);
    } else {
        color = vec4<f32>(color.rgb * u.ambient_linear.rgb, color.a);
    }

    if u.crt > 0.0 {
        let scan = 0.5 + 0.5 * sin(uv.y * u.scene_size.y * 3.14159265 * 2.0);
        color = vec4<f32>(color.rgb * mix(1.0, 0.78 + 0.22 * scan, u.crt), color.a);
    }

    if u.vignette > 0.0 {
        let d = distance(uv, vec2<f32>(0.5, 0.5)) * 1.4142135;
        let vig = clamp(1.0 - smoothstep(0.45, 1.15, d) * u.vignette, 0.0, 1.0);
        color = vec4<f32>(color.rgb * vig, color.a);
    }

    if u.dither_mode != 0u && u.dither_strength > 0.0 {
        let px = vec2<u32>(floor(uv * u.scene_size));
        var threshold = 0.0;
        if u.dither_mode == 1u {
            threshold = bayer4(px);
        } else {
            threshold = bayer8(px);
        }
        let srgb = linear_to_srgb_vec(color.rgb);
        let levels = max(u.dither_levels, 2.0) - 1.0;
        let quant = clamp(floor((srgb + threshold * (u.dither_strength / levels)) * levels + 0.5) / levels, vec3<f32>(0.0), vec3<f32>(1.0));
        color = vec4<f32>(
            vec3<f32>(srgb_to_linear_ch(quant.r), srgb_to_linear_ch(quant.g), srgb_to_linear_ch(quant.b)),
            color.a
        );
    }

    return color;
}
"#;

pub(crate) struct PostProcessPass {
    format: wgpu::TextureFormat,
    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    scene_size: (u32, u32),
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    _fallback_light_tex: wgpu::Texture,
    has_bound_light: bool,
}

impl PostProcessPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        initial_size: (u32, u32),
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pite post process"),
            source: wgpu::ShaderSource::Wgsl(POST_SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pite post layout"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pite post pipe layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pite post pipeline"),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pite post sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let scene_size = (initial_size.0.max(1), initial_size.1.max(1));
        let (scene_tex, scene_view) = create_scene_tex(device, format, scene_size);
        let (depth_tex, depth_view) = create_depth_tex(device, scene_size);
        let init_u = PostUniforms {
            scene_size: [scene_size.0 as f32, scene_size.1 as f32],
            target_size: [scene_size.0 as f32, scene_size.1 as f32],
            ambient_linear: [1.0, 1.0, 1.0, 1.0],
            dither_mode: 0,
            dither_levels: 16.0,
            dither_strength: 0.0,
            bloom_intensity: 0.0,
            vignette: 0.0,
            crt: 0.0,
            stretch_mode: 1,
            pixel_snap: 0,
            has_lightmap: 0,
            _pad: [0; 3],
        };
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite post uniforms"),
            contents: bytemuck::bytes_of(&init_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (fallback_light_tex, fallback_light_view) =
            create_scene_tex(device, wgpu::TextureFormat::Rgba8Unorm, (1, 1));
        let bind_group = create_post_bind_group(
            device,
            &bind_layout,
            &scene_view,
            &sampler,
            &uniform_buf,
            &fallback_light_view,
        );
        Self {
            format,
            scene_tex,
            scene_view,
            depth_tex,
            depth_view,
            scene_size,
            uniform_buf,
            bind_group,
            bind_layout,
            sampler,
            pipeline,
            _fallback_light_tex: fallback_light_tex,
            has_bound_light: false,
        }
    }

    pub(crate) fn desired_scene_size(
        target_size: (u32, u32),
        env: &RenderEnvironment,
    ) -> (u32, u32) {
        match env.stretch_mode {
            StretchMode::Viewport => (env.virtual_size.0.max(1), env.virtual_size.1.max(1)),
            _ => (target_size.0.max(1), target_size.1.max(1)),
        }
    }

    pub(crate) fn ensure_scene_target(
        &mut self,
        device: &wgpu::Device,
        target_size: (u32, u32),
        env: &RenderEnvironment,
        light_view: &wgpu::TextureView,
        light_resized: bool,
    ) -> (u32, u32) {
        let desired = Self::desired_scene_size(target_size, env);
        let scene_changed = self.scene_size != desired;
        if scene_changed {
            self.scene_size = desired;
            let (tex, view) = create_scene_tex(device, self.format, desired);
            let (dtex, dview) = create_depth_tex(device, desired);
            self.scene_tex = tex;
            self.scene_view = view;
            self.depth_tex = dtex;
            self.depth_view = dview;
        }
        if scene_changed || light_resized || !self.has_bound_light {
            self.bind_group = create_post_bind_group(
                device,
                &self.bind_layout,
                &self.scene_view,
                &self.sampler,
                &self.uniform_buf,
                light_view,
            );
            self.has_bound_light = true;
        }
        desired
    }

    pub(crate) fn scene_view(&self) -> &wgpu::TextureView {
        &self.scene_view
    }

    pub(crate) fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }

    pub(crate) fn write_uniforms(
        &self,
        queue: &wgpu::Queue,
        target_size: (u32, u32),
        env: &RenderEnvironment,
        has_lightmap: bool,
    ) {
        let uniforms = PostUniforms {
            scene_size: [self.scene_size.0 as f32, self.scene_size.1 as f32],
            target_size: [target_size.0.max(1) as f32, target_size.1.max(1) as f32],
            ambient_linear: [
                srgb_to_linear(env.ambient_color[0] as f32 / 255.0),
                srgb_to_linear(env.ambient_color[1] as f32 / 255.0),
                srgb_to_linear(env.ambient_color[2] as f32 / 255.0),
                env.ambient_color[3] as f32 / 255.0,
            ],
            dither_mode: match env.dither_mode {
                DitherMode::None => 0,
                DitherMode::Bayer4 => 1,
                DitherMode::Bayer8 => 2,
            },
            dither_levels: env.dither_levels.max(2) as f32,
            dither_strength: env.dither_strength.max(0.0),
            bloom_intensity: env.bloom_intensity.max(0.0),
            vignette: env.vignette.clamp(0.0, 1.0),
            crt: env.crt.clamp(0.0, 1.0),
            stretch_mode: match env.stretch_mode {
                StretchMode::Disabled => 0,
                StretchMode::CanvasItems => 1,
                StretchMode::Viewport => 2,
            },
            pixel_snap: u32::from(env.pixel_snap),
            has_lightmap: u32::from(has_lightmap),
            _pad: [0; 3],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
    }

    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pite post pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn create_scene_tex(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    size: (u32, u32),
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pite scene color target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn create_depth_tex(device: &wgpu::Device, size: (u32, u32)) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pite scene depth target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn create_post_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniform_buf: &wgpu::Buffer,
    light_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("pite post bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(light_view),
            },
        ],
    })
}
