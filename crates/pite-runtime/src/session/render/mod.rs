// SPDX-License-Identifier: MIT OR Apache-2.0
//! Submits visible scene nodes to `Renderer2D` in tree order.

mod extract;
mod helpers;

use anyhow::Result;
use pite_core::{global_position, NodeSchemaRegistry, PropValue};
use pite_render::Renderer2D;

use super::GameSession;
use extract::{collect_draws, DrawCtx};
use helpers::{image_dimensions_vfs, submit_lights_and_occluders, submit_sized_sprite};

#[cfg(test)]
pub(crate) use extract::extract_draw;
pub(crate) use extract::NodeDraw;
pub(crate) use helpers::resolve_normal_for_path;

impl GameSession {
    pub fn draw_into(&mut self, r: &mut dyn Renderer2D) -> Result<()> {
        if !self.dirty_assets.is_empty() {
            for p in self.dirty_assets.drain() {
                self.atlas_cache.remove(&p);
                r.reload_asset(&p.to_string_lossy());
            }
            self.tilemap_cache.clear();
        }
        let (cam, _) = self.camera_view();
        r.set_camera(cam, self.effective_zoom());
        let manifest = self
            .project_dir
            .as_deref()
            .and_then(|dir| pite_project::load_manifest(dir).ok());
        let env = self.build_render_environment(manifest.as_ref());
        r.set_environment(&env);
        let default_font = manifest
            .map(|m| m.project.default_font)
            .filter(|s| !s.is_empty())
            .map(|f| self.resolve_path(&f).to_string_lossy().into_owned());
        r.set_default_font(default_font.as_deref());

        // One walk: every renderable node becomes a NodeDraw, drawn in tree
        // order (matching Godot's z-order — reorder the tree to reorder draws).
        let schemas = self.schemas.clone();
        let elapsed = self.elapsed_time;
        let draws: Vec<NodeDraw> = self.host.with_tree(|tree| {
            let mut out = Vec::new();
            if let Some(root) = tree.root() {
                let ctx = DrawCtx {
                    cam,
                    elapsed,
                    offset: (0.0, 0.0),
                    layer: pite_render::RenderLayer::World,
                };
                collect_draws(&schemas, tree, root, ctx, &mut out);
            }
            out
        });

        for draw in draws {
            self.draw_node_item(r, draw, cam)?;
        }
        let resolve_tex = |raw: &str| self.resolve_path(raw).to_string_lossy().into_owned();
        self.host.with_tree(|tree| {
            self.particle_manager
                .draw(r, tree, &resolve_tex, pite_render::RenderLayer::World)?;
            submit_lights_and_occluders(r, tree);
            Ok::<_, anyhow::Error>(())
        })?;
        self.draw_custom_scripts(r, &schemas)
    }

    fn build_render_environment(
        &self,
        manifest: Option<&pite_project::PiteManifest>,
    ) -> pite_render::RenderEnvironment {
        let mut env = pite_render::RenderEnvironment::default();
        if let Some(m) = manifest {
            env.virtual_size = (
                m.project.window_width.max(1),
                m.project.window_height.max(1),
            );
            env.stretch_mode = match m.render.stretch_mode {
                pite_project::StretchMode::Disabled => pite_render::StretchMode::Disabled,
                pite_project::StretchMode::CanvasItems => pite_render::StretchMode::CanvasItems,
                pite_project::StretchMode::Viewport => pite_render::StretchMode::Viewport,
            };
            env.pixel_snap = m.render.pixel_snap;
            env.dither_mode = match m.render.dither_mode {
                pite_project::DitherMode::None => pite_render::DitherMode::None,
                pite_project::DitherMode::Bayer4 => pite_render::DitherMode::Bayer4,
                pite_project::DitherMode::Bayer8 => pite_render::DitherMode::Bayer8,
            };
            env.dither_strength = m.render.dither_strength;
            env.dither_levels = m.render.dither_levels;
            env.dither_ui = m.render.dither_ui;
            env.bloom_intensity = m.render.bloom_intensity;
            env.vignette = m.render.vignette;
            env.crt = m.render.crt;
            env.ambient_color = m.render.ambient_color;
        }
        self.host.with_tree(|tree| {
            let Some(node) = tree.iter().find(|n| {
                n.type_name == "WorldEnvironment2D" && n.props.get_bool("enabled").unwrap_or(true)
            }) else {
                return;
            };
            if let Some(c) = node
                .props
                .get("ambient_color")
                .and_then(PropValue::as_color)
            {
                env.ambient_color = [c.r, c.g, c.b, c.a];
            }
            if let Some(mode) = node.props.get_str("dither_mode") {
                env.dither_mode = match mode {
                    "bayer4" => pite_render::DitherMode::Bayer4,
                    "bayer8" => pite_render::DitherMode::Bayer8,
                    _ => pite_render::DitherMode::None,
                };
            }
            if let Some(v) = node.props.get_f64("dither_strength") {
                env.dither_strength = v as f32;
            }
            if let Some(v) = node.props.get("dither_levels").and_then(PropValue::as_i64) {
                env.dither_levels = v.max(2) as u32;
            }
            if let Some(v) = node.props.get_bool("dither_ui") {
                env.dither_ui = v;
            }
            if let Some(v) = node.props.get_f64("bloom_intensity") {
                env.bloom_intensity = v as f32;
            }
            if let Some(v) = node.props.get_f64("vignette") {
                env.vignette = v as f32;
            }
            if let Some(v) = node.props.get_f64("crt") {
                env.crt = v as f32;
            }
        });
        env
    }

    fn draw_node_item(
        &mut self,
        r: &mut dyn Renderer2D,
        draw: NodeDraw,
        cam: (f64, f64),
    ) -> Result<()> {
        match draw {
            NodeDraw::Sprite {
                id,
                texture,
                atlas,
                frame,
                pos,
                rotation,
                modulate,
                blend_mode,
                layer,
                shader,
                size,
                size_mode,
                use_texture_normal,
                z_index,
                y_sort,
            } => {
                let has_texture = !texture.is_empty();
                let atlas = atlas.filter(|s| !s.is_empty());
                let frame = frame.filter(|s| !s.is_empty());
                let resolved_shader = shader
                    .as_deref()
                    .map(|s| self.resolve_path(s).to_string_lossy().into_owned());
                if has_texture && atlas.is_some() {
                    anyhow::bail!("node {id}: 	exture and tlas are mutually exclusive");
                }
                match (atlas, frame) {
                    (Some(atlas), Some(frame)) => {
                        let sidecar = self.resolve_path(&atlas);
                        let sheet = pite_render::atlas::sheet_for_sidecar(&sidecar);
                        let resolved_normal = resolve_normal_for_path(&sheet, use_texture_normal);
                        let frame_info = self
                            .cached_atlas(&id, &sidecar)
                            .and_then(|a| a.frame(&frame).ok().map(|f| (f.uv(a.size), (f.w, f.h))));
                        let sheet_str = sheet.to_string_lossy();
                        let mut cmd = pite_render::DrawSpriteCmd::new(&sheet_str, pos);
                        cmd.frame = Some(&frame);
                        cmd.rotation = rotation as f64;
                        cmd.z_index = z_index;
                        cmd.y_sort = y_sort;
                        cmd.color = modulate;
                        cmd.blend_mode = blend_mode;
                        cmd.layer = layer;
                        cmd.shader = resolved_shader.as_deref();
                        cmd.normal_texture = resolved_normal.as_deref();
                        submit_sized_sprite(
                            r,
                            cmd,
                            frame_info.map(|(_, sz)| sz),
                            frame_info.map(|(uv, _)| uv),
                            size,
                            &size_mode,
                        )?;
                    }
                    (Some(_), None) => anyhow::bail!("node {id}: tlas requires a rame"),
                    (None, Some(_)) => anyhow::bail!("node {id}: rame requires an tlas"),
                    (None, None) if has_texture => {
                        let resolved = self.resolve_path(&texture);
                        let resolved_normal =
                            resolve_normal_for_path(&resolved, use_texture_normal);
                        let native_px = (size_mode != "auto" && size.0 > 0.0 && size.1 > 0.0)
                            .then(|| image_dimensions_vfs(&resolved))
                            .flatten();
                        let tex_str = resolved.to_string_lossy();
                        let mut cmd = pite_render::DrawSpriteCmd::new(&tex_str, pos);
                        cmd.rotation = rotation as f64;
                        cmd.z_index = z_index;
                        cmd.y_sort = y_sort;
                        cmd.color = modulate;
                        cmd.blend_mode = blend_mode;
                        cmd.layer = layer;
                        cmd.shader = resolved_shader.as_deref();
                        cmd.normal_texture = resolved_normal.as_deref();
                        submit_sized_sprite(r, cmd, native_px, None, size, &size_mode)?;
                    }
                    (None, None) => {}
                }
            }
            NodeDraw::SpriteStack {
                id,
                atlas,
                stack,
                pos,
                rotation,
                layer_spacing,
                ao_strength,
                alpha_cutoff,
                modulate,
                blend_mode,
                use_texture_normal,
                z_index,
                y_sort,
            } => {
                if atlas.is_empty() {
                    return Ok(());
                }
                let sidecar = self.resolve_path(&atlas);
                let Some(atlas_obj) = self.cached_atlas(&id, &sidecar) else {
                    return Ok(());
                };
                let stack_name = if !stack.is_empty() {
                    Some(stack.as_str())
                } else {
                    atlas_obj.stack_names().into_iter().next()
                };
                if let Some(st) = stack_name.and_then(|n| atlas_obj.stack(n).ok()) {
                    let count = st.frames.len();
                    if count > 0 {
                        let sheet = pite_render::atlas::sheet_for_sidecar(&sidecar);
                        let resolved_normal = resolve_normal_for_path(&sheet, use_texture_normal);
                        let sheet_str = sheet.to_string_lossy().into_owned();
                        for (i, frame_name) in st.frames.iter().enumerate() {
                            let frac = if count > 1 {
                                i as f64 / (count - 1) as f64
                            } else {
                                1.0
                            };
                            let ao = (1.0 - ao_strength * (1.0 - frac)).clamp(0.0, 1.0);
                            let slice_color = [
                                (modulate[0] as f64 * ao).round() as u8,
                                (modulate[1] as f64 * ao).round() as u8,
                                (modulate[2] as f64 * ao).round() as u8,
                                modulate[3],
                            ];
                            let slice_pos = (pos.0, pos.1 - (i as f64) * layer_spacing);
                            let mut cmd = pite_render::DrawSpriteCmd::new(&sheet_str, slice_pos);
                            cmd.frame = Some(frame_name);
                            cmd.rotation = rotation as f64;
                            cmd.z_index = z_index;
                            cmd.depth_offset = -(i as f32) * 1e-6;
                            cmd.y_sort = y_sort;
                            cmd.alpha_cutoff = alpha_cutoff;
                            cmd.color = slice_color;
                            cmd.blend_mode = blend_mode;
                            cmd.normal_texture = resolved_normal.as_deref();
                            r.submit_sprite(cmd)?;
                        }
                    }
                }
            }
            NodeDraw::AnimatedSprite {
                id,
                atlas,
                animation,
                frame,
                pos,
                rotation,
                modulate,
                size,
                size_mode,
                use_texture_normal,
                z_index,
                y_sort,
            } => {
                if atlas.is_empty() {
                    return Ok(());
                }
                let sidecar = self.resolve_path(&atlas);
                let Some(atlas_obj) = self.cached_atlas(&id, &sidecar) else {
                    return Ok(());
                };
                let anim_name = if !animation.is_empty() {
                    Some(animation.as_str())
                } else {
                    atlas_obj.animation_names().into_iter().next()
                };
                if let Some(anim) = anim_name.and_then(|n| atlas_obj.animation(n).ok()) {
                    if !anim.frames.is_empty() {
                        let idx = (frame.max(0) as usize) % anim.frames.len();
                        let frame_name = anim.frames[idx].clone();
                        let frame_info = atlas_obj
                            .frame(&frame_name)
                            .ok()
                            .map(|f| (f.uv(atlas_obj.size), (f.w, f.h)));
                        let sheet = pite_render::atlas::sheet_for_sidecar(&sidecar);
                        let resolved_normal = resolve_normal_for_path(&sheet, use_texture_normal);
                        let sheet_str = sheet.to_string_lossy();
                        let mut cmd = pite_render::DrawSpriteCmd::new(&sheet_str, pos);
                        cmd.frame = Some(&frame_name);
                        cmd.rotation = rotation as f64;
                        cmd.z_index = z_index;
                        cmd.y_sort = y_sort;
                        cmd.color = modulate;
                        cmd.normal_texture = resolved_normal.as_deref();
                        submit_sized_sprite(
                            r,
                            cmd,
                            frame_info.map(|(_, sz)| sz),
                            frame_info.map(|(uv, _)| uv),
                            size,
                            &size_mode,
                        )?;
                    }
                }
            }
            NodeDraw::Text {
                text,
                size,
                font,
                color,
                pos,
                extent: (w, h),
                z_index,
            } => {
                let resolved = font
                    .as_deref()
                    .map(|f| self.resolve_path(f).to_string_lossy().into_owned());
                let center = (pos.0 + w * 0.5, pos.1 + h * 0.5);
                r.draw_text_font(&text, center, size, color, resolved.as_deref(), z_index)?;
            }
            NodeDraw::PushClip(rect) => r.push_clip_rect(rect),
            NodeDraw::PopClip => r.pop_clip_rect(),
            NodeDraw::Button {
                text,
                size,
                font,
                color,
                pos,
                extent: (w, h),
                z_index,
            } => {
                let center = (pos.0 + w * 0.5, pos.1 + h * 0.5);
                r.draw_rect_layered(center, (w, h), color, z_index)?;
                if !text.is_empty() {
                    let resolved = font
                        .as_deref()
                        .map(|f| self.resolve_path(f).to_string_lossy().into_owned());
                    r.draw_text_font(
                        &text,
                        center,
                        size,
                        [255, 255, 255, 255],
                        resolved.as_deref(),
                        z_index,
                    )?;
                }
            }
            NodeDraw::TileMap {
                id,
                pos,
                use_texture_normal,
                z_index,
                y_sort,
            } => {
                self.draw_tilemap(
                    r,
                    super::render_tilemap::TileMapDraw {
                        id: &id,
                        pos,
                        use_texture_normal,
                        z_index,
                        y_sort,
                        cam,
                    },
                )?;
            }
        }
        Ok(())
    }

    fn draw_custom_scripts(
        &mut self,
        r: &mut dyn Renderer2D,
        schemas: &NodeSchemaRegistry,
    ) -> Result<()> {
        let draw_targets: Vec<(usize, (f64, f64), i32)> = self.host.with_tree(|tree| {
            self.instances
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.has_draw && !slot.errored)
                .filter_map(|(idx, slot)| {
                    let node = tree.get(&slot.id)?;
                    if matches!(node.props.get("visible"), Some(PropValue::Bool(false))) {
                        return None;
                    }
                    let origin = if schemas.is_subtype_of(&node.type_name, "Node2D") {
                        global_position(tree, &node.id)
                    } else {
                        (0.0, 0.0)
                    };
                    let z_index = node.props.get_i64("z_index").unwrap_or(0) as i32;
                    Some((idx, origin, z_index))
                })
                .collect()
        });

        let mut custom_draws = Vec::new();
        for (idx, origin, z_index) in draw_targets {
            let slot = &mut self.instances[idx];
            match slot.backend.call_draw(origin, z_index) {
                Ok(cmds) => custom_draws.extend(cmds),
                Err(e) => {
                    tracing::error!(node = %slot.id, "_draw error: {e:#}");
                    slot.errored = true;
                    if self.pause_on_error && self.last_error.is_none() {
                        self.last_error = slot.backend.last_script_error();
                    }
                }
            }
        }

        for cmd in custom_draws {
            match cmd {
                pite_script::DrawCommand::Rect {
                    pos,
                    size,
                    color,
                    z_index,
                } => r.draw_rect_layered(pos, size, color, z_index)?,
                pite_script::DrawCommand::Line {
                    from,
                    to,
                    color,
                    thickness,
                    z_index,
                } => r.draw_line_layered(from, to, color, thickness, z_index)?,
                pite_script::DrawCommand::Text {
                    text,
                    pos,
                    size,
                    color,
                    z_index,
                } => r.draw_text_layered(&text, pos, size, color, z_index)?,
                pite_script::DrawCommand::Sprite {
                    texture,
                    pos,
                    rotation,
                    z_index,
                } => {
                    let resolved = self.resolve_path(&texture);
                    r.draw_sprite_layered(
                        &resolved.to_string_lossy(),
                        None,
                        pos,
                        rotation,
                        z_index,
                    )?;
                }
            }
        }
        Ok(())
    }
}
