// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dope Sheet, collapsible track tree, and keyframe inspector.

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::AnimatedValue;

use super::super::animation_curve::{
    fit_curve_view, px_to_time, show_bezier_curve_canvas, time_to_px,
};
use super::super::EditorApp;
use super::state::{AddTrackKind, CopiedKeyframe};
use crate::theme;

/// Group track indices by their owning node, preserving first-appearance order.
fn build_node_groups(tracks: &[pite_anim::Track]) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (idx, tr) in tracks.iter().enumerate() {
        let node_name = match tr {
            pite_anim::Track::Property { target, .. } => target.node.clone(),
            pite_anim::Track::Bezier { target, .. } => target.node.clone(),
            pite_anim::Track::Method { node, .. } => node.clone(),
        };
        if let Some((_, list)) = groups.iter_mut().find(|(n, _)| n == &node_name) {
            list.push(idx);
        } else {
            groups.push((node_name, vec![idx]));
        }
    }
    groups
}

impl EditorApp {
    pub(super) fn show_animation_timeline_body(&mut self, ui: &mut egui::Ui) {
        let Some(lib) = self.anim_editor.library.clone() else {
            return;
        };
        let Some(clip) = lib.clips.get(&self.anim_editor.selected_clip).cloned() else {
            return;
        };
        let mut edited_clip = clip.clone();
        let mut mutated = false;

        // Clip metadata row (thin 24px row, center-aligned horizontally)
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.label("Length:");
                if ui
                    .add(
                        egui::DragValue::new(&mut edited_clip.duration)
                            .speed(0.05)
                            .range(0.05..=3600.0)
                            .suffix("s"),
                    )
                    .changed()
                {
                    mutated = true;
                }
                ui.label("FPS:");
                if ui
                    .add(
                        egui::DragValue::new(&mut edited_clip.fps)
                            .speed(1.0)
                            .range(1.0..=240.0),
                    )
                    .changed()
                {
                    mutated = true;
                }
                ui.label("Loop:");
                egui::ComboBox::from_id_salt("anim_loop_mode")
                    .selected_text(match edited_clip.loop_mode {
                        pite_anim::LoopMode::None => "None",
                        pite_anim::LoopMode::Loop => "Loop",
                        pite_anim::LoopMode::PingPong => "Ping-Pong",
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut edited_clip.loop_mode,
                                pite_anim::LoopMode::None,
                                "None",
                            )
                            .changed()
                        {
                            mutated = true;
                        }
                        if ui
                            .selectable_value(
                                &mut edited_clip.loop_mode,
                                pite_anim::LoopMode::Loop,
                                "Loop",
                            )
                            .changed()
                        {
                            mutated = true;
                        }
                        if ui
                            .selectable_value(
                                &mut edited_clip.loop_mode,
                                pite_anim::LoopMode::PingPong,
                                "Ping-Pong",
                            )
                            .changed()
                        {
                            mutated = true;
                        }
                    });
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(regular::PLUS).size(15.0))
                            .frame(false),
                    )
                    .on_hover_text("Add track")
                    .clicked()
                {
                    self.anim_editor.add_track_open = !self.anim_editor.add_track_open;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{:.3}s", self.anim_editor.playhead));
                });
            },
        );

        if self.anim_editor.add_track_open {
            let (node_ids, prop_choices) = self.session.host().with_tree(|tree| {
                let ids: Vec<String> = tree.iter().map(|n| n.id.as_str().to_string()).collect();
                let mut props = Vec::new();
                if let Some(n) = tree.get(&pite_core::NodeId::new(&self.anim_editor.add_track_node))
                {
                    for def in pite_core::all_props(&n.type_name) {
                        match def.default_value {
                            pite_core::DefaultPropVal::Vec2(_, _)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(format!("{}.x", def.key));
                                props.push(format!("{}.y", def.key));
                            }
                            pite_core::DefaultPropVal::Color(_)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(format!("{}.r", def.key));
                                props.push(format!("{}.g", def.key));
                                props.push(format!("{}.b", def.key));
                                props.push(format!("{}.a", def.key));
                            }
                            pite_core::DefaultPropVal::Num(_)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(def.key.to_string());
                            }
                            _ if self.anim_editor.add_track_kind == AddTrackKind::Property => {
                                props.push(def.key.to_string());
                            }
                            _ => {}
                        }
                    }
                }
                (ids, props)
            });
            if self.anim_editor.add_track_node.is_empty() {
                if let Some(first) = node_ids.first() {
                    self.anim_editor.add_track_node = first.clone();
                }
            }
            if self.anim_editor.add_track_kind != AddTrackKind::Method
                && !prop_choices.is_empty()
                && !prop_choices.contains(&self.anim_editor.add_track_prop)
            {
                self.anim_editor.add_track_prop = prop_choices[0].clone();
            }

            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_height(24.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Property,
                        "Property",
                    );
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Bezier,
                        "Bezier",
                    );
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Method,
                        "Method",
                    );
                    ui.separator();
                    egui::ComboBox::from_id_salt("anim_add_track_node")
                        .width(110.0)
                        .selected_text(if self.anim_editor.add_track_node.is_empty() {
                            "<node>"
                        } else {
                            &self.anim_editor.add_track_node
                        })
                        .show_ui(ui, |ui| {
                            for nid in &node_ids {
                                ui.selectable_value(
                                    &mut self.anim_editor.add_track_node,
                                    nid.clone(),
                                    nid,
                                );
                            }
                        });
                    if self.anim_editor.add_track_kind != AddTrackKind::Method {
                        egui::ComboBox::from_id_salt("anim_add_track_prop")
                            .width(110.0)
                            .selected_text(if self.anim_editor.add_track_prop.is_empty() {
                                "<prop>"
                            } else {
                                &self.anim_editor.add_track_prop
                            })
                            .show_ui(ui, |ui| {
                                for p in &prop_choices {
                                    ui.selectable_value(
                                        &mut self.anim_editor.add_track_prop,
                                        p.clone(),
                                        p,
                                    );
                                }
                            });
                    }
                    if ui
                        .add_sized([60.0, 20.0], egui::Button::new("Create"))
                        .clicked()
                        && !self.anim_editor.add_track_node.is_empty()
                    {
                        let node = self.anim_editor.add_track_node.clone();
                        let prop = self.anim_editor.add_track_prop.clone();
                        let track = match self.anim_editor.add_track_kind {
                            AddTrackKind::Property => pite_anim::Track::Property {
                                target: pite_anim::TrackTarget::parse(&node, &prop),
                                interpolation: pite_anim::Interpolation::Linear,
                                update_mode: pite_anim::UpdateMode::Continuous,
                                keyframes: Vec::new(),
                            },
                            AddTrackKind::Bezier => pite_anim::Track::Bezier {
                                target: pite_anim::TrackTarget::parse(&node, &prop),
                                keyframes: Vec::new(),
                            },
                            AddTrackKind::Method => pite_anim::Track::Method {
                                node,
                                keyframes: Vec::new(),
                            },
                        };
                        edited_clip.tracks.push(track);
                        let new_idx = edited_clip.tracks.len() - 1;
                        self.anim_editor.selected_track = Some(new_idx);
                        if let pite_anim::Track::Bezier { keyframes, .. } =
                            &edited_clip.tracks[new_idx]
                        {
                            fit_curve_view(keyframes, &mut self.anim_editor.curve_view);
                        }
                        self.anim_editor.add_track_open = false;
                        mutated = true;
                    }
                },
            );
        }

        ui.separator();

        // Main split: collapsible node/track tree (left) + Dope Sheet (middle) + inspector (right)
        let mut remove_track_idx: Option<usize> = None;
        let avail_h = ui.available_height().max(120.0);
        let ruler_h = 20.0;
        let row_h = 20.0;
        let node_groups = build_node_groups(&edited_clip.tracks);
        let mut row_y_for_track: Vec<(usize, f32)> = Vec::new();

        let inspector_w = if self.anim_editor.selected_track.is_some() {
            242.0
        } else {
            0.0
        };
        let splitter_w = 6.0;
        let max_track_w = (ui.available_width() - inspector_w - splitter_w - 140.0).max(120.0);
        self.anim_editor.track_col_w = self.anim_editor.track_col_w.clamp(120.0, max_track_w);
        let track_col_w = self.anim_editor.track_col_w;
        let timeline_w =
            (ui.available_width() - track_col_w - splitter_w - inspector_w - 28.0).max(80.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Left + Middle: unified vertical scroll so node/prop rows stay locked 1:1 with timeline rows
            ui.allocate_ui_with_layout(
                egui::vec2(track_col_w + splitter_w + timeline_w + 16.0, avail_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("anim_unified_vscroll")
                        .max_height(avail_h)
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                // Left: collapsible node sections (exact 20px rows, 0 vertical spacing)
                                ui.allocate_ui_with_layout(
                                    egui::vec2(track_col_w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.spacing_mut().interact_size.y = row_h;
                                        let tree_top = ui.cursor().top();
                                        for (node_name, track_indices) in &node_groups {
                                            let hdr = egui::CollapsingHeader::new(
                                                egui::RichText::new(node_name)
                                                    .strong()
                                                    .size(12.5)
                                                    .color(theme::TEXT),
                                            )
                                            .id_salt(("anim_node_grp", node_name))
                                            .default_open(true)
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                ui.spacing_mut().interact_size.y = row_h;
                                                for &idx in track_indices {
                                                    let tr = &edited_clip.tracks[idx];
                                                    let (kind_icon, prop_label) = match tr {
                                                        pite_anim::Track::Property {
                                                            target,
                                                            ..
                                                        } => (
                                                            regular::DIAMOND,
                                                            target.property_path(),
                                                        ),
                                                        pite_anim::Track::Bezier {
                                                            target,
                                                            ..
                                                        } => (
                                                            regular::WAVE_SINE,
                                                            target.property_path(),
                                                        ),
                                                        pite_anim::Track::Method { .. } => (
                                                            regular::CODE,
                                                            "(method)".to_string(),
                                                        ),
                                                    };
                                                    let row_top = ui.cursor().top();
                                                    row_y_for_track.push((
                                                        idx,
                                                        (row_top - tree_top) + row_h * 0.5,
                                                    ));
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(track_col_w, row_h),
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.set_height(row_h);
                                                            ui.add_sized(
                                                                [16.0, row_h],
                                                                egui::Label::new(
                                                                    egui::RichText::new(kind_icon)
                                                                        .size(12.0)
                                                                        .color(theme::ACCENT),
                                                                ),
                                                            );
                                                            if ui
                                                                .selectable_label(
                                                                    self.anim_editor.selected_track
                                                                        == Some(idx),
                                                                    egui::RichText::new(prop_label)
                                                                        .size(12.5),
                                                                )
                                                                .clicked()
                                                            {
                                                                self.anim_editor.selected_track =
                                                                    Some(idx);
                                                                self.anim_editor.selected_keyframe =
                                                                    None;
                                                                if let pite_anim::Track::Bezier {
                                                                    keyframes,
                                                                    ..
                                                                } = tr
                                                                {
                                                                    fit_curve_view(
                                                                        keyframes,
                                                                        &mut self.anim_editor.curve_view,
                                                                    );
                                                                }
                                                            }
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(
                                                                    egui::Align::Center,
                                                                ),
                                                                |ui| {
                                                                    if ui
                                                                        .add(
                                                                            egui::Button::new(
                                                                                egui::RichText::new(
                                                                                    regular::TRASH,
                                                                                )
                                                                                .size(12.0)
                                                                                .color(theme::FAINT),
                                                                            )
                                                                            .frame(false),
                                                                        )
                                                                        .on_hover_text("Remove track")
                                                                        .clicked()
                                                                    {
                                                                        remove_track_idx = Some(idx);
                                                                    }
                                                                },
                                                            );
                                                        },
                                                    );
                                                }
                                            });
                                            let _ = hdr;
                                        }
                                    },
                                );

                                // Resizable vertical splitter between track list and timeline
                                let (split_rect, split_resp) = ui.allocate_exact_size(
                                    egui::vec2(splitter_w, avail_h),
                                    egui::Sense::drag(),
                                );
                                if split_resp.hovered() || split_resp.dragged() {
                                    ui.ctx()
                                        .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                                if split_resp.dragged() {
                                    self.anim_editor.track_col_w = (self.anim_editor.track_col_w
                                        + split_resp.drag_delta().x)
                                        .clamp(120.0, max_track_w);
                                }
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(split_rect.center().x, split_rect.top()),
                                        egui::pos2(split_rect.center().x, split_rect.bottom()),
                                    ],
                                    egui::Stroke::new(1.0, theme::PANEL_STROKE),
                                );

                                // Middle: Dope Sheet (horizontal scroll inside bounded timeline_w)
                                ui.allocate_ui_with_layout(
                                    egui::vec2(timeline_w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        let content_w = (edited_clip.duration as f32
                                            * self.anim_editor.zoom_px_per_sec
                                            + 60.0)
                                            .max(timeline_w);
                                        let total_rows =
                                            node_groups.len() + edited_clip.tracks.len() + 1;
                                        let content_h =
                                            (total_rows as f32 * row_h + ruler_h).max(avail_h);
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

                            // Time ruler ticks at top + full-height dimmed vertical guides
                            let guide_color = egui::Color32::from_white_alpha(14);
                            let span_color = egui::Color32::from_white_alpha(45);
                            painter.line_segment(
                                [
                                    egui::pos2(rect.left(), rect.top() + ruler_h),
                                    egui::pos2(rect.right(), rect.top() + ruler_h),
                                ],
                                egui::Stroke::new(1.0, theme::PANEL_STROKE),
                            );
                            let mut tick_t = 0.0;
                            while tick_t <= edited_clip.duration + 0.001 {
                                let tx = time_to_px(
                                    tick_t,
                                    rect.left(),
                                    self.anim_editor.pan_time,
                                    self.anim_editor.zoom_px_per_sec,
                                );
                                if tx >= rect.left() && tx <= rect.right() {
                                    painter.line_segment(
                                        [
                                            egui::pos2(tx, rect.top()),
                                            egui::pos2(tx, rect.top() + ruler_h),
                                        ],
                                        egui::Stroke::new(1.0, theme::PANEL_STROKE),
                                    );
                                    painter.line_segment(
                                        [
                                            egui::pos2(tx, rect.top() + ruler_h),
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

                            // Dimmed horizontal row guide lines aligned to exact row boundaries
                            for (_, rel_y) in &row_y_for_track {
                                let top_y = rect.top() + *rel_y - row_h * 0.5;
                                let bot_y = rect.top() + *rel_y + row_h * 0.5;
                                for hy in [top_y, bot_y] {
                                    if hy > rect.top() + ruler_h && hy < rect.bottom() {
                                        painter.line_segment(
                                            [
                                                egui::pos2(rect.left(), hy),
                                                egui::pos2(rect.right(), hy),
                                            ],
                                            egui::Stroke::new(1.0, guide_color),
                                        );
                                    }
                                }
                            }

                            // Ctrl+Scroll horizontal zoom
                            if resp.hovered() {
                                let (ctrl, scroll_y) = ui.input(|i| {
                                    (i.modifiers.command, i.smooth_scroll_delta.y)
                                });
                                if ctrl && scroll_y.abs() > 0.1 {
                                    let factor = (1.0 + scroll_y * 0.003).clamp(0.5, 2.0);
                                    self.anim_editor.zoom_px_per_sec =
                                        (self.anim_editor.zoom_px_per_sec * factor)
                                            .clamp(20.0, 800.0);
                                }
                            }

                            // Hit-test keyframe click / drag / double-click insert
                            let mut handled_kf_interaction = false;
                            if resp.clicked() || resp.drag_started() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    'hit: for (t_idx, rel_y) in &row_y_for_track {
                                        let y = rect.top() + *rel_y;
                                        let times: Vec<f64> = match &edited_clip.tracks[*t_idx] {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                        };
                                        for (k_idx, kt) in times.iter().enumerate() {
                                            let kx = time_to_px(
                                                *kt,
                                                rect.left(),
                                                self.anim_editor.pan_time,
                                                self.anim_editor.zoom_px_per_sec,
                                            );
                                            if pos.distance(egui::pos2(kx, y)) < 8.0 {
                                                self.anim_editor.selected_track = Some(*t_idx);
                                                self.anim_editor.selected_keyframe = Some(k_idx);
                                                if resp.drag_started()
                                                    && self.anim_editor.dragging_keyframe.is_none()
                                                {
                                                    self.anim_editor.dragging_keyframe = Some((
                                                        *t_idx,
                                                        k_idx,
                                                        lib.clone(),
                                                    ));
                                                }
                                                handled_kf_interaction = true;
                                                break 'hit;
                                            }
                                        }
                                    }
                                }
                            }

                            if resp.double_clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let mut t = px_to_time(
                                        pos.x,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    )
                                    .clamp(0.0, edited_clip.duration);
                                    if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                        let step = 1.0 / edited_clip.fps;
                                        t = (t / step).round() * step;
                                    }
                                    if let Some((t_idx, _)) = row_y_for_track.iter().min_by(|a, b| {
                                        ((rect.top() + a.1) - pos.y)
                                            .abs()
                                            .total_cmp(&((rect.top() + b.1) - pos.y).abs())
                                    }) {
                                        match &mut edited_clip.tracks[*t_idx] {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                let val = keyframes
                                                    .last()
                                                    .map(|k| k.value.clone())
                                                    .unwrap_or(AnimatedValue::Num(0.0));
                                                keyframes.push(pite_anim::PropertyKeyframe {
                                                    time: t,
                                                    value: val,
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                let val = keyframes
                                                    .last()
                                                    .map(|k| k.value)
                                                    .unwrap_or(0.0);
                                                keyframes.push(pite_anim::BezierKeyframe {
                                                    time: t,
                                                    value: val,
                                                    in_handle: [-0.1, 0.0],
                                                    out_handle: [0.1, 0.0],
                                                    mode: pite_anim::BezierHandleMode::Auto,
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes.push(pite_anim::MethodKeyframe {
                                                    time: t,
                                                    method: "on_event".to_string(),
                                                    args: Vec::new(),
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                        }
                                        self.anim_editor.selected_track = Some(*t_idx);
                                        mutated = true;
                                        handled_kf_interaction = true;
                                    }
                                }
                            }

                            if resp.dragged() {
                                if let Some((dt_idx, dk_idx, _)) =
                                    self.anim_editor.dragging_keyframe
                                {
                                    if let Some(pos) = resp.interact_pointer_pos() {
                                        let mut t = px_to_time(
                                            pos.x,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        )
                                        .clamp(0.0, edited_clip.duration);
                                        if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                            let step = 1.0 / edited_clip.fps;
                                            t = (t / step).round() * step;
                                        }
                                        if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                                            match tr {
                                                pite_anim::Track::Property { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                                pite_anim::Track::Bezier { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                                pite_anim::Track::Method { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                            }
                                            if let Some(l) = self.anim_editor.library.as_mut() {
                                                l.clips.insert(
                                                    self.anim_editor.selected_clip.clone(),
                                                    edited_clip.clone(),
                                                );
                                            }
                                            self.anim_editor.dirty = true;
                                            self.apply_anim_preview();
                                        }
                                        handled_kf_interaction = true;
                                    }
                                }
                            }

                            if resp.drag_stopped() {
                                if let Some((dt_idx, _, before_lib)) =
                                    self.anim_editor.dragging_keyframe.take()
                                {
                                    if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                                        match tr {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                        }
                                    }
                                    let mut after = before_lib.clone();
                                    after.clips.insert(
                                        self.anim_editor.selected_clip.clone(),
                                        edited_clip.clone(),
                                    );
                                    self.commit_anim_library_edit(before_lib, after);
                                    return;
                                }
                            }

                            if !handled_kf_interaction && (resp.clicked() || resp.dragged()) {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let mut t = px_to_time(
                                        pos.x,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    )
                                    .clamp(0.0, edited_clip.duration);
                                    if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                        let step = 1.0 / edited_clip.fps;
                                        t = (t / step).round() * step;
                                    }
                                    self.anim_editor.playhead = t;
                                    self.apply_anim_preview();
                                }
                            }

                            // Draw playhead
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

                            // Draw track rows, dimmed keyframe spans, & diamond keyframes
                            let body_clip = rect.with_min_y(rect.top() + ruler_h);
                            let body_painter = ui.painter_at(body_clip);
                            for (t_idx, rel_y) in &row_y_for_track {
                                let y = rect.top() + *rel_y;
                                if y > rect.bottom() {
                                    continue;
                                }
                                let tr = &edited_clip.tracks[*t_idx];
                                let times: Vec<f64> = match tr {
                                    pite_anim::Track::Property { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                    pite_anim::Track::Bezier { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                    pite_anim::Track::Method { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                };
                                if let (Some(first_t), Some(last_t)) = (times.first(), times.last())
                                {
                                    if times.len() >= 2 {
                                        let x0 = time_to_px(
                                            *first_t,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        );
                                        let x1 = time_to_px(
                                            *last_t,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        );
                                        body_painter.line_segment(
                                            [egui::pos2(x0, y), egui::pos2(x1, y)],
                                            egui::Stroke::new(1.5, span_color),
                                        );
                                    }
                                }
                                for (k_idx, kt) in times.iter().enumerate() {
                                    let kx = time_to_px(
                                        *kt,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    );
                                    let is_sel = self.anim_editor.selected_track == Some(*t_idx)
                                        && self.anim_editor.selected_keyframe == Some(k_idx);
                                    let col = if is_sel {
                                        theme::ACCENT
                                    } else {
                                        theme::TEXT
                                    };
                                    let d = 5.0;
                                    let pts = vec![
                                        egui::pos2(kx, y - d),
                                        egui::pos2(kx + d, y),
                                        egui::pos2(kx, y + d),
                                        egui::pos2(kx - d, y),
                                    ];
                                    body_painter.add(egui::Shape::convex_polygon(
                                        pts,
                                        col,
                                        egui::Stroke::NONE,
                                    ));
                                }
                            }
                                            });
                                    },
                                );
                            });
                        });
                },
            );

            // Auto-collapsible right-hand Keyframe & Track Inspector (shown only when a track is selected)
            if let Some(t_idx) = self.anim_editor.selected_track {
                if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(226.0, avail_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("anim_kf_inspector")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong("Inspector");
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(regular::X)
                                                                .size(13.0),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Collapse inspector")
                                                    .clicked()
                                                {
                                                    self.anim_editor.selected_track = None;
                                                    self.anim_editor.selected_keyframe = None;
                                                }
                                            },
                                        );
                                    });
                                    ui.separator();

                                    match tr {
                                        pite_anim::Track::Property {
                                            interpolation,
                                            update_mode,
                                            keyframes,
                                            ..
                                        } => {
                                            egui::ComboBox::from_label("Interp")
                                                .selected_text(format!("{interpolation:?}"))
                                                .show_ui(ui, |ui| {
                                                    for opt in [
                                                        pite_anim::Interpolation::Nearest,
                                                        pite_anim::Interpolation::Linear,
                                                        pite_anim::Interpolation::Cubic,
                                                    ] {
                                                        if ui
                                                            .selectable_value(
                                                                interpolation,
                                                                opt,
                                                                format!("{opt:?}"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                    }
                                                });
                                            egui::ComboBox::from_label("Update")
                                                .selected_text(format!("{update_mode:?}"))
                                                .show_ui(ui, |ui| {
                                                    for opt in [
                                                        pite_anim::UpdateMode::Continuous,
                                                        pite_anim::UpdateMode::Discrete,
                                                    ] {
                                                        if ui
                                                            .selectable_value(
                                                                update_mode,
                                                                opt,
                                                                format!("{opt:?}"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                    }
                                                });
                                            if let Some(k_idx) = self.anim_editor.selected_keyframe
                                            {
                                                if let Some(kf) = keyframes.get_mut(k_idx) {
                                                    ui.separator();
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut kf.time)
                                                                .speed(0.01)
                                                                .range(0.0..=edited_clip.duration)
                                                                .prefix("Time: ")
                                                                .suffix("s"),
                                                        )
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    match &mut kf.value {
                                                        AnimatedValue::Num(n) => {
                                                            if ui
                                                                .add(
                                                                    egui::DragValue::new(n)
                                                                        .speed(0.1),
                                                                )
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Int(i) => {
                                                            if ui
                                                                .add(
                                                                    egui::DragValue::new(i)
                                                                        .speed(1.0),
                                                                )
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Bool(b) => {
                                                            if ui.checkbox(b, "Value").changed() {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Str(s) => {
                                                            if ui
                                                                .text_edit_singleline(s)
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Vec2(x, y) => {
                                                            ui.horizontal(|ui| {
                                                                if ui
                                                                    .add(
                                                                        egui::DragValue::new(x)
                                                                            .speed(0.5)
                                                                            .prefix("x:"),
                                                                    )
                                                                    .changed()
                                                                {
                                                                    mutated = true;
                                                                }
                                                                if ui
                                                                    .add(
                                                                        egui::DragValue::new(y)
                                                                            .speed(0.5)
                                                                            .prefix("y:"),
                                                                    )
                                                                    .changed()
                                                                {
                                                                    mutated = true;
                                                                }
                                                            });
                                                        }
                                                        AnimatedValue::Color(r, g, b, a) => {
                                                            let mut c = egui::Color32::from_rgba_unmultiplied(*r, *g, *b, *a);
                                                            if ui.color_edit_button_srgba(&mut c).changed() {
                                                                *r = c.r();
                                                                *g = c.g();
                                                                *b = c.b();
                                                                *a = c.a();
                                                                mutated = true;
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        pite_anim::Track::Bezier { .. } => {
                                            if show_bezier_curve_canvas(
                                                ui,
                                                tr,
                                                &mut self.anim_editor.selected_keyframe,
                                                self.anim_editor.zoom_px_per_sec,
                                                self.anim_editor.pan_time,
                                                self.anim_editor.playhead,
                                                &mut self.anim_editor.curve_view,
                                            ) {
                                                mutated = true;
                                            }
                                            if let pite_anim::Track::Bezier { keyframes, .. } = tr {
                                                if let Some(k_idx) =
                                                    self.anim_editor.selected_keyframe
                                                {
                                                    if let Some(kf) = keyframes.get_mut(k_idx) {
                                                        ui.separator();
                                                        if ui
                                                            .add(
                                                                egui::DragValue::new(&mut kf.time)
                                                                    .speed(0.01)
                                                                    .range(0.0..=edited_clip.duration)
                                                                    .prefix("Time: ")
                                                                    .suffix("s"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                        if ui
                                                            .add(
                                                                egui::DragValue::new(&mut kf.value)
                                                                    .speed(0.5)
                                                                    .prefix("Val: "),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                        egui::ComboBox::from_label("Handle")
                                                            .selected_text(format!("{:?}", kf.mode))
                                                            .show_ui(ui, |ui| {
                                                                for m in [
                                                                    pite_anim::BezierHandleMode::Free,
                                                                    pite_anim::BezierHandleMode::Aligned,
                                                                    pite_anim::BezierHandleMode::Auto,
                                                                ] {
                                                                    if ui
                                                                        .selectable_value(
                                                                            &mut kf.mode,
                                                                            m,
                                                                            format!("{m:?}"),
                                                                        )
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                            });
                                                    }
                                                }
                                            }
                                        }
                                        pite_anim::Track::Method { keyframes, .. } => {
                                            if let Some(k_idx) = self.anim_editor.selected_keyframe
                                            {
                                                if let Some(kf) = keyframes.get_mut(k_idx) {
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut kf.time)
                                                                .speed(0.01)
                                                                .range(0.0..=edited_clip.duration)
                                                                .prefix("Time: ")
                                                                .suffix("s"),
                                                        )
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    ui.label("Method:");
                                                    if ui
                                                        .text_edit_singleline(&mut kf.method)
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    ui.label("Args:");
                                                    let mut rem_arg = None;
                                                    for (ai, arg) in kf.args.iter_mut().enumerate()
                                                    {
                                                        ui.horizontal(|ui| {
                                                            match arg {
                                                                AnimatedValue::Str(s) => {
                                                                    if ui
                                                                        .text_edit_singleline(s)
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Num(n) => {
                                                                    if ui
                                                                        .add(egui::DragValue::new(n).speed(0.1))
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Int(i) => {
                                                                    if ui
                                                                        .add(egui::DragValue::new(i).speed(1.0))
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Bool(b) => {
                                                                    if ui.checkbox(b, "").changed() {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                _ => {
                                                                    ui.label(format!("{arg:?}"));
                                                                }
                                                            }
                                                            if ui.small_button("×").clicked() {
                                                                rem_arg = Some(ai);
                                                            }
                                                        });
                                                    }
                                                    if let Some(ai) = rem_arg {
                                                        kf.args.remove(ai);
                                                        mutated = true;
                                                    }
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(
                                                                &mut self.anim_editor.new_arg_str,
                                                            )
                                                            .desired_width(110.0)
                                                            .hint_text("str or num"),
                                                        );
                                                        if ui.small_button("+").clicked()
                                                            && !self
                                                                .anim_editor
                                                                .new_arg_str
                                                                .is_empty()
                                                        {
                                                            let raw = self
                                                                .anim_editor
                                                                .new_arg_str
                                                                .trim();
                                                            let val = if let Ok(i) = raw.parse::<i64>() {
                                                                AnimatedValue::Int(i)
                                                            } else if let Ok(f) = raw.parse::<f64>() {
                                                                AnimatedValue::Num(f)
                                                            } else if raw == "true" {
                                                                AnimatedValue::Bool(true)
                                                            } else if raw == "false" {
                                                                AnimatedValue::Bool(false)
                                                            } else {
                                                                AnimatedValue::Str(raw.to_string())
                                                            };
                                                            kf.args.push(val);
                                                            self.anim_editor.new_arg_str.clear();
                                                            mutated = true;
                                                        }
                                                    });
                                                }
                                            }
                                        }
                                    }

                                    if self.anim_editor.selected_keyframe.is_some() {
                                        ui.separator();
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(format!(
                                                        "{} Delete Keyframe",
                                                        regular::TRASH
                                                    ))
                                                    .size(13.0),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            if let Some(k_idx) =
                                                self.anim_editor.selected_keyframe.take()
                                            {
                                                match tr {
                                                    pite_anim::Track::Property {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    pite_anim::Track::Bezier {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    pite_anim::Track::Method {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    _ => {}
                                                }
                                                mutated = true;
                                            }
                                        }
                                    }
                                });
                        },
                    );
                }
            }
        });

        // Keyboard shortcuts: Delete selected keyframe, Ctrl+C / Ctrl+V copy-paste
        if !ui.ctx().egui_wants_keyboard_input() {
            let (del_pressed, copy_pressed, paste_pressed) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.modifiers.command && i.key_pressed(egui::Key::C),
                    i.modifiers.command && i.key_pressed(egui::Key::V),
                )
            });
            if del_pressed {
                if let (Some(t_idx), Some(k_idx)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.selected_keyframe.take(),
                ) {
                    if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                        match tr {
                            pite_anim::Track::Property { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            pite_anim::Track::Bezier { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            pite_anim::Track::Method { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            _ => {}
                        }
                    }
                }
            } else if copy_pressed {
                if let (Some(t_idx), Some(k_idx)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.selected_keyframe,
                ) {
                    if let Some(tr) = edited_clip.tracks.get(t_idx) {
                        self.anim_editor.copied_keyframe = match tr {
                            pite_anim::Track::Property { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Property)
                            }
                            pite_anim::Track::Bezier { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Bezier)
                            }
                            pite_anim::Track::Method { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Method)
                            }
                        };
                    }
                }
            } else if paste_pressed {
                if let (Some(t_idx), Some(copied)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.copied_keyframe.clone(),
                ) {
                    let t = self.anim_editor.playhead;
                    if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                        match (tr, copied) {
                            (
                                pite_anim::Track::Property { keyframes, .. },
                                CopiedKeyframe::Property(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            (
                                pite_anim::Track::Bezier { keyframes, .. },
                                CopiedKeyframe::Bezier(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            (
                                pite_anim::Track::Method { keyframes, .. },
                                CopiedKeyframe::Method(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        if let Some(idx) = remove_track_idx {
            if idx < edited_clip.tracks.len() {
                edited_clip.tracks.remove(idx);
                self.anim_editor.selected_track = None;
                self.anim_editor.selected_keyframe = None;
                mutated = true;
            }
        }

        if mutated {
            let mut after = lib.clone();
            after
                .clips
                .insert(self.anim_editor.selected_clip.clone(), edited_clip);
            self.commit_anim_library_edit(lib, after);
        }
    }
}
