// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders inspector sections for custom project properties and tilemap layers.
use std::collections::HashSet;

use eframe::egui;
use egui_phosphor::regular;
use pite_core::{Node, NodeId, PropValue};

use super::super::EditorApp;
use super::props::{default_for_custom_type, render_custom_value_editor};
use super::sections::draw_section_header;

impl EditorApp {
    pub(super) fn show_custom_props(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        node_id: &NodeId,
        node: &Node,
        handled_keys: &HashSet<String>,
    ) {
        // 4. Custom Properties Section (unknown / extra props)
        let mut custom_keys: Vec<String> = node
            .props
            .0
            .keys()
            .filter(|k| !handled_keys.contains(k.as_str()))
            .cloned()
            .collect();
        custom_keys.sort();

        let custom_sec_id = ui.make_persistent_id(format!("sec_custom_{}", id));
        let custom_is_open = draw_section_header(
            ui,
            custom_sec_id,
            "Custom Properties",
            regular::GEAR,
            crate::theme::FAINT,
        );

        if custom_is_open {
            ui.add_space(2.0);
            let label_w = (ui.available_width() * 0.42).clamp(110.0, 150.0);
            let action_w = 20.0;
            let row_h = 22.0;
            let grid_spacing = egui::vec2(6.0, 4.0);
            let col1_w = (ui.available_width() - label_w - grid_spacing.x - 2.0).max(80.0);

            if !custom_keys.is_empty() {
                let custom_grid_id = ui.make_persistent_id(format!("sec_grid_custom_{}", id));
                egui::Grid::new(custom_grid_id)
                    .num_columns(2)
                    .min_col_width(label_w)
                    .max_col_width(col1_w)
                    .min_row_height(row_h)
                    .spacing(grid_spacing)
                    .show(ui, |ui| {
                        for key in &custom_keys {
                            // Col 0: Label
                            ui.allocate_ui_with_layout(
                                egui::vec2(label_w, row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(key).color(crate::theme::TEXT),
                                        )
                                        .truncate(),
                                    );
                                },
                            );

                            // Col 1: Value Editor + Action / Delete
                            ui.allocate_ui_with_layout(
                                egui::vec2(col1_w, row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
                                    ui.spacing_mut().interact_size.y = row_h;

                                    let val_w = (col1_w - action_w - 4.0).max(30.0);

                                    let current_val = node
                                        .props
                                        .get(key)
                                        .cloned()
                                        .unwrap_or(PropValue::Str(String::new()));

                                    if let Some(new_val) =
                                        render_custom_value_editor(ui, &current_val, val_w)
                                    {
                                        self.set_prop(node_id, key, new_val);
                                    }

                                    let del_btn = egui::Button::new(
                                        egui::RichText::new(regular::TRASH)
                                            .size(13.0)
                                            .color(crate::theme::FAINT),
                                    )
                                    .frame(false);
                                    if ui
                                        .add_sized(egui::vec2(action_w, row_h), del_btn)
                                        .on_hover_text("Delete property")
                                        .clicked()
                                    {
                                        self.remove_prop(node_id, key);
                                    }
                                },
                            );

                            ui.end_row();
                        }
                    });
            } else {
                ui.label(
                    egui::RichText::new("No custom properties.")
                        .color(crate::theme::FAINT)
                        .size(11.0),
                );
            }

            ui.add_space(4.0);
            // Add UI: pick from `[props]` declared keys that aren't yet set
            // on this node. Type is declared in the manifest, not chosen here.
            let available: Vec<String> = self
                .custom_props
                .keys()
                .filter(|k| !node.props.0.contains_key(k.as_str()))
                .cloned()
                .collect();
            let prop_choice_id = ui.make_persistent_id("add_custom_prop_choice");
            let mut draft_choice: Option<String> =
                ui.data_mut(|d| d.get_temp::<Option<String>>(prop_choice_id).flatten());

            let add_grid_id = ui.make_persistent_id(format!("sec_grid_add_custom_{}", id));
            egui::Grid::new(add_grid_id)
                .num_columns(2)
                .min_col_width(label_w)
                .max_col_width(col1_w)
                .min_row_height(row_h)
                .spacing(grid_spacing)
                .show(ui, |ui| {
                    // Col 0: declared-prop ComboBox (or an "all declared" hint).
                    ui.allocate_ui_with_layout(
                        egui::vec2(label_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if available.is_empty() {
                                ui.label(
                                    egui::RichText::new(if self.custom_props.is_empty() {
                                        "(no [props])"
                                    } else {
                                        "(all set)"
                                    })
                                    .color(crate::theme::FAINT)
                                    .size(11.0),
                                );
                            } else {
                                let selected_text = draft_choice
                                    .clone()
                                    .filter(|c| available.contains(c))
                                    .unwrap_or_else(|| available[0].clone());
                                draft_choice = Some(selected_text.clone());
                                let combo_w = (label_w - 4.0).max(40.0);
                                egui::ComboBox::from_id_salt("custom_prop_choice_combo")
                                    .width(combo_w)
                                    .selected_text(&selected_text)
                                    .show_ui(ui, |ui| {
                                        for opt in &available {
                                            ui.selectable_value(
                                                &mut draft_choice,
                                                Some(opt.clone()),
                                                opt,
                                            );
                                        }
                                    });
                            }
                        },
                    );

                    // Col 1: type hint + Add button
                    ui.allocate_ui_with_layout(
                        egui::vec2(col1_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
                            ui.spacing_mut().interact_size.y = row_h;

                            let can_add = !available.is_empty() && draft_choice.is_some();
                            if let Some(choice) = draft_choice.as_ref().filter(|_| can_add) {
                                if let Some(ty) = self.custom_props.get(choice.as_str()) {
                                    ui.label(
                                        egui::RichText::new(format!(": {ty}"))
                                            .color(crate::theme::FAINT)
                                            .size(11.0),
                                    );
                                }
                            }

                            let add_btn = egui::Button::new(
                                egui::RichText::new(regular::PLUS)
                                    .size(13.0)
                                    .color(if can_add {
                                        crate::theme::ACCENT
                                    } else {
                                        crate::theme::FAINT
                                    }),
                            )
                            .frame(false);
                            if ui
                                .add_sized(egui::vec2(action_w, row_h), add_btn)
                                .on_hover_text("Add declared custom prop with its schema default")
                                .clicked()
                                && can_add
                            {
                                if let Some(choice) = draft_choice.clone() {
                                    if let Some(ty) = self.custom_props.get(choice.as_str()) {
                                        if let Some(default) = default_for_custom_type(ty) {
                                            self.set_prop(node_id, &choice, default);
                                            draft_choice = None;
                                        }
                                    }
                                }
                            }
                        },
                    );

                    ui.end_row();
                });

            ui.data_mut(|d| {
                d.insert_temp::<Option<String>>(prop_choice_id, draft_choice);
            });
            ui.add_space(2.0);
        }
    }

    pub(super) fn show_tilemap_inspector(&mut self, ui: &mut egui::Ui, node_id: &NodeId) {
        let doc_opt = self.session.host().get_tilemap_doc(node_id.as_str());
        let Some(mut doc) = doc_opt else {
            ui.add_space(8.0);
            ui.label("No tilemap loaded. Set `tilemap` property to a valid .ptmap file.");
            return;
        };

        ui.add_space(8.0);
        ui.separator();
        ui.heading("Tilemap Editor");

        let mut changed = false;

        // Layer selection
        ui.horizontal(|ui| {
            ui.label("Active Layer:");
            let layer_count = doc.layers.len();
            if layer_count == 0 {
                ui.label("None");
            } else {
                if self.tilemap_active_layer >= layer_count {
                    self.tilemap_active_layer = 0;
                }
                let current_name = doc.layers[self.tilemap_active_layer].name.clone();
                egui::ComboBox::from_id_salt("tilemap_layers")
                    .selected_text(format!("[{}] {}", self.tilemap_active_layer, current_name))
                    .show_ui(ui, |ui| {
                        for (i, layer) in doc.layers.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.tilemap_active_layer,
                                i,
                                format!("[{i}] {}", layer.name),
                            );
                        }
                    });
            }
        });

        // Layer properties
        if let Some(layer) = doc.layers.get_mut(self.tilemap_active_layer) {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut layer.visible, "Visible").changed() {
                    changed = true;
                    self.viewport_dirty = true;
                }
                if ui
                    .checkbox(&mut layer.collision_enabled, "Collisions")
                    .changed()
                {
                    changed = true;
                    self.session.rebuild_physics();
                    self.viewport_dirty = true;
                }
            });
        }

        // Tool toggles: Brush vs Eraser
        ui.horizontal(|ui| {
            let brush_active = !self.tilemap_eraser && self.tilemap_selected_frame.is_some();
            if ui.selectable_label(brush_active, "🖌 Brush").clicked() {
                self.tilemap_eraser = false;
            }
            if ui
                .selectable_label(self.tilemap_eraser, "🧹 Eraser")
                .clicked()
            {
                self.tilemap_eraser = true;
            }
        });

        if let Some(frame) = &self.tilemap_selected_frame {
            ui.label(format!("Brush tile: {frame}"));
        } else if self.tilemap_eraser {
            ui.label("Brush: Erase mode");
        } else {
            ui.label("Select a tile below to paint");
        }

        // Palette
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Tile Palette:");
            if self.resolve_res(&doc.atlas).is_some() && ui.small_button("Edit Atlas").clicked() {
                if let Some(abs) = self.resolve_res(&doc.atlas) {
                    self.open_atlas_editor(abs, doc.atlas.clone());
                }
            }
        });

        let loaded_atlas = self.resolve_loaded_atlas(&doc.atlas);
        let sheet_tex = self
            .atlas_editor
            .as_ref()
            .filter(|e| e.res_path == doc.atlas)
            .and_then(|e| e.sheet_tex.clone());

        if let Some(atlas) = loaded_atlas {
            egui::ScrollArea::vertical()
                .id_salt("tile_palette")
                .max_height(140.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for name in atlas.names() {
                            let selected = !self.tilemap_eraser
                                && self.tilemap_selected_frame.as_deref() == Some(name);
                            let resp = if let (Some(tex), Ok(fr)) = (&sheet_tex, atlas.frame(name))
                            {
                                let uv_arr = fr.uv(atlas.size);
                                let uv = egui::Rect::from_min_max(
                                    egui::pos2(uv_arr[0], uv_arr[1]),
                                    egui::pos2(uv_arr[2], uv_arr[3]),
                                );
                                ui.add(
                                    egui::Button::image(
                                        egui::Image::new((tex.id(), egui::vec2(24.0, 24.0))).uv(uv),
                                    )
                                    .selected(selected),
                                )
                                .on_hover_text(name)
                            } else {
                                ui.selectable_label(selected, name)
                            };
                            if resp.clicked() {
                                self.tilemap_selected_frame = Some(name.to_string());
                                self.tilemap_eraser = false;
                            }
                        }
                    });
                });
        } else {
            ui.label(format!("Cannot load atlas: {}", doc.atlas));
        }

        if changed {
            let node_path = self.session.host().with_tree(|t| {
                t.get(node_id).and_then(|n| match n.props.get("tilemap") {
                    Some(pite_core::PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                    _ => None,
                })
            });
            if let Some(map_ref) = node_path {
                if let Some(fs_path) = self.resolve_res(&map_ref) {
                    let _ = pite_scene::save_tilemap(&fs_path, &doc);
                }
            }
            self.session.host().set_tilemap_doc(node_id.as_str(), doc);
        }
    }
}
