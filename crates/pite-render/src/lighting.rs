// SPDX-License-Identifier: MIT OR Apache-2.0
//! 2D dynamic lighting pass: normal-map sampling, point & directional lights, and 2D ray-segment shadow occlusion.

use wgpu::util::DeviceExt;

use crate::{
    DirectionalLightCmd, LightOccluderCmd, OccluderShape, PointLightCmd, RenderEnvironment,
};

pub(crate) const MAX_POINT_LIGHTS: usize = 16;
pub(crate) const MAX_DIR_LIGHTS: usize = 4;
pub(crate) const MAX_OCCLUDER_SEGS: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuPointLight {
    pub(crate) pos: [f32; 2],
    pub(crate) radius: f32,
    pub(crate) energy: f32,
    pub(crate) color: [f32; 4],
    pub(crate) shadow_enabled: u32,
    pub(crate) shadow_softness: f32,
    pub(crate) light_mask: u32,
    pub(crate) _pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuDirLight {
    pub(crate) dir: [f32; 2],
    pub(crate) energy: f32,
    pub(crate) light_mask: u32,
    pub(crate) color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuSegment {
    pub(crate) a: [f32; 2],
    pub(crate) b: [f32; 2],
    pub(crate) mask: u32,
    pub(crate) self_lit: u32,
    pub(crate) _pad: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LightUniforms {
    pub(crate) cam: [f32; 2],
    pub(crate) zoom: f32,
    pub(crate) _pad0: f32,
    pub(crate) scene_size: [f32; 2],
    pub(crate) point_count: u32,
    pub(crate) dir_count: u32,
    pub(crate) ambient_linear: [f32; 4],
    pub(crate) seg_count: u32,
    pub(crate) _pad1: [u32; 3],
    pub(crate) point_lights: [GpuPointLight; MAX_POINT_LIGHTS],
    pub(crate) dir_lights: [GpuDirLight; MAX_DIR_LIGHTS],
    pub(crate) segments: [GpuSegment; MAX_OCCLUDER_SEGS],
}

impl Default for LightUniforms {
    fn default() -> Self {
        Self {
            cam: [0.0, 0.0],
            zoom: 1.0,
            _pad0: 0.0,
            scene_size: [1280.0, 720.0],
            point_count: 0,
            dir_count: 0,
            ambient_linear: [1.0, 1.0, 1.0, 1.0],
            seg_count: 0,
            _pad1: [0; 3],
            point_lights: [GpuPointLight::default(); MAX_POINT_LIGHTS],
            dir_lights: [GpuDirLight::default(); MAX_DIR_LIGHTS],
            segments: [GpuSegment::default(); MAX_OCCLUDER_SEGS],
        }
    }
}

const LIGHT_SHADER: &str = r#"
struct PointLight {
    pos: vec2<f32>,
    radius: f32,
    energy: f32,
    color: vec4<f32>,
    shadow_enabled: u32,
    shadow_softness: f32,
    light_mask: u32,
    _pad: u32,
};

struct DirLight {
    dir: vec2<f32>,
    energy: f32,
    light_mask: u32,
    color: vec4<f32>,
};

struct Segment {
    a: vec2<f32>,
    b: vec2<f32>,
    mask: u32,
    self_lit: u32,
    _pad0: u32,
    _pad1: u32,
};

struct LightUniforms {
    cam: vec2<f32>,
    zoom: f32,
    _pad0: f32,
    scene_size: vec2<f32>,
    point_count: u32,
    dir_count: u32,
    ambient_linear: vec4<f32>,
    seg_count: u32,
    _pad1: u32,
    _pad2: u32,
    _pad3: u32,
    point_lights: array<PointLight, 16>,
    dir_lights: array<DirLight, 4>,
    segments: array<Segment, 128>,
};

@group(0) @binding(0) var normal_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_smp: sampler;
@group(0) @binding(2) var<uniform> u: LightUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    var out: VsOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn cross2(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

fn ray_segment_hit(p: vec2<f32>, r: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> bool {
    let s = b - a;
    let denom = cross2(r, s);
    if abs(denom) < 1e-6 {
        return false;
    }
    let qp = a - p;
    let t = cross2(qp, s) / denom;
    let u_param = cross2(qp, r) / denom;
    return t > 0.001 && t < 0.999 && u_param >= 0.0 && u_param <= 1.0;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let screen_px = in.uv * u.scene_size;
    let world_pos = u.cam + (screen_px - u.scene_size * 0.5) / max(u.zoom, 1e-4);

    let raw_n = textureSample(normal_tex, normal_smp, in.uv).xyz;
    let normal = normalize(raw_n * 2.0 - 1.0);

    var total = u.ambient_linear.rgb;

    for (var i = 0u; i < u.dir_count; i = i + 1u) {
        let dl = u.dir_lights[i];
        let ldir = normalize(vec3<f32>(-dl.dir.x, -dl.dir.y, 0.55));
        let ndotl = max(dot(normal, ldir), 0.0);
        total += dl.color.rgb * dl.energy * ndotl;
    }

    for (var i = 0u; i < u.point_count; i = i + 1u) {
        let pl = u.point_lights[i];
        let to_light = pl.pos - world_pos;
        let dist = length(to_light);
        if dist >= pl.radius {
            continue;
        }
        let t_dist = clamp(1.0 - dist / max(pl.radius, 1.0), 0.0, 1.0);
        let att = t_dist * t_dist;
        let ldir = normalize(vec3<f32>(to_light.x, to_light.y, 32.0));
        let ndotl = max(dot(normal, ldir), 0.0);

        var vis = 1.0;
        if pl.shadow_enabled != 0u && u.seg_count > 0u {
            let ray = world_pos - pl.pos;
            var hits = 0u;
            var hit_self_lit = false;
            for (var s = 0u; s < u.seg_count; s = s + 1u) {
                let seg = u.segments[s];
                if (seg.mask & pl.light_mask) == 0u {
                    continue;
                }
                if ray_segment_hit(pl.pos, ray, seg.a, seg.b) {
                    hits = hits + 1u;
                    if seg.self_lit != 0u {
                        hit_self_lit = true;
                    }
                }
            }
            if hits > 0u {
                if !(hits == 1u && hit_self_lit) {
                    vis = 0.0;
                }
            }
        }
        total += pl.color.rgb * pl.energy * att * ndotl * vis;
    }

    // Half-encode lightmap so [0..2.0] HDR range fits in Rgba8Unorm without float-filterable flags.
    return vec4<f32>(clamp(total * 0.5, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

pub(crate) struct LightingPass {
    normal_tex: wgpu::Texture,
    normal_view: wgpu::TextureView,
    light_tex: wgpu::Texture,
    light_view: wgpu::TextureView,
    size: (u32, u32),
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
}

pub(crate) struct LightFrame<'a> {
    pub(crate) cam: (f64, f64),
    pub(crate) zoom: f64,
    pub(crate) scene_size: (u32, u32),
    pub(crate) env: &'a RenderEnvironment,
    pub(crate) points: &'a [PointLightCmd],
    pub(crate) dirs: &'a [DirectionalLightCmd],
    pub(crate) occluders: &'a [LightOccluderCmd],
}

impl LightingPass {
    pub(crate) fn new(device: &wgpu::Device, initial_size: (u32, u32)) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pite lighting"),
            source: wgpu::ShaderSource::Wgsl(LIGHT_SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pite lighting layout"),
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
            ],
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pite lighting pipe layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pite lighting pipeline"),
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
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pite lighting sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let size = (initial_size.0.max(1), initial_size.1.max(1));
        let (normal_tex, normal_view) = create_rgba8_tex(device, "pite normal target", size);
        let (light_tex, light_view) = create_rgba8_tex(device, "pite lightmap target", size);
        let init_u = LightUniforms::default();
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite lighting uniforms"),
            contents: bytemuck::bytes_of(&init_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group =
            create_light_bind_group(device, &bind_layout, &normal_view, &sampler, &uniform_buf);
        Self {
            normal_tex,
            normal_view,
            light_tex,
            light_view,
            size,
            uniform_buf,
            bind_group,
            bind_layout,
            sampler,
            pipeline,
        }
    }

    /// Resize normal and lightmap targets to match `scene_size`. Returns `true` if `light_view` was recreated.
    pub(crate) fn ensure_size(&mut self, device: &wgpu::Device, scene_size: (u32, u32)) -> bool {
        let clamped = (scene_size.0.max(1), scene_size.1.max(1));
        if self.size == clamped {
            return false;
        }
        self.size = clamped;
        let (nt, nv) = create_rgba8_tex(device, "pite normal target", clamped);
        let (lt, lv) = create_rgba8_tex(device, "pite lightmap target", clamped);
        self.normal_tex = nt;
        self.normal_view = nv;
        self.light_tex = lt;
        self.light_view = lv;
        self.bind_group = create_light_bind_group(
            device,
            &self.bind_layout,
            &self.normal_view,
            &self.sampler,
            &self.uniform_buf,
        );
        true
    }

    pub(crate) fn normal_view(&self) -> &wgpu::TextureView {
        &self.normal_view
    }

    pub(crate) fn light_view(&self) -> &wgpu::TextureView {
        &self.light_view
    }

    pub(crate) fn write_uniforms(&self, queue: &wgpu::Queue, frame: &LightFrame<'_>) {
        let LightFrame {
            cam,
            zoom,
            scene_size,
            env,
            points,
            dirs,
            occluders,
        } = *frame;
        let mut u = LightUniforms {
            cam: [cam.0 as f32, cam.1 as f32],
            zoom: zoom as f32,
            _pad0: 0.0,
            scene_size: [scene_size.0.max(1) as f32, scene_size.1.max(1) as f32],
            point_count: points.len().min(MAX_POINT_LIGHTS) as u32,
            dir_count: dirs.len().min(MAX_DIR_LIGHTS) as u32,
            ambient_linear: [
                srgb_to_linear(env.ambient_color[0] as f32 / 255.0),
                srgb_to_linear(env.ambient_color[1] as f32 / 255.0),
                srgb_to_linear(env.ambient_color[2] as f32 / 255.0),
                env.ambient_color[3] as f32 / 255.0,
            ],
            ..Default::default()
        };
        for (i, p) in points.iter().take(MAX_POINT_LIGHTS).enumerate() {
            u.point_lights[i] = GpuPointLight {
                pos: [p.pos.0 as f32, p.pos.1 as f32],
                radius: p.radius.max(1.0),
                energy: p.energy.max(0.0),
                color: [
                    srgb_to_linear(p.color[0] as f32 / 255.0),
                    srgb_to_linear(p.color[1] as f32 / 255.0),
                    srgb_to_linear(p.color[2] as f32 / 255.0),
                    p.color[3] as f32 / 255.0,
                ],
                shadow_enabled: u32::from(p.shadow_enabled),
                shadow_softness: p.shadow_softness.max(0.0),
                light_mask: p.light_mask,
                _pad: 0,
            };
        }
        for (i, d) in dirs.iter().take(MAX_DIR_LIGHTS).enumerate() {
            u.dir_lights[i] = GpuDirLight {
                dir: [d.direction.0, d.direction.1],
                energy: d.energy.max(0.0),
                light_mask: d.light_mask,
                color: [
                    srgb_to_linear(d.color[0] as f32 / 255.0),
                    srgb_to_linear(d.color[1] as f32 / 255.0),
                    srgb_to_linear(d.color[2] as f32 / 255.0),
                    d.color[3] as f32 / 255.0,
                ],
            };
        }
        let mut seg_idx = 0usize;
        for occ in occluders {
            if seg_idx >= MAX_OCCLUDER_SEGS {
                break;
            }
            let pts = occluder_world_points(occ);
            if pts.len() < 2 {
                continue;
            }
            for w in 0..pts.len() {
                if seg_idx >= MAX_OCCLUDER_SEGS {
                    break;
                }
                let a = pts[w];
                let b = pts[(w + 1) % pts.len()];
                u.segments[seg_idx] = GpuSegment {
                    a: [a.0, a.1],
                    b: [b.0, b.1],
                    mask: occ.light_mask,
                    self_lit: u32::from(occ.self_lit),
                    _pad: [0; 2],
                };
                seg_idx += 1;
            }
        }
        u.seg_count = seg_idx as u32;
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));
    }

    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pite lighting pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.light_view,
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

fn occluder_world_points(occ: &LightOccluderCmd) -> Vec<(f32, f32)> {
    let local: Vec<(f32, f32)> = match &occ.shape {
        OccluderShape::Box(w, h) => {
            let hw = w * 0.5;
            let hh = h * 0.5;
            vec![(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
        }
        OccluderShape::Circle(r) => (0..12)
            .map(|i| {
                let a = (i as f32 / 12.0) * std::f32::consts::TAU;
                (r * a.cos(), r * a.sin())
            })
            .collect(),
        OccluderShape::Capsule { radius, height } => {
            let hh = height * 0.5;
            let mut pts = Vec::with_capacity(12);
            for i in 0..6 {
                let a = -std::f32::consts::PI + (i as f32 / 5.0) * std::f32::consts::PI;
                pts.push((radius * a.cos(), -hh + radius * a.sin()));
            }
            for i in 0..6 {
                let a = (i as f32 / 5.0) * std::f32::consts::PI;
                pts.push((radius * a.cos(), hh + radius * a.sin()));
            }
            pts
        }
        OccluderShape::Polygon(pts) => pts.clone(),
    };
    let (sin_r, cos_r) = occ.rotation.sin_cos();
    let cx = occ.pos.0 as f32;
    let cy = occ.pos.1 as f32;
    local
        .into_iter()
        .map(|(lx, ly)| (cx + lx * cos_r - ly * sin_r, cy + lx * sin_r + ly * cos_r))
        .collect()
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn create_rgba8_tex(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn create_light_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    normal_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniform_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("pite lighting bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(normal_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform_buf.as_entire_binding(),
            },
        ],
    })
}
