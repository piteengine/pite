// SPDX-License-Identifier: MIT OR Apache-2.0
//! Viewport panel: rendering, pan/zoom navigation, toolbar, and overlays.

mod gizmo;
mod gizmo_math;
mod overlays;
mod playtest;
mod tilemap_pill;

use eframe::egui;
use pite_core::{PropValue, Vec2};
use pite_render::{OffscreenRenderer, Renderer2D};

use super::EditorApp;

#[cfg(test)]
pub(crate) use gizmo_math::{
    apply_gizmo_drag, apply_resize_drag, apply_rotate_drag, snap_value, GizmoAxis, ResizeHandle,
};
pub(crate) use gizmo_math::{GizmoDragState, ViewportTool};

struct NodeViewportData {
    id: String,
    type_name: String,
    position: Vec2,
    text: String,
    size: Vec2,
}

/// Minimum and maximum editor viewport zoom multipliers.
pub(crate) const VIEWPORT_MIN_ZOOM: f32 = 0.25;
pub(crate) const VIEWPORT_MAX_ZOOM: f32 = 8.0;

/// Cursor in offscreen pixels from an egui pointer position. The texture
/// stretches uniformly into its rect, so this is a pure rescale.
pub(crate) fn viewport_cursor(
    rect: egui::Rect,
    view: (u32, u32),
    pointer: egui::Pos2,
) -> Option<(f64, f64)> {
    if view.0 == 0 || view.1 == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let x = (pointer.x - rect.min.x) as f64 / rect.width() as f64 * view.0 as f64;
    let y = (pointer.y - rect.min.y) as f64 / rect.height() as f64 * view.1 as f64;
    Some((x, y))
}

/// Compute the fitted, zoomed, and panned viewport rectangle inside `outer_rect`.
pub(crate) fn viewport_frame_rect(
    outer_rect: egui::Rect,
    view: (u32, u32),
    pan: egui::Vec2,
    zoom: f32,
) -> egui::Rect {
    let fitted = fit_view(outer_rect.size(), view);
    let zoom = zoom.clamp(VIEWPORT_MIN_ZOOM, VIEWPORT_MAX_ZOOM);
    egui::Rect::from_center_size(outer_rect.center() + pan, fitted * zoom)
}

/// Update `(pan, zoom)` so `anchor` stays pinned to the same relative point in the viewport.
pub(crate) fn zoom_viewport_at(
    base_center: egui::Pos2,
    pan: egui::Vec2,
    zoom: f32,
    new_zoom: f32,
    anchor: egui::Pos2,
) -> (egui::Vec2, f32) {
    let old_zoom = zoom.clamp(VIEWPORT_MIN_ZOOM, VIEWPORT_MAX_ZOOM);
    let clamped = new_zoom.clamp(VIEWPORT_MIN_ZOOM, VIEWPORT_MAX_ZOOM);
    if (clamped - old_zoom).abs() < f32::EPSILON {
        return (pan, clamped);
    }
    let rel = anchor - (base_center + pan);
    let new_pan = pan + rel * (1.0 - clamped / old_zoom);
    (new_pan, clamped)
}

/// Largest (width, height) with `view`'s aspect that fits inside `avail`.
/// "Contain", not "fill": whichever axis binds first decides the scale, so
/// the viewport grows and shrinks on both axes instead of blowing past the
/// panel on the height axis when the editor is wide.
pub(crate) fn fit_view(avail: egui::Vec2, view: (u32, u32)) -> egui::Vec2 {
    let aspect = (view.0 as f32 / view.1.max(1) as f32).max(0.0001);
    let avail = egui::Vec2::new(avail.x.max(1.0), avail.y.max(1.0));
    if avail.x / avail.y > aspect {
        egui::Vec2::new(avail.y * aspect, avail.y)
    } else {
        egui::Vec2::new(avail.x, avail.x / aspect)
    }
}

impl EditorApp {
    pub(super) fn show_viewport(&mut self, ui: &mut egui::Ui) {
        let (view_w, view_h) = self.view_size;
        self.refresh_viewport_texture(ui, view_w, view_h);

        let textured = self.viewport.is_some() && self.viewport_tex.is_some();
        let avail = ui.available_size();
        // Allocate the full panel so panning/zooming stays clipped inside the
        // viewport bounds without bleeding into neighboring panels.
        let (outer, _outer_painter) = ui.allocate_painter(avail, egui::Sense::click_and_drag());
        let (active_pan, active_zoom) = if self.playing {
            (egui::Vec2::ZERO, 1.0)
        } else {
            self.handle_viewport_navigation(ui, &outer);
            (self.viewport_pan, self.viewport_zoom)
        };
        let view_rect = viewport_frame_rect(outer.rect, (view_w, view_h), active_pan, active_zoom);
        let resp = ui.interact(
            view_rect.intersect(outer.rect),
            ui.scope_id().with("viewport"),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(outer.rect);
        self.viewport_hovered = resp.hovered();
        self.viewport_rect = Some(view_rect);

        if textured {
            if let Some(handle) = self.viewport_tex.as_ref() {
                ui.scope_builder(egui::UiBuilder::new().max_rect(outer.rect), |ui| {
                    ui.set_clip_rect(outer.rect);
                    egui::Image::from_texture(handle).paint_at(ui, view_rect);
                });
            }
        } else {
            self.draw_fallback_viewport(&painter, view_rect, (view_w, view_h));
        }

        if !self.playing && ((active_zoom - 1.0).abs() > 0.001 || active_pan != egui::Vec2::ZERO) {
            painter.rect_stroke(
                view_rect,
                0.0,
                egui::Stroke::new(1.0, crate::theme::PANEL_STROKE),
                egui::StrokeKind::Outside,
            );
        }
        if !self.playing {
            let pill_rects_id = ui.make_persistent_id("viewport_pill_rects");
            let pill_rects: Vec<egui::Rect> =
                ui.data(|d| d.get_temp(pill_rects_id)).unwrap_or_default();
            let hover_pos = ui.input(|i| i.pointer.hover_pos());
            let pointer_over_pill =
                hover_pos.is_some_and(|p| pill_rects.iter().any(|r| r.contains(p)));
            let pointer_blocked = !outer.hovered() || pointer_over_pill;

            let consumed = !pointer_blocked
                && self.handle_plugin_viewport_pointer(ui, view_rect, (view_w, view_h));
            overlays::draw_collision_overlays(&self.session, &painter, view_rect, (view_w, view_h));
            if !consumed {
                let tilemap_paint_active = if !pointer_blocked {
                    self.handle_tilemap_viewport(
                        ui,
                        &painter,
                        outer.rect,
                        view_rect,
                        (view_w, view_h),
                    )
                } else {
                    self.is_tilemap_paint_active()
                };
                let shape_dragged = !pointer_blocked
                    && !tilemap_paint_active
                    && self.handle_shape_and_light_gizmo(
                        ui,
                        &painter,
                        outer.rect,
                        view_rect,
                        (view_w, view_h),
                    );
                if !shape_dragged {
                    self.handle_transform_gizmo(
                        ui,
                        &outer,
                        &painter,
                        view_rect,
                        (view_w, view_h),
                        !tilemap_paint_active && !pointer_blocked,
                    );
                }
            }
            let snapshot = self.editor_snapshot();
            let (errors, actions) = self.editor_plugins.draw_viewport_overlays(ui, snapshot);
            self.apply_plugin_feedback(errors, actions);
            let mut new_pill_rects = Vec::new();
            if let Some(r) = self.draw_viewport_hud(ui, outer.rect) {
                new_pill_rects.push(r);
            }
            let toolbar_rect = self.draw_viewport_toolbar(ui, outer.rect, outer.hovered());
            new_pill_rects.push(toolbar_rect);
            if let Some(r) = self.draw_tilemap_pill(ui, outer.rect, toolbar_rect.right() + 8.0) {
                new_pill_rects.push(r);
            }
            ui.data_mut(|d| d.insert_temp(pill_rects_id, new_pill_rects));
            self.draw_viewport_pick_menu(ui);
        } else {
            self.gizmo_drag = None;
            self.viewport_pick_menu = None;
        }
    }

    fn refresh_viewport_texture(&mut self, ui: &egui::Ui, view_w: u32, view_h: u32) {
        let want_refresh = self.playing || self.viewport_dirty;
        if self.viewport.is_none() && !self.viewport_failed {
            match OffscreenRenderer::new_offscreen(view_w, view_h) {
                Ok(r) => self.viewport = Some(r),
                Err(e) => {
                    self.viewport_failed = true;
                    self.console
                        .push(format!("viewport GPU unavailable, using fallback: {e:#}"));
                }
            }
        }
        let mut fresh_rgba: Option<Vec<u8>> = None;
        let mut render_err: Option<String> = None;
        if let Some(renderer) = self.viewport.as_mut() {
            if want_refresh {
                // The offscreen buffer is the design size: sync the session
                // viewport here, not only while playing, or a fresh or just-
                // stopped session still carries the (800, 600) init and the
                // preview draws shrunken.
                self.session.set_viewport(view_w, view_h);
                if !self.playing {
                    let schemas = self.session.schemas().clone();
                    self.session
                        .host()
                        .with_tree_mut(|tree| pite_core::layout_containers(tree, &schemas));
                }
                let draw = renderer.begin_frame().and_then(|()| {
                    self.session.draw_into(renderer)?;
                    renderer.render_to_rgba()
                });
                match draw {
                    Ok(rgba) => fresh_rgba = Some(rgba),
                    Err(e) => render_err = Some(format!("viewport render failed: {e:#}")),
                }
            }
        }
        if let Some(rgba) = fresh_rgba {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([view_w as usize, view_h as usize], &rgba);
            match self.viewport_tex.as_mut() {
                Some(handle) => handle.set(image, egui::TextureOptions::NEAREST),
                None => {
                    let handle = ui.ctx().load_texture(
                        "pite-viewport",
                        image,
                        egui::TextureOptions::NEAREST,
                    );
                    self.viewport_tex = Some(handle);
                }
            }
            self.viewport_dirty = false;
        }
        if let Some(err) = render_err {
            self.log(err);
        }
    }

    fn draw_fallback_viewport(
        &self,
        painter: &egui::Painter,
        view_rect: egui::Rect,
        (view_w, _view_h): (u32, u32),
    ) {
        let nodes = self.session.host().with_tree(|t| -> Vec<NodeViewportData> {
            t.iter()
                .map(|n| {
                    let position = match n.props.get("position") {
                        Some(PropValue::Vec2(x, y)) => Vec2 { x: *x, y: *y },
                        _ => Vec2::default(),
                    };
                    let text = match n.props.get("text") {
                        Some(PropValue::Str(s)) => s.clone(),
                        _ => String::new(),
                    };
                    let size = match n.props.get("size") {
                        Some(PropValue::Vec2(w, h)) => Vec2 { x: *w, y: *h },
                        _ => Vec2::default(),
                    };
                    NodeViewportData {
                        id: n.id.to_string(),
                        type_name: n.type_name.clone(),
                        position,
                        text,
                        size,
                    }
                })
                .collect()
        });
        let center = view_rect.center();
        let scale = view_rect.width() / view_w.max(1) as f32;
        painter.rect_filled(view_rect, 0.0, crate::theme::BG);
        for node in nodes {
            let p = center
                + egui::Vec2::new(
                    node.position.x as f32 * scale,
                    node.position.y as f32 * scale,
                );
            let color = if node.type_name == "Sprite2D" || node.type_name == "AnimatedSprite2D" {
                egui::Color32::from_rgb(111, 179, 167)
            } else {
                egui::Color32::from_rgb(124, 155, 184)
            };
            painter.circle_filled(p, 6.0, color);
            if node.type_name == "Button" && node.size.x > 0.0 && node.size.y > 0.0 {
                painter.rect_stroke(
                    egui::Rect::from_center_size(
                        p,
                        egui::Vec2::new(node.size.x as f32 * scale, node.size.y as f32 * scale),
                    ),
                    4.0,
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(111, 179, 167)),
                    egui::StrokeKind::Middle,
                );
            }
            let caption = if node.text.is_empty() {
                node.id
            } else {
                node.text
            };
            painter.text(
                p + egui::Vec2::new(10.0, -10.0),
                egui::Align2::LEFT_TOP,
                caption,
                egui::FontId::monospace(11.0),
                egui::Color32::from_rgb(201, 209, 216),
            );
        }
    }

    /// Handle middle-drag / Space+drag panning, cursor-centered zoom, and `Ctrl+0` reset.
    fn handle_viewport_navigation(&mut self, ui: &mut egui::Ui, outer: &egui::Response) {
        let (space_down, reset_pressed, delta, scroll_y, pinch, hover_pos) = ui.input(|i| {
            let reset = outer.hovered() && i.modifiers.command && i.key_pressed(egui::Key::Num0);
            (
                i.key_down(egui::Key::Space),
                reset,
                i.pointer.delta(),
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        if reset_pressed {
            self.viewport_pan = egui::Vec2::ZERO;
            self.viewport_zoom = 1.0;
            return;
        }
        let panning = outer.dragged_by(egui::PointerButton::Middle)
            || (space_down && outer.dragged_by(egui::PointerButton::Primary));
        if panning {
            self.viewport_pan += delta;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if space_down && outer.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if outer.hovered() && (scroll_y.abs() > 0.0 || (pinch - 1.0).abs() > 0.001) {
            let factor = if (pinch - 1.0).abs() > 0.001 {
                pinch
            } else {
                (scroll_y * 0.002).exp()
            };
            let anchor = hover_pos.unwrap_or_else(|| outer.rect.center());
            let (new_pan, new_zoom) = zoom_viewport_at(
                outer.rect.center(),
                self.viewport_pan,
                self.viewport_zoom,
                self.viewport_zoom * factor,
                anchor,
            );
            self.viewport_pan = new_pan;
            self.viewport_zoom = new_zoom;
        }
    }

    fn is_tilemap_paint_active(&self) -> bool {
        if !self.tilemap_pen && !self.tilemap_eraser {
            return false;
        }
        let Some(selected_id) = self.selected.as_deref() else {
            return false;
        };
        let node_id = pite_core::NodeId::from(selected_id.to_string());
        self.session
            .host()
            .with_tree(|t| t.get(&node_id).is_some_and(|n| n.type_name == "TileMap2D"))
    }

    /// Show a compact zoom indicator and reset button when the viewport is panned or zoomed.
    fn draw_viewport_hud(
        &mut self,
        ui: &mut egui::Ui,
        outer_rect: egui::Rect,
    ) -> Option<egui::Rect> {
        if (self.viewport_zoom - 1.0).abs() <= 0.001 && self.viewport_pan == egui::Vec2::ZERO {
            return None;
        }
        let hud_rect = egui::Rect::from_min_max(
            egui::pos2(outer_rect.right() - 200.0, outer_rect.top() + 8.0),
            egui::pos2(outer_rect.right() - 8.0, outer_rect.top() + 36.0),
        );
        let resp = ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(hud_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Min)),
            |ui| {
                egui::Frame::NONE
                    .fill(crate::theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, crate::theme::PANEL_STROKE))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{:.0}%", self.viewport_zoom * 100.0))
                                    .small()
                                    .color(crate::theme::FAINT),
                            );
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new("Reset").small())
                                        .frame(false),
                                )
                                .on_hover_text("Reset viewport pan & zoom (Ctrl+0)")
                                .clicked()
                            {
                                self.viewport_pan = egui::Vec2::ZERO;
                                self.viewport_zoom = 1.0;
                            }
                        });
                    })
                    .response
                    .rect
            },
        );
        Some(resp.inner)
    }

    /// Show the Godot-style edit mode toolbar (Select / Move / Rotate / Resize) and snap toggle.
    fn draw_viewport_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        outer_rect: egui::Rect,
        hovered: bool,
    ) -> egui::Rect {
        if hovered && !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| {
                if !i.modifiers.any() {
                    if i.key_pressed(egui::Key::Q) {
                        self.viewport_tool = ViewportTool::Select;
                    } else if i.key_pressed(egui::Key::W) {
                        self.viewport_tool = ViewportTool::Move;
                    } else if i.key_pressed(egui::Key::E) {
                        self.viewport_tool = ViewportTool::Rotate;
                    } else if i.key_pressed(egui::Key::S) {
                        self.viewport_tool = ViewportTool::Resize;
                    }
                }
            });
        }

        let hud_rect = egui::Rect::from_min_size(
            egui::pos2(outer_rect.left() + 8.0, outer_rect.top() + 8.0),
            egui::vec2(220.0, 24.0),
        );
        let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
            egui::Frame::NONE
                .fill(crate::theme::PANEL)
                .stroke(egui::Stroke::new(1.0, crate::theme::PANEL_STROKE))
                .corner_radius(crate::theme::CORNER_RADIUS)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.set_height(20.0);
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.spacing_mut().button_padding.y = 0.0;
                        let tools = [
                            (
                                ViewportTool::Select,
                                egui_phosphor::regular::CURSOR,
                                "Select Mode (Q)\nCtrl: Rotate • Alt: Move • Ctrl+Alt: Resize",
                            ),
                            (
                                ViewportTool::Move,
                                egui_phosphor::regular::ARROWS_OUT_CARDINAL,
                                "Move Mode (W)\nShift: Lock to single axis",
                            ),
                            (
                                ViewportTool::Rotate,
                                egui_phosphor::regular::ARROW_CLOCKWISE,
                                "Rotate Mode (E)\nShift: Snap to 15° steps",
                            ),
                            (
                                ViewportTool::Resize,
                                egui_phosphor::regular::ARROWS_OUT,
                                "Resize Mode (S)\nShift: Keep aspect ratio",
                            ),
                        ];
                        for (tool, icon, tip) in tools {
                            let active = self.viewport_tool == tool;
                            let col = if active {
                                crate::theme::ACCENT
                            } else {
                                crate::theme::TEXT
                            };
                            let btn =
                                egui::Button::new(egui::RichText::new(icon).size(12.0).color(col))
                                    .frame(false)
                                    .min_size(egui::vec2(18.0, 18.0));
                            if ui.add(btn).on_hover_text(tip).clicked() {
                                self.viewport_tool = tool;
                            }
                        }
                        ui.separator();
                        let label = if self.gizmo_snap_enabled {
                            format!("Snap: {}px", self.gizmo_snap_step as i32)
                        } else {
                            "Snap: Off".to_string()
                        };
                        let color = if self.gizmo_snap_enabled {
                            crate::theme::ACCENT
                        } else {
                            crate::theme::FAINT
                        };
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new(label).small().color(color))
                                    .frame(false),
                            )
                            .on_hover_text("Toggle grid snap for viewport gizmos")
                            .clicked()
                        {
                            self.gizmo_snap_enabled = !self.gizmo_snap_enabled;
                        }
                    });
                })
                .response
                .rect
        });
        resp.inner
    }

    /// Show the RMB node-picker menu in Select mode when multiple nodes overlap under cursor.
    fn draw_viewport_pick_menu(&mut self, ui: &mut egui::Ui) {
        let Some((pos, items)) = self.viewport_pick_menu.clone() else {
            return;
        };
        let mut close = false;
        let area_resp = egui::Area::new(ui.make_persistent_id("viewport_pick_menu"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(140.0);
                    for (id, label) in &items {
                        let is_sel = self.selected.as_deref() == Some(id.as_str());
                        if ui.selectable_label(is_sel, label).clicked() {
                            self.selected = Some(id.clone());
                            close = true;
                        }
                    }
                });
            });
        if close
            || (ui.input(|i| i.pointer.any_pressed()) && !area_resp.response.hovered())
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.viewport_pick_menu = None;
        }
    }

    fn handle_plugin_viewport_pointer(
        &mut self,
        ui: &egui::Ui,
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) -> bool {
        let (pos, kind, button) = ui.input(|i| {
            let pos = i.pointer.hover_pos();
            let kind = if i.pointer.any_pressed() {
                Some("press")
            } else if i.pointer.any_released() {
                Some("release")
            } else if i.pointer.delta() != egui::Vec2::ZERO {
                Some("move")
            } else {
                None
            };
            let button = if i.pointer.primary_down()
                || i.pointer.primary_pressed()
                || i.pointer.primary_released()
            {
                "left"
            } else if i.pointer.secondary_down()
                || i.pointer.secondary_pressed()
                || i.pointer.secondary_released()
            {
                "right"
            } else if i.pointer.button_down(egui::PointerButton::Middle)
                || i.pointer.button_pressed(egui::PointerButton::Middle)
                || i.pointer.button_released(egui::PointerButton::Middle)
            {
                "middle"
            } else {
                "none"
            };
            (pos, kind, button)
        });
        let (Some(cursor_pos), Some(kind)) = (pos, kind) else {
            return false;
        };
        if !view_rect.contains(cursor_pos) {
            return false;
        }
        let Some(offscreen) = viewport_cursor(view_rect, view_size, cursor_pos) else {
            return false;
        };
        let ((cam_x, cam_y), _) = self.session.camera_view();
        let eff_zoom = self.session.effective_zoom();
        let world = pite_render::screen_to_world(
            (offscreen.0 as f32, offscreen.1 as f32),
            (cam_x, cam_y),
            eff_zoom,
            view_size,
        );
        let snapshot = self.editor_snapshot();
        let (consumed, errors, actions) = self.editor_plugins.dispatch_viewport_pointer(
            crate::plugins::ViewportPointerEvent {
                kind,
                x: world.0,
                y: world.1,
                button,
            },
            snapshot,
        );
        self.apply_plugin_feedback(errors, actions);
        consumed
    }
}
