// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders node-specific inspector sections such as scripts, physics, and signals.
use eframe::egui;
use egui_phosphor::regular;
use pite_core::{Node, NodeId};

use super::super::assets::AssetDndPayload;
use super::super::EditorApp;

pub(super) fn draw_section_header(
    ui: &mut egui::Ui,
    section_id: egui::Id,
    title: &str,
    icon: &str,
    icon_color: egui::Color32,
) -> bool {
    let mut is_open = ui.data_mut(|d| d.get_temp::<bool>(section_id).unwrap_or(true));
    let header_w = ui.available_width();
    let (header_rect, header_resp) =
        ui.allocate_exact_size(egui::vec2(header_w, 22.0), egui::Sense::click());
    if header_resp.clicked() {
        is_open = !is_open;
        ui.data_mut(|d| d.insert_temp(section_id, is_open));
    }
    let bg_color = if header_resp.hovered() {
        egui::Color32::from_rgb(28, 34, 42)
    } else {
        egui::Color32::from_rgb(18, 22, 27)
    };
    ui.painter().rect_filled(header_rect, 3.0, bg_color);
    ui.painter().text(
        egui::Pos2::new(header_rect.left() + 6.0, header_rect.center().y),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
        icon_color,
    );
    ui.painter().text(
        egui::Pos2::new(header_rect.left() + 24.0, header_rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::new(12.0, egui::FontFamily::Proportional),
        crate::theme::TEXT,
    );
    let caret = if is_open {
        regular::CARET_DOWN
    } else {
        regular::CARET_RIGHT
    };
    ui.painter().text(
        egui::Pos2::new(header_rect.right() - 8.0, header_rect.center().y),
        egui::Align2::RIGHT_CENTER,
        caret,
        egui::FontId::new(11.0, egui::FontFamily::Proportional),
        crate::theme::FAINT,
    );
    is_open
}

impl EditorApp {
    pub(in crate::app) fn pick_asset_dialog(&self, filter: &[&str]) -> Option<String> {
        let mut dialog = rfd::FileDialog::new().add_filter("Asset", filter);
        if let Some(dir) = self.project_dir.as_ref() {
            let assets_dir = dir.join("assets");
            if assets_dir.is_dir() {
                dialog = dialog.set_directory(&assets_dir);
            } else {
                dialog = dialog.set_directory(dir);
            }
        }
        let path = dialog.pick_file()?;
        let res_path = if let Some(dir) = self.project_dir.as_ref() {
            if let Ok(rel) = path.strip_prefix(dir) {
                format!("res://{}", rel.to_string_lossy().replace('\\', "/"))
            } else {
                format!(
                    "res://{}",
                    path.file_name().and_then(|s| s.to_str()).unwrap_or("asset")
                )
            }
        } else {
            format!(
                "res://{}",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("asset")
            )
        };
        Some(res_path)
    }

    fn attach_or_create_script_dialog(
        &mut self,
        node_id: &NodeId,
        node_name: &str,
        type_name: &str,
    ) {
        let default_file = format!("{}.py", node_name.to_lowercase().replace(' ', "_"));
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Python Script", &["py"])
            .set_file_name(&default_file);
        if let Some(dir) = self.project_dir.as_ref() {
            let scripts_dir = dir.join("scripts");
            if scripts_dir.is_dir() {
                dialog = dialog.set_directory(&scripts_dir);
            } else {
                dialog = dialog.set_directory(dir);
            }
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let path = if path.extension().and_then(|e| e.to_str()) != Some("py") {
            path.with_extension("py")
        } else {
            path
        };
        let class_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| {
                let mut c = String::new();
                for part in s.split('_') {
                    let mut chars = part.chars();
                    if let Some(first) = chars.next() {
                        c.extend(first.to_uppercase());
                        c.push_str(chars.as_str());
                    }
                }
                if c.is_empty() {
                    "Script".to_string()
                } else {
                    c
                }
            })
            .unwrap_or_else(|| "Script".to_string());

        if !path.exists() {
            let template = format!(
                "import pite\n\n\nclass {class_name}(pite.{type_name}):\n    def _ready(self):\n        pass\n\n    def _process(self, delta: float):\n        pass\n"
            );
            if let Err(e) = std::fs::write(&path, template) {
                self.log(format!("create script failed: {e:#}"));
                return;
            }
        }

        let res_path = if let Some(dir) = self.project_dir.as_ref() {
            if let Ok(rel) = path.strip_prefix(dir) {
                format!("res://{}", rel.to_string_lossy().replace('\\', "/"))
            } else {
                format!(
                    "res://{}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("script.py")
                )
            }
        } else {
            format!(
                "res://{}",
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("script.py")
            )
        };

        self.session.host().with_tree_mut(|t| {
            if let Some(n) = t.get_mut(node_id) {
                n.script = Some(pite_core::ScriptRef {
                    path: res_path.clone(),
                    class_name,
                });
            }
        });
        self.viewport_dirty = true;
        self.open_asset(&path);
        self.log(format!("Attached script {res_path} to {node_id}"));
    }

    pub(super) fn show_script_card(&mut self, ui: &mut egui::Ui, node_id: &NodeId, node: &Node) {
        // 2. Script Card
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(20, 24, 29))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(42, 49, 56)))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
                    ui.label(egui::RichText::new(regular::FILE_CODE).color(crate::theme::FAINT));
                    ui.label(egui::RichText::new("Script").strong());

                    if node.script.is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let detach_btn = egui::Button::new(
                                egui::RichText::new("✕")
                                    .size(13.0)
                                    .color(crate::theme::FAINT),
                            )
                            .frame(false);
                            if ui
                                .add(detach_btn)
                                .on_hover_text("Detach script from node")
                                .clicked()
                            {
                                self.session.host().with_tree_mut(|t| {
                                    if let Some(n) = t.get_mut(node_id) {
                                        n.script = None;
                                    }
                                });
                                self.viewport_dirty = true;
                                self.log(format!("Detached script from {node_id}"));
                            }
                        });
                    }
                });

                ui.add_space(4.0);

                let full_w = ui.available_width();
                let (btn_rect, btn_resp) =
                    ui.allocate_exact_size(egui::vec2(full_w, 28.0), egui::Sense::click());

                let is_hovered = btn_resp.hovered();
                let fill_color = if is_hovered {
                    egui::Color32::from_rgb(28, 34, 42)
                } else {
                    egui::Color32::from_rgb(24, 28, 34)
                };
                let stroke_color = if is_hovered {
                    egui::Color32::from_rgb(11, 147, 135)
                } else {
                    egui::Color32::from_rgb(42, 49, 56)
                };

                ui.painter().rect_filled(btn_rect, 3.0, fill_color);
                ui.painter().rect_stroke(
                    btn_rect,
                    3.0,
                    egui::Stroke::new(1.0, stroke_color),
                    egui::StrokeKind::Middle,
                );

                if let Some(script) = &node.script {
                    let path_text = script.path.strip_prefix("res://").unwrap_or(&script.path);
                    let max_chars = ((full_w / 7.5) as usize).max(16);
                    let display_text = truncate_left_chars(path_text, max_chars);
                    ui.painter().text(
                        btn_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        display_text,
                        egui::FontId::new(12.5, egui::FontFamily::Proportional),
                        crate::theme::TEXT,
                    );
                    btn_resp.clone().on_hover_text(&script.path);

                    if btn_resp.clicked() {
                        if let Some(resolved) = self.resolve_res(&script.path) {
                            self.open_asset(&resolved);
                        }
                    }
                } else {
                    ui.painter().text(
                        btn_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "+ Attach or Create Script…",
                        egui::FontId::new(12.5, egui::FontFamily::Proportional),
                        crate::theme::FAINT,
                    );
                    btn_resp.clone().on_hover_text(
                        "Click to select or create a script, or drop a .py file here",
                    );

                    if btn_resp.clicked() {
                        self.attach_or_create_script_dialog(node_id, &node.name, &node.type_name);
                    }
                }
                if let Some(payload) = btn_resp.dnd_release_payload::<AssetDndPayload>() {
                    if payload.rel_path.ends_with(".py") {
                        let class_name = std::path::Path::new(&payload.rel_path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Script")
                            .to_string();
                        let res_path = format!("res://{}", payload.rel_path);
                        self.session.host().with_tree_mut(|t| {
                            if let Some(n) = t.get_mut(node_id) {
                                n.script = Some(pite_core::ScriptRef {
                                    path: res_path.clone(),
                                    class_name,
                                });
                            }
                        });
                        self.viewport_dirty = true;
                        self.log(format!("Attached script {res_path} to {node_id}"));
                    }
                }
            });
    }
}

fn truncate_left_chars(text: &str, max_chars: usize) -> String {
    let char_count = text.chars().count();
    if char_count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = text.chars().skip(char_count - keep).collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::truncate_left_chars;

    #[test]
    fn truncate_left_chars_handles_multibyte_utf8() {
        assert_eq!(truncate_left_chars("short.py", 16), "short.py");
        assert_eq!(
            truncate_left_chars("scripts/プレイヤー_キャラクター_controller.py", 16),
            "…ー_controller.py"
        );
        assert_eq!(
            truncate_left_chars("日本語の長いスクリプト名.py", 6),
            "…ト名.py"
        );
    }
}
