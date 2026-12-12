// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders the interactive sprite-sheet preview canvas and frame overlays.
use eframe::egui;
use pite_render::atlas::AtlasFrame;

use super::atlas::{AtlasEditorState, CanvasDrag};
pub(super) fn clamp_frame(frame: &mut AtlasFrame, sheet: (u32, u32)) {
    let (sw, sh) = (sheet.0.max(1), sheet.1.max(1));
    frame.w = frame.w.clamp(1, sw);
    frame.h = frame.h.clamp(1, sh);
    frame.x = frame.x.min(sw - frame.w);
    frame.y = frame.y.min(sh - frame.h);
}

pub(super) fn draw_checkerboard(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(24, 28, 33));
    let cell = 8.0;
    let mut y = rect.top();
    let mut row = 0usize;
    while y < rect.bottom() {
        let mut x = rect.left();
        let mut col = row % 2;
        while x < rect.right() {
            if col.is_multiple_of(2) {
                let c_rect = egui::Rect::from_min_max(
                    egui::pos2(x, y),
                    egui::pos2((x + cell).min(rect.right()), (y + cell).min(rect.bottom())),
                );
                painter.rect_filled(c_rect, 0.0, egui::Color32::from_rgb(31, 36, 42));
            }
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

pub(super) fn show_sheet_canvas(ui: &mut egui::Ui, ed: &mut AtlasEditorState) {
    let (sw, sh) = (ed.atlas.size.0.max(1) as f32, ed.atlas.size.1.max(1) as f32);
    let avail_w = ui.available_width().max(160.0);
    let est_canvas_h = (ui.available_height() - 48.0).max(80.0);
    let fit_zoom = (avail_w / sw).min(est_canvas_h / sh);
    if ed.zoom <= 0.0 {
        ed.zoom = fit_zoom.clamp(0.25, 4.0);
    }

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("Zoom: {:.0}%", ed.zoom * 100.0))
                .size(11.0)
                .color(crate::theme::FAINT),
        );
        if ui.button("-").clicked() {
            ed.zoom = (ed.zoom * 0.8).clamp(0.25, 8.0);
        }
        if ui.button("+").clicked() {
            ed.zoom = (ed.zoom * 1.25).clamp(0.25, 8.0);
        }
        if ui.button("Fit").clicked() {
            ed.zoom = fit_zoom.clamp(0.25, 8.0);
            ed.pan = egui::Vec2::ZERO;
        }
        if ui.button("1x").clicked() {
            ed.zoom = 1.0;
            ed.pan = egui::Vec2::ZERO;
        }
    });

    let canvas_h = (ui.available_height() - 20.0).max(80.0);
    let (canvas_rect, resp) =
        ui.allocate_exact_size(egui::vec2(avail_w, canvas_h), egui::Sense::click_and_drag());

    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = if scroll > 0.0 { 1.12 } else { 0.89 };
            ed.zoom = (ed.zoom * factor).clamp(0.25, 8.0);
        }
    }

    let img_size = egui::vec2(sw * ed.zoom, sh * ed.zoom);
    let origin = egui::pos2(
        canvas_rect.center().x - img_size.x * 0.5 + ed.pan.x,
        canvas_rect.center().y - img_size.y * 0.5 + ed.pan.y,
    );
    let img_rect = egui::Rect::from_min_size(origin, img_size);

    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, 3.0, egui::Color32::from_rgb(16, 19, 24));
    draw_checkerboard(&painter, img_rect);

    if let Some(tex) = &ed.sheet_tex {
        painter.image(
            tex.id(),
            img_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    // Draw frame boxes
    for (name, frame) in &ed.atlas.frames {
        let is_selected = ed.selected_frame.as_deref() == Some(name.as_str());
        let f_rect = egui::Rect::from_min_size(
            egui::pos2(
                img_rect.left() + frame.x as f32 * ed.zoom,
                img_rect.top() + frame.y as f32 * ed.zoom,
            ),
            egui::vec2(frame.w as f32 * ed.zoom, frame.h as f32 * ed.zoom),
        );
        let stroke = if is_selected {
            egui::Stroke::new(2.0, crate::theme::ACCENT)
        } else {
            egui::Stroke::new(
                1.0,
                egui::Color32::from_rgba_unmultiplied(200, 210, 220, 110),
            )
        };
        if is_selected {
            painter.rect_filled(
                f_rect,
                0.0,
                egui::Color32::from_rgba_unmultiplied(11, 147, 135, 36),
            );
        }
        painter.rect_stroke(f_rect, 0.0, stroke, egui::StrokeKind::Inside);

        if is_selected {
            let handle = egui::Rect::from_center_size(f_rect.right_bottom(), egui::vec2(8.0, 8.0));
            painter.rect_filled(handle, 1.0, crate::theme::ACCENT);
        }
    }

    painter.rect_stroke(
        canvas_rect,
        3.0,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(42, 49, 56)),
        egui::StrokeKind::Inside,
    );

    let zoom = ed.zoom;
    let to_sheet_px = move |pos: egui::Pos2| -> (i32, i32) {
        let px = ((pos.x - img_rect.left()) / zoom).floor() as i32;
        let py = ((pos.y - img_rect.top()) / zoom).floor() as i32;
        (px, py)
    };

    // Click selects frame under cursor
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let (px, py) = to_sheet_px(pos);
            let hit = ed
                .atlas
                .frames
                .iter()
                .find(|(_, f)| {
                    px >= f.x as i32
                        && py >= f.y as i32
                        && px < (f.x + f.w) as i32
                        && py < (f.y + f.h) as i32
                })
                .map(|(n, _)| n.clone());
            if hit.is_some() {
                ed.select_frame(hit);
            }
        }
    }

    // Drag start: middle/Shift pan, resize selected corner, move selected, or draw new frame
    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let middle_or_shift = ui.input(|i| i.pointer.middle_down() || i.modifiers.shift);
            if middle_or_shift {
                ed.drag_mode = Some(CanvasDrag::Pan { last_pos: pos });
            } else if let Some(sel) = ed.selected_frame.clone() {
                if let Some(orig) = ed.atlas.frames.get(&sel).copied() {
                    let f_rect = egui::Rect::from_min_size(
                        egui::pos2(
                            img_rect.left() + orig.x as f32 * ed.zoom,
                            img_rect.top() + orig.y as f32 * ed.zoom,
                        ),
                        egui::vec2(orig.w as f32 * ed.zoom, orig.h as f32 * ed.zoom),
                    );
                    let handle =
                        egui::Rect::from_center_size(f_rect.right_bottom(), egui::vec2(12.0, 12.0));
                    let (px, py) = to_sheet_px(pos);
                    if handle.contains(pos) {
                        ed.drag_mode = Some(CanvasDrag::ResizeFrame { name: sel, orig });
                    } else if f_rect.contains(pos) {
                        ed.drag_mode = Some(CanvasDrag::MoveFrame {
                            name: sel,
                            orig,
                            anchor_px: (px, py),
                        });
                    } else {
                        start_draw_drag(ed, pos, img_rect);
                    }
                } else {
                    start_draw_drag(ed, pos, img_rect);
                }
            } else {
                start_draw_drag(ed, pos, img_rect);
            }
        }
    }

    if resp.dragged() {
        if let (Some(pos), Some(mode)) = (resp.interact_pointer_pos(), ed.drag_mode.clone()) {
            let sheet = ed.atlas.size;
            let sw_u = sheet.0.max(1);
            let sh_u = sheet.1.max(1);
            match mode {
                CanvasDrag::Pan { last_pos } => {
                    ed.pan += pos - last_pos;
                    ed.drag_mode = Some(CanvasDrag::Pan { last_pos: pos });
                }
                CanvasDrag::DrawNew { start, frame_name } => {
                    let (px, py) = to_sheet_px(pos);
                    let cur_x = (px.max(0) as u32).min(sw_u - 1);
                    let cur_y = (py.max(0) as u32).min(sh_u - 1);
                    let x0 = start.0.min(cur_x);
                    let y0 = start.1.min(cur_y);
                    let w = start.0.abs_diff(cur_x).max(1);
                    let h = start.1.abs_diff(cur_y).max(1);
                    let mut next = AtlasFrame { x: x0, y: y0, w, h };
                    clamp_frame(&mut next, sheet);
                    ed.atlas.frames.insert(frame_name, next);
                    ed.dirty = true;
                }
                CanvasDrag::MoveFrame {
                    name,
                    orig,
                    anchor_px,
                } => {
                    let (px, py) = to_sheet_px(pos);
                    let dx = px - anchor_px.0;
                    let dy = py - anchor_px.1;
                    let mut moved = orig;
                    moved.x = (orig.x as i32 + dx).max(0) as u32;
                    moved.y = (orig.y as i32 + dy).max(0) as u32;
                    clamp_frame(&mut moved, sheet);
                    if let Some(slot) = ed.atlas.frames.get_mut(&name) {
                        *slot = moved;
                        ed.dirty = true;
                    }
                }
                CanvasDrag::ResizeFrame { name, orig } => {
                    let (px, py) = to_sheet_px(pos);
                    let w = (px - orig.x as i32 + 1).max(1) as u32;
                    let h = (py - orig.y as i32 + 1).max(1) as u32;
                    let mut resized = AtlasFrame {
                        x: orig.x,
                        y: orig.y,
                        w,
                        h,
                    };
                    clamp_frame(&mut resized, sheet);
                    if let Some(slot) = ed.atlas.frames.get_mut(&name) {
                        *slot = resized;
                        ed.dirty = true;
                    }
                }
            }
        }
    }

    if resp.drag_stopped() {
        ed.drag_mode = None;
    }

    ui.label(
        egui::RichText::new(
            "Click: select • Drag: draw/move • Corner: resize • Wheel/Shift+drag: zoom/pan",
        )
        .size(10.0)
        .color(crate::theme::FAINT),
    );
}

fn start_draw_drag(ed: &mut AtlasEditorState, pos: egui::Pos2, img_rect: egui::Rect) {
    let sw = ed.atlas.size.0.max(1);
    let sh = ed.atlas.size.1.max(1);
    let px = (((pos.x - img_rect.left()) / ed.zoom).floor() as i32).clamp(0, sw as i32 - 1) as u32;
    let py = (((pos.y - img_rect.top()) / ed.zoom).floor() as i32).clamp(0, sh as i32 - 1) as u32;
    let frame_name = ed.next_frame_name("frame_");
    ed.atlas.frames.insert(
        frame_name.clone(),
        AtlasFrame {
            x: px,
            y: py,
            w: 1,
            h: 1,
        },
    );
    ed.select_frame(Some(frame_name.clone()));
    ed.dirty = true;
    ed.drag_mode = Some(CanvasDrag::DrawNew {
        start: (px, py),
        frame_name,
    });
}
