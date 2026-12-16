// SPDX-License-Identifier: MIT OR Apache-2.0
//! Individual dock tab bodies and header action buttons.

use std::path::{Path, PathBuf};

use eframe::egui;
use pite_core::NodeId;

use crate::icons::{self, Icon};

use super::super::{assets, ops, tree, EditorApp};
use super::layout::{DockSlot, DockTab};

impl EditorApp {
    pub(super) fn show_tab_header_actions(&mut self, ui: &mut egui::Ui, tab: &DockTab) {
        match tab {
            DockTab::Scene => {
                if icons::icon_button(ui, Icon::Save, "Save Scene (Ctrl+S)").clicked() {
                    self.save_all();
                }
                if icons::icon_button(ui, Icon::Scene, "Instantiate Child Scene… (Ctrl+Shift+A)")
                    .clicked()
                {
                    let parent = self.selected.clone().map(NodeId::from);
                    self.open_instance_modal(parent);
                }
                if icons::icon_button(ui, Icon::Add, "Add Child Node… (Ctrl+A)").clicked() {
                    let parent = self.selected.clone().map(NodeId::from);
                    self.open_add_node_modal(parent);
                }
            }
            DockTab::Assets => {
                if icons::icon_button(ui, Icon::FilePlus, "New File…").clicked() {
                    self.open_new_file_modal("", assets::NewFileKind::Script);
                }
                if icons::icon_button(ui, Icon::FolderPlus, "New Folder…").clicked() {
                    self.open_new_folder_modal("");
                }
            }
            DockTab::Console => {
                if icons::icon_button(ui, Icon::Trash, "Clear console output").clicked() {
                    self.clear_console();
                }
            }
            DockTab::Code => {
                if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                    self.save_all();
                }
            }
            DockTab::Viewport => {}
            DockTab::AtlasEditor => {
                if self.atlas_editor.is_some()
                    && icons::icon_button(ui, Icon::Save, "Save atlas").clicked()
                {
                    self.save_atlas_editor();
                }
            }
            DockTab::Animation => {
                if self.anim_editor.library.is_some()
                    && icons::icon_button(ui, Icon::Save, "Save animation library").clicked()
                {
                    self.save_anim_library();
                }
            }
            DockTab::Inspector | DockTab::PluginBottom(_) => {}
        }
    }

    pub(super) fn show_tab_body(&mut self, ui: &mut egui::Ui, tab: &DockTab, slot: DockSlot) {
        match tab {
            DockTab::Scene => self.show_scene_panel_body(ui, slot),
            DockTab::Assets => self.show_assets_panel_body(ui, slot),
            DockTab::Inspector => {
                egui::ScrollArea::vertical()
                    .id_salt(("inspector_scroll", slot))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        apply_inspector_style(ui);
                        match self.selected.clone() {
                            Some(id) => self.show_inspector(ui, &id),
                            None => {
                                ui.label("Select a node to inspect.");
                            }
                        }
                    });
            }
            DockTab::AtlasEditor => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 6,
                        top: 4,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        if self.atlas_editor.is_some() {
                            self.show_atlas_editor(ui);
                        } else {
                            ui.horizontal(|ui| {
                                ui.label("Double-click a .ptatlas in Assets, or");
                                if ui.button("Open Atlas…").clicked() {
                                    self.open_atlas_picker();
                                }
                            });
                        }
                    });
            }
            DockTab::Animation => {
                self.show_animation_panel(ui);
            }
            DockTab::Console => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 4,
                        right: 4,
                        top: 4,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("console_scroll", slot))
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.console {
                                    ui.monospace(line);
                                }
                                ui.add_space(4.0);
                            });
                    });
            }
            DockTab::Viewport => {
                self.show_viewport(ui);
            }
            DockTab::Code => {
                ui.horizontal(|ui| {
                    if let Some(file) = self.code_file.clone() {
                        let label = if self.code_is_dirty() {
                            format!("{}*", file.to_string_lossy())
                        } else {
                            file.to_string_lossy().to_string()
                        };
                        ui.label(label);
                        if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                            self.save_all();
                        }
                    } else {
                        ui.label("Open a .py file from Assets.");
                    }
                });
                ui.separator();
                self.show_code(ui);
            }
            DockTab::PluginBottom(plugin_id) => {
                let snapshot = self.editor_snapshot();
                let (errors, actions) = self
                    .editor_plugins
                    .draw_bottom_panel(plugin_id, ui, snapshot);
                self.apply_plugin_feedback(errors, actions);
            }
        }
    }

    fn show_scene_panel_body(&mut self, ui: &mut egui::Ui, slot: DockSlot) {
        let scene_name = self
            .scene_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("scene.ptscn");
        let full_path = self.scene_path.to_string_lossy();
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            icons::draw_icon(
                ui.painter(),
                egui::Rect::from_min_size(
                    egui::pos2(ui.cursor().left(), ui.cursor().top() + 2.0),
                    egui::vec2(14.0, 14.0),
                ),
                Icon::Scene,
                crate::theme::FAINT,
            );
            ui.add_space(16.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(scene_name)
                        .size(12.0)
                        .color(crate::theme::FAINT),
                )
                .truncate(),
            )
            .on_hover_text(full_path.as_ref());
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("tree_scroll", slot))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let root = self.session.host().with_tree(|t| t.root().cloned());
                if let Some(root) = root {
                    self.show_node(ui, &root);
                }
                let avail = ui.available_size();
                if avail.y > 8.0 {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(avail.x.max(1.0), avail.y),
                        egui::Sense::hover(),
                    );
                    let has_node_dnd =
                        egui::DragAndDrop::has_payload_of_type::<tree::NodeDndPayload>(ui.ctx());
                    if has_node_dnd && resp.contains_pointer() {
                        self.hovered_node_target =
                            Some(("Root".to_string(), tree::DropZone::Under));
                        ui.painter().rect_filled(
                            rect,
                            2.0,
                            egui::Color32::from_rgba_unmultiplied(11, 147, 135, 40),
                        );
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(11, 147, 135)),
                            egui::StrokeKind::Middle,
                        );
                    }
                    if let Some(dragged) = resp.dnd_release_payload::<tree::NodeDndPayload>() {
                        if let Some(root) = self.session.host().with_tree(|t| t.root().cloned()) {
                            let dragged_id = NodeId::from(dragged.id.as_str());
                            let result = self.session.host().with_tree_mut(|t| {
                                let len = t.children_of(&root).len();
                                ops::place_node(t, &dragged_id, &root, len)
                            });
                            match result {
                                Ok(()) => {
                                    self.viewport_dirty = true;
                                    self.log(format!("moved {dragged_id}."));
                                }
                                Err(e) => self.log(format!("Move failed: {e:#}")),
                            }
                        }
                    }
                }
            });
    }

    fn show_assets_panel_body(&mut self, ui: &mut egui::Ui, slot: DockSlot) {
        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        egui::ScrollArea::vertical()
            .id_salt(("assets_scroll", slot))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.show_asset_dir(ui, &root, "");
                let avail = ui.available_size();
                if avail.y > 8.0 {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(avail.x.max(1.0), avail.y),
                        egui::Sense::hover(),
                    );
                    let is_drop_target_root = if let Some(dragged) =
                        egui::DragAndDrop::payload::<assets::AssetDndPayload>(ui.ctx())
                    {
                        let parent = Path::new(&dragged.rel_path)
                            .parent()
                            .unwrap_or(Path::new(""));
                        !parent.as_os_str().is_empty()
                    } else {
                        false
                    };
                    if egui::DragAndDrop::has_any_payload(ui.ctx()) && resp.contains_pointer() {
                        if is_drop_target_root {
                            self.hovered_asset_folder = Some(String::new());
                            ui.painter().rect_filled(
                                rect,
                                2.0,
                                egui::Color32::from_rgba_unmultiplied(11, 147, 135, 45),
                            );
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(11, 147, 135)),
                                egui::StrokeKind::Middle,
                            );
                        } else {
                            ui.painter().rect_filled(
                                rect,
                                2.0,
                                egui::Color32::from_rgba_unmultiplied(220, 80, 80, 30),
                            );
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(220, 80, 80)),
                                egui::StrokeKind::Middle,
                            );
                        }
                    }
                    if let Some(dragged) = resp.dnd_release_payload::<assets::AssetDndPayload>() {
                        let parent = Path::new(&dragged.rel_path)
                            .parent()
                            .unwrap_or(Path::new(""));
                        if !parent.as_os_str().is_empty() {
                            self.execute_asset_move(&dragged.rel_path, "");
                        }
                    }
                }
            });
    }
}

fn apply_inspector_style(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.visuals.widgets.inactive.bg_fill = crate::theme::BG;
    style.visuals.widgets.inactive.weak_bg_fill = crate::theme::BG;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(6.0, 3.0);
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(12.0, egui::FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
    );
}
