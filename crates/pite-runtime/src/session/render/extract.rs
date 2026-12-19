// SPDX-License-Identifier: MIT OR Apache-2.0
//! Extracts renderable `NodeDraw` payloads from the scene tree.

use pite_core::{global_transform, Node, NodeSchemaRegistry, NodeTree, PropValue};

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
pub(super) struct DrawCtx {
    pub(super) cam: (f64, f64),
    pub(super) elapsed: f64,
    pub(super) offset: (f64, f64),
    pub(super) layer: pite_render::RenderLayer,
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

pub(super) fn collect_draws(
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
