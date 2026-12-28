// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders modal dialogs for creating, renaming, and deleting project assets.
use std::path::Path;

use eframe::egui;

use super::super::EditorApp;
use super::modal_actions::AssetModalAction;
use super::{list_asset_dir, AssetModal, NewFileKind};

impl EditorApp {
    pub(in crate::app) fn show_asset_modals(&mut self, ctx: &egui::Context, root: &Path) {
        let Some(mut modal) = self.asset_modal.take() else {
            return;
        };
        let mut close = false;
        let mut action: Option<AssetModalAction> = None;

        match &mut modal {
            AssetModal::NewFolder { .. }
            | AssetModal::NewFile { .. }
            | AssetModal::Rename { .. } => {
                draw_name_modal(ctx, &mut modal, &mut close, &mut action);
            }
            AssetModal::NewAtlas { .. } => {
                let parent_rel = match &modal {
                    AssetModal::NewAtlas { parent_rel, .. } => parent_rel.as_str(),
                    _ => "",
                };
                let png_options = list_project_pngs(root, parent_rel);
                draw_new_atlas_modal(ctx, &mut modal, &png_options, &mut close, &mut action);
            }
            AssetModal::ConfirmDelete { rel_path, is_dir } => {
                draw_confirm_delete_modal(ctx, rel_path, *is_dir, &mut close, &mut action);
            }
        }

        if !close {
            self.asset_modal = Some(modal);
        }
        if let Some(act) = action {
            self.execute_asset_modal_action(act, root);
        }
    }
}

fn list_project_pngs(root: &Path, parent_rel: &str) -> Vec<String> {
    let (_, files) = list_asset_dir(root, parent_rel);
    files
        .into_iter()
        .filter(|f| f.name.to_ascii_lowercase().ends_with(".png"))
        .map(|f| f.rel_path)
        .collect()
}

fn res_folder_label(parent_rel: &str) -> String {
    if parent_rel.is_empty() {
        "res://(project root)".to_string()
    } else {
        format!("res://{parent_rel}")
    }
}

fn modal_window(ctx: &egui::Context, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, body);
}

fn draw_modal_footer(
    ui: &mut egui::Ui,
    error: Option<&str>,
    confirm_label: &str,
    close: &mut bool,
    on_confirm: impl FnOnce(),
) {
    if let Some(err) = error {
        ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button(confirm_label).clicked() {
            on_confirm();
        }
        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            *close = true;
        }
    });
}

fn draw_name_modal(
    ctx: &egui::Context,
    modal: &mut AssetModal,
    close: &mut bool,
    action: &mut Option<AssetModalAction>,
) {
    let (title, prompt, hint, confirm_label, input, error) = match modal {
        AssetModal::NewFolder {
            parent_rel,
            name,
            error,
        } => (
            "New Folder",
            format!("Create inside: {}", res_folder_label(parent_rel)),
            "folder_name",
            "Create",
            name,
            error.as_deref(),
        ),
        AssetModal::NewFile {
            parent_rel,
            name,
            kind,
            error,
        } => {
            let (title, hint) = match kind {
                NewFileKind::Empty => ("New File", "filename.ext"),
                NewFileKind::Script => ("New Script", "script_name.py"),
                NewFileKind::Scene => ("New Scene", "scene_name.ptscn"),
            };
            (
                title,
                format!("Create inside: {}", res_folder_label(parent_rel)),
                hint,
                "Create",
                name,
                error.as_deref(),
            )
        }
        AssetModal::Rename {
            rel_path,
            new_name,
            error,
        } => (
            "Rename Asset",
            format!("Rename: res://{rel_path}"),
            "",
            "Rename",
            new_name,
            error.as_deref(),
        ),
        _ => return,
    };

    let mut confirmed = false;
    modal_window(ctx, title, |ui| {
        ui.label(prompt);
        ui.add_space(4.0);
        let text_edit = ui.add(
            egui::TextEdit::singleline(input)
                .hint_text(hint)
                .desired_width(240.0),
        );
        if text_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            confirmed = true;
            return;
        }
        draw_modal_footer(ui, error, confirm_label, close, || confirmed = true);
    });

    if confirmed {
        *action = build_name_modal_action(modal);
    }
}

fn build_name_modal_action(modal: &AssetModal) -> Option<AssetModalAction> {
    match modal {
        AssetModal::NewFolder {
            parent_rel, name, ..
        } => Some(AssetModalAction::CreateFolder {
            parent_rel: parent_rel.clone(),
            name: name.clone(),
        }),
        AssetModal::NewFile {
            parent_rel,
            name,
            kind,
            ..
        } => Some(AssetModalAction::CreateFile {
            parent_rel: parent_rel.clone(),
            name: name.clone(),
            kind: kind.clone(),
        }),
        AssetModal::Rename {
            rel_path, new_name, ..
        } => Some(AssetModalAction::Rename {
            rel_path: rel_path.clone(),
            new_name: new_name.clone(),
        }),
        _ => None,
    }
}

fn draw_new_atlas_modal(
    ctx: &egui::Context,
    modal: &mut AssetModal,
    png_options: &[String],
    close: &mut bool,
    action: &mut Option<AssetModalAction>,
) {
    let AssetModal::NewAtlas {
        parent_rel,
        png_rel,
        atlas_name,
        use_grid,
        tile_w,
        tile_h,
        assign_node,
        error,
    } = modal
    else {
        return;
    };

    modal_window(ctx, "Create Atlas (.ptatlas)", |ui| {
        ui.label(format!("Folder: {}", res_folder_label(parent_rel)));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Sheet PNG:");
            if png_options.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(png_rel)
                        .hint_text("assets/sheet.png")
                        .desired_width(180.0),
                );
            } else {
                egui::ComboBox::from_id_salt("new_atlas_png_combo")
                    .width(180.0)
                    .selected_text(if png_rel.is_empty() {
                        "Select a PNG…"
                    } else {
                        png_rel.as_str()
                    })
                    .show_ui(ui, |ui| {
                        for opt in png_options {
                            if ui
                                .selectable_value(&mut *png_rel, opt.clone(), opt)
                                .changed()
                            {
                                let stem = Path::new(opt)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("sheet");
                                *atlas_name = format!("{stem}.ptatlas");
                            }
                        }
                    });
            }
        });
        ui.horizontal(|ui| {
            ui.label("Atlas File:");
            ui.add(
                egui::TextEdit::singleline(atlas_name)
                    .hint_text("sheet.ptatlas")
                    .desired_width(180.0),
            );
        });
        crate::theme::check_box(ui, use_grid, "Auto-slice grid on create");
        if *use_grid {
            ui.horizontal(|ui| {
                ui.label("Tile W:");
                ui.add(egui::DragValue::new(tile_w).range(1..=4096));
                ui.label("H:");
                ui.add(egui::DragValue::new(tile_h).range(1..=4096));
            });
        }
        draw_modal_footer(ui, error.as_deref(), "Create", close, || {
            *action = Some(AssetModalAction::CreateAtlas {
                parent_rel: parent_rel.clone(),
                png_rel: png_rel.clone(),
                atlas_name: atlas_name.clone(),
                use_grid: *use_grid,
                tile_w: *tile_w,
                tile_h: *tile_h,
                assign_node: assign_node.clone(),
            });
        });
    });
}

fn draw_confirm_delete_modal(
    ctx: &egui::Context,
    rel_path: &str,
    is_dir: bool,
    close: &mut bool,
    action: &mut Option<AssetModalAction>,
) {
    modal_window(ctx, "Delete Asset", |ui| {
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
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            *action = Some(AssetModalAction::Delete {
                rel_path: rel_path.to_string(),
                is_dir,
            });
            return;
        }
        draw_modal_footer(ui, None, "Delete", close, || {
            *action = Some(AssetModalAction::Delete {
                rel_path: rel_path.to_string(),
                is_dir,
            });
        });
    });
}
