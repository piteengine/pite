// SPDX-License-Identifier: MIT OR Apache-2.0

use anyhow::Result;
use pite_core::{global_position, Node, NodeTree, PropValue, SchemaRegistry};
use pite_render::Renderer2D;

use super::physics::prop_num_in;
use super::GameSession;

/// Which draw call a node type produces. `draw_into` walks the tree once
/// through this, rather than three separate `filter(type_name == ...)`
/// passes. Adding a renderable type = one new arm here, no new loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderRole {
    Sprite,
    AnimatedSprite,
    Label,
    Button,
    TileMap,
}

pub(crate) fn render_role_in(schemas: &SchemaRegistry, type_name: &str) -> Option<RenderRole> {
    for ancestor in schemas.inheritance_chain(type_name) {
        match ancestor {
            "Sprite2D" => return Some(RenderRole::Sprite),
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
        z_index: i32,
    },
    AnimatedSprite {
        id: String,
        atlas: String,
        animation: String,
        frame: i64,
        pos: (f64, f64),
        rotation: f32,
        modulate: [u8; 4],
        z_index: i32,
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
        z_index: i32,
    },
}

pub(crate) fn extract_draw(
    schemas: &SchemaRegistry,
    node: &Node,
    tree: &NodeTree,
) -> Option<NodeDraw> {
    let role = render_role_in(schemas, &node.type_name)?;
    let pos = global_position(tree, &node.id);
    let z_index = match node.props.get("z_index") {
        Some(PropValue::Int(i)) => *i as i32,
        Some(PropValue::Num(n)) => *n as i32,
        _ => 0,
    };
    match role {
        RenderRole::Sprite => {
            let prop = |key: &str| match node.props.get(key) {
                Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            };
            let modulate = match node.props.get("modulate") {
                Some(PropValue::Color(r, g, b, a)) => [*r, *g, *b, *a],
                _ => [255, 255, 255, 255],
            };
            Some(NodeDraw::Sprite {
                id: node.id.to_string(),
                texture: prop("texture").unwrap_or_default(),
                atlas: prop("atlas"),
                frame: prop("frame"),
                pos,
                rotation: prop_num_in(schemas, node, "rotation"),
                modulate,
                z_index,
            })
        }
        RenderRole::AnimatedSprite => {
            let prop_str = |key: &str| match node.props.get(key) {
                Some(PropValue::Str(s)) if !s.is_empty() => s.clone(),
                _ => String::new(),
            };
            let frame = match node.props.get("frame") {
                Some(PropValue::Int(i)) => *i,
                Some(PropValue::Num(n)) => *n as i64,
                _ => 0,
            };
            let modulate = match node.props.get("modulate") {
                Some(PropValue::Color(r, g, b, a)) => [*r, *g, *b, *a],
                _ => [255, 255, 255, 255],
            };
            Some(NodeDraw::AnimatedSprite {
                id: node.id.to_string(),
                atlas: prop_str("atlas"),
                animation: prop_str("animation"),
                frame,
                pos,
                rotation: prop_num_in(schemas, node, "rotation"),
                modulate,
                z_index,
            })
        }
        RenderRole::Label => {
            let text = match node.props.get("text") {
                Some(PropValue::Str(s)) if !s.is_empty() => s.clone(),
                _ => return None,
            };
            let size = match node.props.get("font_size") {
                Some(PropValue::Num(s)) => *s as f32,
                Some(PropValue::Int(s)) => *s as f32,
                _ => 16.0,
            };
            let color = match node.props.get("color") {
                Some(PropValue::Color(r, g, b, a)) => [*r, *g, *b, *a],
                _ => [255, 255, 255, 255],
            };
            let font = match node.props.get("font") {
                Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            };
            let extent = match node.props.get("size") {
                Some(PropValue::Vec2(w, h)) => (*w, *h),
                _ => (100.0, 40.0),
            };
            Some(NodeDraw::Text {
                text,
                size,
                font,
                color,
                pos,
                extent,
                z_index,
            })
        }
        RenderRole::Button => {
            let text = match node.props.get("text") {
                Some(PropValue::Str(s)) => s.clone(),
                _ => String::new(),
            };
            let size = match node.props.get("font_size") {
                Some(PropValue::Num(s)) => *s as f32,
                Some(PropValue::Int(s)) => *s as f32,
                _ => 16.0,
            };
            let color = match node.props.get("color") {
                Some(PropValue::Color(r, g, b, a)) => [*r, *g, *b, *a],
                _ => [51, 65, 85, 255],
            };
            let font = match node.props.get("font") {
                Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            };
            let extent = button_size(node);
            Some(NodeDraw::Button {
                text,
                size,
                font,
                color,
                pos,
                extent,
                z_index,
            })
        }
        RenderRole::TileMap => Some(NodeDraw::TileMap {
            id: node.id.to_string(),
            pos,
            z_index,
        }),
    }
}

pub(crate) fn button_size(node: &pite_core::Node) -> (f64, f64) {
    match node.props.get("size") {
        Some(PropValue::Vec2(w, h)) => (*w, *h),
        _ => (120.0, 40.0),
    }
}

fn collect_draws(
    schemas: &SchemaRegistry,
    tree: &pite_core::NodeTree,
    id: &pite_core::NodeId,
    out: &mut Vec<NodeDraw>,
) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let is_scroll = node.type_name == "ScrollContainer";
    if is_scroll {
        let pos = pite_core::global_position(tree, id);
        let (w, h) = match node.props.get("size") {
            Some(PropValue::Vec2(w, h)) => (*w, *h),
            _ => (100.0, 40.0),
        };
        out.push(NodeDraw::PushClip([pos.0, pos.1, w, h]));
    }
    if let Some(draw) = extract_draw(schemas, node, tree) {
        out.push(draw);
    }
    for cid in tree.children_of(id) {
        collect_draws(schemas, tree, &cid, out);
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
        let default_font = self
            .project_dir
            .as_deref()
            .and_then(|dir| pite_project::load_manifest(dir).ok())
            .map(|m| m.project.default_font)
            .filter(|s| !s.is_empty())
            .map(|f| self.resolve_path(&f).to_string_lossy().into_owned());
        r.set_default_font(default_font.as_deref());

        // One walk: every renderable node becomes a NodeDraw, drawn in tree
        // order (matching Godot's z-order — reorder the tree to reorder draws).
        let schemas = self.schemas.clone();
        let draws: Vec<NodeDraw> = self.host.with_tree(|tree| {
            let mut out = Vec::new();
            if let Some(root) = tree.root() {
                collect_draws(&schemas, tree, root, &mut out);
            }
            out
        });

        for draw in draws {
            self.draw_node_item(r, draw, cam)?;
        }
        self.draw_custom_scripts(r, &schemas)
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
                z_index,
            } => {
                let has_texture = !texture.is_empty();
                let atlas = atlas.filter(|s| !s.is_empty());
                let frame = frame.filter(|s| !s.is_empty());
                if has_texture && atlas.is_some() {
                    anyhow::bail!("node {id}: 	exture and tlas are mutually exclusive");
                }
                match (atlas, frame) {
                    (Some(atlas), Some(frame)) => {
                        let sidecar = self.resolve_path(&atlas);
                        let sheet = pite_render::atlas::sheet_for_sidecar(&sidecar);
                        r.draw_sprite_tinted(
                            &sheet.to_string_lossy(),
                            Some(&frame),
                            pos,
                            rotation as f64,
                            z_index,
                            modulate,
                        )?;
                    }
                    (Some(_), None) => anyhow::bail!("node {id}: tlas requires a rame"),
                    (None, Some(_)) => anyhow::bail!("node {id}: rame requires an tlas"),
                    (None, None) if has_texture => {
                        let resolved = self.resolve_path(&texture);
                        r.draw_sprite_tinted(
                            &resolved.to_string_lossy(),
                            None,
                            pos,
                            rotation as f64,
                            z_index,
                            modulate,
                        )?;
                    }
                    (None, None) => {}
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
                z_index,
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
                        let frame_name = &anim.frames[idx];
                        let sheet = pite_render::atlas::sheet_for_sidecar(&sidecar);
                        r.draw_sprite_tinted(
                            &sheet.to_string_lossy(),
                            Some(frame_name),
                            pos,
                            rotation as f64,
                            z_index,
                            modulate,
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
            NodeDraw::TileMap { id, pos, z_index } => {
                self.draw_tilemap(r, &id, pos, z_index, cam)?;
            }
        }
        Ok(())
    }

    fn draw_custom_scripts(
        &mut self,
        r: &mut dyn Renderer2D,
        schemas: &SchemaRegistry,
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
                    let origin = if schemas
                        .inheritance_chain(&node.type_name)
                        .contains(&"Node2D")
                    {
                        global_position(tree, &node.id)
                    } else {
                        (0.0, 0.0)
                    };
                    let z_index = match node.props.get("z_index") {
                        Some(PropValue::Int(z)) => *z as i32,
                        _ => 0,
                    };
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
