// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::Path;

use eframe::egui;

use super::super::EditorApp;
use super::modal_actions::AssetModalAction;
use super::{list_asset_dir, AssetModal, NewFileKind};

impl EditorApp {
    pub(in crate::app) fn show_asset_modals(&mut self, ctx: &egui::Context, root: &Path) {
        let Some(modal) = self.asset_modal.clone() else {
            return;
        };
        let mut close = false;
        let mut action: Option<AssetModalAction> = None;
        match modal {
            AssetModal::NewFolder {
                parent_rel,
                mut name,
                error,
            } => {
                egui::Window::new("New Folder")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        let dest_desc = if parent_rel.is_empty() {
                            "res:// (project root)".to_string()
                        } else {
                            format!("res://{parent_rel}")
                        };
                        ui.label(format!("Create inside: {dest_desc}"));
                        ui.add_space(4.0);

                        let text_edit = ui.add(
                            egui::TextEdit::singleline(&mut name)
                                .hint_text("folder_name")
                                .desired_width(240.0),
                        );
                        if text_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            action = Some(AssetModalAction::CreateFolder {
                                parent_rel: parent_rel.clone(),
                                name: name.clone(),
                            });
                        }

                        if let Some(err) = &error {
                            ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Create").clicked() {
                                action = Some(AssetModalAction::CreateFolder {
                                    parent_rel: parent_rel.clone(),
                                    name: name.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                        self.asset_modal = Some(AssetModal::NewFolder {
                            parent_rel,
                            name,
                            error,
                        });
                    });
            }
            AssetModal::NewFile {
                parent_rel,
                mut name,
                kind,
                error,
            } => {
                let title = match kind {
                    NewFileKind::Empty => "New File",
                    NewFileKind::Script => "New Script",
                    NewFileKind::Scene => "New Scene",
                };
                egui::Window::new(title)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        let dest_desc = if parent_rel.is_empty() {
                            "res:// (project root)".to_string()
                        } else {
                            format!("res://{parent_rel}")
                        };
                        ui.label(format!("Create inside: {dest_desc}"));
                        ui.add_space(4.0);

                        let hint = match kind {
                            NewFileKind::Empty => "filename.ext",
                            NewFileKind::Script => "script_name.py",
                            NewFileKind::Scene => "scene_name.ptscn",
                        };
                        let text_edit = ui.add(
                            egui::TextEdit::singleline(&mut name)
                                .hint_text(hint)
                                .desired_width(240.0),
                        );
                        if text_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            action = Some(AssetModalAction::CreateFile {
                                parent_rel: parent_rel.clone(),
                                name: name.clone(),
                                kind: kind.clone(),
                            });
                        }

                        if let Some(err) = &error {
                            ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Create").clicked() {
                                action = Some(AssetModalAction::CreateFile {
                                    parent_rel: parent_rel.clone(),
                                    name: name.clone(),
                                    kind: kind.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                        self.asset_modal = Some(AssetModal::NewFile {
                            parent_rel,
                            name,
                            kind,
                            error,
                        });
                    });
            }
            AssetModal::NewAtlas {
                parent_rel,
                mut png_rel,
                mut atlas_name,
                mut use_grid,
                mut tile_w,
                mut tile_h,
                assign_node,
                error,
            } => {
                let (_, files) = list_asset_dir(root, &parent_rel);
                let png_options: Vec<String> = files
                    .into_iter()
                    .filter(|f| f.name.to_ascii_lowercase().ends_with(".png"))
                    .map(|f| f.rel_path)
                    .collect();
                egui::Window::new("Create Atlas (.ptatlas)")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!(
                            "Folder: res://{}",
                            if parent_rel.is_empty() {
                                "(project root)"
                            } else {
                                &parent_rel
                            }
                        ));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label("Sheet PNG:");
                            if png_options.is_empty() {
                                ui.add(
                                    egui::TextEdit::singleline(&mut png_rel)
                                        .hint_text("assets/sheet.png")
                                        .desired_width(180.0),
                                );
                            } else {
                                egui::ComboBox::from_id_salt("new_atlas_png_combo")
                                    .width(180.0)
                                    .selected_text(if png_rel.is_empty() {
                                        "Select a PNG…"
                                    } else {
                                        &png_rel
                                    })
                                    .show_ui(ui, |ui| {
                                        for opt in &png_options {
                                            if ui
                                                .selectable_value(&mut png_rel, opt.clone(), opt)
                                                .changed()
                                            {
                                                let stem = Path::new(opt)
                                                    .file_stem()
                                                    .and_then(|s| s.to_str())
                                                    .unwrap_or("sheet");
                                                atlas_name = format!("{stem}.ptatlas");
                                            }
                                        }
                                    });
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Atlas File:");
                            ui.add(
                                egui::TextEdit::singleline(&mut atlas_name)
                                    .hint_text("sheet.ptatlas")
                                    .desired_width(180.0),
                            );
                        });
                        ui.checkbox(&mut use_grid, "Auto-slice grid on create");
                        if use_grid {
                            ui.horizontal(|ui| {
                                ui.label("Tile W:");
                                ui.add(egui::DragValue::new(&mut tile_w).range(1..=4096));
                                ui.label("H:");
                                ui.add(egui::DragValue::new(&mut tile_h).range(1..=4096));
                            });
                        }
                        if let Some(err) = &error {
                            ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Create").clicked() {
                                action = Some(AssetModalAction::CreateAtlas {
                                    parent_rel: parent_rel.clone(),
                                    png_rel: png_rel.clone(),
                                    atlas_name: atlas_name.clone(),
                                    use_grid,
                                    tile_w,
                                    tile_h,
                                    assign_node: assign_node.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                        self.asset_modal = Some(AssetModal::NewAtlas {
                            parent_rel,
                            png_rel,
                            atlas_name,
                            use_grid,
                            tile_w,
                            tile_h,
                            assign_node,
                            error,
                        });
                    });
            }
            AssetModal::Rename {
                rel_path,
                mut new_name,
                error,
            } => {
                egui::Window::new("Rename Asset")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("Rename: res://{rel_path}"));
                        ui.add_space(4.0);

                        let text_edit =
                            ui.add(egui::TextEdit::singleline(&mut new_name).desired_width(240.0));
                        if text_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            action = Some(AssetModalAction::Rename {
                                rel_path: rel_path.clone(),
                                new_name: new_name.clone(),
                            });
                        }

                        if let Some(err) = &error {
                            ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Rename").clicked() {
                                action = Some(AssetModalAction::Rename {
                                    rel_path: rel_path.clone(),
                                    new_name: new_name.clone(),
                                });
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                        self.asset_modal = Some(AssetModal::Rename {
                            rel_path,
                            new_name,
                            error,
                        });
                    });
            }
            AssetModal::ConfirmDelete { rel_path, is_dir } => {
                egui::Window::new("Delete Asset")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        let kind_str = if is_dir {
                            "folder and all its contents"
                        } else {
                            "file"
                        };
                        ui.label(format!("Are you sure you want to delete this {kind_str}?"));
                        ui.colored_label(
                            egui::Color32::from_rgb(230, 80, 80),
                            format!("res://{rel_path}"),
                        );
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            if ui.button("Delete").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                action = Some(AssetModalAction::Delete {
                                    rel_path: rel_path.clone(),
                                    is_dir,
                                });
                            }
                            if ui.button("Cancel").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close = true;
                            }
                        });
                    });
            }
        }

        if close {
            self.asset_modal = None;
        }

        if let Some(act) = action {
            self.execute_asset_modal_action(act, root);
        }
    }
}
