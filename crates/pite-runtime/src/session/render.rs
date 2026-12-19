// SPDX-License-Identifier: MIT OR Apache-2.0
//! Submits visible scene nodes to `Renderer2D` in tree order.

use anyhow::Result;
use pite_core::{global_position, global_transform, Node, NodeSchemaRegistry, NodeTree, PropValue};
use pite_render::Renderer2D;

use super::GameSession;

/// Which draw call a node type produces. `draw_into` walks the tree once
/// through this, rather than three separate `filter(type_name == ...)`
/// passes. Adding a renderable type = one new arm here, no new loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderRole {
    Sprite,
    SpriteStack,
    AnimatedSprite,
    Label,
    Button,
    TileMap,
}

pub(crate) fn render_role_in(schemas: &NodeSchemaRegistry, type_name: &str) -> Option<RenderRole> {
    for ancestor in schemas.inheritance_chain(type_name) {
        match ancestor {
            "Sprite2D" => return Some(RenderRole::Sprite),
            "SpriteStack2D" => return Some(RenderRole::SpriteStack),
            "AnimatedSprite2D" => return Some(RenderRole::AnimatedSprite),
            "Label" => return Some(RenderRole::Label),
            "Button" => return Some(RenderRole::Button),
            "TileMap2D" => return Some(RenderRole::TileMap),
            _ => {}
        }
    }
    None
}

/// One node's renderable payload, resolved under the tree lock and drawn
/// after it's released.
pub(crate) enum NodeDraw {
    Sprite {
        id: String,
        texture: String,
        atlas: Option<String>,
        frame: Option<String>,
        pos: (f64, f64),
        rotation: f32,
        modulate: [u8; 4],
        blend_mode: pite_render::BlendMode,
        layer: pite_render::RenderLayer,
        shader: Option<String>,
        size: (f64, f64),
        size_mode: String,
        use_texture_normal: bool,
        z_index: i32,
        y_sort: bool,
    },
    SpriteStack {
        id: String,
        atlas: String,
        stack: String,
        pos: (f64, f64),
        rotation: f32,
        layer_spacing: f64,
        ao_strength: f64,
        alpha_cutoff: f32,
        modulate: [u8; 4],
        blend_mode: pite_render::BlendMode,
        use_texture_normal: bool,
        z_index: i32,
        y_sort: bool,
    },
    AnimatedSprite {
        id: String,
        atlas: String,
        animation: String,
        frame: i64,
        pos: (f64, f64),
        rotation: f32,
        modulate: [u8; 4],
        size: (f64, f64),
        size_mode: String,
        use_texture_normal: bool,
        z_index: i32,
        y_sort: bool,
    },
    Text {
        text: String,
        size: f32,
        font: Option<String>,
        color: [u8; 4],
        pos: (f64, f64),
        extent: (f64, f64),
        z_index: i32,
    },
    PushClip([f64; 4]),
    PopClip,
    Button {
        text: String,
        size: f32,
        font: Option<String>,
        color: [u8; 4],
        pos: (f64, f64),
        extent: (f64, f64),
        z_index: i32,
    },
    TileMap {
        id: String,
        pos: (f64, f64),
        use_texture_normal: bool,
        z_index: i32,
        y_sort: bool,
    },
}

pub(crate) fn extract_draw(
    schemas: &NodeSchemaRegistry,
    node: &Node,
    tree: &NodeTree,
) -> Option<NodeDraw> {
    let role = render_role_in(schemas, &node.type_name)?;
    let (pos, rotation_f64) = global_transform(tree, &node.id);
    let rotation = rotation_f64 as f32;
    let z_index = node.props.get_i64("z_index").unwrap_or(0) as i32;
    let non_empty_str = |key: &str| {
        node.props
            .get_str(key)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let color_or = |key: &str, default: [u8; 4]| {
        node.props
            .get_color(key)
            .map(pite_core::Color::to_array)
            .unwrap_or(default)
    };
    let y_sort = node.props.get_bool("y_sort").unwrap_or(false);
    let use_texture_normal = node.props.get_bool("use_texture_normal").unwrap_or(true);
    let size_prop = node.props.get_vec2("size").unwrap_or((0.0, 0.0));
    let size_mode = node
        .props
        .get_str("size_mode")
        .unwrap_or("auto")
        .to_string();
    let parse_blend = |s: Option<&str>| match s {
        Some("additive") => pite_render::BlendMode::Additive,
        Some("multiply") => pite_render::BlendMode::Multiply,
        Some("screen") => pite_render::BlendMode::Screen,
        _ => pite_render::BlendMode::Normal,
    };
    match role {
        RenderRole::Sprite => Some(NodeDraw::Sprite {
            id: node.id.to_string(),
            texture: non_empty_str("texture").unwrap_or_default(),
            atlas: non_empty_str("atlas"),
            frame: non_empty_str("frame"),
            pos,
            rotation,
            modulate: color_or("modulate", [255, 255, 255, 255]),
            blend_mode: parse_blend(node.props.get_str("blend_mode")),
            layer: pite_render::RenderLayer::World,
            shader: non_empty_str("shader"),
            size: size_prop,
            size_mode,
            use_texture_normal,
            z_index,
            y_sort,
        }),
        RenderRole::SpriteStack => Some(NodeDraw::SpriteStack {
            id: node.id.to_string(),
            atlas: non_empty_str("atlas").unwrap_or_default(),
            stack: non_empty_str("stack").unwrap_or_default(),
            pos,
            rotation,
            layer_spacing: node.props.get_f64("layer_spacing").unwrap_or(1.0),
            ao_strength: node
                .props
                .get_f64("ao_strength")
                .unwrap_or(0.25)
                .clamp(0.0, 1.0),
            alpha_cutoff: node
                .props
                .get_f64("alpha_cutoff")
                .unwrap_or(0.5)
                .clamp(0.0, 1.0) as f32,
            modulate: color_or("modulate", [255, 255, 255, 255]),
            blend_mode: parse_blend(node.props.get_str("blend_mode")),
            use_texture_normal,
            z_index,
            y_sort,
        }),
        RenderRole::AnimatedSprite => Some(NodeDraw::AnimatedSprite {
            id: node.id.to_string(),
            atlas: non_empty_str("atlas").unwrap_or_default(),
            animation: non_empty_str("animation").unwrap_or_default(),
            frame: node.props.get_i64("frame").unwrap_or(0),
            pos,
            rotation,
            modulate: color_or("modulate", [255, 255, 255, 255]),
            size: size_prop,
            size_mode,
            use_texture_normal,
            z_index,
            y_sort,
        }),
        RenderRole::Label => {
            let text = non_empty_str("text")?;
            Some(NodeDraw::Text {
                text,
                size: node.props.get_f64("font_size").unwrap_or(16.0) as f32,
                font: non_empty_str("font"),
                color: color_or("color", [255, 255, 255, 255]),
                pos,
                extent: node.props.get_vec2("size").unwrap_or((100.0, 40.0)),
                z_index,
            })
        }
        RenderRole::Button => Some(NodeDraw::Button {
            text: node.props.get_str("text").unwrap_or_default().to_string(),
            size: node.props.get_f64("font_size").unwrap_or(16.0) as f32,
            font: non_empty_str("font"),
            color: color_or("color", [51, 65, 85, 255]),
            pos,
            extent: button_size(node),
            z_index,
        }),
        RenderRole::TileMap => Some(NodeDraw::TileMap {
            id: node.id.to_string(),
            pos,
            use_texture_normal,
            z_index,
            y_sort,
        }),
    }
}

pub(crate) fn button_size(node: &pite_core::Node) -> (f64, f64) {
    match node.props.get("size") {
        Some(PropValue::Vec2(w, h)) => (*w, *h),
        _ => (120.0, 40.0),
    }
}

#[derive(Clone, Copy)]
struct DrawCtx {
    cam: (f64, f64),
    elapsed: f64,
    offset: (f64, f64),
    layer: pite_render::RenderLayer,
}

fn apply_ctx(mut draw: NodeDraw, ctx: DrawCtx) -> NodeDraw {
    match &mut draw {
        NodeDraw::Sprite { pos, layer, .. } => {
            pos.0 += ctx.offset.0;
            pos.1 += ctx.offset.1;
            *layer = ctx.layer;
        }
        NodeDraw::SpriteStack { pos, .. }
        | NodeDraw::AnimatedSprite { pos, .. }
        | NodeDraw::Text { pos, .. }
        | NodeDraw::Button { pos, .. }
        | NodeDraw::TileMap { pos, .. } => {
            pos.0 += ctx.offset.0;
            pos.1 += ctx.offset.1;
        }
        NodeDraw::PushClip(_) | NodeDraw::PopClip => {}
    }
    draw
}

fn collect_draws(
    schemas: &NodeSchemaRegistry,
    tree: &pite_core::NodeTree,
    id: &pite_core::NodeId,
    ctx: DrawCtx,
    out: &mut Vec<NodeDraw>,
) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let mut child_ctx = ctx;
    if node.type_name == "CanvasLayer" {
        let layer_num = node.props.get_i64("layer").unwrap_or(1);
        let follow = node.props.get_bool("follow_viewport").unwrap_or(false);
        let off = node.props.get_vec2("offset").unwrap_or((0.0, 0.0));
        child_ctx.layer = if layer_num >= 0 {
            pite_render::RenderLayer::UiOverlay
        } else {
            pite_render::RenderLayer::World
        };
        if !follow {
            child_ctx.offset = (
                ctx.offset.0 + ctx.cam.0 + off.0,
                ctx.offset.1 + ctx.cam.1 + off.1,
            );
        } else {
            child_ctx.offset = (ctx.offset.0 + off.0, ctx.offset.1 + off.1);
        }
    } else if node.type_name == "Parallax2D" {
        let scale = node.props.get_vec2("scroll_scale").unwrap_or((0.5, 0.5));
        let auto = node.props.get_vec2("autoscroll").unwrap_or((0.0, 0.0));
        let repeat = node.props.get_vec2("repeat_size").unwrap_or((0.0, 0.0));
        let mut dx = ctx.cam.0 * (1.0 - scale.0) + auto.0 * ctx.elapsed;
        let mut dy = ctx.cam.1 * (1.0 - scale.1) + auto.1 * ctx.elapsed;
        if repeat.0 > 0.0 {
            dx = dx.rem_euclid(repeat.0);
        }
        if repeat.1 > 0.0 {
            dy = dy.rem_euclid(repeat.1);
        }
        child_ctx.offset = (ctx.offset.0 + dx, ctx.offset.1 + dy);
    }

    let is_scroll = node.type_name == "ScrollContainer";
    if is_scroll {
        let pos = pite_core::global_position(tree, id);
        let (w, h) = match node.props.get("size") {
            Some(PropValue::Vec2(w, h)) => (*w, *h),
            _ => (100.0, 40.0),
        };
        out.push(NodeDraw::PushClip([
            pos.0 + child_ctx.offset.0,
            pos.1 + child_ctx.offset.1,
            w,
            h,
        ]));
    }
    if let Some(draw) = extract_draw(schemas, node, tree) {
        out.push(apply_ctx(draw, child_ctx));
    }
    for cid in tree.children_of(id) {
        collect_draws(schemas, tree, &cid, child_ctx, out);
    }
    if is_scroll {
        out.push(NodeDraw::PopClip);
    }
}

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

pub(super) fn resolve_normal_for_path(path: &std::path::Path, use_normal: bool) -> Option<String> {
    if !use_normal {
        return None;
    }
    let cand = pite_core::normal_map_candidate(path)?;
    pite_core::vfs::is_file(&cand).then(|| cand.to_string_lossy().into_owned())
}

fn image_dimensions_vfs(path: &std::path::Path) -> Option<(u32, u32)> {
    let bytes = pite_core::vfs::read_bytes(path).ok()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.into_dimensions().ok()
}

fn submit_sized_sprite(
    r: &mut dyn Renderer2D,
    mut cmd: pite_render::DrawSpriteCmd<'_>,
    native_px: Option<(u32, u32)>,
    frame_uv: Option<[f32; 4]>,
    size: (f64, f64),
    size_mode: &str,
) -> Result<()> {
    if size_mode == "auto" || size.0 <= 0.0 || size.1 <= 0.0 {
        return r.submit_sprite(cmd);
    }
    match size_mode {
        "stretch" => {
            cmd.size_px = Some((size.0 as f32, size.1 as f32));
            r.submit_sprite(cmd)
        }
        "keep_aspect" => {
            let (nw, nh) = native_px.unwrap_or((size.0.max(1.0) as u32, size.1.max(1.0) as u32));
            let s = (size.0 / nw.max(1) as f64).min(size.1 / nh.max(1) as f64);
            cmd.size_px = Some(((nw as f64 * s) as f32, (nh as f64 * s) as f32));
            r.submit_sprite(cmd)
        }
        "tile" => {
            let (tw, th) = native_px
                .map(|(w, h)| (w.max(1) as f64, h.max(1) as f64))
                .unwrap_or((32.0, 32.0));
            let base_uv = frame_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]);
            let (sin_r, cos_r) = cmd.rotation.sin_cos();
            let cx = cmd.pos.0;
            let cy = cmd.pos.1;
            let start_x = -size.0 * 0.5;
            let start_y = -size.1 * 0.5;
            let mut y = 0.0;
            while y < size.1 - 1e-4 {
                let tile_h = (size.1 - y).min(th);
                let fy = (tile_h / th) as f32;
                let mut x = 0.0;
                while x < size.0 - 1e-4 {
                    let tile_w = (size.0 - x).min(tw);
                    let fx = (tile_w / tw) as f32;
                    let lx = start_x + x + tile_w * 0.5;
                    let ly = start_y + y + tile_h * 0.5;
                    let mut tile_cmd = cmd.clone();
                    tile_cmd.frame = None;
                    tile_cmd.pos = (cx + lx * cos_r - ly * sin_r, cy + lx * sin_r + ly * cos_r);
                    tile_cmd.size_px = Some((tile_w as f32, tile_h as f32));
                    tile_cmd.uv = Some([
                        base_uv[0],
                        base_uv[1],
                        base_uv[0] + (base_uv[2] - base_uv[0]) * fx,
                        base_uv[1] + (base_uv[3] - base_uv[1]) * fy,
                    ]);
                    r.submit_sprite(tile_cmd)?;
                    x += tw;
                }
                y += th;
            }
            Ok(())
        }
        _ => r.submit_sprite(cmd),
    }
}

fn submit_lights_and_occluders(r: &mut dyn Renderer2D, tree: &pite_core::NodeTree) {
    for node in tree.iter() {
        if !node.props.get_bool("enabled").unwrap_or(true) {
            continue;
        }
        match node.type_name.as_str() {
            "PointLight2D" => {
                let pos = global_position(tree, &node.id);
                let color = node
                    .props
                    .get_color("color")
                    .map(pite_core::Color::to_array)
                    .unwrap_or([255, 255, 255, 255]);
                r.submit_point_light(pite_render::PointLightCmd {
                    pos,
                    color,
                    energy: node.props.get_f64("energy").unwrap_or(1.0) as f32,
                    radius: node.props.get_f64("radius").unwrap_or(128.0) as f32,
                    shadow_enabled: node.props.get_bool("shadow_enabled").unwrap_or(false),
                    shadow_softness: node.props.get_f64("shadow_softness").unwrap_or(2.0) as f32,
                    light_mask: node.props.get_i64("light_mask").unwrap_or(1).max(0) as u32,
                });
            }
            "DirectionalLight2D" => {
                let color = node
                    .props
                    .get_color("color")
                    .map(pite_core::Color::to_array)
                    .unwrap_or([255, 255, 255, 255]);
                let dir = node.props.get_vec2("direction").unwrap_or((0.5, 0.866));
                r.submit_directional_light(pite_render::DirectionalLightCmd {
                    direction: (dir.0 as f32, dir.1 as f32),
                    color,
                    energy: node.props.get_f64("energy").unwrap_or(1.0) as f32,
                    light_mask: node.props.get_i64("light_mask").unwrap_or(1).max(0) as u32,
                });
            }
            "LightOccluder2D" => {
                let (pos, rot) = global_transform(tree, &node.id);
                let rotation = rot as f32;
                let shape = match node.props.get_str("shape").unwrap_or("box") {
                    "circle" => pite_render::OccluderShape::Circle(
                        node.props.get_f64("radius").unwrap_or(16.0) as f32,
                    ),
                    "capsule" => pite_render::OccluderShape::Capsule {
                        radius: node.props.get_f64("radius").unwrap_or(16.0) as f32,
                        height: node.props.get_f64("height").unwrap_or(32.0) as f32,
                    },
                    "polygon" => {
                        let pts = pite_core::nodes::light_occluder2d::parse_polygon_points(
                            node.props.get_str("points").unwrap_or(""),
                        )
                        .into_iter()
                        .map(|(x, y)| (x as f32, y as f32))
                        .collect();
                        pite_render::OccluderShape::Polygon(pts)
                    }
                    _ => {
                        let sz = node.props.get_vec2("size").unwrap_or((32.0, 32.0));
                        pite_render::OccluderShape::Box(sz.0 as f32, sz.1 as f32)
                    }
                };
                r.submit_light_occluder(pite_render::LightOccluderCmd {
                    pos,
                    rotation,
                    shape,
                    self_lit: node.props.get_bool("occluder_self_lit").unwrap_or(true),
                    light_mask: node.props.get_i64("light_mask").unwrap_or(1).max(0) as u32,
                });
            }
            _ => {}
        }
    }
}
