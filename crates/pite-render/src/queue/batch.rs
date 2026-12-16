// SPDX-License-Identifier: MIT OR Apache-2.0
//! Builds z-sorted sprite batches and encodes GPU render passes.

use anyhow::Result;

use crate::atlas::{self, Atlas};
use crate::coords::{screen_to_ndc, world_to_screen};
use crate::pipeline::{SpriteInstance, FULL_UV};
use crate::{BlendMode, RenderLayer};

use super::SharedQueue;
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpriteBatch {
    pub(crate) texture_id: u32,
    pub(crate) clip_rect: [u32; 4],
    pub(crate) blend_mode: BlendMode,
    pub(crate) layer: RenderLayer,
    pub(crate) shader: Option<String>,
    pub(crate) normal_texture_id: Option<u32>,
    pub(crate) instance_range: std::ops::Range<u32>,
}

pub(crate) struct QueuedSprite {
    pub(crate) texture_id: u32,
    pub(crate) world: (f64, f64),
    pub(crate) size_world: Option<(f64, f64)>,
    /// Frame size in pixels; `None` means "the whole texture".
    pub(crate) size_px: Option<(u32, u32)>,
    pub(crate) uv: [f32; 4],
    /// Radians, positive = clockwise on screen (y-down NDC).
    pub(crate) rotation: f32,
    pub(crate) color: [u8; 4],
    pub(crate) z_index: i32,
    pub(crate) order: usize,
    pub(crate) clip_rect: Option<[f64; 4]>,
    pub(crate) blend_mode: BlendMode,
    pub(crate) layer: RenderLayer,
    pub(crate) depth_offset: f32,
    pub(crate) y_sort: bool,
    pub(crate) alpha_cutoff: f32,
    pub(crate) shader: Option<String>,
    pub(crate) normal_texture_id: Option<u32>,
}

impl QueuedSprite {
    pub(super) fn plain(texture_id: u32, world: (f64, f64), z_index: i32, order: usize) -> Self {
        Self {
            texture_id,
            world,
            size_world: None,
            size_px: None,
            uv: FULL_UV,
            rotation: 0.0,
            color: [255, 255, 255, 255],
            z_index,
            order,
            clip_rect: None,
            blend_mode: BlendMode::Normal,
            layer: RenderLayer::World,
            depth_offset: 0.0,
            y_sort: false,
            alpha_cutoff: 0.01,
            shader: None,
            normal_texture_id: None,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct SpriteSortKey {
    layer: u8,
    z_index: i32,
    blend: u8,
    texture_id: u32,
    order: u32,
}

/// Shared vertex-build half of `end_frame`: sorts sprites by z-index and submission order,
/// batching consecutive sprites that share a texture. Sizes are resolved by the caller (which
/// owns the texture cache) so both the surface and offscreen paths share it.
pub(crate) fn build_groups(
    sprites: Vec<QueuedSprite>,
    sizes: &[(u32, u32)],
    cam: (f64, f64),
    zoom: f64,
    size: (u32, u32),
) -> (Vec<SpriteBatch>, Vec<SpriteInstance>) {
    let mut sort_keys: Vec<(SpriteSortKey, u32)> = sprites
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            (
                SpriteSortKey {
                    layer: match s.layer {
                        RenderLayer::World => 0,
                        RenderLayer::UiOverlay => 1,
                    },
                    z_index: s.z_index,
                    blend: match s.blend_mode {
                        BlendMode::Normal => 0,
                        BlendMode::Additive => 1,
                        BlendMode::Multiply => 2,
                        BlendMode::Screen => 3,
                    },
                    texture_id: s.texture_id,
                    order: (s.order & 0xffff_ffff) as u32,
                },
                idx as u32,
            )
        })
        .collect();
    sort_keys.sort_unstable_by_key(|&(key, _)| key);

    let inv_viewport = [2.0 / size.0 as f32, 2.0 / size.1 as f32];
    let mut batches: Vec<SpriteBatch> = Vec::new();
    let mut instances: Vec<SpriteInstance> = Vec::with_capacity(sprites.len());

    for &(_, idx) in &sort_keys {
        let sprite = &sprites[idx as usize];
        let (tw, th) = sizes
            .get(sprite.texture_id as usize)
            .copied()
            .unwrap_or((8, 8));
        // Every size scales with zoom: positions already do, so a sprite
        // that stayed pixel-fixed while its center moved would shear apart
        // from the scene on resize (and under Camera2D zoom).
        let (w, h) = match (sprite.size_world, sprite.size_px) {
            (Some((w, h)), _) => ((w * zoom) as f32, (h * zoom) as f32),
            (None, Some((w, h))) => ((w as f64 * zoom) as f32, (h as f64 * zoom) as f32),
            (None, None) => ((tw as f64 * zoom) as f32, (th as f64 * zoom) as f32),
        };
        let screen = world_to_screen(sprite.world, cam, zoom, size);
        let ndc = screen_to_ndc(screen, size);

        let base_depth = 0.5 - (sprite.z_index.clamp(-100, 100) as f32) * 0.004;
        let y_term = if sprite.y_sort {
            -(sprite.world.1 as f32).clamp(-10_000.0, 10_000.0) * 1e-7
        } else {
            0.0
        };
        let depth = (base_depth + y_term + sprite.depth_offset).clamp(0.0001, 0.9999);
        let instance = SpriteInstance {
            center_ndc: [ndc.0, ndc.1],
            size_px: [w, h],
            inv_viewport,
            uv_rect: sprite.uv,
            rotation: sprite.rotation,
            color: sprite.color,
            depth,
            alpha_cutoff: sprite.alpha_cutoff,
        };
        let pixel_clip = match sprite.clip_rect {
            Some([rx, ry, rw, rh]) => {
                let (x0, y0) = world_to_screen((rx, ry), cam, zoom, size);
                let (x1, y1) = world_to_screen((rx + rw, ry + rh), cam, zoom, size);
                let min_x = (x0.min(x1).floor().max(0.0) as u32).min(size.0);
                let min_y = (y0.min(y1).floor().max(0.0) as u32).min(size.1);
                let max_x = (x0.max(x1).ceil().max(0.0) as u32).min(size.0);
                let max_y = (y0.max(y1).ceil().max(0.0) as u32).min(size.1);
                let cw = max_x.saturating_sub(min_x);
                let ch = max_y.saturating_sub(min_y);
                if cw == 0 || ch == 0 {
                    continue;
                }
                [min_x, min_y, cw, ch]
            }
            None => [0, 0, size.0.max(1), size.1.max(1)],
        };

        if let Some(last) = batches.last_mut() {
            if last.texture_id == sprite.texture_id
                && last.clip_rect == pixel_clip
                && last.blend_mode == sprite.blend_mode
                && last.layer == sprite.layer
                && last.shader == sprite.shader
                && last.normal_texture_id == sprite.normal_texture_id
            {
                instances.push(instance);
                last.instance_range.end += 1;
                continue;
            }
        }
        let start = instances.len() as u32;
        instances.push(instance);
        batches.push(SpriteBatch {
            texture_id: sprite.texture_id,
            clip_rect: pixel_clip,
            blend_mode: sprite.blend_mode,
            layer: sprite.layer,
            shader: sprite.shader.clone(),
            normal_texture_id: sprite.normal_texture_id,
            instance_range: start..start + 1,
        });
    }
    (batches, instances)
}

/// Resolve a frame name to UV rect + pixel size, loading the sheet's sidecar
/// on first use. Missing sidecar or frame is an error, never a silent
/// full-texture fallback.
pub(crate) fn frame_uv(
    cache: &mut std::collections::HashMap<String, Atlas>,
    texture: &str,
    frame: &str,
) -> Result<([f32; 4], (u32, u32))> {
    if !cache.contains_key(texture) {
        let sidecar = atlas::sidecar_for(std::path::Path::new(texture));
        let loaded = atlas::load_atlas(&sidecar)?;
        cache.insert(texture.to_string(), loaded);
    }
    let atlas = &cache[texture];
    let found = atlas.frame(frame)?;
    Ok((found.uv(atlas.size), (found.w, found.h)))
}

/// Encode one render pass drawing `batches` into `view`.
pub(crate) fn encode_pass(
    encoder: &mut wgpu::CommandEncoder,
    shared: &mut SharedQueue,
    batches: &[&SpriteBatch],
    view: &wgpu::TextureView,
    depth_view: Option<&wgpu::TextureView>,
    clear: bool,
) {
    let load = if clear {
        wgpu::LoadOp::Clear(wgpu::Color {
            r: 0.07,
            g: 0.07,
            b: 0.10,
            a: 1.0,
        })
    } else {
        wgpu::LoadOp::Load
    };
    let with_depth = depth_view.is_some();
    let depth_stencil_attachment = depth_view.map(|dv| wgpu::RenderPassDepthStencilAttachment {
        view: dv,
        depth_ops: Some(wgpu::Operations {
            load: if clear {
                wgpu::LoadOp::Clear(1.0)
            } else {
                wgpu::LoadOp::Load
            },
            store: wgpu::StoreOp::Store,
        }),
        stencil_ops: None,
    });
    // Pre-compile any custom shaders before borrowing `shared` inside the render pass.
    for batch in batches {
        if let Some(shader_path) = batch.shader.as_deref() {
            let _ = shared.shader_cache.get_or_compile(
                &shared.device,
                &shared.tex_layout,
                shared.pipelines.format,
                shader_path,
                batch.blend_mode,
                with_depth,
            );
        }
    }
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("pite pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_vertex_buffer(0, shared.quad_vbuf.slice(..));
    pass.set_index_buffer(shared.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
    pass.set_vertex_buffer(1, shared.instance_buf.slice(..));
    let mut active_key: Option<(BlendMode, Option<&str>)> = None;
    for batch in batches {
        if batch.instance_range.is_empty() {
            continue;
        }
        let Some(Some(tex)) = shared.textures.get(batch.texture_id as usize) else {
            continue;
        };
        let key = (batch.blend_mode, batch.shader.as_deref());
        if active_key != Some(key) {
            let mut used_custom = false;
            if let Some(shader_path) = batch.shader.as_deref() {
                if let Some(pipe) =
                    shared
                        .shader_cache
                        .get_cached(shader_path, batch.blend_mode, with_depth)
                {
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(1, shared.shader_cache.uniform_bind_group(), &[]);
                    used_custom = true;
                }
            }
            if !used_custom {
                pass.set_pipeline(shared.pipelines.for_mode(batch.blend_mode, with_depth));
            }
            active_key = Some(key);
        }
        pass.set_scissor_rect(
            batch.clip_rect[0],
            batch.clip_rect[1],
            batch.clip_rect[2],
            batch.clip_rect[3],
        );
        pass.set_bind_group(0, &tex.bind_group, &[]);
        pass.draw_indexed(0..6, 0, batch.instance_range.clone());
    }
}

/// Encode the tangent-space normal G-buffer pass for sprites with `normal_texture`.
pub(crate) fn encode_normal_pass(
    encoder: &mut wgpu::CommandEncoder,
    shared: &SharedQueue,
    batches: &[&SpriteBatch],
    normal_view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("pite normal pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: normal_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 1.0,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(&shared.pipelines.normal_map);
    pass.set_vertex_buffer(0, shared.quad_vbuf.slice(..));
    pass.set_index_buffer(shared.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
    pass.set_vertex_buffer(1, shared.instance_buf.slice(..));
    for batch in batches {
        let Some(nid) = batch.normal_texture_id else {
            continue;
        };
        if batch.instance_range.is_empty() {
            continue;
        }
        let Some(Some(tex)) = shared.textures.get(nid as usize) else {
            continue;
        };
        pass.set_scissor_rect(
            batch.clip_rect[0],
            batch.clip_rect[1],
            batch.clip_rect[2],
            batch.clip_rect[3],
        );
        pass.set_bind_group(0, &tex.bind_group, &[]);
        pass.draw_indexed(0..6, 0, batch.instance_range.clone());
    }
}
