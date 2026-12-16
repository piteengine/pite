// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders schema-inherited node property editors and asset pickers.
use std::collections::HashSet;

use eframe::egui;
use egui_phosphor::regular;
use pite_core::{Node, NodeId, PropValue, RuntimePropSchema};

use crate::icons;

use super::super::EditorApp;
use super::sections::draw_section_header;

impl EditorApp {
    pub(super) fn show_inherited_props(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        node_id: &NodeId,
        node: &Node,
    ) -> HashSet<String> {
        // 3. Inherited Property Sections (Driven by active NodeSchemaRegistry)
        let schemas = self.session.schemas().clone();
        let chain: Vec<String> = schemas
            .inheritance_chain(&node.type_name)
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut handled_keys: HashSet<String> = HashSet::new();

        for section_name in &chain {
            let defs = schemas.direct_props(section_name);
            // Chain is leaf→root, so overrides in a descendant are seen first and
            // shadow the ancestor's declaration.
            let filtered: Vec<RuntimePropSchema> = defs
                .iter()
                .filter(|d| !handled_keys.contains(d.key.as_ref()))
                .cloned()
                .collect();
            if filtered.is_empty() {
                continue;
            }
            for def in &filtered {
                handled_keys.insert(def.key.to_string());
            }

            let is_sprite_section = section_name == "Sprite2D"
                || section_name == "AnimatedSprite2D"
                || section_name == "SpriteStack2D";
            let has_atlas = matches!(
                node.props.get("atlas"),
                Some(PropValue::Str(s)) if !s.is_empty()
            );
            let grid_props: Vec<RuntimePropSchema> = if is_sprite_section {
                filtered
                    .iter()
                    .filter(|d| match d.key.as_ref() {
                        // Atlas assignment is handled by the atlas actions row.
                        "atlas" => false,
                        // Texture and atlas are mutually exclusive, so only show
                        // the texture row when no atlas is assigned.
                        "texture" => !has_atlas,
                        _ => true,
                    })
                    .cloned()
                    .collect()
            } else {
                filtered.clone()
            };

            let section_id = ui.make_persistent_id(format!("sec_{}_{}", id, section_name));
            let sec_icon = icons::node_type_icon_in(&schemas, section_name);
            let sec_color = icons::node_type_color_in(&schemas, section_name);
            let is_open =
                draw_section_header(ui, section_id, section_name, sec_icon.as_str(), sec_color);

            if is_open {
                ui.add_space(2.0);
                if is_sprite_section {
                    self.show_sprite_atlas_actions(ui, node_id, node, section_name);
                    if !grid_props.is_empty() {
                        ui.add_space(4.0);
                    }
                }
                let label_w = (ui.available_width() * 0.42).clamp(110.0, 150.0);
                let action_w = 20.0;
                let row_h = 22.0;
                let grid_spacing = egui::vec2(6.0, 4.0);
                let col1_w = (ui.available_width() - label_w - grid_spacing.x - 2.0).max(80.0);

                if !grid_props.is_empty() {
                    let grid_id =
                        ui.make_persistent_id(format!("sec_grid_{}_{}", id, section_name));
                    egui::Grid::new(grid_id)
                        .num_columns(2)
                        .min_col_width(label_w)
                        .max_col_width(col1_w)
                        .min_row_height(row_h)
                        .spacing(grid_spacing)
                        .show(ui, |ui| {
                            for def in &grid_props {
                                let key = def.key.as_ref();
                                let is_present = node.props.0.contains_key(key);
                                let live_val = node.props.get(key);
                                let is_modified =
                                    is_present && live_val.is_some_and(|v| !def.matches_default(v));

                                let label_style = if is_modified {
                                    egui::RichText::new(def.label.as_ref())
                                        .color(crate::theme::TEXT)
                                        .strong()
                                } else {
                                    egui::RichText::new(def.label.as_ref())
                                        .color(crate::theme::FAINT)
                                };

                                // Col 0: Label
                                ui.allocate_ui_with_layout(
                                    egui::vec2(label_w, row_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let resp = ui.add(egui::Label::new(label_style).truncate());
                                        if !def.doc.is_empty() {
                                            resp.on_hover_text(def.doc.as_ref());
                                        }
                                    },
                                );

                                // Col 1: Value Editor + Action Button
                                ui.allocate_ui_with_layout(
                                    egui::vec2(col1_w, row_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
                                        ui.spacing_mut().interact_size.y = row_h;

                                        let (val_w, show_reset) = if is_modified {
                                            ((col1_w - action_w - 4.0).max(30.0), true)
                                        } else {
                                            (col1_w, false)
                                        };

                                        let current_val = live_val
                                            .cloned()
                                            .unwrap_or_else(|| def.default_value.clone());

                                        let atlas_ref = match node.props.get("atlas") {
                                            Some(PropValue::Str(s)) if !s.is_empty() => {
                                                Some(s.as_str())
                                            }
                                            _ => None,
                                        };
                                        let is_atlas_picker = (section_name == "Sprite2D"
                                            && key == "frame")
                                            || (section_name == "AnimatedSprite2D"
                                                && key == "animation")
                                            || (section_name == "SpriteStack2D" && key == "stack");
                                        let handled_by_picker = if is_atlas_picker {
                                            if let Some(a_ref) = atlas_ref {
                                                self.render_atlas_member_picker(
                                                    ui,
                                                    node_id,
                                                    a_ref,
                                                    key,
                                                    &current_val,
                                                    val_w,
                                                )
                                            } else {
                                                false
                                            }
                                        } else {
                                            false
                                        };
                                        let key_w = if self.anim_editor.library.is_some()
                                            && !self.anim_editor.selected_clip.is_empty()
                                        {
                                            22.0
                                        } else {
                                            0.0
                                        };
                                        let effective_val_w = (val_w - key_w).max(40.0);
                                        if !handled_by_picker {
                                            if let Some(new_val) = self.render_prop_editor(
                                                ui,
                                                &current_val,
                                                &def.hint,
                                                effective_val_w,
                                            ) {
                                                self.set_prop(node_id, key, new_val);
                                            }
                                        }

                                        if self.anim_editor.library.is_some()
                                            && !self.anim_editor.selected_clip.is_empty()
                                        {
                                            let kf_btn = egui::Button::new(
                                                egui::RichText::new("◆")
                                                    .size(12.0)
                                                    .color(crate::theme::ACCENT),
                                            )
                                            .frame(false);
                                            if ui
                                                .add(kf_btn)
                                                .on_hover_text("Insert animation keyframe")
                                                .clicked()
                                            {
                                                self.insert_keyframe_from_inspector(
                                                    node_id.as_str(),
                                                    key,
                                                    current_val.clone(),
                                                );
                                            }
                                        }

                                        if show_reset {
                                            let rev_btn = egui::Button::new(
                                                egui::RichText::new(
                                                    regular::ARROW_COUNTER_CLOCKWISE,
                                                )
                                                .size(13.0)
                                                .color(crate::theme::FAINT),
                                            )
                                            .frame(false);
                                            if ui
                                                .add_sized(egui::vec2(action_w, row_h), rev_btn)
                                                .on_hover_text("Reset to default")
                                                .clicked()
                                            {
                                                self.remove_prop(node_id, key);
                                            }
                                        }
                                    },
                                );

                                ui.end_row();
                            }
                        });
                }
                ui.add_space(2.0);
            }
        }
        handled_keys
    }

    pub(in crate::app) fn resolve_loaded_atlas(
        &self,
        atlas_ref: &str,
    ) -> Option<pite_render::atlas::Atlas> {
        if let Some(ed) = &self.atlas_editor {
            if ed.res_path == atlas_ref {
                return Some(ed.atlas.clone());
            }
        }
        let sidecar = self.resolve_res(atlas_ref)?;
        pite_render::atlas::load_atlas(&sidecar).ok()
    }

    fn render_atlas_member_picker(
        &mut self,
        ui: &mut egui::Ui,
        node_id: &NodeId,
        atlas_ref: &str,
        key: &str,
        current: &PropValue,
        available_w: f32,
    ) -> bool {
        let Some(atlas) = self.resolve_loaded_atlas(atlas_ref) else {
            return false;
        };
        let mut current_str = match current {
            PropValue::Str(s) => s.clone(),
            _ => String::new(),
        };
        let options: Vec<(String, String)> = if key == "frame" {
            atlas
                .frames
                .iter()
                .map(|(n, f)| (n.clone(), format!("{n} ({}×{})", f.w, f.h)))
                .collect()
        } else if key == "stack" {
            atlas
                .stacks
                .iter()
                .map(|(n, s)| (n.clone(), format!("{n} ({} slices)", s.frames.len())))
                .collect()
        } else {
            atlas
                .animations
                .iter()
                .map(|(n, a)| (n.clone(), format!("{n} ({:.0} fps)", a.fps)))
                .collect()
        };
        if options.is_empty() {
            return false;
        }
        let mut changed = false;
        egui::ComboBox::from_id_salt(ui.scope_id().with(("atlas_member", key)))
            .width((available_w - 8.0).max(40.0))
            .selected_text(if current_str.is_empty() {
                format!("(select {key})")
            } else {
                current_str.clone()
            })
            .show_ui(ui, |ui| {
                for (name, label) in &options {
                    if ui
                        .selectable_value(&mut current_str, name.clone(), label)
                        .changed()
                    {
                        changed = true;
                    }
                }
            });
        if changed {
            self.set_prop(node_id, key, PropValue::Str(current_str));
        }
        true
    }

    fn show_sprite_atlas_actions(
        &mut self,
        ui: &mut egui::Ui,
        node_id: &NodeId,
        node: &Node,
        section_name: &str,
    ) {
        let is_atlas_only = section_name == "AnimatedSprite2D" || section_name == "SpriteStack2D";
        let atlas_ref = match node.props.get("atlas") {
            Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let tex_ref = match node.props.get("texture") {
            Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };

        let icon_btn_w = 24.0;
        let row_h = 22.0;
        let spacing = 4.0;

        if let Some(a_ref) = atlas_ref {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                let main_w = (ui.available_width() - icon_btn_w * 2.0 - spacing * 2.0).max(60.0);
                if ui
                    .add_sized(egui::vec2(main_w, row_h), egui::Button::new("Edit Atlas…"))
                    .on_hover_text(&a_ref)
                    .clicked()
                {
                    if let Some(abs) = self.resolve_res(&a_ref) {
                        self.open_atlas_editor(abs, a_ref.clone());
                    }
                }
                let filter: &[&str] = if is_atlas_only {
                    &["ptatlas"]
                } else {
                    &["png", "ptatlas"]
                };
                if ui
                    .add_sized(
                        egui::vec2(icon_btn_w, row_h),
                        egui::Button::new(egui_phosphor::regular::FOLDER_OPEN),
                    )
                    .on_hover_text("Browse texture or atlas…")
                    .clicked()
                {
                    if let Some(picked) = self.pick_asset_dialog(filter) {
                        if picked.to_ascii_lowercase().ends_with(".ptatlas") {
                            self.set_prop(node_id, "texture", PropValue::Str(String::new()));
                            self.set_prop(node_id, "atlas", PropValue::Str(picked));
                        } else {
                            self.set_prop(node_id, "atlas", PropValue::Str(String::new()));
                            self.set_prop(node_id, "frame", PropValue::Str(String::new()));
                            self.set_prop(node_id, "texture", PropValue::Str(picked));
                        }
                    }
                }
                if ui
                    .add_sized(egui::vec2(icon_btn_w, row_h), egui::Button::new("×"))
                    .on_hover_text("Clear atlas")
                    .clicked()
                {
                    self.set_prop(node_id, "atlas", PropValue::Str(String::new()));
                }
            });
        } else {
            let has_tex = !is_atlas_only && tex_ref.is_some();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                let extra_btns = if has_tex { 2.0 } else { 1.0 };
                let main_w =
                    (ui.available_width() - icon_btn_w * extra_btns - spacing * extra_btns)
                        .max(60.0);
                let tip = tex_ref
                    .as_deref()
                    .unwrap_or("Create an atlas from a .png spritesheet");
                if ui
                    .add_sized(
                        egui::vec2(main_w, row_h),
                        egui::Button::new("Create Atlas…"),
                    )
                    .on_hover_text(tip)
                    .clicked()
                {
                    if let Some(rel) = tex_ref
                        .as_deref()
                        .and_then(|t| t.strip_prefix("res://"))
                        .filter(|r| r.to_ascii_lowercase().ends_with(".png"))
                    {
                        self.open_new_atlas_modal(rel, Some(node_id.to_string()));
                    } else if let Some(picked) = self.pick_asset_dialog(&["png"]) {
                        if let Some(rel) = picked.strip_prefix("res://") {
                            self.open_new_atlas_modal(rel, Some(node_id.to_string()));
                        }
                    }
                }
                let filter: &[&str] = if is_atlas_only {
                    &["ptatlas"]
                } else {
                    &["png", "ptatlas"]
                };
                if ui
                    .add_sized(
                        egui::vec2(icon_btn_w, row_h),
                        egui::Button::new(egui_phosphor::regular::FOLDER_OPEN),
                    )
                    .on_hover_text(if is_atlas_only {
                        "Browse atlas (.ptatlas)…"
                    } else {
                        "Browse texture (.png) or atlas (.ptatlas)…"
                    })
                    .clicked()
                {
                    if let Some(picked) = self.pick_asset_dialog(filter) {
                        if picked.to_ascii_lowercase().ends_with(".ptatlas") {
                            self.set_prop(node_id, "texture", PropValue::Str(String::new()));
                            self.set_prop(node_id, "atlas", PropValue::Str(picked));
                        } else {
                            self.set_prop(node_id, "frame", PropValue::Str(String::new()));
                            self.set_prop(node_id, "texture", PropValue::Str(picked));
                        }
                    }
                }
                if has_tex
                    && ui
                        .add_sized(egui::vec2(icon_btn_w, row_h), egui::Button::new("×"))
                        .on_hover_text("Clear texture")
                        .clicked()
                {
                    self.set_prop(node_id, "texture", PropValue::Str(String::new()));
                }
            });
        }
    }
}
