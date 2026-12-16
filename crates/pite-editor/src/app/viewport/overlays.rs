// SPDX-License-Identifier: MIT OR Apache-2.0
//! TileMap2D painting and CollisionShape2D debug overlays in the viewport.

use eframe::egui;
use pite_core::{NodeId, PropValue};
use pite_runtime::GameSession;

use super::super::undo::{TileCellChange, UndoCommand};
use super::super::EditorApp;
use super::viewport_cursor;

impl EditorApp {
    pub(super) fn handle_tilemap_viewport(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        outer_rect: egui::Rect,
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) -> bool {
        let Some(selected_id) = self.selected.clone() else {
            return false;
        };
        let node_id = NodeId::from(selected_id.clone());
        let is_tilemap = self
            .session
            .host()
            .with_tree(|t| t.get(&node_id).is_some_and(|n| n.type_name == "TileMap2D"));
        if !is_tilemap || (!self.tilemap_pen && !self.tilemap_eraser) {
            return false;
        }

        let Some(mut doc) = self.session.host().get_tilemap_doc(&selected_id) else {
            return true;
        };

        let origin = self
            .session
            .host()
            .with_tree(|t| pite_core::global_position(t, &node_id));
        let tile_size = (doc.tile_size[0] as f64, doc.tile_size[1] as f64);
        let ((cam_x, cam_y), _cam_zoom) = self.session.camera_view();
        let eff_zoom = self.session.effective_zoom();

        let Some(cursor_pos) = ui.input(|i| i.pointer.hover_pos()) else {
            return true;
        };
        if !outer_rect.contains(cursor_pos) {
            return true;
        }

        let Some(offscreen_coords) = viewport_cursor(view_rect, view_size, cursor_pos) else {
            return true;
        };
        let world = pite_render::screen_to_world(
            (offscreen_coords.0 as f32, offscreen_coords.1 as f32),
            (cam_x, cam_y),
            eff_zoom,
            view_size,
        );
        let cell = pite_scene::world_to_map(world, origin, tile_size);

        // Draw preview grid cell outline
        let cell_tl_world = (
            origin.0 + cell.0 as f64 * tile_size.0,
            origin.1 + cell.1 as f64 * tile_size.1,
        );
        let cell_br_world = (cell_tl_world.0 + tile_size.0, cell_tl_world.1 + tile_size.1);
        let s_tl = pite_render::world_to_screen(cell_tl_world, (cam_x, cam_y), eff_zoom, view_size);
        let s_br = pite_render::world_to_screen(cell_br_world, (cam_x, cam_y), eff_zoom, view_size);

        let to_egui = |s: (f32, f32)| {
            egui::Pos2::new(
                view_rect.min.x + s.0 / view_size.0 as f32 * view_rect.width(),
                view_rect.min.y + s.1 / view_size.1 as f32 * view_rect.height(),
            )
        };
        let egui_rect = egui::Rect::from_min_max(to_egui(s_tl), to_egui(s_br));

        let preview_color = if self.tilemap_eraser {
            egui::Color32::from_rgba_unmultiplied(220, 50, 50, 160)
        } else {
            egui::Color32::from_rgba_unmultiplied(11, 147, 135, 180)
        };
        painter.rect_stroke(
            egui_rect,
            0.0,
            egui::Stroke::new(1.5, preview_color),
            egui::StrokeKind::Middle,
        );

        let left_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
        let right_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Secondary));

        let old_frame = doc
            .get_cell(self.tilemap_active_layer, cell.0, cell.1)
            .map(str::to_string);
        let mut modified = false;
        let mut new_frame = old_frame.clone();
        if left_down {
            if self.tilemap_eraser {
                if doc.erase_cell(self.tilemap_active_layer, cell.0, cell.1) {
                    modified = true;
                    new_frame = None;
                }
            } else if let Some(frame) = &self.tilemap_selected_frame {
                if old_frame.as_deref() != Some(frame.as_str()) {
                    doc.set_cell(self.tilemap_active_layer, cell.0, cell.1, frame.clone());
                    modified = true;
                    new_frame = Some(frame.clone());
                }
            }
        } else if right_down && doc.erase_cell(self.tilemap_active_layer, cell.0, cell.1) {
            modified = true;
            new_frame = None;
        }

        if modified {
            let map_ref_opt = self.session.host().with_tree(|t| {
                t.get(&node_id).and_then(|n| match n.props.get("tilemap") {
                    Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                    _ => None,
                })
            });
            if let Some(map_ref) = map_ref_opt {
                if let Some(fs_path) = self.resolve_res(&map_ref) {
                    let _ = pite_scene::save_tilemap(&fs_path, &doc);
                    let ck = format!("tilemap:{selected_id}:{}", self.tilemap_active_layer);
                    self.undo_history.begin_coalesce(ck.clone());
                    self.undo_history.push(UndoCommand::TileMapStroke {
                        node_id: selected_id.clone(),
                        path: fs_path,
                        layer: self.tilemap_active_layer,
                        cells: vec![TileCellChange {
                            x: cell.0,
                            y: cell.1,
                            old: old_frame,
                            new: new_frame,
                        }],
                        coalesce_key: Some(ck),
                    });
                }
            }
            self.session.host().set_tilemap_doc(&selected_id, doc);
            self.session.rebuild_physics();
            self.viewport_dirty = true;
        }
        true
    }

    /// Interactive viewport handles for `CollisionShape2D`, `LightOccluder2D`, `PointLight2D`, and `DirectionalLight2D`.
    /// Returns `true` while actively dragging a handle so the transform gizmo yields priority.
    pub(super) fn handle_shape_and_light_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        outer_rect: egui::Rect,
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) -> bool {
        let Some(selected_id) = self.selected.clone() else {
            return false;
        };
        let node_id = NodeId::from(selected_id.clone());
        let info = self.session.host().with_tree(|tree| {
            let n = tree.get(&node_id)?;
            if !matches!(
                n.type_name.as_str(),
                "CollisionShape2D" | "LightOccluder2D" | "PointLight2D" | "DirectionalLight2D"
            ) {
                return None;
            }
            Some((
                n.type_name.clone(),
                pite_core::global_transform(tree, &node_id),
                n.props.get_str("shape").unwrap_or("box").to_string(),
                n.props.get_vec2("size").unwrap_or((32.0, 32.0)),
                n.props.get_f64("radius").unwrap_or(16.0),
                n.props.get_vec2("direction").unwrap_or((0.5, 0.866)),
                n.props.get_str("points").unwrap_or("").to_string(),
            ))
        });
        let Some((type_name, (center, rotation), shape, size, radius, direction, points_raw)) =
            info
        else {
            return false;
        };

        let ((cam_x, cam_y), _) = self.session.camera_view();
        let eff_zoom = self.session.effective_zoom();
        let (view_w, view_h) = view_size;
        let world_to_vp = |wp: (f64, f64)| -> egui::Pos2 {
            let (sx, sy) =
                pite_render::world_to_screen(wp, (cam_x, cam_y), eff_zoom, (view_w, view_h));
            egui::pos2(
                view_rect.min.x + (sx / view_w.max(1) as f32) * view_rect.width(),
                view_rect.min.y + (sy / view_h.max(1) as f32) * view_rect.height(),
            )
        };

        let (sin_r, cos_r) = rotation.sin_cos();
        let local_to_world = |lx: f64, ly: f64| -> (f64, f64) {
            (
                center.0 + lx * cos_r - ly * sin_r,
                center.1 + lx * sin_r + ly * cos_r,
            )
        };
        let mut handles_world: Vec<(f64, f64)> = Vec::new();
        if type_name == "PointLight2D" {
            handles_world.push((center.0 + radius, center.1));
        } else if type_name == "DirectionalLight2D" {
            let len = (direction.0 * direction.0 + direction.1 * direction.1)
                .sqrt()
                .max(1e-4);
            handles_world.push((
                center.0 + (direction.0 / len) * 28.0,
                center.1 + (direction.1 / len) * 28.0,
            ));
        } else {
            match shape.as_str() {
                "circle" | "capsule" => handles_world.push(local_to_world(radius, 0.0)),
                "polygon" => {
                    for (px, py) in
                        pite_core::nodes::light_occluder2d::parse_polygon_points(&points_raw)
                    {
                        handles_world.push(local_to_world(px, py));
                    }
                }
                _ => handles_world.push(local_to_world(size.0 * 0.5, size.1 * 0.5)),
            }
        }
        if handles_world.is_empty() {
            return false;
        }

        let drag_id = ui.make_persistent_id("shape_light_gizmo_handle");
        let mut active_idx: Option<usize> = ui.data(|d| d.get_temp(drag_id)).flatten();
        let (hover_pos, primary_pressed, primary_down) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
            )
        });

        if !primary_down {
            active_idx = None;
        } else if primary_pressed {
            if let Some(hp) = hover_pos.filter(|p| outer_rect.contains(*p)) {
                active_idx = handles_world
                    .iter()
                    .enumerate()
                    .find(|(_, wp)| world_to_vp(**wp).distance(hp) <= 8.0)
                    .map(|(i, _)| i);
            }
        }
        ui.data_mut(|d| d.insert_temp(drag_id, active_idx));

        for (i, wp) in handles_world.iter().enumerate() {
            let vp = world_to_vp(*wp);
            let is_active = active_idx == Some(i);
            let fill = if is_active {
                crate::theme::ACCENT
            } else {
                egui::Color32::WHITE
            };
            painter.circle_filled(vp, 4.5, fill);
            painter.circle_stroke(vp, 4.5, egui::Stroke::new(1.5, egui::Color32::BLACK));
        }

        let Some(idx) = active_idx else {
            return false;
        };
        if let Some(hp) = hover_pos {
            if let Some(off) = viewport_cursor(view_rect, view_size, hp) {
                let w = pite_render::screen_to_world(
                    (off.0 as f32, off.1 as f32),
                    (cam_x, cam_y),
                    eff_zoom,
                    view_size,
                );
                let wx = w.0 as f64;
                let wy = w.1 as f64;
                let ck = format!("shape_gizmo:{selected_id}:{idx}");
                self.undo_history.begin_coalesce(ck.clone());
                if type_name == "DirectionalLight2D" {
                    let dx = wx - center.0;
                    let dy = wy - center.1;
                    let len = (dx * dx + dy * dy).sqrt().max(1e-4);
                    let _ = self.set_prop_recorded(
                        &node_id,
                        "direction",
                        PropValue::Vec2(
                            (dx / len * 1000.0).round() / 1000.0,
                            (dy / len * 1000.0).round() / 1000.0,
                        ),
                        Some(ck),
                    );
                } else if type_name == "PointLight2D" || shape == "circle" || shape == "capsule" {
                    let r = ((wx - center.0).hypot(wy - center.1)).max(1.0).round();
                    let _ = self.set_prop_recorded(&node_id, "radius", PropValue::Num(r), Some(ck));
                } else if shape == "polygon" {
                    let mut pts =
                        pite_core::nodes::light_occluder2d::parse_polygon_points(&points_raw);
                    if let Some(pt) = pts.get_mut(idx) {
                        let dx = wx - center.0;
                        let dy = wy - center.1;
                        let lx = dx * cos_r + dy * sin_r;
                        let ly = -dx * sin_r + dy * cos_r;
                        *pt = (lx.round(), ly.round());
                        let formatted =
                            pite_core::nodes::light_occluder2d::format_polygon_points(&pts);
                        let _ = self.set_prop_recorded(
                            &node_id,
                            "points",
                            PropValue::Str(formatted),
                            Some(ck),
                        );
                    }
                } else {
                    let dx = wx - center.0;
                    let dy = wy - center.1;
                    let lx = dx * cos_r + dy * sin_r;
                    let ly = -dx * sin_r + dy * cos_r;
                    let nw = (lx.abs() * 2.0).max(2.0).round();
                    let nh = (ly.abs() * 2.0).max(2.0).round();
                    let _ =
                        self.set_prop_recorded(&node_id, "size", PropValue::Vec2(nw, nh), Some(ck));
                }
            }
        }
        true
    }
}

enum OverlayKind {
    Collision,
    Occluder,
    PointLight {
        color: [u8; 4],
    },
    DirectionalLight {
        direction: (f64, f64),
        color: [u8; 4],
    },
}

struct ShapeLightOverlay {
    kind: OverlayKind,
    shape_type: String,
    center: (f64, f64),
    rotation: f64,
    size: (f64, f64),
    radius: f64,
    height: f64,
    points: Vec<(f64, f64)>,
    enabled: bool,
}

pub(super) fn draw_collision_overlays(
    session: &GameSession,
    painter: &egui::Painter,
    view_rect: egui::Rect,
    view_size: (u32, u32),
) {
    let gizmos: Vec<ShapeLightOverlay> = session.host().with_tree(|tree| {
        tree.iter()
            .filter_map(|n| match n.type_name.as_str() {
                "CollisionShape2D" | "LightOccluder2D" => {
                    let is_occ = n.type_name == "LightOccluder2D";
                    let enabled = if is_occ {
                        n.props.get_bool("enabled").unwrap_or(true)
                    } else {
                        !n.props.get_bool("disabled").unwrap_or(false)
                    };
                    Some(ShapeLightOverlay {
                        kind: if is_occ {
                            OverlayKind::Occluder
                        } else {
                            OverlayKind::Collision
                        },
                        shape_type: n.props.get_str("shape").unwrap_or("box").to_string(),
                        center: pite_core::global_position(tree, &n.id),
                        rotation: pite_core::global_rotation(tree, &n.id),
                        size: n.props.get_vec2("size").unwrap_or((32.0, 32.0)),
                        radius: n.props.get_f64("radius").unwrap_or(16.0),
                        height: n.props.get_f64("height").unwrap_or(32.0),
                        points: pite_core::nodes::light_occluder2d::parse_polygon_points(
                            n.props.get_str("points").unwrap_or(""),
                        ),
                        enabled,
                    })
                }
                "PointLight2D" => Some(ShapeLightOverlay {
                    kind: OverlayKind::PointLight {
                        color: n
                            .props
                            .get_color("color")
                            .map(pite_core::Color::to_array)
                            .unwrap_or([255, 216, 102, 255]),
                    },
                    shape_type: "circle".to_string(),
                    center: pite_core::global_position(tree, &n.id),
                    rotation: 0.0,
                    size: (0.0, 0.0),
                    radius: n.props.get_f64("radius").unwrap_or(128.0),
                    height: 0.0,
                    points: Vec::new(),
                    enabled: n.props.get_bool("enabled").unwrap_or(true),
                }),
                "DirectionalLight2D" => Some(ShapeLightOverlay {
                    kind: OverlayKind::DirectionalLight {
                        direction: n.props.get_vec2("direction").unwrap_or((0.5, 0.866)),
                        color: n
                            .props
                            .get_color("color")
                            .map(pite_core::Color::to_array)
                            .unwrap_or([255, 216, 102, 255]),
                    },
                    shape_type: String::new(),
                    center: pite_core::global_position(tree, &n.id),
                    rotation: 0.0,
                    size: (0.0, 0.0),
                    radius: 0.0,
                    height: 0.0,
                    points: Vec::new(),
                    enabled: n.props.get_bool("enabled").unwrap_or(true),
                }),
                _ => None,
            })
            .collect()
    });

    if gizmos.is_empty() {
        return;
    }

    let (cam, _) = session.camera_view();
    let zoom = session.effective_zoom();
    let (view_w, view_h) = view_size;
    let scale = (view_rect.width() / view_w as f32) * zoom as f32;
    let to_vp = |wp: (f64, f64)| -> egui::Pos2 {
        let (sx, sy) = pite_render::world_to_screen(wp, cam, zoom, (view_w, view_h));
        egui::pos2(
            view_rect.min.x + (sx / view_w.max(1) as f32) * view_rect.width(),
            view_rect.min.y + (sy / view_h.max(1) as f32) * view_rect.height(),
        )
    };

    for gizmo in gizmos {
        let center_pos = to_vp(gizmo.center);
        let (fill_col, stroke_col) = match gizmo.kind {
            OverlayKind::Collision => {
                if gizmo.enabled {
                    (
                        egui::Color32::from_rgba_unmultiplied(72, 220, 140, 50),
                        egui::Color32::from_rgb(72, 220, 140),
                    )
                } else {
                    (
                        egui::Color32::from_rgba_unmultiplied(160, 160, 160, 35),
                        egui::Color32::from_rgb(160, 160, 160),
                    )
                }
            }
            OverlayKind::Occluder => {
                if gizmo.enabled {
                    (
                        egui::Color32::from_rgba_unmultiplied(240, 180, 60, 45),
                        egui::Color32::from_rgb(240, 180, 60),
                    )
                } else {
                    (
                        egui::Color32::from_rgba_unmultiplied(160, 160, 160, 30),
                        egui::Color32::from_rgb(160, 160, 160),
                    )
                }
            }
            OverlayKind::PointLight { color } | OverlayKind::DirectionalLight { color, .. } => {
                if gizmo.enabled {
                    (
                        egui::Color32::from_rgba_unmultiplied(color[0], color[1], color[2], 18),
                        egui::Color32::from_rgb(color[0], color[1], color[2]),
                    )
                } else {
                    (
                        egui::Color32::from_rgba_unmultiplied(150, 150, 150, 15),
                        egui::Color32::from_rgb(150, 150, 150),
                    )
                }
            }
        };
        let stroke = egui::Stroke::new(1.5, stroke_col);

        if let OverlayKind::DirectionalLight { direction, .. } = gizmo.kind {
            let len = (direction.0 * direction.0 + direction.1 * direction.1)
                .sqrt()
                .max(1e-4);
            let tip = to_vp((
                gizmo.center.0 + (direction.0 / len) * 28.0,
                gizmo.center.1 + (direction.1 / len) * 28.0,
            ));
            painter.circle_filled(center_pos, 4.0, stroke_col);
            painter.line_segment([center_pos, tip], stroke);
            let dir_vp = (tip - center_pos).normalized();
            let perp = egui::vec2(-dir_vp.y, dir_vp.x);
            let head = 7.0;
            painter.line_segment([tip, tip - dir_vp * head + perp * (head * 0.55)], stroke);
            painter.line_segment([tip, tip - dir_vp * head - perp * (head * 0.55)], stroke);
            continue;
        }

        if matches!(gizmo.kind, OverlayKind::PointLight { .. }) {
            let r = (gizmo.radius as f32 * scale).max(2.0);
            painter.circle_filled(center_pos, 4.5, stroke_col);
            painter.circle_filled(center_pos, r, fill_col);
            painter.circle_stroke(center_pos, r, stroke);
            continue;
        }

        match gizmo.shape_type.as_str() {
            "circle" => {
                let r = (gizmo.radius as f32 * scale).max(1.0);
                painter.circle_filled(center_pos, r, fill_col);
                painter.circle_stroke(center_pos, r, stroke);
            }
            "capsule" => {
                let r = gizmo.radius.max(1.0);
                let half_h = (gizmo.height * 0.5).max(0.0);
                let (sin_r, cos_r) = gizmo.rotation.sin_cos();
                let mut pts = Vec::with_capacity(24);
                let steps = 10usize;
                for i in 0..=steps {
                    let a = std::f64::consts::PI * (i as f64 / steps as f64);
                    let lx = r * a.cos();
                    let ly = -half_h - r * a.sin();
                    pts.push(to_vp((
                        gizmo.center.0 + lx * cos_r - ly * sin_r,
                        gizmo.center.1 + lx * sin_r + ly * cos_r,
                    )));
                }
                for i in 0..=steps {
                    let a = std::f64::consts::PI * (i as f64 / steps as f64);
                    let lx = -r * a.cos();
                    let ly = half_h + r * a.sin();
                    pts.push(to_vp((
                        gizmo.center.0 + lx * cos_r - ly * sin_r,
                        gizmo.center.1 + lx * sin_r + ly * cos_r,
                    )));
                }
                painter.add(egui::Shape::convex_polygon(pts, fill_col, stroke));
            }
            "polygon" if gizmo.points.len() >= 2 => {
                let (sin_r, cos_r) = gizmo.rotation.sin_cos();
                let screen_pts: Vec<egui::Pos2> = gizmo
                    .points
                    .iter()
                    .map(|&(lx, ly)| {
                        to_vp((
                            gizmo.center.0 + lx * cos_r - ly * sin_r,
                            gizmo.center.1 + lx * sin_r + ly * cos_r,
                        ))
                    })
                    .collect();
                painter.add(egui::Shape::closed_line(screen_pts, stroke));
            }
            _ => {
                let hw = gizmo.size.0 * 0.5;
                let hh = gizmo.size.1 * 0.5;
                let (sin_r, cos_r) = gizmo.rotation.sin_cos();
                let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
                    .into_iter()
                    .map(|(lx, ly)| {
                        to_vp((
                            gizmo.center.0 + lx * cos_r - ly * sin_r,
                            gizmo.center.1 + lx * sin_r + ly * cos_r,
                        ))
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(corners, fill_col, stroke));
            }
        }
    }
}
