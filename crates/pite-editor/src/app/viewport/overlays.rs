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
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) {
        let Some(selected_id) = self.selected.clone() else {
            return;
        };
        let node_id = NodeId::from(selected_id.clone());
        let is_tilemap = self
            .session
            .host()
            .with_tree(|t| t.get(&node_id).is_some_and(|n| n.type_name == "TileMap2D"));
        if !is_tilemap {
            return;
        }

        let Some(mut doc) = self.session.host().get_tilemap_doc(&selected_id) else {
            return;
        };

        let origin = self
            .session
            .host()
            .with_tree(|t| pite_core::global_position(t, &node_id));
        let tile_size = (doc.tile_size[0] as f64, doc.tile_size[1] as f64);
        let ((cam_x, cam_y), _cam_zoom) = self.session.camera_view();
        let eff_zoom = self.session.effective_zoom();

        let Some(cursor_pos) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        if !view_rect.contains(cursor_pos) {
            return;
        }

        let Some(offscreen_coords) = viewport_cursor(view_rect, view_size, cursor_pos) else {
            return;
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
    }
}

struct CollisionGizmo {
    shape_type: String,
    center: (f64, f64),
    size: (f64, f64),
    radius: f64,
    height: f64,
    disabled: bool,
}

pub(super) fn draw_collision_overlays(
    session: &GameSession,
    painter: &egui::Painter,
    view_rect: egui::Rect,
    view_size: (u32, u32),
) {
    let gizmos: Vec<CollisionGizmo> = session.host().with_tree(|tree| {
        tree.iter()
            .filter(|n| n.type_name == "CollisionShape2D")
            .map(|n| {
                let shape_type = match n.props.get("shape") {
                    Some(PropValue::Str(s)) => s.clone(),
                    _ => "box".to_string(),
                };
                let size = match n.props.get("size") {
                    Some(PropValue::Vec2(w, h)) => (*w, *h),
                    _ => (32.0, 32.0),
                };
                let radius = match n.props.get("radius") {
                    Some(PropValue::Num(r)) => *r,
                    _ => 16.0,
                };
                let height = match n.props.get("height") {
                    Some(PropValue::Num(h)) => *h,
                    _ => 32.0,
                };
                let disabled = match n.props.get("disabled") {
                    Some(PropValue::Bool(b)) => *b,
                    _ => false,
                };
                let center = pite_core::global_position(tree, &n.id);
                CollisionGizmo {
                    shape_type,
                    center,
                    size,
                    radius,
                    height,
                    disabled,
                }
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

    for gizmo in gizmos {
        let (sx, sy) = pite_render::world_to_screen(gizmo.center, cam, zoom, (view_w, view_h));
        let vp_x = view_rect.min.x + (sx / view_w as f32) * view_rect.width();
        let vp_y = view_rect.min.y + (sy / view_h as f32) * view_rect.height();
        let center_pos = egui::pos2(vp_x, vp_y);

        let (fill_col, stroke_col) = if gizmo.disabled {
            (
                egui::Color32::from_rgba_unmultiplied(160, 160, 160, 35),
                egui::Color32::from_rgb(160, 160, 160),
            )
        } else {
            (
                egui::Color32::from_rgba_unmultiplied(72, 220, 140, 50),
                egui::Color32::from_rgb(72, 220, 140),
            )
        };
        let stroke = egui::Stroke::new(1.5, stroke_col);

        match gizmo.shape_type.as_str() {
            "circle" => {
                let r = (gizmo.radius as f32 * scale).max(1.0);
                painter.circle_filled(center_pos, r, fill_col);
                painter.circle_stroke(center_pos, r, stroke);
            }
            "capsule" => {
                let r = (gizmo.radius as f32 * scale).max(1.0);
                let half_h = (gizmo.height as f32 * 0.5 * scale).max(0.0);
                let rect = egui::Rect::from_center_size(
                    center_pos,
                    egui::vec2(r * 2.0, half_h * 2.0 + r * 2.0),
                );
                painter.rect_filled(rect, r, fill_col);
                painter.rect_stroke(rect, r, stroke, egui::StrokeKind::Middle);
            }
            _ => {
                let w = (gizmo.size.0 as f32 * scale).max(2.0);
                let h = (gizmo.size.1 as f32 * scale).max(2.0);
                let rect = egui::Rect::from_center_size(center_pos, egui::vec2(w, h));
                painter.rect_filled(rect, 0.0, fill_col);
                painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Middle);
            }
        }
    }
}
