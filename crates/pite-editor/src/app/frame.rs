// SPDX-License-Identifier: MIT OR Apache-2.0
//! `eframe::App` frame loop (`logic` + top-level `ui` shell).

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui;

use crate::icons::{self, Icon};

use super::{apply_menu_text_style, assets, dock, EditorApp, Tab};

impl eframe::App for EditorApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_bridge();
        self.sync_anim_editor_for_selection();
        let cmd = |key: egui::Key| {
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(key))
        };
        let cmd_shift = |key: egui::Key| {
            ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(key))
        };
        if cmd(egui::Key::S) {
            self.save_all();
        }
        if cmd(egui::Key::N) {
            self.new_scene_via_dialog();
        }
        if cmd(egui::Key::O) {
            self.open_scene_via_dialog();
        }
        if cmd_shift(egui::Key::S) {
            self.save_scene_as_via_dialog();
        }
        if cmd(egui::Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Playtest shortcuts stay out of text fields so typing in the Inspector,
        // Code editor, or a rename field keeps priority. They are handled here,
        // before game input forwarding, so they also work with the pointer over
        // the viewport.
        if !ctx.text_edit_focused() {
            if ctx.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F5)) {
                self.stop();
            } else if ctx.input(|i| i.key_pressed(egui::Key::F5)) || cmd(egui::Key::R) {
                self.toggle_play();
            }
        }

        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        self.show_asset_modals(ctx, &root);
        self.show_node_modals(ctx);
        self.show_trust_modal(ctx);
        self.show_playtest_save_modal(ctx);
        self.show_return_to_manager_modal(ctx);
        self.handle_os_drop(ctx, &root);

        self.pointer_down = ctx.input(|i| i.pointer.any_down());
        if !self.pointer_down {
            self.undo_history.end_coalesce();
        }
        if self.tab != Tab::Code && !ctx.egui_wants_keyboard_input() {
            if cmd(egui::Key::Z) {
                self.undo();
            } else if cmd(egui::Key::Y) || cmd_shift(egui::Key::Z) {
                self.redo();
            }
        }
        if self.tab != Tab::Code && !ctx.egui_wants_keyboard_input() && !ctx.text_edit_focused() {
            if cmd(egui::Key::A) {
                let parent = self.selected_node_id();
                self.open_add_node_modal(parent);
            }
            if cmd_shift(egui::Key::A) {
                let parent = self.selected_node_id();
                self.open_instance_modal(parent);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.open_rename_modal(&sel);
                } else if let Some(sel) = self.selected_node_id() {
                    self.open_rename_node_modal(sel);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(sel) = self.selected_asset.clone() {
                    let is_dir = root
                        .join(sel.replace('/', std::path::MAIN_SEPARATOR_STR))
                        .is_dir();
                    self.open_delete_modal(&sel, is_dir);
                } else if let Some(sel) = self.selected_node_id() {
                    self.delete_node(&sel);
                }
            }
            if cmd(egui::Key::ArrowUp) {
                if let Some(sel) = self.selected_node_id() {
                    self.move_sibling(&sel, -1);
                }
            }
            if cmd(egui::Key::ArrowDown) {
                if let Some(sel) = self.selected_node_id() {
                    self.move_sibling(&sel, 1);
                }
            }
            if cmd(egui::Key::C) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.asset_clipboard = Some(assets::AssetClipboardEntry {
                        rel_path: sel,
                        is_cut: false,
                    });
                }
            }
            if cmd(egui::Key::X) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.asset_clipboard = Some(assets::AssetClipboardEntry {
                        rel_path: sel,
                        is_cut: true,
                    });
                }
            }
            if cmd(egui::Key::V) {
                let target_dir = match &self.selected_asset {
                    Some(sel) => {
                        let fs = root.join(sel.replace('/', std::path::MAIN_SEPARATOR_STR));
                        if fs.is_dir() {
                            sel.clone()
                        } else {
                            Path::new(sel)
                                .parent()
                                .and_then(|p| p.to_str())
                                .unwrap_or("")
                                .to_string()
                        }
                    }
                    None => String::new(),
                };
                self.execute_asset_paste(&target_dir);
            }
            if cmd(egui::Key::D) {
                if self.selected_asset.is_none() && self.selected.is_some() {
                    self.duplicate_selected_node();
                } else if let Some(sel) = self.selected_asset.clone() {
                    self.execute_asset_duplicate(&sel);
                }
            }
        }
        if self.playing {
            let delta = self.last_frame.elapsed().as_secs_f64().min(0.1);
            self.last_frame = Instant::now();
            self.pump_game_input(ctx);
            self.session.frame(delta);
            self.drain_script_errors();
            ctx.request_repaint();
        } else if self.session.poll_watch() {
            self.viewport_dirty = true;
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.hovered_asset_folder = None;
        self.hovered_node_target = None;

        egui::Panel::top("menu").show(ui, |ui| {
            // Everything lives inside the MenuBar scope: MenuBar claims the
            // full row width, so siblings after it in an outer horizontal
            // row get zero space and vanish.
            egui::MenuBar::new().ui(ui, |ui| {
                ui.style_mut().spacing.button_padding = egui::vec2(8.0, 4.0);
                ui.menu_button("Scene", |ui| {
                    apply_menu_text_style(ui);
                    if ui
                        .add(egui::Button::new("New Scene").shortcut_text("Ctrl+N"))
                        .clicked()
                    {
                        self.new_scene_via_dialog();
                        ui.close();
                    }
                    if ui
                        .add(egui::Button::new("Open Scene…").shortcut_text("Ctrl+O"))
                        .clicked()
                    {
                        self.open_scene_via_dialog();
                        ui.close();
                    }
                    if self.recent.is_empty() {
                        ui.add_enabled(false, egui::Button::new("Open Recent"));
                    } else {
                        ui.menu_button("Open Recent", |ui| {
                            apply_menu_text_style(ui);
                            let recent = self.recent.clone();
                            for path in &recent {
                                if ui.button(path.display().to_string()).clicked() {
                                    let path = path.clone();
                                    self.open_scene_file(&path);
                                    ui.close();
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                        .clicked()
                    {
                        self.save_all();
                        ui.close();
                    }
                    if ui
                        .add(egui::Button::new("Save Scene As…").shortcut_text("Ctrl+Shift+S"))
                        .clicked()
                    {
                        self.save_scene_as_via_dialog();
                        ui.close();
                    }
                    ui.separator();
                    let play_menu_label = if self.playing { "Pause" } else { "Play" };
                    if ui
                        .add(egui::Button::new(play_menu_label).shortcut_text("F5 / Ctrl+R"))
                        .clicked()
                    {
                        self.toggle_play();
                        ui.close();
                    }
                    if ui
                        .add(egui::Button::new("Stop").shortcut_text("Shift+F5"))
                        .clicked()
                    {
                        self.stop();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::new("Quit").shortcut_text("Ctrl+Q"))
                        .clicked()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    apply_menu_text_style(ui);
                    let undo_label = match self.undo_history.undo_label() {
                        Some(l) => format!("Undo {l}"),
                        None => "Undo".to_string(),
                    };
                    if ui
                        .add_enabled(
                            self.undo_history.can_undo(),
                            egui::Button::new(undo_label).shortcut_text("Ctrl+Z"),
                        )
                        .clicked()
                    {
                        self.undo();
                        ui.close();
                    }
                    let redo_label = match self.undo_history.redo_label() {
                        Some(l) => format!("Redo {l}"),
                        None => "Redo".to_string(),
                    };
                    if ui
                        .add_enabled(
                            self.undo_history.can_redo(),
                            egui::Button::new(redo_label).shortcut_text("Ctrl+Y"),
                        )
                        .clicked()
                    {
                        self.redo();
                        ui.close();
                    }
                });
                ui.menu_button("Project", |ui| {
                    apply_menu_text_style(ui);
                    if ui.button("Project Manager…").clicked() {
                        if self.undo_history.is_dirty() {
                            self.confirm_manager_modal = true;
                        } else {
                            self.return_to_manager_requested = true;
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Project Settings…").clicked() {
                        self.open_settings();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Reset Layout").clicked() {
                        self.dock_layout = dock::DockLayout::default();
                        self.dock_layout.save();
                        ui.close();
                    }
                });
                let menu_actions = self.editor_plugins.menu_actions();
                if !menu_actions.is_empty() {
                    let mut clicked_action: Option<(String, String)> = None;
                    ui.menu_button("Plugins", |ui| {
                        apply_menu_text_style(ui);
                        for (plugin_id, label) in &menu_actions {
                            if ui.button(label).clicked() {
                                clicked_action = Some((plugin_id.clone(), label.clone()));
                                ui.close();
                            }
                        }
                    });
                    if let Some((plugin_id, label)) = clicked_action {
                        let snapshot = self.editor_snapshot();
                        let (errors, actions) = self
                            .editor_plugins
                            .trigger_menu_action(&plugin_id, &label, snapshot);
                        self.apply_plugin_feedback(errors, actions);
                    }
                }
                ui.menu_button("Help", |ui| {
                    apply_menu_text_style(ui);
                    if ui.button("Repository").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab("https://github.com/piteengine/pite"));
                    }
                    if ui.button("Issues").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://github.com/piteengine/pite/issues",
                        ));
                    }
                    ui.separator();
                    if ui.button("About Pite").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                    if ui.button("Copy Debug Info").clicked() {
                        self.debug_info(ui.ctx());
                        ui.close();
                    }
                });
                // Centered Godot-style workspace switcher (Viewport / Code + any Center-docked tabs).
                self.show_top_center_tabs(ui);

                // Transport controls pinned to the right end, Godot-style:
                // the same actions as the Run menu, always visible.
                // Right-to-left places the first widget rightmost, so Stop
                // comes first to keep the Play, Stop order.
                let (play_icon, play_tip) = if self.playing {
                    (Icon::Pause, "Pause the scene (F5 / Ctrl+R)")
                } else {
                    (Icon::Play, "Run the scene (F5 / Ctrl+R)")
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, Icon::Stop, "Stop and reset the scene (Shift+F5)")
                        .clicked()
                    {
                        self.stop();
                    }
                    if icons::icon_button(ui, play_icon, play_tip).clicked() {
                        self.toggle_play();
                    }
                });
            });
        });

        self.show_safe_mode_banner(ui);

        if self.about_open {
            egui::Window::new("About Pite")
                .open(&mut self.about_open)
                .show(ui, |ui| {
                    ui.label(format!("Pite game engine {}", env!("CARGO_PKG_VERSION")));
                    ui.label("Scene-tree 2D engine: Rust core, embedded Python, egui editor.");
                    ui.horizontal(|ui| {
                        if ui.button("Repository").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                "https://github.com/piteengine/pite",
                            ));
                        }
                        if ui.button("Issues").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                "https://github.com/piteengine/pite/issues",
                            ));
                        }
                    });
                });
        }

        self.show_dock_workspace(ui);

        self.show_settings(&ctx);
        self.show_asset_drag_preview(&ctx);
        self.show_node_drag_preview(&ctx);
    }
}

impl EditorApp {
    fn show_return_to_manager_modal(&mut self, ctx: &egui::Context) {
        if !self.confirm_manager_modal {
            return;
        }
        let mut open = true;
        let mut save_and_return = false;
        let mut discard_and_return = false;
        let mut cancel = false;

        egui::Window::new("Unsaved Changes")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(380.0, 0.0))
            .show(ctx, |ui| {
                ui.label("Save changes before returning to the Project Manager?");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save_btn = egui::Button::new(
                            egui::RichText::new("Save & Return").color(crate::theme::TEXT),
                        )
                        .fill(crate::theme::ACCENT);
                        if ui.add(save_btn).clicked() {
                            save_and_return = true;
                        }
                        if ui.button("Discard").clicked() {
                            discard_and_return = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            });

        if save_and_return {
            self.save_all();
            self.confirm_manager_modal = false;
            if !self.undo_history.is_dirty() {
                self.return_to_manager_requested = true;
            }
        } else if discard_and_return {
            self.confirm_manager_modal = false;
            self.return_to_manager_requested = true;
        } else if cancel || !open {
            self.confirm_manager_modal = false;
        }
    }
}
