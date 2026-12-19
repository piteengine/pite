// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dope Sheet canvas, grid, playhead, and keyframe mouse interaction.

use eframe::egui;
use pite_anim::{
    AnimationClip, AnimationLibrary, BezierHandleMode, BezierKeyframe, MethodKeyframe,
    PropertyKeyframe, Track,
};
use pite_core::PropValue;

use super::super::animation_curve::{px_to_time, time_to_px};
use super::super::EditorApp;
use super::timeline::{sort_track_keyframes, track_keyframe_times, ROW_H, RULER_H};
use crate::theme;

pub(super) struct DopesheetCtx<'a> {
    pub(super) lib: &'a AnimationLibrary,
    pub(super) clip: &'a mut AnimationClip,
    pub(super) node_groups: &'a [(String, Vec<usize>)],
    pub(super) row_y_for_track: &'a [(usize, f32)],
    pub(super) size: egui::Vec2,
}

impl EditorApp {
    pub(super) fn show_dopesheet(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &mut DopesheetCtx<'_>,
    ) -> (bool, bool) {
        let lib = ctx.lib;
        let edited_clip = &mut *ctx.clip;
        let node_groups = ctx.node_groups;
        let row_y_for_track = ctx.row_y_for_track;
        let timeline_w = ctx.size.x;
        let avail_h = ctx.size.y;
        let mut mutated = false;
        let mut committed_drag = false;

        ui.allocate_ui_with_layout(
            egui::vec2(timeline_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let content_w = (edited_clip.duration as f32 * self.anim_editor.zoom_px_per_sec
                    + 60.0)
                    .max(timeline_w);
                let total_rows = node_groups.len() + edited_clip.tracks.len() + 1;
                let content_h = (total_rows as f32 * ROW_H + RULER_H).max(avail_h);

                egui::ScrollArea::horizontal()
                    .id_salt("anim_dopesheet_hscroll")
                    .max_width(timeline_w)
                    .show(ui, |ui| {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(content_w, content_h),
                            egui::Sense::click_and_drag(),
                        );
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, 2.0, theme::PANEL);

                        draw_dopesheet_grid(
                            &painter,
                            rect,
                            edited_clip.duration,
                            self.anim_editor.pan_time,
                            self.anim_editor.zoom_px_per_sec,
                            row_y_for_track,
                        );

                        if resp.hovered() {
                            let (ctrl, scroll_y) =
                                ui.input(|i| (i.modifiers.command, i.smooth_scroll_delta.y));
                            if ctrl && scroll_y.abs() > 0.1 {
                                let factor = (1.0 + scroll_y * 0.003).clamp(0.5, 2.0);
                                self.anim_editor.zoom_px_per_sec =
                                    (self.anim_editor.zoom_px_per_sec * factor).clamp(20.0, 800.0);
                            }
                        }

                        let (m, c) = self.handle_dopesheet_input(
                            &resp,
                            rect,
                            lib,
                            edited_clip,
                            row_y_for_track,
                        );
                        mutated |= m;
                        committed_drag |= c;
                        if committed_drag {
                            return;
                        }

                        let ph_x = time_to_px(
                            self.anim_editor.playhead,
                            rect.left(),
                            self.anim_editor.pan_time,
                            self.anim_editor.zoom_px_per_sec,
                        );
                        painter.line_segment(
                            [
                                egui::pos2(ph_x, rect.top()),
                                egui::pos2(ph_x, rect.bottom()),
                            ],
                            egui::Stroke::new(1.5, theme::ACCENT),
                        );

                        let body_painter = ui.painter_at(rect.with_min_y(rect.top() + RULER_H));
                        draw_dopesheet_tracks(
                            &body_painter,
                            edited_clip,
                            &TrackViewState {
                                rect,
                                row_y_for_track,
                                pan_time: self.anim_editor.pan_time,
                                zoom: self.anim_editor.zoom_px_per_sec,
                                selected_track: self.anim_editor.selected_track,
                                selected_keyframe: self.anim_editor.selected_keyframe,
                            },
                        );
                    });
            },
        );

        (mutated, committed_drag)
    }

    fn handle_dopesheet_input(
        &mut self,
        resp: &egui::Response,
        rect: egui::Rect,
        lib: &AnimationLibrary,
        edited_clip: &mut AnimationClip,
        row_y_for_track: &[(usize, f32)],
    ) -> (bool, bool) {
        let mut mutated = false;
        let mut handled_kf = false;
        let pan = self.anim_editor.pan_time;
        let zoom = self.anim_editor.zoom_px_per_sec;

        if resp.clicked() || resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                'hit: for (t_idx, rel_y) in row_y_for_track {
                    let y = rect.top() + *rel_y;
                    for (k_idx, kt) in track_keyframe_times(&edited_clip.tracks[*t_idx])
                        .into_iter()
                        .enumerate()
                    {
                        let kx = time_to_px(kt, rect.left(), pan, zoom);
                        if pos.distance(egui::pos2(kx, y)) < 8.0 {
                            self.anim_editor.selected_track = Some(*t_idx);
                            self.anim_editor.selected_keyframe = Some(k_idx);
                            if resp.drag_started() && self.anim_editor.dragging_keyframe.is_none() {
                                self.anim_editor.dragging_keyframe =
                                    Some((*t_idx, k_idx, lib.clone()));
                            }
                            handled_kf = true;
                            break 'hit;
                        }
                    }
                }
            }
        }

        if resp.double_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t = snap_clip_time(
                    pos.x,
                    rect.left(),
                    pan,
                    zoom,
                    edited_clip,
                    self.anim_editor.snap_fps,
                );
                if let Some((t_idx, _)) = row_y_for_track.iter().min_by(|a, b| {
                    ((rect.top() + a.1) - pos.y)
                        .abs()
                        .total_cmp(&((rect.top() + b.1) - pos.y).abs())
                }) {
                    insert_default_keyframe(&mut edited_clip.tracks[*t_idx], t);
                    self.anim_editor.selected_track = Some(*t_idx);
                    mutated = true;
                    handled_kf = true;
                }
            }
        }

        if resp.dragged() {
            if let Some((dt_idx, dk_idx, _)) = self.anim_editor.dragging_keyframe {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let t = snap_clip_time(
                        pos.x,
                        rect.left(),
                        pan,
                        zoom,
                        edited_clip,
                        self.anim_editor.snap_fps,
                    );
                    if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                        set_keyframe_time(tr, dk_idx, t);
                        if let Some(l) = self.anim_editor.library.as_mut() {
                            l.clips.insert(
                                self.anim_editor.selected_clip.clone(),
                                edited_clip.clone(),
                            );
                        }
                        self.anim_editor.dirty = true;
                        self.apply_anim_preview();
                    }
                    handled_kf = true;
                }
            }
        }

        if resp.drag_stopped() {
            if let Some((dt_idx, _, before_lib)) = self.anim_editor.dragging_keyframe.take() {
                if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                    sort_track_keyframes(tr);
                }
                let mut after = before_lib.clone();
                after
                    .clips
                    .insert(self.anim_editor.selected_clip.clone(), edited_clip.clone());
                self.commit_anim_library_edit(before_lib, after);
                return (mutated, true);
            }
        }

        if !handled_kf && (resp.clicked() || resp.dragged()) {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.anim_editor.playhead = snap_clip_time(
                    pos.x,
                    rect.left(),
                    pan,
                    zoom,
                    edited_clip,
                    self.anim_editor.snap_fps,
                );
                self.apply_anim_preview();
            }
        }

        (mutated, false)
    }
}

fn set_keyframe_time(track: &mut Track, k_idx: usize, t: f64) {
    match track {
        Track::Property { keyframes, .. } => {
            if let Some(k) = keyframes.get_mut(k_idx) {
                k.time = t;
            }
        }
        Track::Bezier { keyframes, .. } => {
            if let Some(k) = keyframes.get_mut(k_idx) {
                k.time = t;
            }
        }
        Track::Method { keyframes, .. } => {
            if let Some(k) = keyframes.get_mut(k_idx) {
                k.time = t;
            }
        }
    }
}

fn insert_default_keyframe(track: &mut Track, t: f64) {
    match track {
        Track::Property { keyframes, .. } => {
            let value = keyframes
                .last()
                .map(|k| k.value.clone())
                .unwrap_or(PropValue::Num(0.0));
            keyframes.push(PropertyKeyframe { time: t, value });
        }
        Track::Bezier { keyframes, .. } => {
            let value = keyframes.last().map(|k| k.value).unwrap_or(0.0);
            keyframes.push(BezierKeyframe {
                time: t,
                value,
                in_handle: [-0.1, 0.0],
                out_handle: [0.1, 0.0],
                mode: BezierHandleMode::Auto,
            });
        }
        Track::Method { keyframes, .. } => {
            keyframes.push(MethodKeyframe {
                time: t,
                method: "on_event".to_string(),
                args: Vec::new(),
            });
        }
    }
    sort_track_keyframes(track);
}

fn snap_clip_time(
    x: f32,
    left: f32,
    pan_time: f64,
    zoom: f32,
    clip: &AnimationClip,
    snap_fps: bool,
) -> f64 {
    let mut t = px_to_time(x, left, pan_time, zoom).clamp(0.0, clip.duration);
    if snap_fps && clip.fps > 0.0 {
        let step = 1.0 / clip.fps;
        t = (t / step).round() * step;
    }
    t
}

fn draw_dopesheet_grid(
    painter: &egui::Painter,
    rect: egui::Rect,
    duration: f64,
    pan_time: f64,
    zoom: f32,
    row_y_for_track: &[(usize, f32)],
) {
    let guide_color = egui::Color32::from_white_alpha(14);
    painter.line_segment(
        [
            egui::pos2(rect.left(), rect.top() + RULER_H),
            egui::pos2(rect.right(), rect.top() + RULER_H),
        ],
        egui::Stroke::new(1.0, theme::PANEL_STROKE),
    );
    let mut tick_t = 0.0;
    while tick_t <= duration + 0.001 {
        let tx = time_to_px(tick_t, rect.left(), pan_time, zoom);
        if tx >= rect.left() && tx <= rect.right() {
            painter.line_segment(
                [
                    egui::pos2(tx, rect.top()),
                    egui::pos2(tx, rect.top() + RULER_H),
                ],
                egui::Stroke::new(1.0, theme::PANEL_STROKE),
            );
            painter.line_segment(
                [
                    egui::pos2(tx, rect.top() + RULER_H),
                    egui::pos2(tx, rect.bottom()),
                ],
                egui::Stroke::new(1.0, guide_color),
            );
            painter.text(
                egui::pos2(tx + 3.0, rect.top() + 3.0),
                egui::Align2::LEFT_TOP,
                format!("{tick_t:.1}s"),
                egui::FontId::proportional(11.0),
                theme::FAINT,
            );
        }
        tick_t += 0.5;
    }

    for (_, rel_y) in row_y_for_track {
        let top_y = rect.top() + *rel_y - ROW_H * 0.5;
        let bot_y = rect.top() + *rel_y + ROW_H * 0.5;
        for hy in [top_y, bot_y] {
            if hy > rect.top() + RULER_H && hy < rect.bottom() {
                painter.line_segment(
                    [egui::pos2(rect.left(), hy), egui::pos2(rect.right(), hy)],
                    egui::Stroke::new(1.0, guide_color),
                );
            }
        }
    }
}

struct TrackViewState<'a> {
    rect: egui::Rect,
    row_y_for_track: &'a [(usize, f32)],
    pan_time: f64,
    zoom: f32,
    selected_track: Option<usize>,
    selected_keyframe: Option<usize>,
}

fn draw_dopesheet_tracks(painter: &egui::Painter, clip: &AnimationClip, view: &TrackViewState<'_>) {
    let TrackViewState {
        rect,
        row_y_for_track,
        pan_time,
        zoom,
        selected_track,
        selected_keyframe,
    } = *view;
    let span_color = egui::Color32::from_white_alpha(45);
    for (t_idx, rel_y) in row_y_for_track {
        let y = rect.top() + *rel_y;
        if y > rect.bottom() {
            continue;
        }
        let times = track_keyframe_times(&clip.tracks[*t_idx]);
        if let (Some(first_t), Some(last_t)) = (times.first(), times.last()) {
            if times.len() >= 2 {
                let x0 = time_to_px(*first_t, rect.left(), pan_time, zoom);
                let x1 = time_to_px(*last_t, rect.left(), pan_time, zoom);
                painter.line_segment(
                    [egui::pos2(x0, y), egui::pos2(x1, y)],
                    egui::Stroke::new(1.5, span_color),
                );
            }
        }
        for (k_idx, kt) in times.iter().enumerate() {
            let kx = time_to_px(*kt, rect.left(), pan_time, zoom);
            let is_sel = selected_track == Some(*t_idx) && selected_keyframe == Some(k_idx);
            let col = if is_sel { theme::ACCENT } else { theme::TEXT };
            let d = 5.0;
            let pts = vec![
                egui::pos2(kx, y - d),
                egui::pos2(kx + d, y),
                egui::pos2(kx, y + d),
                egui::pos2(kx - d, y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
        }
    }
}
