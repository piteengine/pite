// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders frame and animation lists inside the atlas inspector.
use std::time::Instant;

use eframe::egui;
use egui_phosphor::regular;
use pite_render::atlas::AtlasAnimation;

use super::atlas::AtlasEditorState;
use super::atlas_canvas::{clamp_frame, draw_checkerboard};
pub(super) fn show_frames_section(ui: &mut egui::Ui, ed: &mut AtlasEditorState) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 24.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            if let Some(sel) = ed.selected_frame.clone() {
                if ui
                    .button("Del")
                    .on_hover_text("Delete selected frame")
                    .clicked()
                {
                    ed.delete_frame(&sel);
                }
                if ui
                    .button("Dup")
                    .on_hover_text("Duplicate selected frame")
                    .clicked()
                {
                    ed.duplicate_frame(&sel);
                }
            }
            if ui
                .button("+ Full")
                .on_hover_text("Add full-sheet frame")
                .clicked()
            {
                ed.add_full_image_frame();
            }
            ui.add(
                egui::TextEdit::singleline(&mut ed.frame_filter)
                    .hint_text("Filter frames…")
                    .desired_width(ui.available_width().max(40.0))
                    .align(egui::Align2::LEFT_CENTER),
            );
        },
    );

    let filter = ed.frame_filter.to_ascii_lowercase();
    let names: Vec<String> = ed
        .atlas
        .frames
        .keys()
        .filter(|n| filter.is_empty() || n.to_ascii_lowercase().contains(&filter))
        .cloned()
        .collect();

    let shift_held = ui.input(|i| i.modifiers.shift);
    let mut clicked_frame: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("atlas_frames_list")
        .max_height(110.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for name in &names {
                    let sel = ed.selected_frame.as_deref() == Some(name.as_str());
                    if ui.selectable_label(sel, name).clicked() {
                        clicked_frame = Some(name.clone());
                    }
                }
            });
        });

    if let Some(name) = clicked_frame {
        if shift_held {
            if let (Some(anim), Some(anchor)) = (ed.selected_anim.clone(), ed.range_anchor.clone())
            {
                ed.append_frame_range_to_anim(&anim, &anchor, &name);
            }
        } else {
            ed.range_anchor = Some(name.clone());
        }
        ed.select_frame(Some(name));
    }

    if let Some(sel) = ed.selected_frame.clone() {
        if let Some(mut frame) = ed.atlas.frames.get(&sel).copied() {
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add_sized([44.0, 22.0], egui::Label::new("Name:"));
                    let w = ui.available_width().max(40.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut ed.frame_rename_buf)
                            .desired_width(w)
                            .min_size(egui::vec2(w, 22.0))
                            .align(egui::Align2::LEFT_CENTER),
                    );
                    let enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (resp.lost_focus() || enter) && ed.frame_rename_buf.trim() != sel {
                        let target = ed.frame_rename_buf.clone();
                        if !ed.rename_frame(&sel, &target) {
                            ed.frame_rename_buf = sel.clone();
                        }
                    }
                },
            );

            let (sw, sh) = ed.atlas.size;
            let mut changed = false;
            egui::Grid::new("atlas_frame_rect_fields")
                .num_columns(4)
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    ui.label("X:");
                    changed |= ui
                        .add(egui::DragValue::new(&mut frame.x).range(0..=sw.saturating_sub(1)))
                        .changed();
                    ui.label("Y:");
                    changed |= ui
                        .add(egui::DragValue::new(&mut frame.y).range(0..=sh.saturating_sub(1)))
                        .changed();
                    ui.end_row();

                    ui.label("W:");
                    changed |= ui
                        .add(egui::DragValue::new(&mut frame.w).range(1..=sw.max(1)))
                        .changed();
                    ui.label("H:");
                    changed |= ui
                        .add(egui::DragValue::new(&mut frame.h).range(1..=sh.max(1)))
                        .changed();
                    ui.end_row();
                });
            if changed {
                clamp_frame(&mut frame, ed.atlas.size);
                let active_key = ed.selected_frame.clone().unwrap_or(sel);
                if let Some(slot) = ed.atlas.frames.get_mut(&active_key) {
                    *slot = frame;
                    ed.dirty = true;
                }
            }
        }
    }
}

pub(super) fn show_animations_section(ui: &mut egui::Ui, ed: &mut AtlasEditorState) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ed.anim_new_name)
                .hint_text("new_anim")
                .desired_width((ui.available_width() - 72.0).max(80.0))
                .align(egui::Align2::LEFT_CENTER),
        );
        if ui.button("+ Add").clicked() {
            let name = ed.anim_new_name.trim().to_string();
            if !name.is_empty() && !ed.atlas.animations.contains_key(&name) {
                let seed = ed
                    .selected_frame
                    .clone()
                    .or_else(|| ed.atlas.frames.keys().next().cloned())
                    .into_iter()
                    .collect();
                ed.atlas.animations.insert(
                    name.clone(),
                    AtlasAnimation {
                        frames: seed,
                        fps: 10.0,
                        looping: true,
                    },
                );
                ed.selected_anim = Some(name.clone());
                ed.anim_rename_buf = name;
                ed.anim_new_name.clear();
                ed.anim_frame_idx = 0;
                ed.anim_elapsed = 0.0;
                ed.dirty = true;
            }
        }
    });

    let anim_names: Vec<String> = ed.atlas.animations.keys().cloned().collect();
    if anim_names.is_empty() {
        ui.label(
            egui::RichText::new("No animations yet. Add one above.")
                .size(11.0)
                .color(crate::theme::FAINT),
        );
        return;
    }

    if ed
        .selected_anim
        .as_ref()
        .is_none_or(|a| !ed.atlas.animations.contains_key(a))
    {
        ed.selected_anim = anim_names.first().cloned();
        ed.anim_rename_buf = ed.selected_anim.clone().unwrap_or_default();
    }

    let Some(active_name) = ed.selected_anim.clone() else {
        return;
    };

    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("atlas_anim_select")
            .width(140.0)
            .selected_text(&active_name)
            .show_ui(ui, |ui| {
                for name in &anim_names {
                    if ui
                        .selectable_value(&mut ed.selected_anim, Some(name.clone()), name)
                        .changed()
                    {
                        ed.anim_rename_buf = name.clone();
                        ed.anim_frame_idx = 0;
                        ed.anim_elapsed = 0.0;
                    }
                }
            });
        if ui.small_button("Del").clicked() {
            ed.atlas.animations.remove(&active_name);
            ed.selected_anim = ed.atlas.animations.keys().next().cloned();
            ed.anim_rename_buf = ed.selected_anim.clone().unwrap_or_default();
            ed.dirty = true;
        }
    });

    let Some(active_name) = ed.selected_anim.clone() else {
        return;
    };

    // Rename animation
    ui.horizontal(|ui| {
        ui.label("Rename:");
        let resp = ui.add(egui::TextEdit::singleline(&mut ed.anim_rename_buf).desired_width(110.0));
        let enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (resp.lost_focus() || enter) && ed.anim_rename_buf.trim() != active_name {
            let target = ed.anim_rename_buf.clone();
            if !ed.rename_animation(&active_name, &target) {
                ed.anim_rename_buf = active_name.clone();
            }
        }
    });

    let Some(active_name) = ed.selected_anim.clone() else {
        return;
    };

    // Advance playback timer
    let now = Instant::now();
    let dt = ed
        .last_tick
        .map(|prev| (now - prev).as_secs_f64().min(0.1))
        .unwrap_or(0.0);
    ed.last_tick = Some(now);

    if let Some(anim) = ed.atlas.animations.get_mut(&active_name) {
        ui.horizontal(|ui| {
            ui.label("FPS:");
            if ui
                .add(
                    egui::DragValue::new(&mut anim.fps)
                        .range(0.5..=120.0)
                        .speed(0.5),
                )
                .changed()
            {
                ed.dirty = true;
            }
            if ui.checkbox(&mut anim.looping, "Loop").changed() {
                ed.dirty = true;
            }
        });

        if !anim.frames.is_empty() {
            if ed.anim_frame_idx >= anim.frames.len() {
                ed.anim_frame_idx = 0;
            }
            if ed.anim_playing && anim.fps > 0.0 {
                let step = 1.0 / anim.fps as f64;
                ed.anim_elapsed += dt;
                while ed.anim_elapsed >= step {
                    ed.anim_elapsed -= step;
                    if ed.anim_frame_idx + 1 < anim.frames.len() {
                        ed.anim_frame_idx += 1;
                    } else if anim.looping {
                        ed.anim_frame_idx = 0;
                    } else {
                        ed.anim_playing = false;
                        break;
                    }
                }
                ui.ctx().request_repaint();
            }
        }
    }

    // Preview thumbnail + playback controls
    let preview_frame = ed.atlas.animations.get(&active_name).and_then(|anim| {
        let fname = anim.frames.get(ed.anim_frame_idx)?;
        ed.atlas.frames.get(fname).copied()
    });
    let total_steps = ed
        .atlas
        .animations
        .get(&active_name)
        .map(|a| a.frames.len())
        .unwrap_or(0);

    ui.horizontal(|ui| {
        let (p_rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
        let painter = ui.painter_at(p_rect);
        draw_checkerboard(&painter, p_rect);
        if let (Some(tex), Some(fr)) = (&ed.sheet_tex, preview_frame) {
            let uv_arr = fr.uv(ed.atlas.size);
            let uv = egui::Rect::from_min_max(
                egui::pos2(uv_arr[0], uv_arr[1]),
                egui::pos2(uv_arr[2], uv_arr[3]),
            );
            let scale = (48.0 / fr.w.max(1) as f32).min(48.0 / fr.h.max(1) as f32);
            let dst = egui::Rect::from_center_size(
                p_rect.center(),
                egui::vec2(fr.w as f32 * scale, fr.h as f32 * scale),
            );
            painter.image(tex.id(), dst, uv, egui::Color32::WHITE);
        }
        painter.rect_stroke(
            p_rect,
            2.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(42, 49, 56)),
            egui::StrokeKind::Inside,
        );

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let play_icon = if ed.anim_playing {
                    regular::PAUSE
                } else {
                    regular::PLAY
                };
                if ui.small_button(play_icon).clicked() {
                    ed.anim_playing = !ed.anim_playing;
                }
                if ui.small_button("<").clicked() && total_steps > 0 {
                    ed.anim_playing = false;
                    ed.anim_frame_idx = if ed.anim_frame_idx == 0 {
                        total_steps - 1
                    } else {
                        ed.anim_frame_idx - 1
                    };
                }
                if ui.small_button(">").clicked() && total_steps > 0 {
                    ed.anim_playing = false;
                    ed.anim_frame_idx = (ed.anim_frame_idx + 1) % total_steps;
                }
            });
            ui.label(
                egui::RichText::new(if total_steps == 0 {
                    "0 / 0".to_string()
                } else {
                    format!("{} / {total_steps}", ed.anim_frame_idx + 1)
                })
                .size(11.0)
                .color(crate::theme::FAINT),
            );
        });
    });

    // Sequence step editor + quick append
    let all_frames: Vec<String> = ed.atlas.frames.keys().cloned().collect();
    let mut add_frame_choice: Option<String> = None;
    if let Some(sel) = &ed.selected_frame {
        ui.horizontal(|ui| {
            if ui.small_button(format!("+ Append '{sel}'")).clicked() {
                add_frame_choice = Some(sel.clone());
            }
            ui.label(
                egui::RichText::new("(Shift+click Frames above for range)")
                    .size(10.0)
                    .color(crate::theme::FAINT),
            );
        });
    }
    if !all_frames.is_empty() {
        egui::ComboBox::from_id_salt("atlas_anim_add_frame")
            .width(160.0)
            .selected_text("+ Add frame step…")
            .show_ui(ui, |ui| {
                for f in &all_frames {
                    if ui.selectable_label(false, f).clicked() {
                        add_frame_choice = Some(f.clone());
                    }
                }
            });
    }
    if let Some(frame_name) = add_frame_choice {
        if let Some(anim) = ed.atlas.animations.get_mut(&active_name) {
            anim.frames.push(frame_name);
            ed.dirty = true;
        }
    }

    if let Some(anim) = ed.atlas.animations.get_mut(&active_name) {
        let mut swap: Option<(usize, usize)> = None;
        let mut dup_idx: Option<usize> = None;
        let mut rm_idx: Option<usize> = None;
        let len = anim.frames.len();
        egui::ScrollArea::vertical()
            .id_salt("atlas_anim_steps")
            .max_height(120.0)
            .show(ui, |ui| {
                for (idx, fname) in anim.frames.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let cur = idx == ed.anim_frame_idx;
                        ui.label(egui::RichText::new(format!("{}. {fname}", idx + 1)).color(
                            if cur {
                                crate::theme::ACCENT
                            } else {
                                crate::theme::TEXT
                            },
                        ));
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 24.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.small_button("✕").clicked() {
                                    rm_idx = Some(idx);
                                }
                                if ui
                                    .small_button("+")
                                    .on_hover_text("Duplicate step")
                                    .clicked()
                                {
                                    dup_idx = Some(idx);
                                }
                                if idx + 1 < len && ui.small_button("↓").clicked() {
                                    swap = Some((idx, idx + 1));
                                }
                                if idx > 0 && ui.small_button("↑").clicked() {
                                    swap = Some((idx, idx - 1));
                                }
                            },
                        );
                    });
                }
            });
        if let Some((a, b)) = swap {
            anim.frames.swap(a, b);
            ed.dirty = true;
        }
        if let Some(i) = dup_idx {
            let copy = anim.frames[i].clone();
            anim.frames.insert(i + 1, copy);
            ed.dirty = true;
        }
        if let Some(i) = rm_idx {
            anim.frames.remove(i);
            ed.dirty = true;
        }
    }
}
