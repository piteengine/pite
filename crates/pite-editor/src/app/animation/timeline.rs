// SPDX-License-Identifier: MIT OR Apache-2.0
//! Animation timeline body: clip metadata, add-track bar, track tree, and shortcuts.

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::{AnimationClip, Interpolation, Track, TrackTarget, UpdateMode};
use pite_core::{all_props, DefaultPropValue, NodeId};

use super::super::animation_curve::fit_curve_view;
use super::super::EditorApp;
use super::state::{AddTrackKind, CopiedKeyframe};
use crate::theme;

pub(super) const RULER_H: f32 = 20.0;
pub(super) const ROW_H: f32 = 20.0;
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
                                    &mut super::dopesheet::DopesheetCtx {
                                        lib: &lib,
                                        clip: &mut edited_clip,
                                        node_groups: &node_groups,
                                        row_y_for_track: &row_y_for_track,
                                        size: egui::vec2(layout.timeline_w, layout.avail_h),
                                    },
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
    default_value: &DefaultPropValue,
    kind: AddTrackKind,
    out: &mut Vec<String>,
) {
    match (kind, default_value) {
        (AddTrackKind::Bezier, DefaultPropValue::Vec2(_, _)) => {
            out.push(format!("{key}.x"));
            out.push(format!("{key}.y"));
        }
        (AddTrackKind::Bezier, DefaultPropValue::Color(_)) => {
            for ch in ["r", "g", "b", "a"] {
                out.push(format!("{key}.{ch}"));
            }
        }
        (AddTrackKind::Bezier, DefaultPropValue::Num(_)) => out.push(key.to_string()),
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

pub(super) fn track_keyframe_times(track: &Track) -> Vec<f64> {
    match track {
        Track::Property { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
        Track::Bezier { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
        Track::Method { keyframes, .. } => keyframes.iter().map(|k| k.time).collect(),
    }
}

pub(super) fn sort_track_keyframes(track: &mut Track) {
    match track {
        Track::Property { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
        Track::Bezier { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
        Track::Method { keyframes, .. } => keyframes.sort_by(|a, b| a.time.total_cmp(&b.time)),
    }
}

pub(super) fn remove_keyframe(track: &mut Track, k_idx: usize) -> bool {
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
