// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dope Sheet, collapsible track tree, and keyframe inspector.

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::{
    AnimatedValue, AnimationClip, AnimationLibrary, BezierHandleMode, BezierKeyframe,
    Interpolation, MethodKeyframe, PropertyKeyframe, Track, TrackTarget, UpdateMode,
};
use pite_core::{all_props, DefaultPropVal, NodeId};

use super::super::animation_curve::{
    fit_curve_view, px_to_time, show_bezier_curve_canvas, time_to_px,
};
use super::super::EditorApp;
use super::state::{AddTrackKind, CopiedKeyframe};
use crate::theme;

const RULER_H: f32 = 20.0;
const ROW_H: f32 = 20.0;
const SPLITTER_W: f32 = 6.0;
const INSPECTOR_W: f32 = 242.0;

struct DopesheetLayout {
    avail_h: f32,
    track_col_w: f32,
    max_track_w: f32,
    timeline_w: f32,
}

impl EditorApp {
    pub(super) fn show_animation_timeline_body(&mut self, ui: &mut egui::Ui) {
        let Some(lib) = self.anim_editor.library.clone() else {
            return;
        };
        let Some(mut edited_clip) = lib.clips.get(&self.anim_editor.selected_clip).cloned() else {
            return;
        };
        let mut mutated = self.show_clip_metadata_bar(ui, &mut edited_clip);

        if self.anim_editor.add_track_open {
            mutated |= self.show_add_track_bar(ui, &mut edited_clip);
        }

        ui.separator();

        let layout = self.compute_dopesheet_layout(ui);
        let node_groups = build_node_groups(&edited_clip.tracks);
        let mut row_y_for_track: Vec<(usize, f32)> = Vec::new();
        let mut remove_track_idx: Option<usize> = None;
        let mut committed_drag = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let left_mid_w = layout.track_col_w + SPLITTER_W + layout.timeline_w + 16.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_mid_w, layout.avail_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("anim_unified_vscroll")
                        .max_height(layout.avail_h)
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                remove_track_idx = self.show_track_tree(
                                    ui,
                                    &edited_clip,
                                    &node_groups,
                                    layout.track_col_w,
                                    &mut row_y_for_track,
                                );
                                self.show_track_splitter(ui, layout.avail_h, layout.max_track_w);
                                let (ds_mutated, ds_committed) = self.show_dopesheet(
                                    ui,
                                    &lib,
                                    &mut edited_clip,
                                    &node_groups,
                                    &row_y_for_track,
                                    layout.timeline_w,
                                    layout.avail_h,
                                );
                                mutated |= ds_mutated;
                                committed_drag = ds_committed;
                            });
                        });
                },
            );

            if !committed_drag {
                mutated |= self.show_keyframe_inspector(ui, &mut edited_clip, layout.avail_h);
            }
        });

        if committed_drag {
            return;
        }

        mutated |= self.handle_timeline_shortcuts(ui, &mut edited_clip);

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

    fn compute_dopesheet_layout(&mut self, ui: &egui::Ui) -> DopesheetLayout {
        let avail_h = ui.available_height().max(120.0);
        let inspector_w = if self.anim_editor.selected_track.is_some() {
            INSPECTOR_W
        } else {
            0.0
        };
        let max_track_w = (ui.available_width() - inspector_w - SPLITTER_W - 140.0).max(120.0);
        self.anim_editor.track_col_w = self.anim_editor.track_col_w.clamp(120.0, max_track_w);
        let track_col_w = self.anim_editor.track_col_w;
        let timeline_w =
            (ui.available_width() - track_col_w - SPLITTER_W - inspector_w - 28.0).max(80.0);
        DopesheetLayout {
            avail_h,
            track_col_w,
            max_track_w,
            timeline_w,
        }
    }

    fn show_clip_metadata_bar(&mut self, ui: &mut egui::Ui, clip: &mut AnimationClip) -> bool {
        let mut mutated = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.label("Length:");
                mutated |= ui
                    .add(
                        egui::DragValue::new(&mut clip.duration)
                            .speed(0.05)
                            .range(0.05..=3600.0)
                            .suffix("s"),
                    )
                    .changed();
                ui.label("FPS:");
                mutated |= ui
                    .add(
                        egui::DragValue::new(&mut clip.fps)
                            .speed(1.0)
                            .range(1.0..=240.0),
                    )
                    .changed();
                ui.label("Loop:");
                let loop_label = |m: pite_anim::LoopMode| match m {
                    pite_anim::LoopMode::None => "None",
                    pite_anim::LoopMode::Loop => "Loop",
                    pite_anim::LoopMode::PingPong => "Ping-Pong",
                };
                egui::ComboBox::from_id_salt("anim_loop_mode")
                    .selected_text(loop_label(clip.loop_mode))
                    .show_ui(ui, |ui| {
                        for mode in [
                            pite_anim::LoopMode::None,
                            pite_anim::LoopMode::Loop,
                            pite_anim::LoopMode::PingPong,
                        ] {
                            mutated |= ui
                                .selectable_value(&mut clip.loop_mode, mode, loop_label(mode))
                                .changed();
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
        mutated
    }

    fn show_add_track_bar(&mut self, ui: &mut egui::Ui, clip: &mut AnimationClip) -> bool {
        let kind = self.anim_editor.add_track_kind;
        let (node_ids, prop_choices) = self.session.host().with_tree(|tree| {
            let ids: Vec<String> = tree.iter().map(|n| n.id.as_str().to_string()).collect();
            let mut props = Vec::new();
            if let Some(n) = tree.get(&NodeId::new(&self.anim_editor.add_track_node)) {
                for def in all_props(&n.type_name) {
                    collect_track_prop_choices(def.key, &def.default_value, kind, &mut props);
                }
            }
            (ids, props)
        });
        if self.anim_editor.add_track_node.is_empty() {
            if let Some(first) = node_ids.first() {
                self.anim_editor.add_track_node = first.clone();
            }
        }
        if kind != AddTrackKind::Method
            && !prop_choices.is_empty()
            && !prop_choices.contains(&self.anim_editor.add_track_prop)
        {
            self.anim_editor.add_track_prop = prop_choices[0].clone();
        }

        let mut created = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (variant, label) in [
                    (AddTrackKind::Property, "Property"),
                    (AddTrackKind::Bezier, "Bezier"),
                    (AddTrackKind::Method, "Method"),
                ] {
                    ui.selectable_value(&mut self.anim_editor.add_track_kind, variant, label);
                }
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
                        AddTrackKind::Property => Track::Property {
                            target: TrackTarget::parse(&node, &prop),
                            interpolation: Interpolation::Linear,
                            update_mode: UpdateMode::Continuous,
                            keyframes: Vec::new(),
                        },
                        AddTrackKind::Bezier => Track::Bezier {
                            target: TrackTarget::parse(&node, &prop),
                            keyframes: Vec::new(),
                        },
                        AddTrackKind::Method => Track::Method {
                            node,
                            keyframes: Vec::new(),
                        },
                    };
                    clip.tracks.push(track);
                    let new_idx = clip.tracks.len() - 1;
                    self.anim_editor.selected_track = Some(new_idx);
                    if let Track::Bezier { keyframes, .. } = &clip.tracks[new_idx] {
                        fit_curve_view(keyframes, &mut self.anim_editor.curve_view);
                    }
                    self.anim_editor.add_track_open = false;
                    created = true;
                }
            },
        );
        created
    }

    fn show_track_tree(
        &mut self,
        ui: &mut egui::Ui,
        clip: &AnimationClip,
        node_groups: &[(String, Vec<usize>)],
        track_col_w: f32,
        row_y_for_track: &mut Vec<(usize, f32)>,
    ) -> Option<usize> {
        let mut remove_track_idx = None;
        ui.allocate_ui_with_layout(
            egui::vec2(track_col_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = ROW_H;
                let tree_top = ui.cursor().top();
                for (node_name, track_indices) in node_groups {
                    egui::CollapsingHeader::new(
                        egui::RichText::new(node_name)
                            .strong()
                            .size(12.5)
                            .color(theme::TEXT),
                    )
                    .id_salt(("anim_node_grp", node_name))
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.spacing_mut().interact_size.y = ROW_H;
                        for &idx in track_indices {
                            let tr = &clip.tracks[idx];
                            let (kind_icon, prop_label) = track_label(tr);
                            let row_top = ui.cursor().top();
                            row_y_for_track.push((idx, (row_top - tree_top) + ROW_H * 0.5));
                            ui.allocate_ui_with_layout(
                                egui::vec2(track_col_w, ROW_H),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_height(ROW_H);
                                    ui.add_sized(
                                        [16.0, ROW_H],
                                        egui::Label::new(
                                            egui::RichText::new(kind_icon)
                                                .size(12.0)
                                                .color(theme::ACCENT),
                                        ),
                                    );
                                    if ui
                                        .selectable_label(
                                            self.anim_editor.selected_track == Some(idx),
                                            egui::RichText::new(prop_label).size(12.5),
                                        )
                                        .clicked()
                                    {
                                        self.anim_editor.selected_track = Some(idx);
                                        self.anim_editor.selected_keyframe = None;
                                        if let Track::Bezier { keyframes, .. } = tr {
                                            fit_curve_view(
                                                keyframes,
                                                &mut self.anim_editor.curve_view,
                                            );
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(regular::TRASH)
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
                }
            },
        );
        remove_track_idx
    }

    fn show_track_splitter(&mut self, ui: &mut egui::Ui, avail_h: f32, max_track_w: f32) {
        let (split_rect, split_resp) =
            ui.allocate_exact_size(egui::vec2(SPLITTER_W, avail_h), egui::Sense::drag());
        if split_resp.hovered() || split_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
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
    }

    #[allow(clippy::too_many_arguments)]
    fn show_dopesheet(
        &mut self,
        ui: &mut egui::Ui,
        lib: &AnimationLibrary,
        edited_clip: &mut AnimationClip,
        node_groups: &[(String, Vec<usize>)],
        row_y_for_track: &[(usize, f32)],
        timeline_w: f32,
        avail_h: f32,
    ) -> (bool, bool) {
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
                            rect,
                            edited_clip,
                            row_y_for_track,
                            self.anim_editor.pan_time,
                            self.anim_editor.zoom_px_per_sec,
                            self.anim_editor.selected_track,
                            self.anim_editor.selected_keyframe,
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

    fn show_keyframe_inspector(
        &mut self,
        ui: &mut egui::Ui,
        edited_clip: &mut AnimationClip,
        avail_h: f32,
    ) -> bool {
        let Some(t_idx) = self.anim_editor.selected_track else {
            return false;
        };
        let duration = edited_clip.duration;
        let Some(tr) = edited_clip.tracks.get_mut(t_idx) else {
            return false;
        };

        let mut mutated = false;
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
                                                egui::RichText::new(regular::X).size(13.0),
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
                            Track::Property {
                                interpolation,
                                update_mode,
                                keyframes,
                                ..
                            } => {
                                mutated |= inspect_property_track(
                                    ui,
                                    self.anim_editor.selected_keyframe,
                                    duration,
                                    interpolation,
                                    update_mode,
                                    keyframes,
                                );
                            }
                            Track::Bezier { .. } => {
                                mutated |= show_bezier_curve_canvas(
                                    ui,
                                    tr,
                                    &mut self.anim_editor.selected_keyframe,
                                    self.anim_editor.zoom_px_per_sec,
                                    self.anim_editor.pan_time,
                                    self.anim_editor.playhead,
                                    &mut self.anim_editor.curve_view,
                                );
                                if let Track::Bezier { keyframes, .. } = tr {
                                    mutated |= inspect_bezier_keyframe(
                                        ui,
                                        self.anim_editor.selected_keyframe,
                                        duration,
                                        keyframes,
                                    );
                                }
                            }
                            Track::Method { keyframes, .. } => {
                                mutated |= inspect_method_track(
                                    ui,
                                    self.anim_editor.selected_keyframe,
                                    duration,
                                    keyframes,
                                    &mut self.anim_editor.new_arg_str,
                                );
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
                                if let Some(k_idx) = self.anim_editor.selected_keyframe.take() {
                                    mutated |= remove_keyframe(tr, k_idx);
                                }
                            }
                        }
                    });
            },
        );
        mutated
    }

    fn handle_timeline_shortcuts(
        &mut self,
        ui: &egui::Ui,
        edited_clip: &mut AnimationClip,
    ) -> bool {
        if ui.ctx().egui_wants_keyboard_input() {
            return false;
        }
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
                    return remove_keyframe(tr, k_idx);
                }
            }
        } else if copy_pressed {
            if let (Some(t_idx), Some(k_idx)) = (
                self.anim_editor.selected_track,
                self.anim_editor.selected_keyframe,
            ) {
                self.anim_editor.copied_keyframe = edited_clip
                    .tracks
                    .get(t_idx)
                    .and_then(|tr| copy_keyframe(tr, k_idx));
            }
        } else if paste_pressed {
            if let (Some(t_idx), Some(copied)) = (
                self.anim_editor.selected_track,
                self.anim_editor.copied_keyframe.clone(),
            ) {
                if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                    return paste_keyframe(tr, copied, self.anim_editor.playhead);
                }
            }
        }
        false
    }
}

/// Group track indices by their owning node, preserving first-appearance order.
fn build_node_groups(tracks: &[Track]) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (idx, tr) in tracks.iter().enumerate() {
        let node_name = match tr {
            Track::Property { target, .. } | Track::Bezier { target, .. } => &target.node,
            Track::Method { node, .. } => node,
        };
        if let Some((_, list)) = groups.iter_mut().find(|(n, _)| n == node_name) {
            list.push(idx);
        } else {
            groups.push((node_name.clone(), vec![idx]));
        }
    }
    groups
}

fn collect_track_prop_choices(
    key: &str,
    default_value: &DefaultPropVal,
    kind: AddTrackKind,
    out: &mut Vec<String>,
) {
    match (kind, default_value) {
        (AddTrackKind::Bezier, DefaultPropVal::Vec2(_, _)) => {
            out.push(format!("{key}.x"));
            out.push(format!("{key}.y"));
        }
        (AddTrackKind::Bezier, DefaultPropVal::Color(_)) => {
            for ch in ["r", "g", "b", "a"] {
                out.push(format!("{key}.{ch}"));
            }
        }
        (AddTrackKind::Bezier, DefaultPropVal::Num(_)) => out.push(key.to_string()),
        (AddTrackKind::Property, _) => out.push(key.to_string()),
        _ => {}
    }
}

fn track_label(track: &Track) -> (&'static str, String) {
    match track {
        Track::Property { target, .. } => (regular::DIAMOND, target.property_path()),
        Track::Bezier { target, .. } => (regular::WAVE_SINE, target.property_path()),
        Track::Method { .. } => (regular::CODE, "(method)".to_string()),
    }
}

fn track_keyframe_times(track: &Track) -> Vec<f64> {
    match track {
        Track::Property { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
        Track::Bezier { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
        Track::Method { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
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

fn sort_track_keyframes(track: &mut Track) {
    match track {
        Track::Property { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
        Track::Bezier { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
        Track::Method { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
    }
}

fn insert_default_keyframe(track: &mut Track, t: f64) {
    match track {
        Track::Property { keyframes, .. } => {
            let value = keyframes
                .last()
                .map(|k| k.value.clone())
                .unwrap_or(AnimatedValue::Num(0.0));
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

fn remove_keyframe(track: &mut Track, k_idx: usize) -> bool {
    match track {
        Track::Property { keyframes, .. } if k_idx < keyframes.len() => {
            keyframes.remove(k_idx);
            true
        }
        Track::Bezier { keyframes, .. } if k_idx < keyframes.len() => {
            keyframes.remove(k_idx);
            true
        }
        Track::Method { keyframes, .. } if k_idx < keyframes.len() => {
            keyframes.remove(k_idx);
            true
        }
        _ => false,
    }
}

fn copy_keyframe(track: &Track, k_idx: usize) -> Option<CopiedKeyframe> {
    match track {
        Track::Property { keyframes, .. } => {
            keyframes.get(k_idx).cloned().map(CopiedKeyframe::Property)
        }
        Track::Bezier { keyframes, .. } => {
            keyframes.get(k_idx).cloned().map(CopiedKeyframe::Bezier)
        }
        Track::Method { keyframes, .. } => {
            keyframes.get(k_idx).cloned().map(CopiedKeyframe::Method)
        }
    }
}

fn paste_keyframe(track: &mut Track, copied: CopiedKeyframe, t: f64) -> bool {
    match (track, copied) {
        (Track::Property { keyframes, .. }, CopiedKeyframe::Property(mut k)) => {
            k.time = t;
            keyframes.push(k);
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
            true
        }
        (Track::Bezier { keyframes, .. }, CopiedKeyframe::Bezier(mut k)) => {
            k.time = t;
            keyframes.push(k);
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
            true
        }
        (Track::Method { keyframes, .. }, CopiedKeyframe::Method(mut k)) => {
            k.time = t;
            keyframes.push(k);
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
            true
        }
        _ => false,
    }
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

#[allow(clippy::too_many_arguments)]
fn draw_dopesheet_tracks(
    painter: &egui::Painter,
    rect: egui::Rect,
    clip: &AnimationClip,
    row_y_for_track: &[(usize, f32)],
    pan_time: f64,
    zoom: f32,
    selected_track: Option<usize>,
    selected_keyframe: Option<usize>,
) {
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

fn drag_kf_time(ui: &mut egui::Ui, time: &mut f64, duration: f64) -> bool {
    ui.add(
        egui::DragValue::new(time)
            .speed(0.01)
            .range(0.0..=duration)
            .prefix("Time: ")
            .suffix("s"),
    )
    .changed()
}

fn edit_animated_value(ui: &mut egui::Ui, val: &mut AnimatedValue) -> bool {
    match val {
        AnimatedValue::Num(n) => ui.add(egui::DragValue::new(n).speed(0.1)).changed(),
        AnimatedValue::Int(i) => ui.add(egui::DragValue::new(i).speed(1.0)).changed(),
        AnimatedValue::Bool(b) => ui.checkbox(b, "Value").changed(),
        AnimatedValue::Str(s) => ui.text_edit_singleline(s).changed(),
        AnimatedValue::Vec2(x, y) => {
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(x).speed(0.5).prefix("x:"))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(y).speed(0.5).prefix("y:"))
                    .changed();
            });
            changed
        }
        AnimatedValue::Color(r, g, b, a) => {
            let mut c = egui::Color32::from_rgba_unmultiplied(*r, *g, *b, *a);
            if ui.color_edit_button_srgba(&mut c).changed() {
                *r = c.r();
                *g = c.g();
                *b = c.b();
                *a = c.a();
                true
            } else {
                false
            }
        }
    }
}

fn inspect_property_track(
    ui: &mut egui::Ui,
    selected_keyframe: Option<usize>,
    duration: f64,
    interpolation: &mut Interpolation,
    update_mode: &mut UpdateMode,
    keyframes: &mut [PropertyKeyframe],
) -> bool {
    let mut mutated = false;
    egui::ComboBox::from_label("Interp")
        .selected_text(format!("{interpolation:?}"))
        .show_ui(ui, |ui| {
            for opt in [
                Interpolation::Nearest,
                Interpolation::Linear,
                Interpolation::Cubic,
            ] {
                mutated |= ui
                    .selectable_value(interpolation, opt, format!("{opt:?}"))
                    .changed();
            }
        });
    egui::ComboBox::from_label("Update")
        .selected_text(format!("{update_mode:?}"))
        .show_ui(ui, |ui| {
            for opt in [UpdateMode::Continuous, UpdateMode::Discrete] {
                mutated |= ui
                    .selectable_value(update_mode, opt, format!("{opt:?}"))
                    .changed();
            }
        });
    if let Some(kf) = selected_keyframe.and_then(|k| keyframes.get_mut(k)) {
        ui.separator();
        mutated |= drag_kf_time(ui, &mut kf.time, duration);
        mutated |= edit_animated_value(ui, &mut kf.value);
    }
    mutated
}

fn inspect_bezier_keyframe(
    ui: &mut egui::Ui,
    selected_keyframe: Option<usize>,
    duration: f64,
    keyframes: &mut [BezierKeyframe],
) -> bool {
    let Some(kf) = selected_keyframe.and_then(|k| keyframes.get_mut(k)) else {
        return false;
    };
    let mut mutated = false;
    ui.separator();
    mutated |= drag_kf_time(ui, &mut kf.time, duration);
    mutated |= ui
        .add(
            egui::DragValue::new(&mut kf.value)
                .speed(0.5)
                .prefix("Val: "),
        )
        .changed();
    egui::ComboBox::from_label("Handle")
        .selected_text(format!("{:?}", kf.mode))
        .show_ui(ui, |ui| {
            for m in [
                BezierHandleMode::Free,
                BezierHandleMode::Aligned,
                BezierHandleMode::Auto,
            ] {
                mutated |= ui
                    .selectable_value(&mut kf.mode, m, format!("{m:?}"))
                    .changed();
            }
        });
    mutated
}

fn inspect_method_track(
    ui: &mut egui::Ui,
    selected_keyframe: Option<usize>,
    duration: f64,
    keyframes: &mut [MethodKeyframe],
    new_arg_str: &mut String,
) -> bool {
    let Some(kf) = selected_keyframe.and_then(|k| keyframes.get_mut(k)) else {
        return false;
    };
    let mut mutated = false;
    mutated |= drag_kf_time(ui, &mut kf.time, duration);
    ui.label("Method:");
    mutated |= ui.text_edit_singleline(&mut kf.method).changed();
    ui.label("Args:");
    let mut rem_arg = None;
    for (ai, arg) in kf.args.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            mutated |= edit_animated_value(ui, arg);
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
            egui::TextEdit::singleline(new_arg_str)
                .desired_width(110.0)
                .hint_text("str or num"),
        );
        let raw = new_arg_str.trim();
        if ui.small_button("+").clicked() && !raw.is_empty() {
            kf.args.push(parse_method_arg(raw));
            new_arg_str.clear();
            mutated = true;
        }
    });
    mutated
}

fn parse_method_arg(raw: &str) -> AnimatedValue {
    if let Ok(i) = raw.parse::<i64>() {
        AnimatedValue::Int(i)
    } else if let Ok(f) = raw.parse::<f64>() {
        AnimatedValue::Num(f)
    } else if raw == "true" {
        AnimatedValue::Bool(true)
    } else if raw == "false" {
        AnimatedValue::Bool(false)
    } else {
        AnimatedValue::Str(raw.to_string())
    }
}
