// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared rendering helpers for normal-map lookup, sized sprites, and 2D lights.

use anyhow::Result;
use pite_core::{global_position, global_transform};
use pite_render::Renderer2D;

pub(crate) fn resolve_normal_for_path(path: &std::path::Path, use_normal: bool) -> Option<String> {
    if !use_normal {
        return None;
    }
    let cand = pite_core::normal_map_candidate(path)?;
    pite_core::vfs::is_file(&cand).then(|| cand.to_string_lossy().into_owned())
}

pub(super) fn image_dimensions_vfs(path: &std::path::Path) -> Option<(u32, u32)> {
    let bytes = pite_core::vfs::read_bytes(path).ok()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.into_dimensions().ok()
}

pub(super) fn submit_sized_sprite(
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

pub(super) fn submit_lights_and_occluders(r: &mut dyn Renderer2D, tree: &pite_core::NodeTree) {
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
