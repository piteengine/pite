// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders modal dialogs for adding, renaming, reparenting, and instancing scene nodes.
use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui;
use egui_phosphor::regular;

use crate::icons::{self, Icon};
use crate::ops;

use super::super::EditorApp;
use super::node_types::{
    build_node_hierarchy_from, node_type_matches_search, node_type_self_matches, NodeTypeInfo,
};

impl EditorApp {
    pub(in crate::app) fn show_node_modals(&mut self, ctx: &egui::Context) {
        self.show_add_node_modal(ctx);
        self.show_rename_node_modal(ctx);
        self.show_instance_scene_modal(ctx);
        self.show_tilemap_setup_modal(ctx);
        self.show_tilemap_layer_rename_modal(ctx);
        self.show_tilemap_layer_delete_modal(ctx);
    }

    fn show_add_node_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.add_node_modal.clone() else {
            return;
        };
        let mut close = false;
        let mut create = false;

        let res = egui::Window::new("Create New Node")
            .id(egui::Id::unique("add_node_modal_window"))
            .default_size(egui::vec2(420.0, 480.0))
            .min_size(egui::vec2(340.0, 400.0))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(regular::MAGNIFYING_GLASS).color(crate::theme::FAINT),
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut modal.search)
                            .hint_text("Search node types…")
                            .desired_width(f32::INFINITY),
                    );
                    if modal.search.is_empty() && ui.ctx().input(|i| i.time < 0.1) {
                        resp.request_focus();
                    }
                });

                ui.separator();

                let schemas = self.session.schemas().clone();
                let hierarchy = build_node_hierarchy_from(&schemas);
                let search_lower = modal.search.to_lowercase();
                let selected_is_abstract = schemas
                    .get(&modal.selected_type)
                    .is_some_and(|s| s.abstract_class);
                let tree_height = ui.available_height() - 140.0;
                egui::ScrollArea::vertical()
                    .max_height(tree_height)
                    .show(ui, |ui| {
                        render_node_hierarchy(
                            ui,
                            &HierarchyCtx {
                                schemas: &schemas,
                                items: &hierarchy,
                                search: &search_lower,
                                parent_matched: false,
                            },
                            &mut NodePickerState {
                                expanded: &mut modal.expanded,
                                selected_type: &mut modal.selected_type,
                                name: &mut modal.name,
                                create: &mut create,
                            },
                        );
                    });

                ui.separator();

                // Description card
                let desc = schemas
                    .get(&modal.selected_type)
                    .map(|s| s.description.as_ref())
                    .unwrap_or("Engine scene node.");
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(16, 20, 24))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        let icon = icons::node_type_icon_in(&schemas, &modal.selected_type);
                        let color = icons::node_type_color_in(&schemas, &modal.selected_type);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(icon.as_str()).color(color).size(16.0));
                            ui.label(egui::RichText::new(&modal.selected_type).strong());
                            if selected_is_abstract {
                                ui.label(egui::RichText::new("(abstract)").weak().size(11.0));
                            }
                        });
                        ui.label(egui::RichText::new(desc).weak().size(12.0));
                    });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Node Name:");
                    let resp = ui.text_edit_singleline(&mut modal.name);
                    if !selected_is_abstract
                        && resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        create = true;
                    }
                });

                ui.add_space(6.0);

                let can_create = !selected_is_abstract
                    && !modal.selected_type.is_empty()
                    && !modal.name.trim().is_empty();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_create, egui::Button::new("Create"))
                        .clicked()
                    {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }

        let selected_is_abstract = self
            .session
            .schemas()
            .get(&modal.selected_type)
            .is_some_and(|s| s.abstract_class);
        if create
            && !selected_is_abstract
            && !modal.selected_type.is_empty()
            && !modal.name.is_empty()
        {
            let parent = modal
                .parent
                .clone()
                .or_else(|| self.selected_node_id())
                .or_else(|| self.session.host().with_tree(|t| t.root().cloned()));

            let schemas = self.session.schemas().clone();
            match self.session.host().with_tree_mut(|t| {
                ops::add_node_with_schemas(
                    t,
                    parent.clone(),
                    &modal.selected_type,
                    &modal.name,
                    &schemas,
                )
            }) {
                Ok(new_id) => {
                    self.record_inserted_subtree(&new_id);
                    self.selected = Some(new_id.to_string());
                    if let Some(p) = &parent {
                        self.open_nodes.insert(p.to_string());
                    }
                    self.viewport_dirty = true;
                    self.log(format!("Added node {} ({})", new_id, modal.selected_type));
                    if modal.selected_type == "TileMap2D" {
                        self.tilemap_pen = true;
                        self.tilemap_eraser = false;
                        self.tilemap_setup_modal =
                            Some(super::TilemapSetupModal::new(new_id.clone()));
                    }
                    close = true;
                }
                Err(e) => self.log(format!("Failed to add node: {e:#}")),
            }
        }

        if close {
            self.add_node_modal = None;
        } else {
            self.add_node_modal = Some(modal);
        }
    }

    fn show_rename_node_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.rename_node_modal.clone() else {
            return;
        };
        let mut close = false;
        let mut rename = false;

        let res = egui::Window::new("Rename Node")
            .id(egui::Id::unique("rename_node_modal_window"))
            .default_size(egui::vec2(280.0, 120.0))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    let resp = ui.text_edit_singleline(&mut modal.name);
                    resp.request_focus();
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        rename = true;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        rename = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }

        if rename && !modal.name.trim().is_empty() {
            match self.rename_node_recorded(&modal.id, &modal.name) {
                Ok(()) => {
                    self.log(format!("Renamed node {} to {}", modal.id, modal.name));
                    close = true;
                }
                Err(e) => self.log(format!("Failed to rename node: {e:#}")),
            }
        }

        if close {
            self.rename_node_modal = None;
        } else {
            self.rename_node_modal = Some(modal);
        }
    }

    fn show_instance_scene_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.instance_modal.clone() else {
            return;
        };
        let mut close = false;
        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));

        let mut scenes = Vec::new();
        for file in self.asset_files() {
            if file.extension().and_then(|e| e.to_str()) == Some("ptscn")
                && !is_same_scene_path(&file, &self.scene_path)
            {
                if let Ok(rel) = file.strip_prefix(&root) {
                    scenes.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }

        let res = egui::Window::new("Instantiate Child Scene")
            .id(egui::Id::unique("instance_scene_modal_window"))
            .default_size(egui::vec2(340.0, 360.0))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                if scenes.is_empty() {
                    ui.label("No other .ptscn scene files found in project.");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for sc in scenes {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 22.0),
                                    egui::Sense::click(),
                                );
                                if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        2.0,
                                        ui.visuals().widgets.hovered.bg_fill,
                                    );
                                }
                                let p = ui.painter();
                                let icon_rect = egui::Rect::from_min_size(
                                    egui::Pos2::new(rect.left() + 4.0, rect.center().y - 8.0),
                                    egui::vec2(16.0, 16.0),
                                );
                                icons::draw_icon(p, icon_rect, Icon::Scene, crate::theme::TEXT);
                                p.text(
                                    egui::Pos2::new(rect.left() + 26.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    &sc,
                                    egui::FontId::new(13.0, egui::FontFamily::Proportional),
                                    crate::theme::TEXT,
                                );
                                if resp.double_clicked() || resp.clicked() {
                                    let fs_path =
                                        root.join(sc.replace('/', std::path::MAIN_SEPARATOR_STR));
                                    if is_same_scene_path(&fs_path, &self.scene_path) {
                                        self.log("Cannot instantiate the current scene in itself.");
                                        continue;
                                    }
                                    let parent = modal
                                        .parent
                                        .clone()
                                        .or_else(|| self.selected_node_id())
                                        .or_else(|| {
                                            self.session.host().with_tree(|t| t.root().cloned())
                                        });
                                    match self.session.host().with_tree_mut(|t| {
                                        ops::instantiate_scene_as_child(t, parent, &fs_path)
                                    }) {
                                        Ok(new_root) => {
                                            self.record_inserted_subtree(&new_root);
                                            self.selected = Some(new_root.to_string());
                                            self.viewport_dirty = true;
                                            self.log(format!(
                                                "Instantiated scene res://{sc} as {new_root}"
                                            ));
                                            close = true;
                                        }
                                        Err(e) => {
                                            self.log(format!("Failed to instantiate scene: {e:#}"))
                                        }
                                    }
                                }
                            }
                        });
                }
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });

        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }

        if close {
            self.instance_modal = None;
        }
    }

    fn show_tilemap_setup_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.tilemap_setup_modal.clone() else {
            return;
        };
        let mut close = false;
        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));

        let to_res = |path: &std::path::Path| -> Option<String> {
            path.strip_prefix(&root)
                .ok()
                .map(|rel| format!("res://{}", rel.to_string_lossy().replace('\\', "/")))
        };

        let res = egui::Window::new("Setup TileMap2D")
            .id(egui::Id::unique("tilemap_setup_modal_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                if !modal.is_new {
                    ui.label("Choose an existing .ptmap or create a new one:");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Create New .ptmap…").clicked() {
                            if let Some(mut picked) = rfd::FileDialog::new()
                                .add_filter("Pite TileMap", &["ptmap"])
                                .set_directory(&root)
                                .set_file_name("tilemap.ptmap")
                                .save_file()
                            {
                                if picked.extension().is_none() {
                                    picked.set_extension("ptmap");
                                }
                                if let Some(res_path) = to_res(&picked) {
                                    if picked.is_file() {
                                        let _ = self.set_prop_recorded(
                                            &modal.node_id,
                                            "tilemap",
                                            pite_core::PropValue::Str(res_path),
                                            None,
                                        );
                                        self.viewport_dirty = true;
                                        close = true;
                                    } else {
                                        modal.ptmap_res = res_path;
                                        modal.ptmap_fs = Some(picked);
                                        modal.is_new = true;
                                        modal.error = None;
                                    }
                                } else {
                                    modal.error = Some(
                                        "TileMap must be saved inside the project folder."
                                            .to_string(),
                                    );
                                }
                            }
                        }
                        if ui.button("Open Existing .ptmap…").clicked() {
                            if let Some(res_path) = self.pick_asset_dialog(&["ptmap"]) {
                                let _ = self.set_prop_recorded(
                                    &modal.node_id,
                                    "tilemap",
                                    pite_core::PropValue::Str(res_path),
                                    None,
                                );
                                self.viewport_dirty = true;
                                close = true;
                            }
                        }
                    });
                } else {
                    ui.label(format!("New TileMap: {}", modal.ptmap_res));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Atlas:");
                        if ui
                            .button(if modal.atlas_res.is_empty() {
                                "Select .ptatlas…"
                            } else {
                                &modal.atlas_res
                            })
                            .clicked()
                        {
                            if let Some(picked) = self.pick_asset_dialog(&["ptatlas"]) {
                                if let Some(atlas) = self.resolve_loaded_atlas(&picked) {
                                    if let Some(first) = atlas.names().into_iter().next() {
                                        if let Ok(fr) = atlas.frame(first) {
                                            modal.tile_w = fr.w.max(1);
                                            modal.tile_h = fr.h.max(1);
                                        }
                                    }
                                }
                                modal.atlas_res = picked;
                                modal.error = None;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tile Size:");
                        ui.add(
                            egui::DragValue::new(&mut modal.tile_w)
                                .range(1..=2048)
                                .prefix("W: "),
                        );
                        ui.add(
                            egui::DragValue::new(&mut modal.tile_h)
                                .range(1..=2048)
                                .prefix("H: "),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let can_create = !modal.atlas_res.is_empty() && modal.ptmap_fs.is_some();
                        if ui
                            .add_enabled(can_create, egui::Button::new("Create & Assign"))
                            .clicked()
                        {
                            if let Some(fs_path) = &modal.ptmap_fs {
                                let mut doc = pite_scene::TileMapDoc::new(
                                    modal.atlas_res.clone(),
                                    modal.tile_w.max(1),
                                    modal.tile_h.max(1),
                                );
                                doc.layers.push(pite_scene::TileMapLayer::new("Layer 0"));
                                match pite_scene::save_tilemap(fs_path, &doc) {
                                    Ok(()) => {
                                        let _ = self.set_prop_recorded(
                                            &modal.node_id,
                                            "tilemap",
                                            pite_core::PropValue::Str(modal.ptmap_res.clone()),
                                            None,
                                        );
                                        self.viewport_dirty = true;
                                        close = true;
                                    }
                                    Err(e) => modal.error = Some(format!("{e:#}")),
                                }
                            }
                        }
                        if ui.button("Back").clicked() {
                            modal.is_new = false;
                        }
                    });
                }

                if let Some(err) = &modal.error {
                    ui.add_space(4.0);
                    ui.colored_label(egui::Color32::from_rgb(230, 80, 80), err);
                }
                ui.add_space(6.0);
                if ui.button("Skip / Cancel").clicked() {
                    close = true;
                }
            });

        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.tilemap_setup_modal = None;
        } else {
            self.tilemap_setup_modal = Some(modal);
        }
    }

    fn show_tilemap_layer_rename_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.tilemap_layer_rename_modal.clone() else {
            return;
        };
        let mut close = false;
        let mut submit = false;
        let res = egui::Window::new("Rename Layer")
            .id(egui::Id::unique("tilemap_layer_rename_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(240.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut modal.name)
                        .desired_width(220.0)
                        .hint_text("Layer name"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!modal.name.trim().is_empty(), egui::Button::new("Rename"))
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if submit && !modal.name.trim().is_empty() {
            if let Some(mut doc) = self.session.host().get_tilemap_doc(modal.node_id.as_str()) {
                if let Some(l) = doc.layers.get_mut(modal.layer_idx) {
                    l.name = modal.name.trim().to_string();
                    self.persist_tilemap_doc(&modal.node_id, doc);
                }
            }
            close = true;
        }
        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.tilemap_layer_rename_modal = None;
        } else {
            self.tilemap_layer_rename_modal = Some(modal);
        }
    }

    fn show_tilemap_layer_delete_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.tilemap_layer_delete_modal.clone() else {
            return;
        };
        let mut close = false;
        let mut confirm = false;
        let res = egui::Window::new("Delete Layer")
            .id(egui::Id::unique("tilemap_layer_delete_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!(
                    "Delete layer '{}' (index {})?",
                    modal.layer_name, modal.layer_idx
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if confirm {
            if let Some(mut doc) = self.session.host().get_tilemap_doc(modal.node_id.as_str()) {
                if doc.layers.len() > 1 && modal.layer_idx < doc.layers.len() {
                    doc.layers.remove(modal.layer_idx);
                    if self.tilemap_active_layer >= doc.layers.len() {
                        self.tilemap_active_layer = doc.layers.len().saturating_sub(1);
                    }
                    self.persist_tilemap_doc(&modal.node_id, doc);
                    self.session.rebuild_physics();
                    self.viewport_dirty = true;
                }
            }
            close = true;
        }
        if res.is_none() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        self.tilemap_layer_delete_modal = if close { None } else { Some(modal) };
    }
}

pub(in crate::app) fn is_same_scene_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

struct HierarchyCtx<'a> {
    schemas: &'a pite_core::NodeSchemaRegistry,
    items: &'a [NodeTypeInfo],
    search: &'a str,
    parent_matched: bool,
}

struct NodePickerState<'a> {
    expanded: &'a mut HashSet<String>,
    selected_type: &'a mut String,
    name: &'a mut String,
    create: &'a mut bool,
}

fn render_node_hierarchy(
    ui: &mut egui::Ui,
    ctx: &HierarchyCtx<'_>,
    state: &mut NodePickerState<'_>,
) {
    let HierarchyCtx {
        schemas,
        items,
        search,
        parent_matched,
    } = *ctx;
    let expanded = &mut *state.expanded;
    let selected_type = &mut *state.selected_type;
    let name = &mut *state.name;
    let create = &mut *state.create;
    for item in items {
        let self_matches =
            search.is_empty() || parent_matched || node_type_self_matches(item, search);
        let any_matches = self_matches
            || item
                .children
                .iter()
                .any(|c| node_type_matches_search(c, search));
        if !any_matches {
            continue;
        }

        let is_selected = *selected_type == item.type_name;
        let has_children = !item.children.is_empty();
        let is_expanded = !search.is_empty() || expanded.contains(&item.type_name);

        let row_width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(row_width, 22.0), egui::Sense::click());

        if is_selected {
            ui.painter()
                .rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
        }

        let p = ui.painter();
        if has_children {
            let caret_icon = if is_expanded {
                Icon::CaretDown
            } else {
                Icon::CaretRight
            };
            let caret_rect = egui::Rect::from_min_size(
                egui::Pos2::new(rect.left() + 2.0, rect.center().y - 6.0),
                egui::vec2(12.0, 12.0),
            );
            icons::draw_icon(p, caret_rect, caret_icon, crate::theme::FAINT);
        }

        let icon = icons::node_type_icon_in(schemas, &item.type_name);
        let color = icons::node_type_color_in(schemas, &item.type_name);
        let icon_rect = egui::Rect::from_min_size(
            egui::Pos2::new(rect.left() + 16.0, rect.center().y - 8.0),
            egui::vec2(16.0, 16.0),
        );
        icons::draw_icon(p, icon_rect, icon, color);

        p.text(
            egui::Pos2::new(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &item.type_name,
            egui::FontId::new(13.0, egui::FontFamily::Proportional),
            crate::theme::TEXT,
        );

        let mut toggled = false;
        if resp.clicked() {
            let on_caret = has_children
                && resp
                    .interact_pointer_pos()
                    .is_some_and(|pos| pos.x < rect.left() + 16.0);
            if on_caret {
                toggled = true;
            } else {
                *selected_type = item.type_name.clone();
                if !item.abstract_class {
                    *name = item.type_name.clone();
                }
            }
        }
        if resp.double_clicked() {
            if item.abstract_class {
                if has_children {
                    toggled = true;
                }
            } else {
                *selected_type = item.type_name.clone();
                *name = item.type_name.clone();
                *create = true;
            }
        }

        if toggled && search.is_empty() {
            if expanded.contains(&item.type_name) {
                expanded.remove(&item.type_name);
            } else {
                expanded.insert(item.type_name.clone());
            }
        }

        if has_children && is_expanded {
            ui.indent(&item.type_name, |ui| {
                render_node_hierarchy(
                    ui,
                    &HierarchyCtx {
                        schemas,
                        items: &item.children,
                        search,
                        parent_matched: self_matches,
                    },
                    &mut NodePickerState {
                        expanded,
                        selected_type,
                        name,
                        create,
                    },
                );
            });
        }
    }
}
