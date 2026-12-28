// SPDX-License-Identifier: MIT OR Apache-2.0
//! Animation dock panel: toolbar and dispatch.

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::{AnimationClip, LoopMode};

use super::super::EditorApp;
use crate::theme;

impl EditorApp {
    pub(crate) fn show_animation_panel(&mut self, ui: &mut egui::Ui) {
        if self.anim_editor.preview_playing {
            let dt = ui.input(|i| i.stable_dt as f64).min(0.1);
            if let Some(clip) = self
                .anim_editor
                .library
                .as_ref()
                .and_then(|l| l.clips.get(&self.anim_editor.selected_clip))
            {
                let len = clip.duration.max(0.001);
                let mut next = self.anim_editor.playhead + dt;
                match clip.loop_mode {
                    LoopMode::Loop | LoopMode::PingPong => {
                        if next > len {
                            next %= len;
                        }
                    }
                    LoopMode::None => {
                        if next >= len {
                            next = len;
                            self.anim_editor.preview_playing = false;
                        }
                    }
                }
                self.anim_editor.playhead = next;
                self.apply_anim_preview();
                ui.ctx().request_repaint();
            } else {
                self.anim_editor.preview_playing = false;
            }
        }

        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 6,
                right: 6,
                top: 6,
                bottom: 4,
            })
            .show(ui, |ui| {
                self.show_animation_panel_inner(ui);
            });
    }

    fn show_animation_panel_inner(&mut self, ui: &mut egui::Ui) {
        // Toolbar (thin 24px row, borderless icon-only buttons with hover hints)
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let icon_btn = |ui: &mut egui::Ui, icon: &str, hint: &str| -> bool {
                    ui.add(egui::Button::new(egui::RichText::new(icon).size(15.0)).frame(false))
                        .on_hover_text(hint)
                        .clicked()
                };

                if icon_btn(ui, regular::FILE_PLUS, "New animation library…") {
                    self.new_anim_library_dialog();
                }
                if icon_btn(ui, regular::FOLDER_OPEN, "Load animation library…") {
                    self.load_anim_library_dialog();
                }
                let save_hint = if self.anim_editor.dirty {
                    "Save animation library (unsaved changes)"
                } else {
                    "Save animation library"
                };
                if ui
                    .add_enabled(
                        self.anim_editor.library.is_some(),
                        egui::Button::new(
                            egui::RichText::new(regular::FLOPPY_DISK).size(15.0).color(
                                if self.anim_editor.dirty {
                                    theme::ACCENT
                                } else {
                                    theme::TEXT
                                },
                            ),
                        )
                        .frame(false),
                    )
                    .on_hover_text(save_hint)
                    .clicked()
                {
                    self.save_anim_library();
                }

                ui.separator();

                if let Some(lib) = self.anim_editor.library.clone() {
                    let clip_names: Vec<String> = lib.clips.keys().cloned().collect();
                    egui::ComboBox::from_id_salt("anim_clip_select")
                        .selected_text(if self.anim_editor.selected_clip.is_empty() {
                            "<no clip>"
                        } else {
                            &self.anim_editor.selected_clip
                        })
                        .show_ui(ui, |ui| {
                            for name in &clip_names {
                                if ui
                                    .selectable_label(self.anim_editor.selected_clip == *name, name)
                                    .clicked()
                                {
                                    self.anim_editor.selected_clip = name.clone();
                                    self.anim_editor.playhead = 0.0;
                                    self.anim_editor.selected_track = None;
                                    self.anim_editor.selected_keyframe = None;
                                }
                            }
                        });

                    if icon_btn(ui, regular::PLUS, "New clip") {
                        let mut after = lib.clone();
                        let mut idx = after.clips.len() + 1;
                        let mut name = format!("anim_{idx}");
                        while after.clips.contains_key(&name) {
                            idx += 1;
                            name = format!("anim_{idx}");
                        }
                        after.clips.insert(
                            name.clone(),
                            AnimationClip {
                                duration: 1.0,
                                loop_mode: LoopMode::None,
                                fps: 30.0,
                                tracks: Vec::new(),
                            },
                        );
                        self.anim_editor.selected_clip = name;
                        self.commit_anim_library_edit(lib.clone(), after);
                    }

                    if !self.anim_editor.selected_clip.is_empty() {
                        if icon_btn(ui, regular::COPY, "Duplicate clip") {
                            if let Some(c) = lib.clips.get(&self.anim_editor.selected_clip).cloned()
                            {
                                let mut after = lib.clone();
                                let new_name = format!("{}_copy", self.anim_editor.selected_clip);
                                after.clips.insert(new_name.clone(), c);
                                self.anim_editor.selected_clip = new_name;
                                self.commit_anim_library_edit(lib.clone(), after);
                            }
                        }
                        if icon_btn(ui, regular::TRASH, "Delete clip") {
                            let mut after = lib.clone();
                            after.clips.remove(&self.anim_editor.selected_clip);
                            self.anim_editor.selected_clip =
                                after.clips.keys().next().cloned().unwrap_or_default();
                            self.commit_anim_library_edit(lib.clone(), after);
                        }
                        if let Some(mut buf) = self.anim_editor.rename_clip_buf.take() {
                            let resp =
                                ui.add(egui::TextEdit::singleline(&mut buf).desired_width(90.0));
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let new_name = buf.trim().to_string();
                                if !new_name.is_empty() && !lib.clips.contains_key(&new_name) {
                                    let mut after = lib.clone();
                                    if let Some(c) =
                                        after.clips.remove(&self.anim_editor.selected_clip)
                                    {
                                        after.clips.insert(new_name.clone(), c);
                                        self.anim_editor.selected_clip = new_name;
                                        self.commit_anim_library_edit(lib.clone(), after);
                                    }
                                }
                            } else if !resp.lost_focus() {
                                self.anim_editor.rename_clip_buf = Some(buf);
                            }
                        } else if icon_btn(ui, regular::PENCIL_SIMPLE, "Rename clip") {
                            self.anim_editor.rename_clip_buf =
                                Some(self.anim_editor.selected_clip.clone());
                        }
                    }

                    ui.separator();

                    let play_icon = if self.anim_editor.preview_playing {
                        regular::PAUSE
                    } else {
                        regular::PLAY
                    };
                    if icon_btn(ui, play_icon, "Play / Pause preview") {
                        self.anim_editor.preview_playing = !self.anim_editor.preview_playing;
                        if self.anim_editor.preview_playing {
                            let clip_len = lib
                                .clips
                                .get(&self.anim_editor.selected_clip)
                                .map(|c| c.duration)
                                .unwrap_or(1.0);
                            if self.anim_editor.playhead >= clip_len - 1e-4 {
                                self.anim_editor.playhead = 0.0;
                            }
                            self.apply_anim_preview();
                        }
                    }
                    if icon_btn(ui, regular::STOP, "Stop preview & restore") {
                        self.restore_anim_preview();
                        self.anim_editor.playhead = 0.0;
                    }

                    ui.separator();

                    crate::theme::check_box(ui, &mut self.anim_editor.snap_fps, "Snap");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        if icon_btn(ui, regular::X, "Close animation") {
                            self.restore_anim_preview();
                            self.anim_editor.library = None;
                            self.anim_editor.library_res_path = None;
                            self.anim_editor.selected_clip.clear();
                            self.anim_editor.dirty = false;
                            self.anim_editor.playhead = 0.0;
                            self.anim_editor.selected_track = None;
                            self.anim_editor.selected_keyframe = None;
                            self.collapse_dock_tab(&super::super::dock::DockTab::Animation);
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_PLUS, "Zoom in timeline") {
                            self.anim_editor.zoom_px_per_sec =
                                (self.anim_editor.zoom_px_per_sec * 1.25).min(800.0);
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_MINUS, "Zoom out timeline") {
                            self.anim_editor.zoom_px_per_sec =
                                (self.anim_editor.zoom_px_per_sec * 0.8).max(20.0);
                        }
                    });
                } else {
                    ui.weak("Select an AnimationPlayer or create/load a .ptanim library.");
                }
            },
        );

        ui.separator();

        if self.anim_editor.library.is_some() && !self.anim_editor.selected_clip.is_empty() {
            self.show_animation_timeline_body(ui);
        }
    }
}
