// SPDX-License-Identifier: MIT OR Apache-2.0
//! Provides 2D batched sprite, text, and shape rendering over `wgpu`.

use anyhow::Result;

pub mod atlas;
mod coords;
mod lighting;
mod offscreen;
mod pipeline;
mod post_process;
mod queue;
pub mod shader_cache;
pub mod text;
mod wgpu_renderer;

pub use atlas::{Atlas, AtlasAnimation, AtlasFrame, AtlasStack};
pub use coords::{fit_scale, screen_to_ndc, screen_to_world, world_to_screen};
pub use offscreen::OffscreenRenderer;
pub use shader_cache::{validate_wgsl_source, PiteShaderUniforms};
pub use wgpu_renderer::WgpuRenderer;

/// Blending mode for 2D sprite, particle, and tile draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Additive,
    Multiply,
    Screen,
}

/// Target render stage for a 2D draw submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderLayer {
    /// World-space geometry: participates in lighting, depth, and post-processing.
    #[default]
    World,
    /// Screen-space UI/HUD overlay: renders crisply after post-processing (unless `dither_ui` is set).
    UiOverlay,
}

/// Viewport scaling policy for the render target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StretchMode {
    Disabled,
    #[default]
    CanvasItems,
    Viewport,
}

/// Ordered dithering pattern applied in the post-process pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DitherMode {
    #[default]
    None,
    Bayer4,
    Bayer8,
}

/// Per-frame environment, post-processing, and stretch configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderEnvironment {
    pub stretch_mode: StretchMode,
    pub virtual_size: (u32, u32),
    pub pixel_snap: bool,
    pub dither_mode: DitherMode,
    pub dither_strength: f32,
    pub dither_levels: u32,
    pub dither_ui: bool,
    pub bloom_intensity: f32,
    pub vignette: f32,
    pub crt: f32,
    pub ambient_color: [u8; 4],
    pub time: f32,
}

impl Default for RenderEnvironment {
    fn default() -> Self {
        Self {
            stretch_mode: StretchMode::CanvasItems,
            virtual_size: (1280, 720),
            pixel_snap: false,
            dither_mode: DitherMode::None,
            dither_strength: 0.0,
            dither_levels: 16,
            dither_ui: false,
            bloom_intensity: 0.0,
            vignette: 0.0,
            crt: 0.0,
            ambient_color: [255, 255, 255, 255],
            time: 0.0,
        }
    }
}

/// Unified sprite draw descriptor submitted to [`Renderer2D::submit_sprite`].
#[derive(Debug, Clone)]
pub struct DrawSpriteCmd<'a> {
    pub texture: &'a str,
    pub frame: Option<&'a str>,
    pub uv: Option<[f32; 4]>,
    pub size_px: Option<(f32, f32)>,
    pub pos: (f64, f64),
    pub rotation: f64,
    pub z_index: i32,
    pub depth_offset: f32,
    pub y_sort: bool,
    pub alpha_cutoff: f32,
    pub color: [u8; 4],
    pub blend_mode: BlendMode,
    pub layer: RenderLayer,
    pub shader: Option<&'a str>,
    pub normal_texture: Option<&'a str>,
}

/// 2D radial point light submitted to [`Renderer2D::submit_point_light`].
#[derive(Debug, Clone)]
pub struct PointLightCmd {
    pub pos: (f64, f64),
    pub color: [u8; 4],
    pub energy: f32,
    pub radius: f32,
    pub shadow_enabled: bool,
    pub shadow_softness: f32,
    pub light_mask: u32,
}

/// Global directional 2D light submitted to [`Renderer2D::submit_directional_light`].
#[derive(Debug, Clone)]
pub struct DirectionalLightCmd {
    pub direction: (f32, f32),
    pub color: [u8; 4],
    pub energy: f32,
    pub light_mask: u32,
}

/// Occluder hull geometry for [`LightOccluderCmd`].
#[derive(Debug, Clone)]
pub enum OccluderShape {
    Box(f32, f32),
    Circle(f32),
    Capsule { radius: f32, height: f32 },
    Polygon(Vec<(f32, f32)>),
}

/// 2D shadow occluder submitted to [`Renderer2D::submit_light_occluder`].
#[derive(Debug, Clone)]
pub struct LightOccluderCmd {
    pub pos: (f64, f64),
    pub rotation: f32,
    pub shape: OccluderShape,
    pub self_lit: bool,
    pub light_mask: u32,
}

impl<'a> DrawSpriteCmd<'a> {
    pub fn new(texture: &'a str, pos: (f64, f64)) -> Self {
        Self {
            texture,
            frame: None,
            uv: None,
            size_px: None,
            pos,
            rotation: 0.0,
            z_index: 0,
            depth_offset: 0.0,
            y_sort: false,
            alpha_cutoff: 0.01,
            color: [255, 255, 255, 255],
            blend_mode: BlendMode::Normal,
            layer: RenderLayer::World,
            shader: None,
            normal_texture: None,
        }
    }
}

pub trait Renderer2D {
    fn begin_frame(&mut self) -> Result<()>;
    fn set_environment(&mut self, env: &RenderEnvironment) {
        let _ = env;
    }
    fn submit_point_light(&mut self, light: PointLightCmd) {
        let _ = light;
    }
    fn submit_directional_light(&mut self, light: DirectionalLightCmd) {
        let _ = light;
    }
    fn submit_light_occluder(&mut self, occluder: LightOccluderCmd) {
        let _ = occluder;
    }
    fn submit_sprite(&mut self, cmd: DrawSpriteCmd<'_>) -> Result<()> {
        if let (Some(uv), Some(size_px)) = (cmd.uv, cmd.size_px) {
            if cmd.color == [255, 255, 255, 255] {
                self.draw_sprite_uv(cmd.texture, uv, size_px, cmd.pos, cmd.rotation, cmd.z_index)
            } else {
                self.draw_sprite_uv_tinted(
                    cmd.texture,
                    uv,
                    size_px,
                    cmd.pos,
                    cmd.rotation,
                    cmd.z_index,
                    cmd.color,
                )
            }
        } else {
            self.draw_sprite_tinted(
                cmd.texture,
                cmd.frame,
                cmd.pos,
                cmd.rotation,
                cmd.z_index,
                cmd.color,
            )
        }
    }
    fn draw_sprite(&mut self, texture: &str, pos: (f64, f64), rotation: f64) -> Result<()>;
    /// Draw `texture`, optionally from one named atlas frame, rotated by
    /// `rotation` radians around the sprite center. The default impl
    /// forwards to `draw_sprite`, so impls without atlas support stay
    /// correct.
    fn draw_sprite_frame(
        &mut self,
        texture: &str,
        frame: Option<&str>,
        pos: (f64, f64),
        rotation: f64,
    ) -> Result<()> {
        let _ = frame;
        self.draw_sprite(texture, pos, rotation)
    }
    /// Draw `texture`, optionally from one named atlas frame, at explicit
    /// `z_index`. Higher z_index values draw on top. Ties fall back to
    /// submission order.
    fn draw_sprite_layered(
        &mut self,
        texture: &str,
        frame: Option<&str>,
        pos: (f64, f64),
        rotation: f64,
        z_index: i32,
    ) -> Result<()> {
        self.draw_sprite_tinted(texture, frame, pos, rotation, z_index, [255, 255, 255, 255])
    }
    /// Draw `texture`, optionally from one named atlas frame, at explicit
    /// `z_index` and modulated by `color` (RGBA). Higher z_index values draw
    /// on top. Ties fall back to submission order.
    fn draw_sprite_tinted(
        &mut self,
        texture: &str,
        frame: Option<&str>,
        pos: (f64, f64),
        rotation: f64,
        z_index: i32,
        color: [u8; 4],
    ) -> Result<()> {
        let _ = (z_index, color);
        self.draw_sprite_frame(texture, frame, pos, rotation)
    }
    /// Draw `texture` using pre-resolved normalized `uv` rect `[u_min, v_min, u_max, v_max]`
    /// and pixel dimensions `size_px: (f32, f32)`. Higher z_index values draw on top.
    fn draw_sprite_uv(
        &mut self,
        texture: &str,
        uv: [f32; 4],
        size_px: (f32, f32),
        pos: (f64, f64),
        rotation: f64,
        z_index: i32,
    ) -> Result<()> {
        self.draw_sprite_uv_tinted(
            texture,
            uv,
            size_px,
            pos,
            rotation,
            z_index,
            [255, 255, 255, 255],
        )
    }
    /// Draw `texture` using pre-resolved normalized `uv` rect `[u_min, v_min, u_max, v_max]`
    /// and pixel dimensions `size_px: (f32, f32)` modulated by `color` (RGBA).
    // Intentional: Item is private and arguments are semantically separated.
    #[allow(clippy::too_many_arguments)]
    fn draw_sprite_uv_tinted(
        &mut self,
        texture: &str,
        uv: [f32; 4],
        size_px: (f32, f32),
        pos: (f64, f64),
        rotation: f64,
        z_index: i32,
        color: [u8; 4],
    ) -> Result<()> {
        let _ = (uv, size_px, color);
        self.draw_sprite_layered(texture, None, pos, rotation, z_index)
    }
    fn draw_text(&mut self, text: &str, pos: (f64, f64), size: f32, color: [u8; 4]) -> Result<()>;
    fn draw_text_layered(
        &mut self,
        text: &str,
        pos: (f64, f64),
        size: f32,
        color: [u8; 4],
        z_index: i32,
    ) -> Result<()> {
        let _ = z_index;
        self.draw_text(text, pos, size, color)
    }
    fn set_default_font(&mut self, _font_path: Option<&str>) {}
    fn draw_text_font(
        &mut self,
        text: &str,
        pos: (f64, f64),
        size: f32,
        color: [u8; 4],
        _font: Option<&str>,
        z_index: i32,
    ) -> Result<()> {
        self.draw_text_layered(text, pos, size, color, z_index)
    }
    fn draw_rect(&mut self, pos: (f64, f64), size: (f64, f64), color: [u8; 4]) -> Result<()>;
    fn draw_rect_layered(
        &mut self,
        pos: (f64, f64),
        size: (f64, f64),
        color: [u8; 4],
        z_index: i32,
    ) -> Result<()> {
        let _ = z_index;
        self.draw_rect(pos, size, color)
    }
    fn draw_line_layered(
        &mut self,
        from: (f64, f64),
        to: (f64, f64),
        color: [u8; 4],
        thickness: f64,
        z_index: i32,
    ) -> Result<()> {
        let _ = (from, to, color, thickness, z_index);
        Ok(())
    }
    fn end_frame(&mut self) -> Result<()>;
    fn set_camera(&mut self, _pos: (f64, f64), _zoom: f64) {}
    fn reload_asset(&mut self, _path: &str) {}
    fn clear_asset_cache(&mut self) {}
    /// Push a world-space scissor clip rectangle `[x, y, w, h]` onto the clip stack.
    fn push_clip_rect(&mut self, _world_rect: [f64; 4]) {}
    /// Pop the most recently pushed scissor clip rectangle.
    fn pop_clip_rect(&mut self) {}
}

#[derive(Debug, Default)]
pub struct NoopRenderer;

impl Renderer2D for NoopRenderer {
    fn begin_frame(&mut self) -> Result<()> {
        Ok(())
    }

    fn draw_sprite(&mut self, _texture: &str, _pos: (f64, f64), _rotation: f64) -> Result<()> {
        Ok(())
    }

    fn draw_sprite_tinted(
        &mut self,
        _texture: &str,
        _frame: Option<&str>,
        _pos: (f64, f64),
        _rotation: f64,
        _z_index: i32,
        _color: [u8; 4],
    ) -> Result<()> {
        Ok(())
    }

    fn draw_text(
        &mut self,
        _text: &str,
        _pos: (f64, f64),
        _size: f32,
        _color: [u8; 4],
    ) -> Result<()> {
        Ok(())
    }

    fn draw_rect(&mut self, _pos: (f64, f64), _size: (f64, f64), _color: [u8; 4]) -> Result<()> {
        Ok(())
    }

    fn end_frame(&mut self) -> Result<()> {
        Ok(())
    }

    fn reload_asset(&mut self, _path: &str) {}
    fn clear_asset_cache(&mut self) {}
    /// Push a world-space scissor clip rectangle `[x, y, w, h]` onto the clip stack.
    fn push_clip_rect(&mut self, _world_rect: [f64; 4]) {}
    /// Pop the most recently pushed scissor clip rectangle.
    fn pop_clip_rect(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{
        bind_group, create_sprite_pipelines, request_device_for, upload, SpriteInstance, FULL_UV,
        QUAD_INDICES, UNIT_QUAD_VERTS,
    };
    use wgpu::util::DeviceExt;

    #[test]
    fn demo_textures_decode() {
        let sheet = image::open("../../examples/minimal-2d/assets/sheet.png").unwrap();
        assert_eq!((sheet.width(), sheet.height()), (128, 64));
    }

    /// Uploads `rgba` (`w`x`h`), draws it centered in a 64x64 `Rgba8Unorm` target cleared to
    /// `clear`, and reads back the 64x64 RGBA pixels. Returns `None` if no GPU adapter exists.
    fn render_rgba_offscreen(rgba: &[u8], w: u32, h: u32, clear: wgpu::Color) -> Option<Vec<u8>> {
        const TARGET_SIZE: u32 = 64;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok((_adapter, device, queue)) = request_device_for(&instance, None, true) else {
            eprintln!("SKIP: no fallback GPU adapter on this machine");
            return None;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (tex_layout, pipelines, sampler) = create_sprite_pipelines(&device, format);
        let pipeline = &pipelines.normal;

        let tex = upload(&device, &queue, rgba, w, h);
        let tex_view = tex.create_view(&Default::default());
        let bg = bind_group(&device, &tex_layout, &sampler, &tex_view);

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pite test target"),
            size: wgpu::Extent3d {
                width: TARGET_SIZE,
                height: TARGET_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        let quad_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite test quad vbuf"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTS),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite test quad ibuf"),
            contents: bytemuck::cast_slice(&QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });
        let sprite_instance = SpriteInstance {
            center_ndc: [0.0, 0.0],
            size_px: [TARGET_SIZE as f32, TARGET_SIZE as f32],
            inv_viewport: [2.0 / TARGET_SIZE as f32, 2.0 / TARGET_SIZE as f32],
            uv_rect: FULL_UV,
            rotation: 0.0,
            color: [255, 255, 255, 255],
            depth: 0.5,
            alpha_cutoff: 0.0,
        };
        let inst_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite test inst buf"),
            contents: bytemuck::cast_slice(&[sprite_instance]),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pite test pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.set_vertex_buffer(0, quad_vbuf.slice(..));
            pass.set_vertex_buffer(1, inst_buf.slice(..));
            pass.set_index_buffer(quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..6, 0, 0..1);
        }

        let byte_size = (TARGET_SIZE * TARGET_SIZE * 4) as u64;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pite test readback"),
            size: byte_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TARGET_SIZE * 4),
                    rows_per_image: Some(TARGET_SIZE),
                },
            },
            wgpu::Extent3d {
                width: TARGET_SIZE,
                height: TARGET_SIZE,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let (tx, rx) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            tx.send(r).unwrap();
        });
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();

        let pixels = readback
            .slice(..)
            .get_mapped_range()
            .expect("offscreen readback maps")
            .to_vec();
        readback.unmap();
        Some(pixels)
    }

    #[test]
    fn sprite_renders_green_pixel_offscreen() {
        let sheet = image::open("../../examples/minimal-2d/assets/sheet.png")
            .unwrap()
            .to_rgba8();
        // The `player` frame's rect from sheet.ptatlas: (0, 0, 32, 32).
        let rgba = image::imageops::crop_imm(&sheet, 0, 0, 32, 32).to_image();
        let Some(pixels) = render_rgba_offscreen(
            &rgba,
            32,
            32,
            wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
        ) else {
            return;
        };
        let i = (32 * 64 + 32) * 4;
        let center = &pixels[i..i + 4];
        assert!(
            center[1] as i32 - center[0] as i32 > 60,
            "center pixel should be sprite-green, got {center:?}"
        );
    }

    #[test]
    fn offscreen_clear_is_srgb_encoded_to_match_the_window_surface() {
        let Ok(mut r) = OffscreenRenderer::new_offscreen(8, 8) else {
            eprintln!("SKIP: no GPU adapter on this machine");
            return;
        };
        let rgba = r.render_to_rgba().expect("offscreen readback");
        assert_eq!(
            &rgba[0..3],
            &[75, 75, 89],
            "editor viewport must show the same background as the game window"
        );
    }

    #[test]
    fn offscreen_sprite_keeps_authored_srgb_colors() {
        let Ok(mut r) = OffscreenRenderer::new_offscreen(64, 64) else {
            eprintln!("SKIP: no GPU adapter on this machine");
            return;
        };
        r.draw_sprite_frame(
            "../../examples/minimal-2d/assets/sheet.png",
            Some("player"),
            (0.0, 0.0),
            0.0,
        )
        .expect("queue sprite");
        let rgba = r.render_to_rgba().expect("offscreen readback");
        let seen: std::collections::HashSet<[u8; 4]> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        assert!(
            seen.contains(&[74, 222, 128, 255]),
            "authored green must survive the round-trip, saw {:?}",
            seen
        );
    }

    #[test]
    fn offscreen_sprite_modulate_tints_color() {
        let Ok(mut r) = OffscreenRenderer::new_offscreen(64, 64) else {
            eprintln!("SKIP: no GPU adapter on this machine");
            return;
        };
        // Draw with pure red tint [255, 0, 0, 255]. Green sprite should have green eliminated!
        r.draw_sprite_tinted(
            "../../examples/minimal-2d/assets/sheet.png",
            Some("player"),
            (0.0, 0.0),
            0.0,
            0,
            [255, 0, 0, 255],
        )
        .expect("queue sprite tinted");
        let rgba = r.render_to_rgba().expect("offscreen readback");
        let seen: std::collections::HashSet<[u8; 4]> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        // Authored green was [74, 222, 128, 255]. Modulated by [255, 0, 0, 255] -> green & blue become 0!
        assert!(
            seen.contains(&[74, 0, 0, 255]),
            "red-modulated sprite should produce [74, 0, 0, 255], saw {:?}",
            seen
        );
    }

    #[test]
    fn offscreen_rect_keeps_authored_srgb_colors() {
        let Ok(mut r) = OffscreenRenderer::new_offscreen(16, 16) else {
            eprintln!("SKIP: no GPU adapter on this machine");
            return;
        };
        r.draw_rect((0.0, 0.0), (16.0, 16.0), [74, 222, 128, 255])
            .expect("queue rect");
        let rgba = r.render_to_rgba().expect("offscreen readback");
        let center = &rgba[((8 * 16 + 8) * 4)..((8 * 16 + 8) * 4 + 4)];
        assert_eq!(
            center,
            &[74, 222, 128, 255],
            "sRGB rect color must survive linear render target round-trip"
        );
    }

    #[test]
    fn offscreen_sprite_covers_its_whole_texture_rect() {
        let Ok(mut r) = OffscreenRenderer::new_offscreen(200, 200) else {
            eprintln!("SKIP: no GPU adapter on this machine");
            return;
        };
        r.draw_sprite_frame(
            "../../examples/minimal-2d/assets/sheet.png",
            Some("player"),
            (0.0, 0.0),
            0.0,
        )
        .expect("queue sprite");
        let rgba = r.render_to_rgba().expect("offscreen readback");
        let clear = (75u8, 75u8, 89u8);
        let mut min = (200usize, 200usize);
        let mut max = (0usize, 0usize);
        for y in 0..200usize {
            for x in 0..200usize {
                let i = (y * 200 + x) * 4;
                if (rgba[i], rgba[i + 1], rgba[i + 2]) != clear {
                    min.0 = min.0.min(x);
                    min.1 = min.1.min(y);
                    max.0 = max.0.max(x);
                    max.1 = max.1.max(y);
                }
            }
        }
        assert_eq!(
            (min.0, min.1, max.0 - min.0 + 1, max.1 - min.1 + 1),
            (68, 68, 64, 64),
            "a 64x64 frame must fill 64x64 pixels, centered in a 200x200 target"
        );
    }

    #[test]
    fn baked_text_renders_bright_pixels_offscreen() {
        let atlas = text::TextAtlas::new().unwrap();
        let baked = atlas.bake("HP", 32.0, [255, 255, 255, 255]);
        let Some(pixels) = render_rgba_offscreen(
            &baked.rgba,
            baked.w,
            baked.h,
            wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.2,
                a: 1.0,
            },
        ) else {
            return;
        };
        let bright = pixels
            .chunks(4)
            .filter(|px| px[0] > 200 && px[1] > 200 && px[2] > 200)
            .count();
        assert!(bright > 10, "expected bright glyph pixels, got {bright}");
    }

    #[test]
    fn offscreen_bayer4_dithering_and_ui_overlay_isolation() {
        let Ok(mut renderer) = OffscreenRenderer::new_offscreen(64, 64) else {
            return;
        };
        let env = RenderEnvironment {
            dither_mode: DitherMode::Bayer4,
            dither_strength: 1.0,
            dither_levels: 2,
            dither_ui: false,
            ambient_color: [128, 128, 128, 255],
            ..RenderEnvironment::default()
        };
        renderer.begin_frame().unwrap();
        renderer.set_environment(&env);
        // World rect (gets darkened by ambient_color + dithered to 0 or 255).
        renderer
            .draw_rect((0.0, 0.0), (64.0, 64.0), [200, 100, 50, 255])
            .unwrap();
        // UI overlay sprite (stays crisp and un-darkened when dither_ui = false).
        let mut ui_cmd = DrawSpriteCmd::new("__white__", (0.0, 0.0));
        ui_cmd.size_px = Some((8.0, 8.0));
        ui_cmd.color = [180, 180, 180, 255];
        ui_cmd.layer = RenderLayer::UiOverlay;
        renderer.submit_sprite(ui_cmd).unwrap();
        let rgba = renderer.render_to_rgba().unwrap();

        // Background corner pixel: quantized to 0 or 255 per channel by dither_levels=2.
        assert!(rgba[0] == 0 || rgba[0] == 255, "got {}", rgba[0]);
        // Center UI pixel: un-dithered & un-darkened (~180).
        let center = (32 * 64 + 32) * 4;
        assert!(
            (rgba[center] as i32 - 180).abs() <= 2,
            "got {}",
            rgba[center]
        );
    }

    #[test]
    fn offscreen_depth_buffer_y_sort_orders_overlapping_sprites() {
        let Ok(mut renderer) = OffscreenRenderer::new_offscreen(64, 64) else {
            return;
        };
        renderer.begin_frame().unwrap();
        let mut front = DrawSpriteCmd::new("__white__", (0.0, 2.0));
        front.size_px = Some((20.0, 20.0));
        front.color = [0, 220, 0, 255];
        front.y_sort = true;
        renderer.submit_sprite(front).unwrap();

        let mut back = DrawSpriteCmd::new("__white__", (0.0, -2.0));
        back.size_px = Some((20.0, 20.0));
        back.color = [220, 0, 0, 255];
        back.y_sort = true;
        renderer.submit_sprite(back).unwrap();

        let rgba = renderer.render_to_rgba().unwrap();
        let center = (32 * 64 + 32) * 4;
        assert!(
            rgba[center + 1] > 180 && rgba[center] < 40,
            "got {:?}",
            &rgba[center..center + 4]
        );
    }

    #[test]
    fn offscreen_point_light_and_occluder_self_lit() {
        let Ok(mut renderer) = OffscreenRenderer::new_offscreen(64, 64) else {
            return;
        };
        let env = RenderEnvironment {
            ambient_color: [20, 20, 20, 255],
            ..RenderEnvironment::default()
        };
        renderer.begin_frame().unwrap();
        renderer.set_environment(&env);
        renderer
            .draw_rect((0.0, 0.0), (64.0, 64.0), [240, 240, 240, 255])
            .unwrap();
        renderer.submit_point_light(PointLightCmd {
            pos: (-16.0, 0.0),
            color: [255, 255, 255, 255],
            energy: 1.5,
            radius: 64.0,
            shadow_enabled: true,
            shadow_softness: 0.0,
            light_mask: 1,
        });
        // Box occluder centered at (0, 0) with self_lit = true:
        // pixel at (0, 0) is inside (lit), pixel at (20, 0) is behind (shadowed),
        // pixel at (-16, 0) is at the light (bright).
        renderer.submit_light_occluder(LightOccluderCmd {
            pos: (0.0, 0.0),
            rotation: 0.0,
            shape: OccluderShape::Box(10.0, 20.0),
            self_lit: true,
            light_mask: 1,
        });
        let rgba = renderer.render_to_rgba().unwrap();
        let px = |x: usize, y: usize| rgba[(y * 64 + x) * 4];
        let lit_side = px(16, 32); // world x = -16
        let inside_occ = px(32, 32); // world x = 0 (inside self_lit occluder)
        let behind_occ = px(52, 32); // world x = +20 (in shadow)
        assert!(lit_side > 150, "lit_side={lit_side}");
        assert!(
            inside_occ > behind_occ + 30,
            "inside={inside_occ} behind={behind_occ}"
        );
    }
}
