// SPDX-License-Identifier: MIT OR Apache-2.0
//! Interactive 2D Bezier Curve Editor canvas for `AnimationClip` Bezier tracks.

use eframe::egui;
use pite_anim::{BezierHandleMode, BezierKeyframe, Track};

use crate::theme;

#[derive(Clone, Debug)]
pub(super) struct BezierCurveView {
    pub(super) y_min: f64,
    pub(super) y_max: f64,
}

impl Default for BezierCurveView {
    fn default() -> Self {
        Self {
            y_min: -100.0,
            y_max: 100.0,
        }
    }
}

pub(super) fn time_to_px(t: f64, origin_x: f32, pan_time: f64, zoom_px_per_sec: f32) -> f32 {
    origin_x + ((t - pan_time) as f32) * zoom_px_per_sec
}

pub(super) fn px_to_time(px: f32, origin_x: f32, pan_time: f64, zoom_px_per_sec: f32) -> f64 {
    pan_time + ((px - origin_x) / zoom_px_per_sec.max(1.0)) as f64
}

pub(super) fn val_to_px(v: f64, rect: egui::Rect, y_min: f64, y_max: f64) -> f32 {
    let span = (y_max - y_min).max(1e-6);
    let norm = ((v - y_min) / span) as f32;
    rect.bottom() - norm * rect.height()
}

pub(super) fn px_to_val(py: f32, rect: egui::Rect, y_min: f64, y_max: f64) -> f64 {
    let span = (y_max - y_min).max(1e-6);
    let norm = ((rect.bottom() - py) / rect.height().max(1.0)) as f64;
    y_min + norm * span
}

/// Keep the opposite handle collinear when `mode == BezierHandleMode::Aligned`.
pub(super) fn enforce_aligned_handle(kf: &mut BezierKeyframe, edited_out: bool) {
    if kf.mode != BezierHandleMode::Aligned {
        return;
    }
    let src = if edited_out {
        kf.out_handle
    } else {
        kf.in_handle
    };
    let opp = if edited_out {
        kf.in_handle
    } else {
        kf.out_handle
    };
    let src_len = (src[0] * src[0] + src[1] * src[1]).sqrt();
    let opp_len = (opp[0] * opp[0] + opp[1] * opp[1]).sqrt();
    if src_len > 1e-9 && opp_len > 1e-9 {
        let dir = [-src[0] / src_len, -src[1] / src_len];
        let aligned = [dir[0] * opp_len, dir[1] * opp_len];
        if edited_out {
            kf.in_handle = aligned;
        } else {
            kf.out_handle = aligned;
        }
    }
}

/// Compute smooth Catmull-Rom-style handles for all `Auto` keyframes in a track.
pub(super) fn compute_auto_handles(kfs: &mut [BezierKeyframe]) {
    let n = kfs.len();
    for i in 0..n {
        if kfs[i].mode != BezierHandleMode::Auto {
            continue;
        }
        let prev = if i > 0 {
            Some((kfs[i - 1].time, kfs[i - 1].value))
        } else {
            None
        };
        let next = if i + 1 < n {
            Some((kfs[i + 1].time, kfs[i + 1].value))
        } else {
            None
        };
        let cur_t = kfs[i].time;
        match (prev, next) {
            (Some((pt, pv)), Some((nt, nv))) => {
                let slope = if (nt - pt).abs() > 1e-9 {
                    (nv - pv) / (nt - pt)
                } else {
                    0.0
                };
                let dt_in = (cur_t - pt) * 0.333;
                let dt_out = (nt - cur_t) * 0.333;
                kfs[i].in_handle = [-dt_in, -slope * dt_in];
                kfs[i].out_handle = [dt_out, slope * dt_out];
            }
            (Some((pt, _)), None) => {
                let dt_in = (cur_t - pt) * 0.333;
                kfs[i].in_handle = [-dt_in, 0.0];
                kfs[i].out_handle = [0.1, 0.0];
            }
            (None, Some((nt, _))) => {
                let dt_out = (nt - cur_t) * 0.333;
                kfs[i].in_handle = [-0.1, 0.0];
                kfs[i].out_handle = [dt_out, 0.0];
            }
            (None, None) => {}
        }
    }
}

pub(super) fn fit_curve_view(keyframes: &[BezierKeyframe], view: &mut BezierCurveView) {
    if keyframes.is_empty() {
        *view = BezierCurveView::default();
        return;
    }
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for kf in keyframes {
        min_v = min_v
            .min(kf.value)
            .min(kf.value + kf.in_handle[1])
            .min(kf.value + kf.out_handle[1]);
        max_v = max_v
            .max(kf.value)
            .max(kf.value + kf.in_handle[1])
            .max(kf.value + kf.out_handle[1]);
    }
    let pad = ((max_v - min_v) * 0.2).max(1.0);
    view.y_min = min_v - pad;
    view.y_max = max_v + pad;
}

pub(super) fn show_bezier_curve_canvas(
    ui: &mut egui::Ui,
    track: &mut Track,
    selected_kf: &mut Option<usize>,
    zoom_px_per_sec: f32,
    pan_time: f64,
    playhead: f64,
    view: &mut BezierCurveView,
) -> bool {
    let Track::Bezier { keyframes, .. } = track else {
        ui.weak("Select a Bezier track in the track list to edit its curve.");
        return false;
    };

    let mut changed = false;
    ui.horizontal(|ui| {
        if ui
            .small_button("Fit")
            .on_hover_text("Fit curve vertically")
            .clicked()
        {
            fit_curve_view(keyframes, view);
        }
        ui.weak(format!("[{:.1} .. {:.1}]", view.y_min, view.y_max));
    });
    let avail = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(avail.x.max(120.0), 150.0),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, theme::PANEL);

    // Wheel vertical zoom & middle-drag vertical pan
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            let factor = (1.0 - scroll_y * 0.002).clamp(0.5, 2.0) as f64;
            let mid = (view.y_min + view.y_max) * 0.5;
            let half = ((view.y_max - view.y_min) * 0.5 * factor).max(0.5);
            view.y_min = mid - half;
            view.y_max = mid + half;
        }
        if ui.input(|i| i.pointer.middle_down()) {
            let dy = ui.input(|i| i.pointer.delta().y);
            if dy.abs() > 0.0 {
                let dv = (dy as f64 / rect.height().max(1.0) as f64) * (view.y_max - view.y_min);
                view.y_min += dv;
                view.y_max += dv;
            }
        }
    }

    // Y-axis labels
    painter.text(
        egui::pos2(rect.left() + 4.0, rect.top() + 3.0),
        egui::Align2::LEFT_TOP,
        format!("{:.1}", view.y_max),
        egui::FontId::proportional(10.0),
        theme::FAINT,
    );
    painter.text(
        egui::pos2(rect.left() + 4.0, rect.bottom() - 3.0),
        egui::Align2::LEFT_BOTTOM,
        format!("{:.1}", view.y_min),
        egui::FontId::proportional(10.0),
        theme::FAINT,
    );

    // Zero value line
    let zero_y = val_to_px(0.0, rect, view.y_min, view.y_max);
    if zero_y >= rect.top() && zero_y <= rect.bottom() {
        painter.line_segment(
            [
                egui::pos2(rect.left(), zero_y),
                egui::pos2(rect.right(), zero_y),
            ],
            egui::Stroke::new(1.0, theme::PANEL_STROKE),
        );
    }

    // Playhead line
    let ph_x = time_to_px(playhead, rect.left(), pan_time, zoom_px_per_sec);
    if ph_x >= rect.left() && ph_x <= rect.right() {
        painter.line_segment(
            [
                egui::pos2(ph_x, rect.top()),
                egui::pos2(ph_x, rect.bottom()),
            ],
            egui::Stroke::new(1.5, theme::ACCENT),
        );
    }

    // Sampled curve polyline
    if !keyframes.is_empty() {
        let steps = 96;
        let t_start = px_to_time(rect.left(), rect.left(), pan_time, zoom_px_per_sec);
        let t_end = px_to_time(rect.right(), rect.left(), pan_time, zoom_px_per_sec);
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = t_start + (t_end - t_start) * (i as f64 / steps as f64);
            if let Some(v) = pite_anim::eval_bezier_track(keyframes, t) {
                let x = time_to_px(t, rect.left(), pan_time, zoom_px_per_sec);
                let y = val_to_px(v, rect, view.y_min, view.y_max);
                pts.push(egui::pos2(x, y));
            }
        }
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(
                pts,
                egui::Stroke::new(2.0, theme::ACCENT),
            ));
        }
    }

    // Keyframe points + handles
    for (idx, kf) in keyframes.iter_mut().enumerate() {
        let kx = time_to_px(kf.time, rect.left(), pan_time, zoom_px_per_sec);
        let ky = val_to_px(kf.value, rect, view.y_min, view.y_max);
        let kpos = egui::pos2(kx, ky);
        let is_sel = *selected_kf == Some(idx);

        if is_sel {
            let in_pos = egui::pos2(
                time_to_px(
                    kf.time + kf.in_handle[0],
                    rect.left(),
                    pan_time,
                    zoom_px_per_sec,
                ),
                val_to_px(kf.value + kf.in_handle[1], rect, view.y_min, view.y_max),
            );
            let out_pos = egui::pos2(
                time_to_px(
                    kf.time + kf.out_handle[0],
                    rect.left(),
                    pan_time,
                    zoom_px_per_sec,
                ),
                val_to_px(kf.value + kf.out_handle[1], rect, view.y_min, view.y_max),
            );
            painter.line_segment([kpos, in_pos], egui::Stroke::new(1.0, theme::FAINT));
            painter.line_segment([kpos, out_pos], egui::Stroke::new(1.0, theme::FAINT));
            painter.circle_filled(in_pos, 4.0, theme::TEXT);
            painter.circle_filled(out_pos, 4.0, theme::TEXT);

            if response.dragged() {
                if let Some(pointer) = response.interact_pointer_pos() {
                    if pointer.distance(in_pos) < 12.0 {
                        kf.in_handle[0] =
                            (px_to_time(pointer.x, rect.left(), pan_time, zoom_px_per_sec)
                                - kf.time)
                                .min(0.0);
                        kf.in_handle[1] =
                            px_to_val(pointer.y, rect, view.y_min, view.y_max) - kf.value;
                        enforce_aligned_handle(kf, false);
                        changed = true;
                    } else if pointer.distance(out_pos) < 12.0 {
                        kf.out_handle[0] =
                            (px_to_time(pointer.x, rect.left(), pan_time, zoom_px_per_sec)
                                - kf.time)
                                .max(0.0);
                        kf.out_handle[1] =
                            px_to_val(pointer.y, rect, view.y_min, view.y_max) - kf.value;
                        enforce_aligned_handle(kf, true);
                        changed = true;
                    } else if pointer.distance(kpos) < 12.0 {
                        kf.time =
                            px_to_time(pointer.x, rect.left(), pan_time, zoom_px_per_sec).max(0.0);
                        kf.value = px_to_val(pointer.y, rect, view.y_min, view.y_max);
                        changed = true;
                    }
                }
            }
        }

        if response.clicked() {
            if let Some(pointer) = response.interact_pointer_pos() {
                if pointer.distance(kpos) < 10.0 {
                    *selected_kf = Some(idx);
                }
            }
        }

        let fill = if is_sel { theme::ACCENT } else { theme::TEXT };
        painter.circle_filled(kpos, 5.0, fill);
    }

    if changed {
        compute_auto_handles(keyframes);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_pixel_roundtrip() {
        let px = time_to_px(1.5, 100.0, 0.25, 200.0);
        let t = px_to_time(px, 100.0, 0.25, 200.0);
        assert!((t - 1.5).abs() < 1e-6);
    }

    #[test]
    fn aligned_handle_keeps_opposite_collinear() {
        let mut kf = BezierKeyframe {
            time: 0.5,
            value: 10.0,
            in_handle: [-0.2, 0.0],
            out_handle: [0.1, 0.1],
            mode: BezierHandleMode::Aligned,
        };
        enforce_aligned_handle(&mut kf, true);
        let dot = kf.in_handle[0] * kf.out_handle[0] + kf.in_handle[1] * kf.out_handle[1];
        assert!(dot < 0.0);
    }

    #[test]
    fn auto_handles_compute_smooth_tangents() {
        let mut kfs = vec![
            BezierKeyframe {
                time: 0.0,
                value: 0.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Auto,
            },
            BezierKeyframe {
                time: 0.5,
                value: 10.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Auto,
            },
            BezierKeyframe {
                time: 1.0,
                value: 20.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Auto,
            },
        ];
        compute_auto_handles(&mut kfs);
        assert!(kfs[1].out_handle[0] > 0.0);
        assert!(kfs[1].out_handle[1] > 0.0);
        assert!(kfs[1].in_handle[0] < 0.0);
        assert!(kfs[1].in_handle[1] < 0.0);
    }
}
