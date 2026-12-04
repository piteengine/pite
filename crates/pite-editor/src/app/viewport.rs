// SPDX-License-Identifier: MIT OR Apache-2.0
use std::time::Instant;

use eframe::egui::{self};
use pite_core::{PropValue, Vec2};
use pite_render::{OffscreenRenderer, Renderer2D};
use pite_runtime::{GameSession, SessionOptions};

use super::EditorApp;

struct NodeViewportData {
    id: String,
    type_name: String,
    position: Vec2,
    text: String,
    size: Vec2,
}

/// egui keys forwarded to the running scene, with the `pite.held` /
/// `pite.pressed` names scripts use. Level-read each frame while playing.
const GAME_KEYS: &[(egui::Key, &str)] = &[
    (egui::Key::Space, "Space"),
    (egui::Key::Enter, "Enter"),
    (egui::Key::Escape, "Escape"),
    (egui::Key::Tab, "Tab"),
    (egui::Key::Backspace, "Backspace"),
    (egui::Key::ArrowLeft, "ArrowLeft"),
    (egui::Key::ArrowRight, "ArrowRight"),
    (egui::Key::ArrowUp, "ArrowUp"),
    (egui::Key::ArrowDown, "ArrowDown"),
    (egui::Key::A, "A"),
    (egui::Key::B, "B"),
    (egui::Key::C, "C"),
    (egui::Key::D, "D"),
    (egui::Key::E, "E"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::I, "I"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::L, "L"),
    (egui::Key::M, "M"),
    (egui::Key::N, "N"),
    (egui::Key::O, "O"),
    (egui::Key::P, "P"),
    (egui::Key::Q, "Q"),
    (egui::Key::R, "R"),
    (egui::Key::S, "S"),
    (egui::Key::T, "T"),
    (egui::Key::U, "U"),
    (egui::Key::V, "V"),
    (egui::Key::W, "W"),
    (egui::Key::X, "X"),
    (egui::Key::Y, "Y"),
    (egui::Key::Z, "Z"),
    (egui::Key::Num0, "0"),
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
    (egui::Key::Num4, "4"),
    (egui::Key::Num5, "5"),
    (egui::Key::Num6, "6"),
    (egui::Key::Num7, "7"),
    (egui::Key::Num8, "8"),
    (egui::Key::Num9, "9"),
];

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

/// Active viewport edit mode (Godot-style).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ViewportTool {
    #[default]
    Select,
    Move,
    Rotate,
    Resize,
}

/// Active drag axis for the viewport transform gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GizmoAxis {
    Free,
    X,
    Y,
}

/// Which of the 8 bounding-box handles (or axis resize) is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Active transform gizmo drag payload.
#[derive(Clone, Debug)]
pub(crate) enum GizmoKind {
    Move {
        axis: GizmoAxis,
        start_world: (f64, f64),
        start_local_pos: (f64, f64),
    },
    Rotate {
        center_world: (f64, f64),
        start_world: (f64, f64),
        start_rotation: f64,
    },
    Resize {
        handle: ResizeHandle,
        start_world: (f64, f64),
        start_local_pos: (f64, f64),
        start_size: (f64, f64),
    },
}

/// Active transform gizmo drag state.
#[derive(Clone, Debug)]
pub(crate) struct GizmoDragState {
    pub(crate) node_id: pite_core::NodeId,
    pub(crate) kind: GizmoKind,
}

/// Snap `value` to the nearest multiple of `step` when `step > 0.0`.
pub(crate) fn snap_value(value: f64, step: f64) -> f64 {
    if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    }
}

/// Compute the new local `(x, y)` position for a transform gizmo drag.
pub(crate) fn apply_gizmo_drag(
    start_local: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    axis: GizmoAxis,
    snap: Option<f64>,
) -> (f64, f64) {
    let dx = match axis {
        GizmoAxis::Free | GizmoAxis::X => cur_world.0 - start_world.0,
        GizmoAxis::Y => 0.0,
    };
    let dy = match axis {
        GizmoAxis::Free | GizmoAxis::Y => cur_world.1 - start_world.1,
        GizmoAxis::X => 0.0,
    };
    let mut nx = start_local.0 + dx;
    let mut ny = start_local.1 + dy;
    if let Some(step) = snap {
        if matches!(axis, GizmoAxis::Free | GizmoAxis::X) {
            nx = snap_value(nx, step);
        }
        if matches!(axis, GizmoAxis::Free | GizmoAxis::Y) {
            ny = snap_value(ny, step);
        }
    }
    (nx, ny)
}

/// Compute the new `rotation` (radians) for a rotate drag.
pub(crate) fn apply_rotate_drag(
    start_rotation: f64,
    center_world: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    snap_15_deg: bool,
) -> f64 {
    let a0 = (start_world.1 - center_world.1).atan2(start_world.0 - center_world.0);
    let a1 = (cur_world.1 - center_world.1).atan2(cur_world.0 - center_world.0);
    let mut rot = start_rotation + (a1 - a0);
    if snap_15_deg {
        rot = snap_value(rot, 15.0_f64.to_radians());
    }
    rot
}

/// Compute `(new_pos, new_size)` for a bounding-box handle or resize drag.
pub(crate) fn apply_resize_drag(
    start_pos: (f64, f64),
    start_size: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    handle: ResizeHandle,
    keep_aspect: bool,
    snap: Option<f64>,
) -> ((f64, f64), (f64, f64)) {
    let mut dx = cur_world.0 - start_world.0;
    let mut dy = cur_world.1 - start_world.1;
    if let Some(step) = snap {
        dx = snap_value(dx, step);
        dy = snap_value(dy, step);
    }

    let (moves_left, moves_right) = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::BottomLeft => (true, false),
        ResizeHandle::TopRight | ResizeHandle::Right | ResizeHandle::BottomRight => (false, true),
        ResizeHandle::Top | ResizeHandle::Bottom => (false, false),
    };
    let (moves_top, moves_bottom) = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Top | ResizeHandle::TopRight => (true, false),
        ResizeHandle::BottomLeft | ResizeHandle::Bottom | ResizeHandle::BottomRight => {
            (false, true)
        }
        ResizeHandle::Left | ResizeHandle::Right => (false, false),
    };

    let mut nx = start_pos.0;
    let mut ny = start_pos.1;
    let mut nw = start_size.0;
    let mut nh = start_size.1;

    if moves_left {
        let clamped_dx = dx.min(start_size.0 - 1.0);
        nx += clamped_dx;
        nw -= clamped_dx;
    } else if moves_right {
        nw = (start_size.0 + dx).max(1.0);
    }

    if moves_top {
        let clamped_dy = dy.min(start_size.1 - 1.0);
        ny += clamped_dy;
        nh -= clamped_dy;
    } else if moves_bottom {
        nh = (start_size.1 + dy).max(1.0);
    }

    if keep_aspect && start_size.0 > 0.0 && start_size.1 > 0.0 {
        let aspect = start_size.0 / start_size.1;
        if moves_left || moves_right {
            let target_h = (nw / aspect).max(1.0);
            if moves_top {
                ny += nh - target_h;
            }
            nh = target_h;
        } else if moves_top || moves_bottom {
            let target_w = (nh * aspect).max(1.0);
            nw = target_w;
        }
    }

    ((nx, ny), (nw.max(1.0), nh.max(1.0)))
}

/// Minimum and maximum editor viewport zoom multipliers.
pub(crate) const VIEWPORT_MIN_ZOOM: f32 = 0.25;
pub(crate) const VIEWPORT_MAX_ZOOM: f32 = 8.0;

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
    pub(super) fn toggle_play(&mut self) {
        if !self.playing && !self.workspace_trusted {
            self.trust_modal_open = true;
            return;
        }
        // A fresh run starts from what is on disk: persist the open scene and
        // script first. Resuming from Pause must not save playtest mutations.
        if !self.playing && !self.play_session_active {
            self.save_all();
            self.play_session_active = true;
        }
        self.playing = !self.playing;
        if self.playing {
            self.switch_workspace_tab(super::Tab::Viewport);
        }
        self.last_frame = Instant::now();
        pite_script::input_clear();
    }

    /// Pause without starting or saving a session. The playtest state stays in
    /// memory so a warning modal can be answered without losing progress.
    pub(super) fn pause_playtest(&mut self) {
        if !self.playing {
            return;
        }
        self.playing = false;
        self.last_frame = Instant::now();
        pite_script::input_clear();
    }

    /// Forward viewport input to the running scene's script input state.
    /// Reads level state (`key_down`) and lets `input_set_key` derive edges;
    /// runs before `session.frame()` so scripts consume this frame's state.
    pub(super) fn pump_game_input(&mut self, ctx: &egui::Context) {
        let (view_w, view_h) = self.view_size;
        self.session.set_viewport(view_w, view_h);
        if !(self.playing && self.viewport_hovered) || self.playtest_save_modal_open {
            // Input is not being forwarded this frame (pointer left the viewport
            // or a modal took focus). Release held keys instead of leaving the
            // last forwarded state stuck in the running scene.
            pite_script::input_release_all();
            return;
        }
        let rect = self.viewport_rect;
        ctx.input(|i| {
            for (key, name) in GAME_KEYS {
                pite_script::input_set_key(name, i.key_down(*key));
            }
            pite_script::input_set_key("Shift", i.modifiers.shift);
            pite_script::input_set_key("Control", i.modifiers.ctrl);
            pite_script::input_set_key("Alt", i.modifiers.alt);
            if let (Some(rect), Some(pos)) = (rect, i.pointer.hover_pos()) {
                if let Some((x, y)) = viewport_cursor(rect, (view_w, view_h), pos) {
                    pite_script::input_set_mouse(x, y);
                }
            }
            pite_script::input_set_key(
                "MouseLeft",
                i.pointer.button_down(egui::PointerButton::Primary),
            );
            pite_script::input_set_key(
                "MouseRight",
                i.pointer.button_down(egui::PointerButton::Secondary),
            );
            pite_script::input_set_key(
                "MouseMiddle",
                i.pointer.button_down(egui::PointerButton::Middle),
            );
        });
    }

    pub(super) fn stop(&mut self) {
        pite_script::input_clear();
        match GameSession::open_with_options(
            &self.scene_path,
            SessionOptions {
                no_reload: false,
                safe_mode: !self.workspace_trusted,
                allow_plugin_errors: true,
            },
        ) {
            Ok(mut session) => {
                session.set_pause_on_error(true);
                self.session = session;
                self.playing = false;
                self.play_session_active = false;
                self.playtest_save_modal_open = false;
                self.playtest_save_action = None;
                self.playtest_save_focus_default = false;
                self.viewport_dirty = true;
            }
            Err(e) => self.log(format!("stop failed: {e:#}")),
        }
    }

    pub(super) fn show_viewport(&mut self, ui: &mut egui::Ui) {
        let (view_w, view_h) = self.view_size;
        let want_refresh = self.playing || self.viewport_dirty;
        if self.viewport.is_none() && !self.viewport_failed {
            match OffscreenRenderer::new_offscreen(view_w, view_h) {
                Ok(r) => {
                    self.viewport = Some(r);
                }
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
                let color = if node.type_name == "Sprite2D" || node.type_name == "AnimatedSprite2D"
                {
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
        if !self.playing && ((active_zoom - 1.0).abs() > 0.001 || active_pan != egui::Vec2::ZERO) {
            painter.rect_stroke(
                view_rect,
                0.0,
                egui::Stroke::new(1.0, crate::theme::PANEL_STROKE),
                egui::StrokeKind::Outside,
            );
        }
        if !self.playing {
            let consumed = self.handle_plugin_viewport_pointer(ui, view_rect, (view_w, view_h));
            if !consumed {
                self.handle_tilemap_viewport(ui, &painter, view_rect, (view_w, view_h));
                self.handle_transform_gizmo(ui, &outer, &painter, view_rect, (view_w, view_h));
            }
            draw_collision_overlays(&self.session, &painter, view_rect, (view_w, view_h));
            let snapshot = self.editor_snapshot();
            let (errors, actions) = self.editor_plugins.draw_viewport_overlays(ui, snapshot);
            self.apply_plugin_feedback(errors, actions);
            self.draw_viewport_hud(ui, outer.rect);
            self.draw_viewport_toolbar(ui, outer.rect, outer.hovered());
            self.draw_viewport_pick_menu(ui);
        } else {
            self.gizmo_drag = None;
            self.viewport_pick_menu = None;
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

    /// Show a compact zoom indicator and reset button when the viewport is panned or zoomed.
    fn draw_viewport_hud(&mut self, ui: &mut egui::Ui, outer_rect: egui::Rect) {
        if (self.viewport_zoom - 1.0).abs() <= 0.001 && self.viewport_pan == egui::Vec2::ZERO {
            return;
        }
        let hud_rect = egui::Rect::from_min_max(
            egui::pos2(outer_rect.right() - 200.0, outer_rect.top() + 8.0),
            egui::pos2(outer_rect.right() - 8.0, outer_rect.top() + 36.0),
        );
        ui.scope_builder(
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
                    });
            },
        );
    }

    /// Show the Godot-style edit mode toolbar (Select / Move / Rotate / Resize) and snap toggle.
    fn draw_viewport_toolbar(&mut self, ui: &mut egui::Ui, outer_rect: egui::Rect, hovered: bool) {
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
        ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
            egui::Frame::NONE
                .fill(crate::theme::PANEL)
                .stroke(egui::Stroke::new(1.0, crate::theme::PANEL_STROKE))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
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
                });
        });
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

    /// Draw and handle Godot-style viewport edit modes (Select / Move / Rotate / Resize).
    fn handle_transform_gizmo(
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

        // Helper closure to compute world-space OBB `(center, size, rotation_rad, local_pos, has_size, in_container)`
        type NodeBounds = ((f64, f64), (f64, f64), f64, (f64, f64), bool, bool);
        let schemas = self.session.schemas().clone();
        let node_bounds = |id: &pite_core::NodeId| -> Option<NodeBounds> {
            let info = self.session.host().with_tree(|t| {
                let n = t.get(id)?;
                if n.type_name == "TileMap2D"
                    && (self.tilemap_selected_frame.is_some() || self.tilemap_eraser)
                {
                    return None;
                }
                let local_pos = match n.props.get("position") {
                    Some(PropValue::Vec2(x, y)) => (*x, *y),
                    _ => return None,
                };
                let gp = pite_core::global_position(t, id);
                let rot = match n.props.get("rotation") {
                    Some(PropValue::Num(r)) => *r,
                    _ => 0.0,
                };
                let size_prop = match n.props.get("size") {
                    Some(PropValue::Vec2(w, h)) => Some((*w, *h)),
                    _ => None,
                };
                let in_container = n
                    .parent
                    .as_ref()
                    .and_then(|pid| t.get(pid))
                    .is_some_and(|p| {
                        schemas
                            .inheritance_chain(&p.type_name)
                            .contains(&"Container")
                    });
                let atlas_frame = if size_prop.is_none()
                    && (n.type_name == "Sprite2D" || n.type_name == "AnimatedSprite2D")
                {
                    let atlas_res = match n.props.get("atlas") {
                        Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                        _ => None,
                    };
                    let frame_name = match n.props.get("frame") {
                        Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                        _ => None,
                    };
                    Some((atlas_res, frame_name))
                } else {
                    None
                };
                Some((gp, rot, local_pos, size_prop, in_container, atlas_frame))
            })?;

            let (gp, rot, local_pos, size_prop, in_container, atlas_frame) = info;
            if let Some((w, h)) = size_prop {
                Some((
                    (gp.0 + w * 0.5, gp.1 + h * 0.5),
                    (w, h),
                    rot,
                    local_pos,
                    true,
                    in_container,
                ))
            } else if let Some((Some(atlas_res), frame_opt)) = atlas_frame {
                let mut sz = (32.0, 32.0);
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
                Some((gp, sz, rot, local_pos, false, in_container))
            } else {
                Some((gp, (24.0, 24.0), rot, local_pos, false, in_container))
            }
        };

        let point_in_box =
            |wp: (f64, f64), center: (f64, f64), size: (f64, f64), rot: f64| -> bool {
                let dx = wp.0 - center.0;
                let dy = wp.1 - center.1;
                let (s, c) = (-rot).sin_cos();
                let lx = dx * c - dy * s;
                let ly = dx * s + dy * c;
                lx.abs() <= size.0 * 0.5 && ly.abs() <= size.1 * 0.5
            };

        let box_corners_vp = |center: (f64, f64), size: (f64, f64), rot: f64| -> [egui::Pos2; 4] {
            let hw = size.0 * 0.5;
            let hh = size.1 * 0.5;
            let (s, c) = rot.sin_cos();
            let local = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
            local.map(|(lx, ly)| {
                let wx = center.0 + lx * c - ly * s;
                let wy = center.1 + lx * s + ly * c;
                world_to_vp((wx, wy))
            })
        };

        // Handle RMB context menu in Select mode
        let mut pending_pick_menu = None;
        if effective_tool == ViewportTool::Select
            && secondary_clicked
            && outer.hovered()
            && !space_down
        {
            if let (Some(cp), Some(cw)) = (hover_pos, cursor_world) {
                let ids: Vec<(pite_core::NodeId, String)> = self.session.host().with_tree(|t| {
                    t.iter()
                        .map(|n| (n.id.clone(), format!("{} ({})", n.name, n.type_name)))
                        .collect()
                });
                let mut hits = Vec::new();
                for (id, label) in ids.into_iter().rev() {
                    if let Some((center, size, rot, _, _, _)) = node_bounds(&id) {
                        if point_in_box(cw, center, size, rot) {
                            hits.push((id.to_string(), label));
                        }
                    }
                }
                if !hits.is_empty() {
                    pending_pick_menu = Some((cp, hits));
                }
            }
        }

        let selected_id = self.selected.clone().map(pite_core::NodeId::from);
        let selected_bounds = selected_id.as_ref().and_then(node_bounds);

        // 8 resize handles in Select mode (only for Control nodes outside a Container)
        let mut handle_positions: Vec<(ResizeHandle, egui::Pos2)> = Vec::new();
        if let Some((center, size, rot, _, has_size, in_container)) = selected_bounds {
            let corners = box_corners_vp(center, size, rot);
            // Bounding box shared in all modes
            painter.add(egui::Shape::closed_line(
                corners.to_vec(),
                egui::Stroke::new(1.5, crate::theme::ACCENT),
            ));

            if effective_tool == ViewportTool::Select && has_size && !in_container {
                let mid =
                    |a: egui::Pos2, b: egui::Pos2| egui::pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                handle_positions = vec![
                    (ResizeHandle::TopLeft, corners[0]),
                    (ResizeHandle::Top, mid(corners[0], corners[1])),
                    (ResizeHandle::TopRight, corners[1]),
                    (ResizeHandle::Right, mid(corners[1], corners[2])),
                    (ResizeHandle::BottomRight, corners[2]),
                    (ResizeHandle::Bottom, mid(corners[2], corners[3])),
                    (ResizeHandle::BottomLeft, corners[3]),
                    (ResizeHandle::Left, mid(corners[3], corners[0])),
                ];
                for (_, hp) in &handle_positions {
                    let hr = egui::Rect::from_center_size(*hp, egui::vec2(7.0, 7.0));
                    painter.rect_filled(hr, 1.0, egui::Color32::WHITE);
                    painter.rect_stroke(
                        hr,
                        1.0,
                        egui::Stroke::new(1.0, crate::theme::ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }

        // Axis gizmos for Move (2 arrows, no free center) and Resize (2 square-tipped axes, Control only)
        const AXIS_LEN: f32 = 42.0;
        let show_move_gizmos = effective_tool == ViewportTool::Move && selected_bounds.is_some();
        let show_resize_gizmos = effective_tool == ViewportTool::Resize
            && selected_bounds.is_some_and(|(_, _, _, _, has_size, _)| has_size);

        let origin = selected_bounds.map(|(c, _, _, _, _, _)| world_to_vp(c));
        let hit_axis = if show_move_gizmos || show_resize_gizmos {
            if let (Some(org), Some(p)) = (origin, hover_pos) {
                let x_tip = org + egui::vec2(AXIS_LEN, 0.0);
                let y_tip = org + egui::vec2(0.0, AXIS_LEN);
                if p.x >= org.x && p.x <= x_tip.x + 8.0 && (p.y - org.y).abs() <= 7.0 {
                    Some(GizmoAxis::X)
                } else if p.y >= org.y && p.y <= y_tip.y + 8.0 && (p.x - org.x).abs() <= 7.0 {
                    Some(GizmoAxis::Y)
                } else {
                    None
                }
            } else {
                None
            }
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

        // Start drag on primary press inside viewport
        if !space_down && primary_pressed && outer.hovered() {
            if let (Some(cp), Some(cw)) = (hover_pos, cursor_world) {
                if view_rect.contains(cp) {
                    match effective_tool {
                        ViewportTool::Select => {
                            if let (Some(h), Some(id), Some((_, size, _, local_pos, _, _))) =
                                (hit_handle, selected_id.as_ref(), selected_bounds)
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
                                (selected_id.as_ref(), selected_bounds)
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
                                } else {
                                    // Pick topmost node under cursor and start dragging it
                                    let ids: Vec<pite_core::NodeId> = self
                                        .session
                                        .host()
                                        .with_tree(|t| t.iter().map(|n| n.id.clone()).collect());
                                    let mut picked = None;
                                    for id in ids.into_iter().rev() {
                                        if let Some((c, s, r, lp, _, _)) = node_bounds(&id) {
                                            if point_in_box(cw, c, s, r) {
                                                picked = Some((id, lp));
                                                break;
                                            }
                                        }
                                    }
                                    if let Some((pid, lp)) = picked {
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
                                }
                            } else {
                                let ids: Vec<pite_core::NodeId> = self
                                    .session
                                    .host()
                                    .with_tree(|t| t.iter().map(|n| n.id.clone()).collect());
                                for id in ids.into_iter().rev() {
                                    if let Some((c, s, r, lp, _, _)) = node_bounds(&id) {
                                        if point_in_box(cw, c, s, r) {
                                            self.selected = Some(id.to_string());
                                            self.gizmo_drag = Some(GizmoDragState {
                                                node_id: id,
                                                kind: GizmoKind::Move {
                                                    axis: GizmoAxis::Free,
                                                    start_world: cw,
                                                    start_local_pos: lp,
                                                },
                                            });
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        ViewportTool::Move => {
                            if let (Some(id), Some((_, _, _, local_pos, _, _))) =
                                (selected_id.as_ref(), selected_bounds)
                            {
                                let axis = hit_axis.unwrap_or(GizmoAxis::Free);
                                self.gizmo_drag = Some(GizmoDragState {
                                    node_id: id.clone(),
                                    kind: GizmoKind::Move {
                                        axis,
                                        start_world: cw,
                                        start_local_pos: local_pos,
                                    },
                                });
                            }
                        }
                        ViewportTool::Rotate => {
                            if let (Some(id), Some((center, _, rot, _, _, _))) =
                                (selected_id.as_ref(), selected_bounds)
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
                                (selected_id.as_ref(), selected_bounds)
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
            }
        }

        // Update active drag
        if !primary_down {
            if self.gizmo_drag.is_some() {
                self.gizmo_drag = None;
                self.undo_history.end_coalesce();
            }
        } else if let (Some(drag), Some(cur_w)) = (self.gizmo_drag.clone(), cursor_world) {
            let snap = if self.gizmo_snap_enabled {
                Some(self.gizmo_snap_step)
            } else {
                None
            };
            match drag.kind {
                GizmoKind::Move {
                    axis,
                    start_world,
                    start_local_pos,
                } => {
                    let eff_axis = if axis == GizmoAxis::Free && modifiers.shift {
                        if (cur_w.0 - start_world.0).abs() >= (cur_w.1 - start_world.1).abs() {
                            GizmoAxis::X
                        } else {
                            GizmoAxis::Y
                        }
                    } else {
                        axis
                    };
                    let (nx, ny) =
                        apply_gizmo_drag(start_local_pos, start_world, cur_w, eff_axis, snap);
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
                    let rot = apply_rotate_drag(
                        start_rotation,
                        center_world,
                        start_world,
                        cur_w,
                        modifiers.shift,
                    );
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
                    let ((nx, ny), (nw, nh)) = apply_resize_drag(
                        start_local_pos,
                        start_size,
                        start_world,
                        cur_w,
                        handle,
                        modifiers.shift,
                        snap,
                    );
                    let ck = format!("gizmo:size:{}", drag.node_id);
                    self.undo_history.begin_coalesce(ck.clone());
                    if (nx - start_local_pos.0).abs() > 1e-6
                        || (ny - start_local_pos.1).abs() > 1e-6
                    {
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
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if (hit_axis.is_some() || hit_handle.is_some()) && !space_down {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // Draw Move / Resize 2-axis gizmos (no free center)
        if let Some(org) = origin {
            if show_move_gizmos || show_resize_gizmos {
                let x_tip = org + egui::vec2(AXIS_LEN, 0.0);
                let y_tip = org + egui::vec2(0.0, AXIS_LEN);
                let drag_axis = self.gizmo_drag.as_ref().and_then(|d| match d.kind {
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
                    // Arrowheads for Move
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
                    // Square tips for Resize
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
        }
        if let Some(menu) = pending_pick_menu {
            self.viewport_pick_menu = Some(menu);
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

    fn handle_tilemap_viewport(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        view_rect: egui::Rect,
        view_size: (u32, u32),
    ) {
        let Some(selected_id) = self.selected.clone() else {
            return;
        };
        let node_id = pite_core::NodeId::from(selected_id.clone());
        let is_tilemap = self
            .session
            .host()
            .with_tree(|t| t.get(&node_id).is_some_and(|n| n.type_name == "TileMap2D"));
        if !is_tilemap {
            return;
        }

        let doc_opt = self.session.host().get_tilemap_doc(&selected_id);
        let Some(mut doc) = doc_opt else {
            return;
        };

        let origin = self
            .session
            .host()
            .with_tree(|t| pite_core::global_position(t, &node_id));
        let tile_size = (doc.tile_size[0] as f64, doc.tile_size[1] as f64);
        let ((cam_x, cam_y), _cam_zoom) = self.session.camera_view();
        let eff_zoom = self.session.effective_zoom();

        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let Some(cursor_pos) = hover_pos else {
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

        // Handle paint clicks / drags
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
                    self.undo_history
                        .push(super::undo::UndoCommand::TileMapStroke {
                            node_id: selected_id.clone(),
                            path: fs_path,
                            layer: self.tilemap_active_layer,
                            cells: vec![super::undo::TileCellChange {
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

fn draw_collision_overlays(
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
