// SPDX-License-Identifier: MIT OR Apache-2.0
//! Right-hand keyframe and track inspector for the animation timeline.

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::{
    AnimationClip, BezierHandleMode, BezierKeyframe, Interpolation, MethodKeyframe,
    PropertyKeyframe, Track, UpdateMode,
};
use pite_core::PropValue;

use super::super::animation_curve::show_bezier_curve_canvas;
use super::super::EditorApp;
use super::timeline::remove_keyframe;

impl EditorApp {
    pub(super) fn show_keyframe_inspector(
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

fn edit_animated_value(ui: &mut egui::Ui, val: &mut PropValue) -> bool {
    match val {
        PropValue::Num(n) => ui.add(egui::DragValue::new(n).speed(0.1)).changed(),
        PropValue::Int(i) => ui.add(egui::DragValue::new(i).speed(1.0)).changed(),
        PropValue::Bool(b) => {
            if crate::theme::bool_pill(ui, *b, ui.available_width().max(72.0)) {
                *b = !*b;
                true
            } else {
                false
            }
        }
        PropValue::Str(s) => ui.text_edit_singleline(s).changed(),
        PropValue::Vec2(x, y) => {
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
        PropValue::Color(r, g, b, a) => {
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

fn parse_method_arg(raw: &str) -> PropValue {
    if let Ok(i) = raw.parse::<i64>() {
        PropValue::Int(i)
    } else if let Ok(f) = raw.parse::<f64>() {
        PropValue::Num(f)
    } else if raw == "true" {
        PropValue::Bool(true)
    } else if raw == "false" {
        PropValue::Bool(false)
    } else {
        PropValue::Str(raw.to_string())
    }
}
