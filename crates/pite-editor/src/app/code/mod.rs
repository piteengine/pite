// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integrated code editor pane, line-number gutter, and text-buffer helpers.

mod completion;
mod lsp;
mod text;

use std::collections::HashMap;
use std::path::Path;

use eframe::egui;

use crate::ops;

use super::EditorApp;

const EDITOR_TEXT_EXTENSIONS: &[&str] =
    &["py", "wgsl", "toml", "cfg", "ini", "json", "yaml", "yml"];

impl EditorApp {
    pub(super) fn current_file_errors(&self) -> Vec<String> {
        let Some(name) = self.code_file_name() else {
            return Vec::new();
        };
        self.session
            .errors()
            .into_iter()
            .filter(|e| e.contains(name))
            .collect()
    }

    pub(super) fn code_is_dirty(&self) -> bool {
        let Some(file) = &self.code_file else {
            return false;
        };
        match std::fs::read_to_string(file) {
            Ok(disk_text) => disk_text != self.code_text,
            Err(_) => !self.code_text.is_empty(),
        }
    }

    pub(super) fn save_code(&mut self) {
        let Some(file) = self.code_file.clone() else {
            self.log("save: no script open.".to_string());
            return;
        };
        match std::fs::write(&file, &self.code_text) {
            Ok(()) => {
                if self.code_is_python() {
                    self.session.reload_script_path(&file);
                    self.viewport_dirty = true;
                }
                self.log(format!("saved {}", file.display()));
            }
            Err(e) => self.log(format!("save failed: {e:#}")),
        }
    }

    pub(super) fn show_code(&mut self, ui: &mut egui::Ui) {
        self.poll_lsp();
        self.draw_code_status_bar(ui);
        self.draw_code_scroll_area(ui);
    }

    pub(super) fn code_uri(&self) -> Option<String> {
        self.code_file
            .as_ref()
            .map(|p| crate::lsp::path_to_uri(p.as_path()))
    }

    pub(super) fn code_is_python(&self) -> bool {
        self.code_extension().as_deref() == Some("py")
    }

    pub(super) fn editor_text_file(file: &Path) -> bool {
        path_extension_lower(file)
            .as_deref()
            .is_some_and(|ext| EDITOR_TEXT_EXTENSIONS.contains(&ext))
    }

    pub(super) fn editor_cursor_byte_offset(
        text: &str,
        ctx: &egui::Context,
        id: egui::Id,
    ) -> Option<usize> {
        let state = egui::widgets::text_edit::TextEditState::load(ctx, id)?;
        let range = state.cursor.char_range()?;
        Some(text::byte_offset_of_char(text, range.primary.index.0))
    }

    pub(super) fn jump_to_line(&mut self, ctx: &egui::Context, line: usize) {
        let byte = text::line_start_byte(&self.code_text, line);
        let index = self.code_text[..byte].chars().count();
        Self::store_code_cursor(ctx, index);
        Self::request_focus(ctx, Self::code_editor_id());
    }

    pub(super) fn store_code_cursor(ctx: &egui::Context, char_index: usize) {
        let edit_id = Self::code_editor_id();
        if let Some(mut state) = egui::widgets::text_edit::TextEditState::load(ctx, edit_id) {
            let cursor = egui::text::CCursor::new(char_index);
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
            state.store(ctx, edit_id);
        }
    }

    fn code_file_name(&self) -> Option<&str> {
        self.code_file
            .as_ref()
            .and_then(|f| f.file_name())
            .and_then(|s| s.to_str())
    }

    fn code_extension(&self) -> Option<String> {
        self.code_file.as_deref().and_then(path_extension_lower)
    }

    fn draw_code_status_bar(&self, ui: &mut egui::Ui) {
        let diag_count = self
            .lsp_client
            .as_ref()
            .map(|c| c.diagnostic_count())
            .unwrap_or(0);
        ui.horizontal(|ui| {
            if self.code_is_python() {
                ui.label(&self.lsp_status);
                if diag_count > 0 {
                    ui.label(format!("diagnostics: {diag_count}"));
                }
                if !self.lsp_hint.is_empty() {
                    ui.monospace(&self.lsp_hint);
                }
            } else {
                let name = self.code_file_name().unwrap_or("no file open");
                ui.label(format!("text: {name}"));
            }
        });
    }

    fn draw_code_scroll_area(&mut self, ui: &mut egui::Ui) {
        let gutter_messages = self.collect_gutter_marks();
        let line_count = self.code_text.split('\n').count().max(1);
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
        let strip_w = gutter_strip_width(ui, line_count);
        let min_rows = (ui.available_size().y / row_h) as usize;

        egui::ScrollArea::vertical()
            .id_salt("code-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    self.draw_line_gutter(ui, line_count, row_h, strip_w, &gutter_messages);
                    self.draw_code_text_edit(ui, line_count, min_rows);
                });
            });
    }

    fn draw_code_text_edit(&mut self, ui: &mut egui::Ui, line_count: usize, min_rows: usize) {
        let ext = self.code_extension().unwrap_or_default();
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap_width: f32| {
            crate::highlight::layout(ui, text.as_str(), &ext)
        };
        let edit_id = Self::code_editor_id();
        let before_len = self.code_text.len();
        self.process_completion_navigation(ui.ctx(), edit_id);
        let completion_accept = self.consume_completion_accept(ui.ctx(), edit_id);
        self.dismiss_completion_on_escape(ui.ctx(), edit_id);

        let output = egui::TextEdit::multiline(&mut self.code_text)
            .code_editor()
            .id(edit_id)
            .desired_rows((line_count + 1).max(min_rows))
            .desired_width(ui.available_size().x)
            .layouter(&mut layouter)
            .show(ui);

        self.record_galley_row_tops(&output, line_count);
        let cursor_offset =
            Self::editor_cursor_byte_offset(&self.code_text, ui.ctx(), output.response.id);
        self.handle_editor_events(ui, &output.response, before_len, cursor_offset);
        if completion_accept {
            self.accept_completion(ui.ctx(), cursor_offset);
        }
        self.show_completion_popup(ui, cursor_offset, completion::cursor_popup_anchor(&output));
    }

    fn collect_gutter_marks(&self) -> HashMap<usize, String> {
        let mut marks = ops::gutter_marks(&self.current_file_errors());
        marks.extend(self.lsp_marks());
        marks.sort();
        marks.dedup();
        marks.into_iter().collect()
    }

    fn draw_line_gutter(
        &mut self,
        ui: &mut egui::Ui,
        line_count: usize,
        row_h: f32,
        strip_w: f32,
        messages: &HashMap<usize, String>,
    ) {
        let font_id = egui::TextStyle::Monospace.resolve(ui.style());
        let has_measured_row_tops = self.code_row_tops.len() == line_count;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.draw_gutter_top_padding(ui, has_measured_row_tops);
            for (idx, line_num) in (1..=line_count).enumerate() {
                let height = if has_measured_row_tops {
                    self.measured_row_height(idx, row_h)
                } else {
                    row_h
                };
                self.draw_gutter_row(
                    ui,
                    line_num,
                    strip_w,
                    height,
                    &font_id,
                    messages.get(&line_num),
                );
            }
        });
    }

    fn draw_gutter_top_padding(&self, ui: &mut egui::Ui, has_measured_row_tops: bool) {
        if has_measured_row_tops {
            let top = self.code_galley_dy + self.code_row_tops[0];
            if top > 0.0 {
                ui.add_space(top);
            }
        } else {
            ui.add_space(2.0);
        }
    }

    fn draw_gutter_row(
        &mut self,
        ui: &mut egui::Ui,
        line_num: usize,
        strip_w: f32,
        height: f32,
        font_id: &egui::FontId,
        message: Option<&String>,
    ) {
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(strip_w, height), egui::Sense::click());
        let color = if message.is_some() {
            egui::Color32::YELLOW
        } else {
            crate::theme::FAINT
        };
        ui.painter().text(
            egui::pos2(rect.right() - 4.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            line_num.to_string(),
            font_id.clone(),
            color,
        );
        let hovered = resp.hovered();
        let clicked = resp.clicked();
        if let Some(msg) = message {
            resp.on_hover_text(msg.as_str());
        }
        if hovered {
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if clicked {
            self.jump_to_line(ui.ctx(), line_num);
            ui.scroll_to_rect(rect, None);
        }
    }

    fn measured_row_height(&self, idx: usize, fallback: f32) -> f32 {
        let tops = &self.code_row_tops;
        if idx + 1 < tops.len() {
            tops[idx + 1] - tops[idx]
        } else if tops.len() >= 2 {
            tops[tops.len() - 1] - tops[tops.len() - 2]
        } else {
            fallback
        }
    }

    fn record_galley_row_tops(
        &mut self,
        output: &egui::text_edit::TextEditOutput,
        line_count: usize,
    ) {
        if output.galley.rows.len() == line_count && !output.galley.rows.is_empty() {
            self.code_row_tops.clear();
            self.code_row_tops
                .extend(output.galley.rows.iter().map(|r| r.pos.y));
            self.code_galley_dy = output.galley_pos.y - output.response.rect.top();
        }
    }

    pub(super) fn handle_editor_events(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        before_len: usize,
        cursor_offset: Option<usize>,
    ) {
        if resp.changed() {
            self.handle_text_change_events(before_len, cursor_offset);
        }
        if resp.has_focus() {
            self.handle_editor_shortcuts(ui, cursor_offset);
        }
    }

    fn handle_text_change_events(&mut self, before_len: usize, cursor_offset: Option<usize>) {
        let grew = self.code_text.len() > before_len;
        let last = cursor_offset.and_then(|off| self.code_text[..off].chars().next_back());
        let is_word = matches!(last, Some(c) if c.is_alphanumeric() || c == '_');
        let open_paren_offset = cursor_offset.filter(|&off| self.code_text[..off].ends_with('('));
        self.code_changed(open_paren_offset);
        if grew {
            if last == Some('.') || is_word {
                self.request_completion_at(cursor_offset);
            } else {
                self.close_completion();
            }
        }
    }

    fn handle_editor_shortcuts(&mut self, ui: &egui::Ui, cursor_offset: Option<usize>) {
        let ctrl_pressed = |key| {
            ui.ctx()
                .input(|i| i.modifiers.command && i.key_pressed(key))
        };
        if ctrl_pressed(egui::Key::Space) {
            self.request_completion_at(cursor_offset);
        } else if ctrl_pressed(egui::Key::H) {
            self.request_hover_at(cursor_offset);
        }
    }
}

fn path_extension_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

fn gutter_strip_width(ui: &mut egui::Ui, line_count: usize) -> f32 {
    let font_id = egui::TextStyle::Monospace.resolve(ui.style());
    let digits = line_count.to_string().len().max(2);
    ui.fonts_mut(|fonts| {
        let sample = fonts.layout_no_wrap("8".repeat(digits), font_id, egui::Color32::WHITE);
        sample.size().x + 10.0
    })
}
