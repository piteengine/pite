// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared sprite queue, z-index/texture batching, and GPU command encoding.

mod batch;
mod delegate;
#[cfg(test)]
mod tests;

use anyhow::Result;
use wgpu::util::DeviceExt;

use crate::atlas::Atlas;
use crate::lighting::LightingPass;
use crate::pipeline::{
    bind_group, upload, GpuTexture, SpriteInstance, SpritePipelines, FULL_UV, QUAD_INDICES,
    UNIT_QUAD_VERTS,
};
use crate::post_process::PostProcessPass;
use crate::{
    text, DirectionalLightCmd, DrawSpriteCmd, LightOccluderCmd, PointLightCmd, RenderEnvironment,
    RenderLayer,
};

pub(crate) use batch::{
    build_groups, encode_normal_pass, encode_pass, frame_uv, QueuedSprite, SpriteBatch,
};
pub(crate) use delegate::delegate_renderer2d_to_shared;
/// The GPU objects, caches, sprite queue and camera that the surface and
/// offscreen paths share. Only submission (and readback) differs between them,
/// so both renderers hold one of these instead of copying the state.
pub(crate) struct SharedQueue {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) pipelines: SpritePipelines,
    sampler: wgpu::Sampler,
    tex_layout: wgpu::BindGroupLayout,
    textures: Vec<Option<GpuTexture>>,
    texture_sizes: Vec<(u32, u32)>,
    texture_lookup: std::collections::HashMap<String, u32>,
    texture_last_used: std::collections::HashMap<String, u64>,
    free_slots: Vec<u32>,
    frame_index: u64,
    baked: std::collections::HashMap<String, text::BakedText>,
    baked_order: std::collections::VecDeque<String>,
    atlas: text::TextAtlas,
    default_font: Option<String>,
    queue_list: Vec<QueuedSprite>,
    order_counter: usize,
    clip_stack: Vec<[f64; 4]>,
    sprite_atlases: std::collections::HashMap<String, Atlas>,
    cam: (f64, f64),
    zoom: f64,
    pub(crate) env: RenderEnvironment,
    pub(crate) point_lights: Vec<PointLightCmd>,
    pub(crate) dir_lights: Vec<DirectionalLightCmd>,
    pub(crate) occluders: Vec<LightOccluderCmd>,
    lighting: LightingPass,
    quad_vbuf: wgpu::Buffer,
    quad_ibuf: wgpu::Buffer,
    instance_buf: wgpu::Buffer,
    instance_buf_capacity: usize,
    pub(crate) shader_cache: crate::shader_cache::ShaderCache,
}

impl SharedQueue {
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        pipelines: SpritePipelines,
        sampler: wgpu::Sampler,
        tex_layout: wgpu::BindGroupLayout,
    ) -> Result<Self> {
        let quad_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite unit quad vbuf"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTS),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pite quad ibuf"),
            contents: bytemuck::cast_slice(&QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });
        const DEFAULT_INSTANCE_CAPACITY: usize = 1024 * 1024; // 1 MB
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pite instance buffer"),
            size: DEFAULT_INSTANCE_CAPACITY as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader_cache = crate::shader_cache::ShaderCache::new(&device);
        let lighting = LightingPass::new(&device, (1, 1));
        Ok(Self {
            device,
            queue,
            pipelines,
            sampler,
            tex_layout,
            textures: Vec::new(),
            texture_sizes: Vec::new(),
            texture_lookup: std::collections::HashMap::new(),
            texture_last_used: std::collections::HashMap::new(),
            free_slots: Vec::new(),
            frame_index: 0,
            baked: std::collections::HashMap::new(),
            baked_order: std::collections::VecDeque::new(),
            atlas: text::TextAtlas::new()?,
            default_font: None,
            queue_list: Vec::new(),
            order_counter: 0,
            clip_stack: Vec::new(),
            sprite_atlases: std::collections::HashMap::new(),
            cam: (0.0, 0.0),
            zoom: 1.0,
            env: RenderEnvironment::default(),
            point_lights: Vec::new(),
            dir_lights: Vec::new(),
            occluders: Vec::new(),
            lighting,
            quad_vbuf,
            quad_ibuf,
            instance_buf,
            instance_buf_capacity: DEFAULT_INSTANCE_CAPACITY,
            shader_cache,
        })
    }

    pub(crate) fn begin_frame(&mut self) {
        self.queue_list.clear();
        self.point_lights.clear();
        self.dir_lights.clear();
        self.occluders.clear();
        self.order_counter = 0;
        self.clip_stack.clear();
    }

    pub(crate) fn push_clip_rect(&mut self, world_rect: [f64; 4]) {
        let next = if let Some(&[px, py, pw, ph]) = self.clip_stack.last() {
            let x0 = world_rect[0].max(px);
            let y0 = world_rect[1].max(py);
            let x1 = (world_rect[0] + world_rect[2]).min(px + pw);
            let y1 = (world_rect[1] + world_rect[3]).min(py + ph);
            [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
        } else {
            world_rect
        };
        self.clip_stack.push(next);
    }

    pub(crate) fn pop_clip_rect(&mut self) {
        self.clip_stack.pop();
    }

    fn current_clip(&self) -> Option<[f64; 4]> {
        self.clip_stack.last().copied()
    }

    fn upload_instances(&mut self, instances: &[SpriteInstance]) {
        if instances.is_empty() {
            return;
        }
        let required_bytes = std::mem::size_of_val(instances);
        if required_bytes > self.instance_buf_capacity {
            let new_cap = (required_bytes * 2).max(self.instance_buf_capacity * 2);
            self.instance_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pite instance buffer"),
                size: new_cap as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_buf_capacity = new_cap;
        }
        self.queue
            .write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(instances));
    }

    pub(crate) fn set_camera(&mut self, pos: (f64, f64), zoom: f64) {
        self.cam = pos;
        self.zoom = if zoom > 0.0 { zoom } else { 1.0 };
    }

    fn next_order(&mut self) -> usize {
        let o = self.order_counter;
        self.order_counter += 1;
        o
    }

    fn load_texture(&self, key: &str) -> GpuTexture {
        let loaded = pite_core::vfs::read_bytes(std::path::Path::new(key))
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| img.to_rgba8());
        match loaded {
            Some(rgba) => {
                let (w, h) = (rgba.width(), rgba.height());
                let texture = upload(&self.device, &self.queue, &rgba, w, h);
                let view = texture.create_view(&Default::default());
                let bind_group = bind_group(&self.device, &self.tex_layout, &self.sampler, &view);
                GpuTexture { bind_group, w, h }
            }
            None => {
                tracing::warn!(texture = key, "cannot load texture, using fallback");
                let texture = upload(&self.device, &self.queue, &[255, 0, 255, 255], 1, 1);
                let view = texture.create_view(&Default::default());
                let bind_group = bind_group(&self.device, &self.tex_layout, &self.sampler, &view);
                GpuTexture {
                    bind_group,
                    w: 8,
                    h: 8,
                }
            }
        }
    }

    fn texture_id_for(&mut self, key: &str) -> u32 {
        self.texture_last_used
            .insert(key.to_string(), self.frame_index);
        if let Some(&id) = self.texture_lookup.get(key) {
            return id;
        }
        let baked = self.baked.get(key).map(|b| (b.rgba.clone(), b.w, b.h));
        let entry = match baked {
            Some((rgba, w, h)) => {
                let texture = upload(&self.device, &self.queue, &rgba, w, h);
                let view = texture.create_view(&Default::default());
                let bind_group = bind_group(&self.device, &self.tex_layout, &self.sampler, &view);
                GpuTexture { bind_group, w, h }
            }
            None if key == "__white__" => {
                let texture = upload(&self.device, &self.queue, &[255, 255, 255, 255], 1, 1);
                let view = texture.create_view(&Default::default());
                let bind_group = bind_group(&self.device, &self.tex_layout, &self.sampler, &view);
                GpuTexture {
                    bind_group,
                    w: 1,
                    h: 1,
                }
            }
            None => self.load_texture(key),
        };
        let size = (entry.w, entry.h);
        if let Some(slot) = self.free_slots.pop() {
            let idx = slot as usize;
            self.textures[idx] = Some(entry);
            self.texture_sizes[idx] = size;
            self.texture_lookup.insert(key.to_string(), slot);
            slot
        } else {
            let slot = self.textures.len() as u32;
            self.textures.push(Some(entry));
            self.texture_sizes.push(size);
            self.texture_lookup.insert(key.to_string(), slot);
            slot
        }
    }

    pub(crate) fn queue_sprite(
        &mut self,
        texture: &str,
        world: (f64, f64),
        rotation: f32,
    ) -> Result<()> {
        self.queue_sprite_tinted(texture, None, world, rotation, 0, [255, 255, 255, 255])
    }

    pub(crate) fn queue_sprite_frame(
        &mut self,
        texture: &str,
        frame: Option<&str>,
        world: (f64, f64),
        rotation: f32,
    ) -> Result<()> {
        self.queue_sprite_tinted(texture, frame, world, rotation, 0, [255, 255, 255, 255])
    }

    pub(crate) fn queue_sprite_cmd(&mut self, cmd: DrawSpriteCmd<'_>) -> Result<()> {
        let order = self.next_order();
        let (uv, size_px) = match (cmd.uv, cmd.size_px, cmd.frame) {
            (Some(uv), Some(sz), _) => (uv, Some((sz.0.round() as u32, sz.1.round() as u32))),
            (_, _, Some(frame_name)) => {
                let (uv, sz) = frame_uv(&mut self.sprite_atlases, cmd.texture, frame_name)?;
                (uv, Some(sz))
            }
            (uv, sz, None) => (
                uv.unwrap_or(FULL_UV),
                sz.map(|s| (s.0.round() as u32, s.1.round() as u32)),
            ),
        };
        let texture_id = self.texture_id_for(cmd.texture);
        let normal_texture_id = cmd
            .normal_texture
            .filter(|s| !s.is_empty())
            .map(|s| self.texture_id_for(s));
        let clip_rect = self.current_clip();
        self.queue_list.push(QueuedSprite {
            texture_id,
            world: cmd.pos,
            size_world: None,
            size_px,
            uv,
            rotation: cmd.rotation as f32,
            color: cmd.color,
            z_index: cmd.z_index,
            order,
            clip_rect,
            blend_mode: cmd.blend_mode,
            layer: cmd.layer,
            depth_offset: cmd.depth_offset,
            y_sort: cmd.y_sort,
            alpha_cutoff: cmd.alpha_cutoff,
            shader: cmd.shader.filter(|s| !s.is_empty()).map(str::to_string),
            normal_texture_id,
        });
        Ok(())
    }

    pub(crate) fn queue_sprite_tinted(
        &mut self,
        texture: &str,
        frame: Option<&str>,
        world: (f64, f64),
        rotation: f32,
        z_index: i32,
        color: [u8; 4],
    ) -> Result<()> {
        let mut cmd = DrawSpriteCmd::new(texture, world);
        cmd.frame = frame;
        cmd.rotation = rotation as f64;
        cmd.z_index = z_index;
        cmd.color = color;
        self.queue_sprite_cmd(cmd)
    }

    pub(crate) fn queue_sprite_uv(&mut self, cmd: DrawSpriteCmd<'_>) -> Result<()> {
        let (Some(uv), Some(size_px)) = (cmd.uv, cmd.size_px) else {
            return Ok(());
        };
        let order = self.next_order();
        let texture_id = self.texture_id_for(cmd.texture);
        let clip_rect = self.current_clip();
        self.queue_list.push(QueuedSprite {
            texture_id,
            world: cmd.pos,
            size_world: None,
            size_px: Some((size_px.0.round() as u32, size_px.1.round() as u32)),
            uv,
            rotation: cmd.rotation as f32,
            color: cmd.color,
            z_index: cmd.z_index,
            order,
            clip_rect,
            blend_mode: crate::BlendMode::Normal,
            layer: RenderLayer::World,
            depth_offset: 0.0,
            y_sort: false,
            alpha_cutoff: 0.01,
            shader: None,
            normal_texture_id: None,
        });
        Ok(())
    }

    /// Encode the full 3-stage frame: World Pass -> PostProcessPass -> UI Overlay Pass.
    pub(crate) fn encode_frame(
        &mut self,
        post: &mut PostProcessPass,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
    ) -> wgpu::CommandBuffer {
        let env = self.env.clone();
        let has_lights = !self.point_lights.is_empty() || !self.dir_lights.is_empty();
        let desired_scene = PostProcessPass::desired_scene_size(target_size, &env);
        let light_resized = self.lighting.ensure_size(&self.device, desired_scene);
        let scene_size = post.ensure_scene_target(
            &self.device,
            target_size,
            &env,
            self.lighting.light_view(),
            light_resized,
        );
        post.write_uniforms(&self.queue, target_size, &env, has_lights);
        self.shader_cache
            .write_uniforms(&self.queue, env.time, scene_size);

        let batches = self.build(scene_size);
        let mut world_batches: Vec<&SpriteBatch> = Vec::new();
        let mut ui_batches: Vec<&SpriteBatch> = Vec::new();
        for batch in &batches {
            if !env.dither_ui && batch.layer == RenderLayer::UiOverlay {
                ui_batches.push(batch);
            } else {
                world_batches.push(batch);
            }
        }

        let mut encoder = self.device.create_command_encoder(&Default::default());
        encode_pass(
            &mut encoder,
            self,
            &world_batches,
            post.scene_view(),
            Some(post.depth_view()),
            true,
        );
        if has_lights {
            encode_normal_pass(
                &mut encoder,
                self,
                &world_batches,
                self.lighting.normal_view(),
                post.depth_view(),
            );
            self.lighting.write_uniforms(
                &self.queue,
                &crate::lighting::LightFrame {
                    cam: self.cam,
                    zoom: self.zoom,
                    scene_size,
                    env: &env,
                    points: &self.point_lights,
                    dirs: &self.dir_lights,
                    occluders: &self.occluders,
                },
            );
            self.lighting.encode(&mut encoder);
        }
        post.encode(&mut encoder, target_view);
        if !ui_batches.is_empty() {
            encode_pass(&mut encoder, self, &ui_batches, target_view, None, false);
        }
        encoder.finish()
    }

    pub(crate) fn queue_rect(&mut self, world: (f64, f64), size: (f64, f64), color: [u8; 4]) {
        self.queue_rect_layered(world, size, color, 0);
    }

    fn ensure_white_1x1(&mut self) -> u32 {
        let key = "__pite_white_1x1";
        if !self.baked.contains_key(key) {
            self.baked.insert(
                key.to_string(),
                text::BakedText {
                    rgba: vec![255, 255, 255, 255],
                    w: 1,
                    h: 1,
                },
            );
        }
        self.texture_id_for(key)
    }

    pub(crate) fn queue_rect_layered(
        &mut self,
        world: (f64, f64),
        size: (f64, f64),
        color: [u8; 4],
        z_index: i32,
    ) {
        let texture_id = self.ensure_white_1x1();
        let order = self.next_order();
        let clip_rect = self.current_clip();
        self.queue_list.push(QueuedSprite {
            size_world: Some((size.0.max(1.0), size.1.max(1.0))),
            color,
            clip_rect,
            ..QueuedSprite::plain(texture_id, world, z_index, order)
        });
    }

    pub(crate) fn queue_line_layered(
        &mut self,
        from: (f64, f64),
        to: (f64, f64),
        color: [u8; 4],
        thickness: f64,
        z_index: i32,
    ) {
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let len = (dx * dx + dy * dy).sqrt();
        let mid = ((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        let texture_id = self.ensure_white_1x1();
        let order = self.next_order();
        let clip_rect = self.current_clip();
        self.queue_list.push(QueuedSprite {
            size_world: Some((len.max(1.0), thickness.max(1.0))),
            rotation: dy.atan2(dx) as f32,
            color,
            clip_rect,
            ..QueuedSprite::plain(texture_id, mid, z_index, order)
        });
    }

    pub(crate) fn draw_text_queued(
        &mut self,
        text: &str,
        world: (f64, f64),
        size: f32,
        color: [u8; 4],
    ) {
        self.draw_text_queued_layered(text, world, size, color, 0);
    }

    pub(crate) fn draw_text_queued_layered(
        &mut self,
        text: &str,
        world: (f64, f64),
        size: f32,
        color: [u8; 4],
        z_index: i32,
    ) {
        self.draw_text_queued_font(text, world, size, color, None, z_index);
    }

    pub(crate) fn set_default_font(&mut self, font_path: Option<&str>) {
        self.default_font = font_path.filter(|s| !s.is_empty()).map(str::to_string);
    }

    pub(crate) fn draw_text_queued_font(
        &mut self,
        text: &str,
        world: (f64, f64),
        size: f32,
        color: [u8; 4],
        font: Option<&str>,
        z_index: i32,
    ) {
        if text.is_empty() {
            return;
        }
        let mut chain: Vec<String> = Vec::new();
        if let Some(p) = font.filter(|s| !s.is_empty()) {
            chain.push(p.to_string());
        }
        if let Some(d) = self.default_font.as_deref().filter(|s| !s.is_empty()) {
            if !chain.iter().any(|c| c == d) {
                chain.push(d.to_string());
            }
        }
        let chain_key = chain.join("|");
        let px = ((size as f64 * self.zoom).round().max(1.0)) as u32;
        let key = text::glyph_cache_key_for_font(text, px, color, Some(&chain_key));
        if !self.baked.contains_key(&key) {
            let chain_refs: Vec<&str> = chain.iter().map(String::as_str).collect();
            let baked = self
                .atlas
                .bake_with_chain(text, px as f32, color, &chain_refs);
            self.baked.insert(key.clone(), baked);
            text::lru_touch(&mut self.baked_order, &key, 64);
            while self.baked_order.len() > 64 {
                if let Some(old) = self.baked_order.pop_front() {
                    self.baked.remove(&old);
                    if let Some(slot) = self.texture_lookup.remove(&old) {
                        self.textures[slot as usize] = None;
                        self.free_slots.push(slot);
                    }
                }
            }
        }
        let texture_id = self.texture_id_for(&key);
        let order = self.next_order();
        let clip_rect = self.current_clip();
        self.queue_list.push(QueuedSprite {
            clip_rect,
            ..QueuedSprite::plain(texture_id, world, z_index, order)
        });
    }

    /// Drain the queue, resolve every queued texture once, and build the
    /// batches ordered by (z_index, order) for a `size`-sized target.
    pub(crate) fn build(&mut self, size: (u32, u32)) -> Vec<SpriteBatch> {
        const TEXTURE_IDLE_TTL_FRAMES: u64 = 300;
        self.order_counter = 0;
        let sprites = std::mem::take(&mut self.queue_list);
        let (batches, instances) =
            build_groups(sprites, &self.texture_sizes, self.cam, self.zoom, size);
        self.upload_instances(&instances);
        self.evict_unused_textures(TEXTURE_IDLE_TTL_FRAMES);
        self.frame_index = self.frame_index.saturating_add(1);
        batches
    }

    fn evict_unused_textures(&mut self, max_idle_frames: u64) {
        let expired = collect_expired_texture_keys(
            &self.texture_last_used,
            self.frame_index,
            max_idle_frames,
        );
        for key in expired {
            self.texture_last_used.remove(&key);
            if let Some(slot) = self.texture_lookup.remove(&key) {
                self.textures[slot as usize] = None;
                self.free_slots.push(slot);
            }
        }
    }

    pub(crate) fn reload_asset(&mut self, path: &str) {
        self.shader_cache.invalidate(path);
        if let Some(&id) = self.texture_lookup.get(path) {
            let tex = self.load_texture(path);
            let size = (tex.w, tex.h);
            self.textures[id as usize] = Some(tex);
            self.texture_sizes[id as usize] = size;
        }
        self.atlas.invalidate_font(path);
        if path.ends_with(".ttf") || path.ends_with(".otf") {
            self.baked.clear();
            self.baked_order.clear();
        }
        self.sprite_atlases.remove(path);
        let path_obj = std::path::Path::new(path);
        if let Some(stem) = path_obj.file_stem().and_then(|s| s.to_str()) {
            let pure_stem = stem.strip_suffix(".atlas").unwrap_or(stem);
            self.sprite_atlases.retain(|k, _| !k.contains(pure_stem));
            for (key, &id) in &self.texture_lookup {
                if key.contains(pure_stem) {
                    let tex = self.load_texture(key);
                    let size = (tex.w, tex.h);
                    self.textures[id as usize] = Some(tex);
                    self.texture_sizes[id as usize] = size;
                }
            }
        }
    }

    pub(crate) fn clear_asset_cache(&mut self) {
        self.textures.clear();
        self.texture_sizes.clear();
        self.texture_lookup.clear();
        self.texture_last_used.clear();
        self.free_slots.clear();
        self.sprite_atlases.clear();
    }
}

fn collect_expired_texture_keys(
    last_used: &std::collections::HashMap<String, u64>,
    frame_index: u64,
    max_idle_frames: u64,
) -> Vec<String> {
    last_used
        .iter()
        .filter(|(key, &used_at)| {
            key.as_str() != "__white__"
                && !key.starts_with("text\0")
                && frame_index.saturating_sub(used_at) >= max_idle_frames
        })
        .map(|(key, _)| key.clone())
        .collect()
}
