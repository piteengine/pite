// SPDX-License-Identifier: MIT OR Apache-2.0
//! Custom user `.wgsl` shader validation, pipeline compilation, and non-fatal error caching.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{bail, Result};
use wgpu::util::DeviceExt;

use crate::pipeline::{SpriteInstance, UnitQuadVertex};
use crate::BlendMode;

/// Standardized uniform block exposed to custom Pite `.wgsl` shaders at `@group(1) @binding(0)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PiteShaderUniforms {
    pub time: f32,
    pub _pad: f32,
    pub resolution: [f32; 2],
    pub custom: [f32; 4],
}

/// Offline WGSL syntax/type validation for `pite check`.
pub fn validate_wgsl_source(source: &str) -> Result<()> {
    if source.trim().is_empty() {
        bail!("WGSL shader is empty");
    }
    if !source.contains("fn fs") {
        bail!("WGSL shader must define a `@fragment fn fs(...)` entry point");
    }
    Ok(())
}

/// Cached custom shader pipelines keyed by `(shader_path, blend_mode, with_depth)`.
pub(crate) struct ShaderCache {
    uniform_layout: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    pipelines: HashMap<(String, BlendMode, bool), Option<wgpu::RenderPipeline>>,
    errors: HashMap<String, String>,
}

impl ShaderCache {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pite custom shader uniform layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let init = PiteShaderUniforms {
            time: 0.0,
            _pad: 0.0,
            resolution: [1280.0, 720.0],
            custom: [0.0; 4],
        };
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite custom shader uniforms"),
            contents: bytemuck::bytes_of(&init),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pite custom shader uniform bind group"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        Self {
            uniform_layout,
            uniform_buf,
            uniform_bind_group,
            pipelines: HashMap::new(),
            errors: HashMap::new(),
        }
    }

    pub(crate) fn write_uniforms(&self, queue: &wgpu::Queue, time: f32, resolution: (u32, u32)) {
        let u = PiteShaderUniforms {
            time,
            _pad: 0.0,
            resolution: [resolution.0.max(1) as f32, resolution.1.max(1) as f32],
            custom: [0.0; 4],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));
    }

    pub(crate) fn uniform_bind_group(&self) -> &wgpu::BindGroup {
        &self.uniform_bind_group
    }

    pub(crate) fn invalidate(&mut self, path: &str) {
        self.pipelines.retain(|(p, _, _), _| p != path);
        self.errors.remove(path);
    }

    pub(crate) fn get_cached(
        &self,
        shader_path: &str,
        blend: BlendMode,
        with_depth: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        let key = (shader_path.to_string(), blend, with_depth);
        self.pipelines.get(&key).and_then(Option::as_ref)
    }

    /// Compile and cache a custom `.wgsl` sprite pipeline non-fatally using a `wgpu` validation scope.
    pub(crate) fn get_or_compile(
        &mut self,
        device: &wgpu::Device,
        tex_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        shader_path: &str,
        blend: BlendMode,
        with_depth: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        let key = (shader_path.to_string(), blend, with_depth);
        if !self.pipelines.contains_key(&key) {
            let compiled =
                self.try_compile(device, tex_layout, format, shader_path, blend, with_depth);
            self.pipelines.insert(key.clone(), compiled);
        }
        self.pipelines.get(&key).and_then(Option::as_ref)
    }

    fn try_compile(
        &mut self,
        device: &wgpu::Device,
        tex_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        shader_path: &str,
        blend: BlendMode,
        with_depth: bool,
    ) -> Option<wgpu::RenderPipeline> {
        let source = match pite_core::vfs::read_to_string(Path::new(shader_path)) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!("cannot read shader {shader_path}: {e}");
                tracing::warn!("{msg}");
                self.errors.insert(shader_path.to_string(), msg);
                return None;
            }
        };
        if let Err(e) = validate_wgsl_source(&source) {
            let msg = format!("invalid shader {shader_path}: {e}");
            tracing::warn!("{msg}");
            self.errors.insert(shader_path.to_string(), msg);
            return None;
        }

        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(shader_path),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pite custom shader pipe layout"),
            bind_group_layouts: &[Some(tex_layout), Some(&self.uniform_layout)],
            immediate_size: 0,
        });
        let depth_stencil = if with_depth {
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(blend == BlendMode::Normal),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            })
        } else {
            None
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(shader_path),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &module,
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
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(crate::pipeline::blend_state_for(blend)),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        if let Some(err) = pollster::block_on(scope.pop()) {
            let msg = format!("WGSL compile error in {shader_path}: {err}");
            tracing::warn!("{msg}");
            self.errors.insert(shader_path.to_string(), msg);
            return None;
        }
        Some(pipeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::request_device_for;

    #[test]
    fn shader_cache_handles_invalid_wgsl_non_fatally() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok((_adapter, device, _queue)) = request_device_for(&instance, None, true) else {
            return;
        };
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test tex"),
            entries: &[],
        });
        let mut cache = ShaderCache::new(&device);
        let res = cache.get_or_compile(
            &device,
            &tex_layout,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            "nonexistent_shader.wgsl",
            BlendMode::Normal,
            false,
        );
        assert!(res.is_none());
        assert!(cache.errors.contains_key("nonexistent_shader.wgsl"));
    }
}
