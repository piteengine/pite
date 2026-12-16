// SPDX-License-Identifier: MIT OR Apache-2.0
//! Top-of-viewport TileMap2D toolbar pill (tools, layer controls, recent tiles, 3-col palette).

use eframe::egui;
use egui_phosphor::regular;
use pite_core::NodeId;
use pite_render::atlas::{sheet_for_sidecar, Atlas};

use super::super::tree::{TilemapLayerDeleteModal, TilemapLayerRenameModal, TilemapSetupModal};
use super::super::EditorApp;
use crate::icons::Icon;

impl EditorApp {
    pub(super) fn select_tilemap_frame(&mut self, frame: String) {
        self.tilemap_selected_frame = Some(frame.clone());
        self.tilemap_pen = true;
        self.tilemap_eraser = false;
        self.tilemap_recent_frames.retain(|f| f != &frame);
        self.tilemap_recent_frames.insert(0, frame);
        self.tilemap_recent_frames.truncate(3);
    }

    fn ensure_tilemap_sheet_tex(
        &mut self,
        ctx: &egui::Context,
        atlas_res: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some((cached_res, tex)) = &self.tilemap_sheet_tex {
            if cached_res == atlas_res {
                return Some(tex.clone());
            }
        }
        if let Some(ed) = &self.atlas_editor {
            if ed.res_path == atlas_res {
                if let Some(tex) = &ed.sheet_tex {
                    self.tilemap_sheet_tex = Some((atlas_res.to_string(), tex.clone()));
                    return Some(tex.clone());
                }
            }
        }
        let sidecar = self.resolve_res(atlas_res)?;
        let sheet = sheet_for_sidecar(&sidecar);
        let img = image::open(&sheet).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img);
        let tex = ctx.load_texture(
            format!("tilemap_sheet:{atlas_res}"),
            color_img,
            egui::TextureOptions::NEAREST,
        );
        self.tilemap_sheet_tex = Some((atlas_res.to_string(), tex.clone()));
        Some(tex)
    }

    pub(super) fn draw_tilemap_pill(
        &mut self,
        ui: &mut egui::Ui,
        outer_rect: egui::Rect,
        left_x: f32,
    ) -> Option<egui::Rect> {
        let selected_id = self.selected.clone()?;
        let node_id = NodeId::from(selected_id.clone());
        let is_tilemap = self
            .session
            .host()
            .with_tree(|t| t.get(&node_id).is_some_and(|n| n.type_name == "TileMap2D"));
        if !is_tilemap {
            return None;
        }

        let doc_opt = self.session.host().get_tilemap_doc(&selected_id);
        let pill_origin = egui::pos2(left_x, outer_rect.top() + 8.0);
        let max_w = (outer_rect.right() - pill_origin.x - 8.0).max(120.0);
        let hud_rect = egui::Rect::from_min_size(pill_origin, egui::vec2(max_w, 24.0));

        let Some(mut doc) = doc_opt else {
            let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
                ui.visuals_mut().button_frame = false;
                ui.spacing_mut().interact_size.y = 18.0;
                egui::Frame::NONE
                    .fill(crate::theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, crate::theme::PANEL_STROKE))
                    .corner_radius(crate::theme::CORNER_RADIUS)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.set_height(20.0);
                            ui.spacing_mut().button_padding.y = 0.0;
                            if ui
                                .add(egui::Button::new("Setup .ptmap…").frame(false))
                                .on_hover_text("Create or assign a .ptmap file for this TileMap2D")
                                .clicked()
                            {
                                self.tilemap_setup_modal = Some(TilemapSetupModal::new(node_id));
                            }
                        });
                    })
                    .response
                    .rect
            });
            return Some(resp.inner);
        };

        let loaded_atlas = self.resolve_loaded_atlas(&doc.atlas);
        let sheet_tex = self.ensure_tilemap_sheet_tex(ui.ctx(), &doc.atlas);
        if self.tilemap_selected_frame.is_none() {
            if let Some(first) = loaded_atlas
                .as_ref()
                .and_then(|a| a.names().into_iter().next())
            {
                self.select_tilemap_frame(first.to_string());
            }
        }

        let mut changed = false;

        let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
            ui.visuals_mut().button_frame = false;
            ui.spacing_mut().interact_size.y = 18.0;
            egui::Frame::NONE
                .fill(crate::theme::PANEL)
                .stroke(egui::Stroke::new(1.0, crate::theme::PANEL_STROKE))
                .corner_radius(crate::theme::CORNER_RADIUS)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.set_height(20.0);
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.spacing_mut().button_padding.y = 0.0;

                        // Pen & Eraser toggles (clicking active toggle deselects it -> hides grid)
                        let pen_col = if self.tilemap_pen {
                            crate::theme::ACCENT
                        } else {
                            crate::theme::TEXT
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(regular::PENCIL_SIMPLE)
                                        .size(13.0)
                                        .color(pen_col),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Paint tiles (click again to disable)")
                            .clicked()
                        {
                            self.tilemap_pen = !self.tilemap_pen;
                            if self.tilemap_pen {
                                self.tilemap_eraser = false;
                            }
                        }

                        let eraser_col = if self.tilemap_eraser {
                            crate::theme::ACCENT
                        } else {
                            crate::theme::TEXT
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(regular::ERASER)
                                        .size(13.0)
                                        .color(eraser_col),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Erase tiles (click again to disable)")
                            .clicked()
                        {
                            self.tilemap_eraser = !self.tilemap_eraser;
                            if self.tilemap_eraser {
                                self.tilemap_pen = false;
                            }
                        }

                        ui.separator();

                        // Current-layer-only toggle BEFORE layer name dropdown
                        let solo_col = if self.tilemap_current_layer_only {
                            crate::theme::ACCENT
                        } else {
                            crate::theme::FAINT
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(regular::STACK_SIMPLE)
                                        .size(13.0)
                                        .color(solo_col),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Current layer only mode")
                            .clicked()
                        {
                            self.tilemap_current_layer_only = !self.tilemap_current_layer_only;
                            if self.tilemap_current_layer_only {
                                for (li, l) in doc.layers.iter_mut().enumerate() {
                                    l.visible = li == self.tilemap_active_layer;
                                }
                            } else {
                                for l in &mut doc.layers {
                                    l.visible = true;
                                }
                            }
                            changed = true;
                            self.viewport_dirty = true;
                        }

                        // Active layer dropdown (fixed width, monospace dimmed index, CloseOnClickOutside)
                        if !doc.layers.is_empty() && self.tilemap_active_layer >= doc.layers.len() {
                            self.tilemap_active_layer = 0;
                        }
                        if !doc.layers.is_empty() {
                            let active_idx = self.tilemap_active_layer;
                            let active_name = doc.layers[active_idx].name.clone();
                            let btn_job = layer_label_job(active_idx, &active_name);
                            let layer_btn = ui
                                .add_sized(
                                    egui::vec2(120.0, 18.0),
                                    egui::Button::new(btn_job).frame(false).truncate(),
                                )
                                .on_hover_text("Active tilemap layer");
                            egui::Popup::menu(&layer_btn)
                                .id(ui.make_persistent_id("tilemap_layer_popup"))
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    ui.visuals_mut().button_frame = false;
                                    for idx in 0..doc.layers.len() {
                                        let is_act = idx == self.tilemap_active_layer;
                                        ui.horizontal(|ui| {
                                            let row_w = 160.0;
                                            let row_h = 22.0;
                                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                                egui::vec2(row_w, row_h),
                                                egui::Sense::click(),
                                            );
                                            if is_act {
                                                ui.painter().rect_filled(
                                                    row_rect,
                                                    crate::theme::CORNER_RADIUS,
                                                    crate::theme::SELECTED_ROW,
                                                );
                                            } else if row_resp.hovered() {
                                                ui.painter().rect_filled(
                                                    row_rect,
                                                    crate::theme::CORNER_RADIUS,
                                                    ui.visuals().widgets.hovered.bg_fill,
                                                );
                                            }
                                            let job = layer_label_job(idx, &doc.layers[idx].name);
                                            let galley = ui.painter().layout_no_wrap(
                                                job.text.clone(),
                                                egui::FontId::proportional(12.0),
                                                crate::theme::TEXT,
                                            );
                                            let _ = galley;
                                            let job_galley = ui.painter().layout_job(job);
                                            ui.painter().galley(
                                                egui::pos2(
                                                    row_rect.left() + 6.0,
                                                    row_rect.center().y - job_galley.size().y * 0.5,
                                                ),
                                                job_galley,
                                                crate::theme::TEXT,
                                            );
                                            if row_resp.clicked() {
                                                self.tilemap_active_layer = idx;
                                                if self.tilemap_current_layer_only {
                                                    for (li, l) in doc.layers.iter_mut().enumerate()
                                                    {
                                                        l.visible = li == idx;
                                                    }
                                                    changed = true;
                                                    self.viewport_dirty = true;
                                                }
                                                ui.close();
                                            }

                                            let vis = doc.layers[idx].visible;
                                            let eye_icon = if vis {
                                                regular::EYE
                                            } else {
                                                regular::EYE_SLASH
                                            };
                                            if ui
                                                .add(egui::Button::new(eye_icon).frame(false))
                                                .on_hover_text("Toggle layer visibility")
                                                .clicked()
                                            {
                                                doc.layers[idx].visible = !vis;
                                                changed = true;
                                                self.viewport_dirty = true;
                                            }
                                            let col = doc.layers[idx].collision_enabled;
                                            let shield_col = if col {
                                                crate::theme::ACCENT
                                            } else {
                                                crate::theme::FAINT
                                            };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(regular::SHIELD)
                                                            .color(shield_col),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text("Toggle layer physics collisions")
                                                .clicked()
                                            {
                                                doc.layers[idx].collision_enabled = !col;
                                                changed = true;
                                                self.session.rebuild_physics();
                                                self.viewport_dirty = true;
                                            }
                                        });
                                    }
                                });
                        }

                        ui.separator();

                        // Add (+), Remove (Trash), Rename (Pen) grouped together with modals
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(regular::PLUS)
                                        .size(13.0)
                                        .color(crate::theme::TEXT),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Add new layer")
                            .clicked()
                        {
                            let idx = doc.layers.len();
                            doc.layers
                                .push(pite_scene::TileMapLayer::new(format!("Layer {idx}")));
                            self.tilemap_active_layer = idx;
                            changed = true;
                        }

                        if !doc.layers.is_empty()
                            && ui
                                .add_enabled(
                                    doc.layers.len() > 1,
                                    egui::Button::new(
                                        egui::RichText::new(regular::TRASH).size(13.0).color(
                                            if doc.layers.len() > 1 {
                                                crate::theme::TEXT
                                            } else {
                                                crate::theme::FAINT
                                            },
                                        ),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Delete active layer")
                                .clicked()
                        {
                            let idx = self.tilemap_active_layer;
                            self.tilemap_layer_delete_modal = Some(TilemapLayerDeleteModal {
                                node_id: node_id.clone(),
                                layer_idx: idx,
                                layer_name: doc.layers[idx].name.clone(),
                            });
                        }

                        if !doc.layers.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(regular::NOTE_PENCIL)
                                            .size(13.0)
                                            .color(crate::theme::TEXT),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Rename active layer")
                                .clicked()
                        {
                            let idx = self.tilemap_active_layer;
                            self.tilemap_layer_rename_modal = Some(TilemapLayerRenameModal {
                                node_id: node_id.clone(),
                                layer_idx: idx,
                                name: doc.layers[idx].name.clone(),
                            });
                        }

                        ui.separator();

                        // Recent 3 tiles thumbnails
                        let recent = self.tilemap_recent_frames.clone();
                        for fname in recent.iter().take(3) {
                            let selected = self.tilemap_pen
                                && !self.tilemap_eraser
                                && self.tilemap_selected_frame.as_deref() == Some(fname.as_str());
                            let resp = draw_tile_thumb(
                                ui,
                                loaded_atlas.as_ref(),
                                sheet_tex.as_ref(),
                                fname,
                                18.0,
                                selected,
                            );
                            if resp.on_hover_text(format!("Tile: {fname}")).clicked() {
                                self.select_tilemap_frame(fname.clone());
                            }
                        }

                        // All-tiles 3-column dropdown (icon only, no text in pill)
                        let all_names: Vec<String> = loaded_atlas
                            .as_ref()
                            .map(|a| a.names().into_iter().map(str::to_string).collect())
                            .unwrap_or_default();
                        ui.menu_button(
                            egui::RichText::new(regular::CARET_DOWN)
                                .size(12.0)
                                .color(crate::theme::TEXT),
                            |ui| {
                                if all_names.is_empty() {
                                    ui.label("No frames in atlas");
                                    return;
                                }
                                egui::ScrollArea::vertical()
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        egui::Grid::new("tilemap_all_tiles_3col")
                                            .num_columns(3)
                                            .spacing(egui::vec2(8.0, 4.0))
                                            .show(ui, |ui| {
                                                for (i, fname) in all_names.iter().enumerate() {
                                                    let selected = self.tilemap_pen
                                                        && !self.tilemap_eraser
                                                        && self.tilemap_selected_frame.as_deref()
                                                            == Some(fname.as_str());
                                                    ui.horizontal(|ui| {
                                                        let thumb_resp = draw_tile_thumb(
                                                            ui,
                                                            loaded_atlas.as_ref(),
                                                            sheet_tex.as_ref(),
                                                            fname,
                                                            18.0,
                                                            selected,
                                                        );
                                                        let lbl_resp = draw_tile_row_label(
                                                            ui, fname, selected,
                                                        );
                                                        if thumb_resp.clicked()
                                                            || lbl_resp.clicked()
                                                        {
                                                            self.select_tilemap_frame(
                                                                fname.clone(),
                                                            );
                                                            ui.close();
                                                        }
                                                    });
                                                    if (i + 1) % 3 == 0 {
                                                        ui.end_row();
                                                    }
                                                }
                                            });
                                    });
                            },
                        )
                        .response
                        .on_hover_text("Browse all tiles");

                        // Open Atlas Editor icon button (same icon as Atlas Editor dock tab)
                        if self.resolve_res(&doc.atlas).is_some()
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(Icon::Image.as_str())
                                            .size(13.0)
                                            .color(crate::theme::TEXT),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Open Atlas Editor")
                                .clicked()
                        {
                            if let Some(abs) = self.resolve_res(&doc.atlas) {
                                self.open_atlas_editor(abs, doc.atlas.clone());
                            }
                        }
                    });
                })
                .response
                .rect
        });

        if changed {
            self.persist_tilemap_doc(&node_id, doc);
        }
        Some(resp.inner)
    }

    pub(in crate::app) fn persist_tilemap_doc(
        &mut self,
        node_id: &NodeId,
        doc: pite_scene::TileMapDoc,
    ) {
        let map_ref = self.session.host().with_tree(|t| {
            t.get(node_id).and_then(|n| match n.props.get("tilemap") {
                Some(pite_core::PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            })
        });
        if let Some(map_ref) = map_ref {
            if let Some(fs_path) = self.resolve_res(&map_ref) {
                let _ = pite_scene::save_tilemap(&fs_path, &doc);
            }
        }
        self.session.host().set_tilemap_doc(node_id.as_str(), doc);
    }
}

fn layer_label_job(idx: usize, name: &str) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &format!("{idx} "),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::monospace(11.0),
            color: crate::theme::FAINT,
            ..Default::default()
        },
    );
    job.append(
        name,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(12.0),
            color: crate::theme::TEXT,
            ..Default::default()
        },
    );
    job
}

fn draw_tile_row_label(ui: &mut egui::Ui, name: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(84.0, 20.0), egui::Sense::click());
    if selected {
        ui.painter().rect_filled(
            rect,
            crate::theme::CORNER_RADIUS,
            crate::theme::SELECTED_ROW,
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            crate::theme::CORNER_RADIUS,
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 4.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.0),
        crate::theme::TEXT,
    );
    resp
}

fn draw_tile_thumb(
    ui: &mut egui::Ui,
    atlas: Option<&Atlas>,
    sheet_tex: Option<&egui::TextureHandle>,
    frame_name: &str,
    size_px: f32,
    selected: bool,
) -> egui::Response {
    if let (Some(atlas), Some(tex)) = (atlas, sheet_tex) {
        if let Ok(fr) = atlas.frame(frame_name) {
            let uv_arr = fr.uv(atlas.size);
            let uv = egui::Rect::from_min_max(
                egui::pos2(uv_arr[0], uv_arr[1]),
                egui::pos2(uv_arr[2], uv_arr[3]),
            );
            let resp = ui.add(
                egui::Button::image(
                    egui::Image::new((tex.id(), egui::vec2(size_px, size_px))).uv(uv),
                )
                .frame(false),
            );
            if selected {
                ui.painter().rect_stroke(
                    resp.rect,
                    crate::theme::CORNER_RADIUS,
                    egui::Stroke::new(1.5, crate::theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            return resp;
        }
    }
    draw_tile_row_label(ui, frame_name, selected)
}
