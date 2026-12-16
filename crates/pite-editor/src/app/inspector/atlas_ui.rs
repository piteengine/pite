// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders atlas inspector controls and grid-slicing tools.
use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui;
use egui_phosphor::regular;
use pite_render::atlas::{save_atlas, sheet_dimensions, sheet_for_sidecar, Atlas};

use super::super::EditorApp;
use super::atlas::AtlasEditorState;
use super::atlas_canvas::show_sheet_canvas;
use super::atlas_lists::{show_animations_section, show_frames_section, show_stacks_section};
use crate::theme;
impl EditorApp {
    /// Open or focus the Atlas Editor for `ptatlas_path`, keeping unsaved edits
    /// if the same file is already loaded.
    pub(in crate::app) fn open_atlas_editor(&mut self, ptatlas_path: PathBuf, res_path: String) {
        if self
            .atlas_editor
            .as_ref()
            .is_some_and(|ed| ed.path == ptatlas_path)
        {
            self.focus_atlas_editor_tab();
            return;
        }
        match AtlasEditorState::from_path(ptatlas_path.clone(), res_path) {
            Ok(state) => {
                self.atlas_editor = Some(state);
                self.focus_atlas_editor_tab();
            }
            Err(e) => self.log(format!(
                "Cannot open atlas {}: {e:#}",
                ptatlas_path.display()
            )),
        }
    }

    /// Pick a `.ptatlas` from disk and open it in the Atlas Editor panel.
    pub(in crate::app) fn open_atlas_picker(&mut self) {
        if let Some(picked) = self.pick_asset_dialog(&["ptatlas"]) {
            if let Some(abs) = self.resolve_res(&picked) {
                self.open_atlas_editor(abs, picked);
            }
        }
    }

    /// Pick a `.png` sprite sheet and create/open its sibling `.ptatlas` in the Atlas Editor.
    pub(in crate::app) fn new_atlas_from_png_dialog(&mut self) {
        let Some(picked_png) = self.pick_asset_dialog(&["png"]) else {
            return;
        };
        let Some(png_abs) = self.resolve_res(&picked_png) else {
            return;
        };
        let ptatlas_abs = png_abs.with_extension("ptatlas");
        let ptatlas_res = PathBuf::from(picked_png.trim_start_matches("res://"))
            .with_extension("ptatlas")
            .to_string_lossy()
            .replace('\\', "/");
        let ptatlas_res = format!("res://{ptatlas_res}");
        if ptatlas_abs.exists() {
            self.open_atlas_editor(ptatlas_abs, ptatlas_res);
            return;
        }
        let size = match sheet_dimensions(&png_abs) {
            Ok((w, h)) if w > 0 && h > 0 => (w, h),
            Ok(_) => {
                self.log(format!(
                    "Cannot create atlas: {} has zero dimensions",
                    png_abs.display()
                ));
                return;
            }
            Err(e) => {
                self.log(format!(
                    "Cannot read PNG dimensions for {}: {e:#}",
                    png_abs.display()
                ));
                return;
            }
        };
        let texture = png_abs
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sheet.png")
            .to_string();
        let atlas = Atlas {
            texture,
            size,
            frames: BTreeMap::new(),
            animations: BTreeMap::new(),
            stacks: BTreeMap::new(),
        };
        if let Err(e) = save_atlas(&ptatlas_abs, &atlas) {
            self.log(format!(
                "Cannot create atlas {}: {e:#}",
                ptatlas_abs.display()
            ));
            return;
        }
        self.open_atlas_editor(ptatlas_abs, ptatlas_res);
    }

    pub(in crate::app) fn save_atlas_editor(&mut self) {
        let Some(ed) = self.atlas_editor.as_mut() else {
            return;
        };
        let path = ed.path.clone();
        let sheet = sheet_for_sidecar(&path);
        match ed.save() {
            Ok(()) => {
                self.session.dirty_assets.insert(path.clone());
                self.session.dirty_assets.insert(sheet);
                self.viewport_dirty = true;
                self.log(format!("Saved atlas {}", path.display()));
            }
            Err(e) => {
                if let Some(ed) = self.atlas_editor.as_mut() {
                    ed.last_error = Some(format!("{e:#}"));
                }
                self.log(format!("Save atlas failed: {e:#}"));
            }
        }
    }

    pub(in crate::app) fn show_atlas_editor(&mut self, ui: &mut egui::Ui) {
        let mut new_requested = false;
        let mut open_requested = false;
        let mut save_requested = false;
        let mut close_requested = false;
        let mut edit_toml_path: Option<PathBuf> = None;

        // Unified 24px borderless icon toolbar (matches Animation panel).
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

                if icon_btn(ui, regular::FILE_PLUS, "New atlas from PNG…") {
                    new_requested = true;
                }
                if icon_btn(ui, regular::FOLDER_OPEN, "Open .ptatlas…") {
                    open_requested = true;
                }
                let is_dirty = self.atlas_editor.as_ref().is_some_and(|ed| ed.dirty);
                let save_hint = if is_dirty {
                    "Save atlas (unsaved changes)"
                } else {
                    "Save atlas"
                };
                if ui
                    .add_enabled(
                        self.atlas_editor.is_some(),
                        egui::Button::new(
                            egui::RichText::new(regular::FLOPPY_DISK)
                                .size(15.0)
                                .color(if is_dirty { theme::ACCENT } else { theme::TEXT }),
                        )
                        .frame(false),
                    )
                    .on_hover_text(save_hint)
                    .clicked()
                {
                    save_requested = true;
                }

                ui.separator();

                if let Some(ed) = self.atlas_editor.as_mut() {
                    ui.label(
                        egui::RichText::new(&ed.res_path)
                            .strong()
                            .color(theme::TEXT),
                    );
                    if ed.dirty {
                        ui.label(egui::RichText::new("*").strong().color(theme::ACCENT))
                            .on_hover_text("Unsaved atlas changes");
                    }
                    ui.separator();
                    let summary = format!(
                        "{}x{}  •  {} frames  •  {} anims",
                        ed.atlas.size.0,
                        ed.atlas.size.1,
                        ed.atlas.frames.len(),
                        ed.atlas.animations.len()
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(summary).size(11.0).color(theme::FAINT),
                        )
                        .truncate(),
                    )
                    .on_hover_text(format!("Sheet: {}", ed.atlas.texture));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        if icon_btn(ui, regular::X, "Close atlas") {
                            close_requested = true;
                        }
                        if icon_btn(ui, regular::CODE, "Edit raw .ptatlas in Code tab") {
                            edit_toml_path = Some(ed.path.clone());
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_PLUS, "Zoom in sheet") {
                            ed.zoom = (ed.zoom * 1.25).clamp(0.25, 8.0);
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_MINUS, "Zoom out sheet") {
                            ed.zoom = (ed.zoom * 0.8).clamp(0.25, 8.0);
                        }
                        if icon_btn(ui, regular::FRAME_CORNERS, "Fit sheet to panel") {
                            ed.zoom = 0.0;
                            ed.pan = egui::Vec2::ZERO;
                        }
                        ui.label(
                            egui::RichText::new(format!("{:.0}%", ed.zoom.max(0.01) * 100.0))
                                .size(11.0)
                                .color(theme::FAINT),
                        );
                    });
                } else {
                    ui.weak("Double-click a .ptatlas in Assets, or create/open one.");
                }
            },
        );

        ui.separator();

        if new_requested {
            self.new_atlas_from_png_dialog();
        }
        if open_requested {
            self.open_atlas_picker();
        }

        let Some(ed) = self.atlas_editor.as_mut() else {
            return;
        };
        let before_atlas = ed.atlas.clone();
        let atlas_path = ed.path.clone();
        ed.ensure_sheet_texture(ui.ctx());

        if let Some(err) = &ed.last_error {
            ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
        }

        // Wide bottom-dock layout: sheet canvas on the left, editing panels on
        // the right. Both fill the available height; the side column scrolls.
        let panel_w = ui.available_width();
        let gap = 8.0;
        let right_w = (panel_w * 0.48)
            .clamp(240.0, 560.0)
            .min((panel_w - 160.0 - gap).max(160.0));
        let left_w = (panel_w - right_w - gap).max(120.0);
        let main_h = ui.available_height().max(80.0);
        let saved_item_spacing_x = ui.spacing().item_spacing.x;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, main_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = saved_item_spacing_x;
                    show_sheet_canvas(ui, ed);
                },
            );
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                egui::vec2(right_w, main_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = saved_item_spacing_x;
                    let tab_id = ui.make_persistent_id("atlas_editor_right_tab");
                    let mut active_tab = ui.data(|d| d.get_temp::<u8>(tab_id)).unwrap_or(0);
                    ui.horizontal(|ui| {
                        for (idx, label) in ["Frames", "Animations", "Stacks", "Grid Slicer"]
                            .into_iter()
                            .enumerate()
                        {
                            let idx_u8 = idx as u8;
                            if EditorApp::draw_underline_tab(ui, active_tab == idx_u8, label) {
                                active_tab = idx_u8;
                            }
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(tab_id, active_tab));
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("atlas_side_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_max_width(ui.available_width());
                            match active_tab {
                                0 => show_frames_section(ui, ed),
                                1 => show_animations_section(ui, ed),
                                2 => show_stacks_section(ui, ed),
                                _ => show_grid_slicer(ui, ed),
                            }
                        });
                },
            );
        });

        let after_atlas = ed.atlas.clone();
        if before_atlas != after_atlas {
            let coalesce_key = if self.pointer_down {
                let ck = format!("atlas:{}", atlas_path.display());
                self.undo_history.begin_coalesce(ck.clone());
                Some(ck)
            } else {
                None
            };
            self.undo_history
                .push(crate::app::undo::UndoCommand::AtlasEdit {
                    path: atlas_path,
                    old: before_atlas,
                    new: after_atlas,
                    coalesce_key,
                });
        }

        if save_requested {
            self.save_atlas_editor();
        }
        if let Some(path) = edit_toml_path {
            self.open_text_file(&path);
        }
        if close_requested {
            self.atlas_editor = None;
            self.collapse_dock_tab(&crate::app::dock::DockTab::AtlasEditor);
        }
    }
}

fn show_grid_slicer(ui: &mut egui::Ui, ed: &mut AtlasEditorState) {
    ui.horizontal(|ui| {
        if EditorApp::draw_underline_tab(ui, !ed.slice_by_cols, "Tile Size") {
            ed.slice_by_cols = false;
        }
        if EditorApp::draw_underline_tab(ui, ed.slice_by_cols, "Cols × Rows") {
            ed.slice_by_cols = true;
        }
    });
    ui.add_space(4.0);
    egui::Grid::new("atlas_grid_slicer_fields")
        .num_columns(4)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            if ed.slice_by_cols {
                ui.label("Cols:");
                ui.add(egui::DragValue::new(&mut ed.slice_cols).range(1..=256));
                ui.label("Rows:");
                ui.add(egui::DragValue::new(&mut ed.slice_rows).range(1..=256));
            } else {
                ui.label("W:");
                ui.add(
                    egui::DragValue::new(&mut ed.slice_tile_w).range(1..=ed.atlas.size.0.max(1)),
                );
                ui.label("H:");
                ui.add(
                    egui::DragValue::new(&mut ed.slice_tile_h).range(1..=ed.atlas.size.1.max(1)),
                );
            }
            ui.end_row();

            ui.label("Offset:");
            ui.add(egui::DragValue::new(&mut ed.slice_offset_x).range(0..=512));
            ui.add(egui::DragValue::new(&mut ed.slice_offset_y).range(0..=512));
            ui.label("");
            ui.end_row();

            ui.label("Pad:");
            ui.add(egui::DragValue::new(&mut ed.slice_spacing_x).range(0..=256));
            ui.add(egui::DragValue::new(&mut ed.slice_spacing_y).range(0..=256));
            ui.label("");
            ui.end_row();
        });
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_sized([44.0, 22.0], egui::Label::new("Prefix:"));
            let w = ui.available_width().max(40.0);
            ui.add(
                egui::TextEdit::singleline(&mut ed.slice_prefix)
                    .desired_width(w)
                    .min_size(egui::vec2(w, 22.0))
                    .align(egui::Align2::LEFT_CENTER),
            );
        },
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut ed.slice_skip_transparent, "Skip empty");
        ui.checkbox(&mut ed.slice_replace, "Replace existing");
    });
    ui.add_space(4.0);
    if ui
        .add_sized(
            [ui.available_width(), 24.0],
            egui::Button::new("Slice Grid"),
        )
        .clicked()
    {
        match ed.apply_grid_slice() {
            Ok(_) => ed.last_error = None,
            Err(e) => ed.last_error = Some(format!("{e:#}")),
        }
    }
}
