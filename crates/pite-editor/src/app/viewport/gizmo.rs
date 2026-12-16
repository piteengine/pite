// SPDX-License-Identifier: MIT OR Apache-2.0
//! Interactive viewport transform gizmos (Select / Move / Rotate / Resize).

use eframe::egui;
use pite_core::{NodeId, PropValue};

use super::super::EditorApp;
use super::gizmo_math::{
    apply_gizmo_drag, apply_resize_drag, apply_rotate_drag, GizmoAxis, GizmoDragState, GizmoKind,
    ResizeHandle, ViewportTool,
};
use super::viewport_cursor;

/// World-space OBB for a node: `(center, size, rotation_rad, local_pos, has_size, in_container)`.
type NodeBounds = ((f64, f64), (f64, f64), f64, (f64, f64), bool, bool);

const AXIS_LEN: f32 = 42.0;

impl EditorApp {
    /// Draw and handle Godot-style viewport edit modes (Select / Move / Rotate / Resize).
    pub(super) fn handle_transform_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        outer: &egui::Response,
        painter: &egui::Painter,
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) {
        let (hover_pos, primary_pressed, primary_down, secondary_clicked, space_down, modifiers) =
            ui.input(|i| {
                (
                    i.pointer.hover_pos(),
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.pointer.secondary_clicked(),
                    i.key_down(egui::Key::Space),
                    i.modifiers,
                )
            });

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

        let cursor_world = hover_pos.and_then(|cp| {
            let off = viewport_cursor(view_rect, view_size, cp)?;
            let w = pite_render::screen_to_world(
                (off.0 as f32, off.1 as f32),
                (cam_x, cam_y),
                eff_zoom,
                view_size,
            );
            Some((w.0 as f64, w.1 as f64))
        });

        // Effective tool: in Select mode, Ctrl -> Rotate, Alt -> Move, Ctrl+Alt -> Resize.
        let effective_tool =
            if self.gizmo_drag.is_none() && self.viewport_tool == ViewportTool::Select {
                match (modifiers.command, modifiers.alt) {
                    (true, true) => ViewportTool::Resize,
                    (true, false) => ViewportTool::Rotate,
                    (false, true) => ViewportTool::Move,
                    (false, false) => ViewportTool::Select,
                }
            } else {
                self.viewport_tool
            };

        if effective_tool == ViewportTool::Select
            && secondary_clicked
            && outer.hovered()
            && !space_down
        {
            if let (Some(cp), Some(cw)) = (hover_pos, cursor_world) {
                let hits = self.pick_nodes_at(cw);
                if !hits.is_empty() {
                    self.viewport_pick_menu = Some((cp, hits));
                }
            }
        }

        let selected_id = self.selected.clone().map(NodeId::from);
        let selected_bounds = selected_id.as_ref().and_then(|id| self.node_bounds(id));

        let handle_positions =
            draw_selection_box(painter, selected_bounds, effective_tool, &world_to_vp);

        let show_move_gizmos = effective_tool == ViewportTool::Move && selected_bounds.is_some();
        let show_resize_gizmos = effective_tool == ViewportTool::Resize
            && selected_bounds.is_some_and(|(_, _, _, _, has_size, _)| has_size);
        let origin = selected_bounds.map(|(c, _, _, _, _, _)| world_to_vp(c));

        let hit_axis = if show_move_gizmos || show_resize_gizmos {
            hit_test_axis(origin, hover_pos)
        } else {
            None
        };
        let hit_handle = if effective_tool == ViewportTool::Select {
            hover_pos.and_then(|p| {
                handle_positions
                    .iter()
                    .find(|(_, hp)| p.distance(*hp) <= 6.0)
                    .map(|(h, _)| *h)
            })
        } else {
            None
        };

        if !space_down && primary_pressed && outer.hovered() {
            if let (Some(cp), Some(cw)) = (hover_pos, cursor_world) {
                if view_rect.contains(cp) {
                    self.start_gizmo_drag(
                        effective_tool,
                        cw,
                        selected_id.as_ref(),
                        selected_bounds,
                        hit_handle,
                        hit_axis,
                    );
                }
            }
        }

        if !primary_down {
            if self.gizmo_drag.is_some() {
                self.gizmo_drag = None;
                self.undo_history.end_coalesce();
            }
        } else if let (Some(drag), Some(cur_w)) = (self.gizmo_drag.clone(), cursor_world) {
            self.update_gizmo_drag(drag, cur_w, modifiers.shift);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if (hit_axis.is_some() || hit_handle.is_some()) && !space_down {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if let Some(org) = origin {
            if show_move_gizmos || show_resize_gizmos {
                draw_axis_gizmos(
                    painter,
                    org,
                    show_move_gizmos,
                    self.gizmo_drag.as_ref(),
                    hit_axis,
                );
            }
        }
    }

    fn node_bounds(&self, id: &NodeId) -> Option<NodeBounds> {
        let schemas = self.session.schemas().clone();
        let info = self.session.host().with_tree(|t| {
            let n = t.get(id)?;
            if n.type_name == "TileMap2D" && (self.tilemap_pen || self.tilemap_eraser) {
                return None;
            }
            let local_pos = match n.props.get("position") {
                Some(PropValue::Vec2(x, y)) => (*x, *y),
                _ => return None,
            };
            let (gp, rot) = pite_core::global_transform(t, id);
            let is_sprite = n.type_name == "Sprite2D" || n.type_name == "AnimatedSprite2D";
            let size_prop = if is_sprite {
                let sz = n.props.get_vec2("size").unwrap_or((0.0, 0.0));
                let mode = n.props.get_str("size_mode").unwrap_or("auto");
                (mode != "auto" && sz.0 > 0.0 && sz.1 > 0.0).then_some(sz)
            } else {
                n.props.get_vec2("size")
            };
            let in_container = n
                .parent
                .as_ref()
                .and_then(|pid| t.get(pid))
                .is_some_and(|p| schemas.is_subtype_of(&p.type_name, "Container"));
            let sprite_info = if is_sprite && size_prop.is_none() {
                let tex_res = n
                    .props
                    .get_str("texture")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let atlas_res = n
                    .props
                    .get_str("atlas")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let frame_name = n
                    .props
                    .get_str("frame")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Some((tex_res, atlas_res, frame_name))
            } else {
                None
            };
            Some((
                n.type_name.clone(),
                gp,
                rot,
                local_pos,
                size_prop,
                in_container,
                sprite_info,
            ))
        })?;

        let (type_name, gp, rot, local_pos, size_prop, in_container, sprite_info) = info;
        let is_sprite = type_name == "Sprite2D" || type_name == "AnimatedSprite2D";
        if let Some((w, h)) = size_prop {
            let center = if is_sprite {
                gp
            } else {
                (gp.0 + w * 0.5, gp.1 + h * 0.5)
            };
            Some((center, (w, h), rot, local_pos, true, in_container))
        } else if let Some((tex_res, atlas_res, frame_opt)) = sprite_info {
            let mut sz = (32.0, 32.0);
            if let Some(atlas_res) = atlas_res {
                if let Some(abs) = self.resolve_res(&atlas_res) {
                    if let Ok(atlas) = pite_render::atlas::load_atlas(&abs) {
                        let f = frame_opt
                            .as_deref()
                            .and_then(|k| atlas.frames.get(k))
                            .or_else(|| atlas.frames.values().next());
                        if let Some(fr) = f {
                            sz = (fr.w as f64, fr.h as f64);
                        }
                    }
                }
            } else if let Some(tex_res) = tex_res {
                if let Some(abs) = self.resolve_res(&tex_res) {
                    if let Ok((w, h)) = image::image_dimensions(&abs) {
                        sz = (w as f64, h as f64);
                    }
                }
            }
            Some((gp, sz, rot, local_pos, true, in_container))
        } else {
            Some((gp, (24.0, 24.0), rot, local_pos, false, in_container))
        }
    }

    fn pick_nodes_at(&self, cw: (f64, f64)) -> Vec<(String, String)> {
        let ids: Vec<(NodeId, String)> = self.session.host().with_tree(|t| {
            t.iter()
                .map(|n| (n.id.clone(), format!("{} ({})", n.name, n.type_name)))
                .collect()
        });
        let mut hits = Vec::new();
        for (id, label) in ids.into_iter().rev() {
            if let Some((center, size, rot, _, _, _)) = self.node_bounds(&id) {
                if point_in_box(cw, center, size, rot) {
                    hits.push((id.to_string(), label));
                }
            }
        }
        hits
    }

    fn pick_topmost_node(&self, cw: (f64, f64)) -> Option<(NodeId, (f64, f64))> {
        let ids: Vec<NodeId> = self
            .session
            .host()
            .with_tree(|t| t.iter().map(|n| n.id.clone()).collect());
        for id in ids.into_iter().rev() {
            if let Some((c, s, r, lp, _, _)) = self.node_bounds(&id) {
                if point_in_box(cw, c, s, r) {
                    return Some((id, lp));
                }
            }
        }
        None
    }

    fn start_gizmo_drag(
        &mut self,
        tool: ViewportTool,
        cw: (f64, f64),
        selected_id: Option<&NodeId>,
        selected_bounds: Option<NodeBounds>,
        hit_handle: Option<ResizeHandle>,
        hit_axis: Option<GizmoAxis>,
    ) {
        match tool {
            ViewportTool::Select => {
                if let (Some(h), Some(id), Some((_, size, _, local_pos, _, _))) =
                    (hit_handle, selected_id, selected_bounds)
                {
                    self.gizmo_drag = Some(GizmoDragState {
                        node_id: id.clone(),
                        kind: GizmoKind::Resize {
                            handle: h,
                            start_world: cw,
                            start_local_pos: local_pos,
                            start_size: size,
                        },
                    });
                } else if let (Some(id), Some((center, size, rot, local_pos, _, _))) =
                    (selected_id, selected_bounds)
                {
                    if point_in_box(cw, center, size, rot) {
                        self.gizmo_drag = Some(GizmoDragState {
                            node_id: id.clone(),
                            kind: GizmoKind::Move {
                                axis: GizmoAxis::Free,
                                start_world: cw,
                                start_local_pos: local_pos,
                            },
                        });
                    } else if let Some((pid, lp)) = self.pick_topmost_node(cw) {
                        self.selected = Some(pid.to_string());
                        self.gizmo_drag = Some(GizmoDragState {
                            node_id: pid,
                            kind: GizmoKind::Move {
                                axis: GizmoAxis::Free,
                                start_world: cw,
                                start_local_pos: lp,
                            },
                        });
                    } else {
                        self.selected = None;
                    }
                } else if let Some((pid, lp)) = self.pick_topmost_node(cw) {
                    self.selected = Some(pid.to_string());
                    self.gizmo_drag = Some(GizmoDragState {
                        node_id: pid,
                        kind: GizmoKind::Move {
                            axis: GizmoAxis::Free,
                            start_world: cw,
                            start_local_pos: lp,
                        },
                    });
                }
            }
            ViewportTool::Move => {
                if let (Some(id), Some((_, _, _, local_pos, _, _))) = (selected_id, selected_bounds)
                {
                    self.gizmo_drag = Some(GizmoDragState {
                        node_id: id.clone(),
                        kind: GizmoKind::Move {
                            axis: hit_axis.unwrap_or(GizmoAxis::Free),
                            start_world: cw,
                            start_local_pos: local_pos,
                        },
                    });
                }
            }
            ViewportTool::Rotate => {
                if let (Some(id), Some((center, _, rot, _, _, _))) = (selected_id, selected_bounds)
                {
                    self.gizmo_drag = Some(GizmoDragState {
                        node_id: id.clone(),
                        kind: GizmoKind::Rotate {
                            center_world: center,
                            start_world: cw,
                            start_rotation: rot,
                        },
                    });
                }
            }
            ViewportTool::Resize => {
                if let (Some(id), Some((_, size, _, local_pos, true, _))) =
                    (selected_id, selected_bounds)
                {
                    let handle = match hit_axis {
                        Some(GizmoAxis::X) => ResizeHandle::Right,
                        Some(GizmoAxis::Y) => ResizeHandle::Bottom,
                        _ => ResizeHandle::BottomRight,
                    };
                    self.gizmo_drag = Some(GizmoDragState {
                        node_id: id.clone(),
                        kind: GizmoKind::Resize {
                            handle,
                            start_world: cw,
                            start_local_pos: local_pos,
                            start_size: size,
                        },
                    });
                }
            }
        }
    }

    fn update_gizmo_drag(&mut self, drag: GizmoDragState, cur_w: (f64, f64), shift: bool) {
        let snap = self.gizmo_snap_enabled.then_some(self.gizmo_snap_step);
        match drag.kind {
            GizmoKind::Move {
                axis,
                start_world,
                start_local_pos,
            } => {
                let eff_axis = if axis == GizmoAxis::Free && shift {
                    if (cur_w.0 - start_world.0).abs() >= (cur_w.1 - start_world.1).abs() {
                        GizmoAxis::X
                    } else {
                        GizmoAxis::Y
                    }
                } else {
                    axis
                };
                let parent_rot = self.session.host().with_tree(|t| {
                    t.get(&drag.node_id)
                        .and_then(|n| n.parent.as_ref())
                        .map(|pid| pite_core::global_rotation(t, pid))
                        .unwrap_or(0.0)
                });
                let (s, c) = (-parent_rot).sin_cos();
                let dx = cur_w.0 - start_world.0;
                let dy = cur_w.1 - start_world.1;
                let local_cur = (
                    start_world.0 + dx * c - dy * s,
                    start_world.1 + dx * s + dy * c,
                );
                let (nx, ny) =
                    apply_gizmo_drag(start_local_pos, start_world, local_cur, eff_axis, snap);
                let ck = format!("gizmo:{}", drag.node_id);
                self.undo_history.begin_coalesce(ck.clone());
                let _ = self.set_prop_recorded(
                    &drag.node_id,
                    "position",
                    PropValue::Vec2(nx, ny),
                    Some(ck),
                );
            }
            GizmoKind::Rotate {
                center_world,
                start_world,
                start_rotation,
            } => {
                let rot =
                    apply_rotate_drag(start_rotation, center_world, start_world, cur_w, shift);
                let ck = format!("gizmo:rot:{}", drag.node_id);
                self.undo_history.begin_coalesce(ck.clone());
                let _ = self.set_prop_recorded(
                    &drag.node_id,
                    "rotation",
                    PropValue::Num(rot),
                    Some(ck),
                );
            }
            GizmoKind::Resize {
                handle,
                start_world,
                start_local_pos,
                start_size,
            } => {
                let ((tl_x, tl_y), (nw, nh)) = apply_resize_drag(
                    start_local_pos,
                    start_size,
                    start_world,
                    cur_w,
                    handle,
                    shift,
                    snap,
                );
                let is_sprite = self.session.host().with_tree(|t| {
                    t.get(&drag.node_id).is_some_and(|n| {
                        n.type_name == "Sprite2D" || n.type_name == "AnimatedSprite2D"
                    })
                });
                let (nx, ny) = if is_sprite {
                    // Sprite position is centered, so only shift by half the size change on left/top drag.
                    (
                        start_local_pos.0 + (tl_x - start_local_pos.0) * 0.5,
                        start_local_pos.1 + (tl_y - start_local_pos.1) * 0.5,
                    )
                } else {
                    (tl_x, tl_y)
                };
                let ck = format!("gizmo:size:{}", drag.node_id);
                self.undo_history.begin_coalesce(ck.clone());
                if is_sprite {
                    let is_auto = self.session.host().with_tree(|t| {
                        t.get(&drag.node_id)
                            .and_then(|n| n.props.get_str("size_mode"))
                            .is_none_or(|m| m == "auto")
                    });
                    if is_auto {
                        let _ = self.set_prop_recorded(
                            &drag.node_id,
                            "size_mode",
                            PropValue::Str("stretch".to_string()),
                            Some(ck.clone()),
                        );
                    }
                }
                if (nx - start_local_pos.0).abs() > 1e-6 || (ny - start_local_pos.1).abs() > 1e-6 {
                    let _ = self.set_prop_recorded(
                        &drag.node_id,
                        "position",
                        PropValue::Vec2(nx, ny),
                        Some(ck.clone()),
                    );
                }
                let _ = self.set_prop_recorded(
                    &drag.node_id,
                    "size",
                    PropValue::Vec2(nw, nh),
                    Some(ck),
                );
            }
        }
    }
}

fn point_in_box(wp: (f64, f64), center: (f64, f64), size: (f64, f64), rot: f64) -> bool {
    let dx = wp.0 - center.0;
    let dy = wp.1 - center.1;
    let (s, c) = (-rot).sin_cos();
    let lx = dx * c - dy * s;
    let ly = dx * s + dy * c;
    lx.abs() <= size.0 * 0.5 && ly.abs() <= size.1 * 0.5
}

fn draw_selection_box(
    painter: &egui::Painter,
    selected_bounds: Option<NodeBounds>,
    effective_tool: ViewportTool,
    world_to_vp: &dyn Fn((f64, f64)) -> egui::Pos2,
) -> Vec<(ResizeHandle, egui::Pos2)> {
    let Some((center, size, rot, _, has_size, in_container)) = selected_bounds else {
        return Vec::new();
    };
    let hw = size.0 * 0.5;
    let hh = size.1 * 0.5;
    let (s, c) = rot.sin_cos();
    let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
        .map(|(lx, ly)| world_to_vp((center.0 + lx * c - ly * s, center.1 + lx * s + ly * c)));
    painter.add(egui::Shape::closed_line(
        corners.to_vec(),
        egui::Stroke::new(1.5, crate::theme::ACCENT),
    ));

    if effective_tool != ViewportTool::Select || !has_size || in_container {
        return Vec::new();
    }
    let mid = |a: egui::Pos2, b: egui::Pos2| egui::pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let handles = vec![
        (ResizeHandle::TopLeft, corners[0]),
        (ResizeHandle::Top, mid(corners[0], corners[1])),
        (ResizeHandle::TopRight, corners[1]),
        (ResizeHandle::Right, mid(corners[1], corners[2])),
        (ResizeHandle::BottomRight, corners[2]),
        (ResizeHandle::Bottom, mid(corners[2], corners[3])),
        (ResizeHandle::BottomLeft, corners[3]),
        (ResizeHandle::Left, mid(corners[3], corners[0])),
    ];
    for (_, hp) in &handles {
        let hr = egui::Rect::from_center_size(*hp, egui::vec2(7.0, 7.0));
        painter.rect_filled(hr, 1.0, egui::Color32::WHITE);
        painter.rect_stroke(
            hr,
            1.0,
            egui::Stroke::new(1.0, crate::theme::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    handles
}

fn hit_test_axis(origin: Option<egui::Pos2>, hover_pos: Option<egui::Pos2>) -> Option<GizmoAxis> {
    let (org, p) = (origin?, hover_pos?);
    let x_tip = org + egui::vec2(AXIS_LEN, 0.0);
    let y_tip = org + egui::vec2(0.0, AXIS_LEN);
    if p.x >= org.x && p.x <= x_tip.x + 8.0 && (p.y - org.y).abs() <= 7.0 {
        Some(GizmoAxis::X)
    } else if p.y >= org.y && p.y <= y_tip.y + 8.0 && (p.x - org.x).abs() <= 7.0 {
        Some(GizmoAxis::Y)
    } else {
        None
    }
}

fn draw_axis_gizmos(
    painter: &egui::Painter,
    org: egui::Pos2,
    show_move_gizmos: bool,
    gizmo_drag: Option<&GizmoDragState>,
    hit_axis: Option<GizmoAxis>,
) {
    let x_tip = org + egui::vec2(AXIS_LEN, 0.0);
    let y_tip = org + egui::vec2(0.0, AXIS_LEN);
    let drag_axis = gizmo_drag.and_then(|d| match d.kind {
        GizmoKind::Move { axis, .. } => Some(axis),
        _ => None,
    });
    let active_axis = drag_axis.or(hit_axis);
    let x_col = if active_axis == Some(GizmoAxis::X) {
        egui::Color32::from_rgb(255, 130, 120)
    } else {
        egui::Color32::from_rgb(224, 86, 76)
    };
    let y_col = if active_axis == Some(GizmoAxis::Y) {
        egui::Color32::from_rgb(120, 235, 150)
    } else {
        egui::Color32::from_rgb(76, 195, 110)
    };

    painter.line_segment([org, x_tip], egui::Stroke::new(2.0, x_col));
    painter.line_segment([org, y_tip], egui::Stroke::new(2.0, y_col));
    if show_move_gizmos {
        painter.add(egui::Shape::convex_polygon(
            vec![
                x_tip + egui::vec2(6.0, 0.0),
                x_tip + egui::vec2(-3.0, -4.0),
                x_tip + egui::vec2(-3.0, 4.0),
            ],
            x_col,
            egui::Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![
                y_tip + egui::vec2(0.0, 6.0),
                y_tip + egui::vec2(-4.0, -3.0),
                y_tip + egui::vec2(4.0, -3.0),
            ],
            y_col,
            egui::Stroke::NONE,
        ));
    } else {
        painter.rect_filled(
            egui::Rect::from_center_size(x_tip, egui::vec2(7.0, 7.0)),
            1.0,
            x_col,
        );
        painter.rect_filled(
            egui::Rect::from_center_size(y_tip, egui::vec2(7.0, 7.0)),
            1.0,
            y_col,
        );
    }
}
