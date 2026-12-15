// SPDX-License-Identifier: MIT OR Apache-2.0
//! Autocomplete popup rendering, prefix filtering, keyboard navigation, and acceptance.

use eframe::egui;

use super::super::EditorApp;

impl EditorApp {
    pub(in super::super) fn close_completion(&mut self) {
        self.lsp_completion_open = false;
        self.lsp_completion_pending.clear();
        self.lsp_completion_selected = 0;
    }

    pub(in super::super) fn completion_filtered(&self, cursor_byte: usize) -> Vec<usize> {
        let trigger_offset = self
            .code_text
            .floor_char_boundary(self.lsp_completion_offset);
        let cursor = self.code_text.floor_char_boundary(cursor_byte);
        let typed_prefix = self.code_text[trigger_offset.min(cursor)..cursor].to_lowercase();
        self.lsp_completions
            .iter()
            .enumerate()
            .filter(|(_, item)| item.label.to_lowercase().starts_with(&typed_prefix))
            .map(|(i, _)| i)
            .collect()
    }

    pub(in super::super) fn accept_completion(
        &mut self,
        ctx: &egui::Context,
        cursor_offset: Option<usize>,
    ) {
        let Some(cursor) = cursor_offset else { return };
        let cursor = self.code_text.floor_char_boundary(cursor);
        let label = self
            .completion_filtered(cursor)
            .get(self.lsp_completion_selected)
            .copied()
            .and_then(|i| self.lsp_completions.get(i))
            .map(|item| item.label.clone());
        let Some(label) = label else { return };
        let range = super::text::word_byte_range(&self.code_text, cursor);
        let start = range.start;
        self.code_text.replace_range(range, &label);
        let index = self.code_text[..start + label.len()].chars().count();
        Self::store_code_cursor(ctx, index);
        self.code_changed(None);
        self.close_completion();
    }

    pub(in super::super) fn show_completion_popup(
        &mut self,
        ui: &mut egui::Ui,
        cursor_offset: Option<usize>,
        anchor: Option<egui::Pos2>,
    ) {
        if !self.lsp_completion_open {
            return;
        }
        if self.lsp_completions.is_empty() {
            self.close_completion();
            return;
        }
        let Some(cursor) = cursor_offset else {
            self.close_completion();
            return;
        };
        let cursor = self.code_text.floor_char_boundary(cursor);
        let word_start = super::text::word_start_before(&self.code_text, cursor);
        if word_start > self.lsp_completion_offset || self.lsp_completion_offset > cursor {
            self.close_completion();
            return;
        }
        let shown = self.completion_filtered(cursor);
        if shown.is_empty() {
            return;
        }
        self.lsp_completion_selected = self.lsp_completion_selected.min(shown.len() - 1);
        let Some(anchor) = anchor else {
            self.close_completion();
            return;
        };
        if let Some(row) = self.draw_completion_window(ui, &shown, anchor) {
            self.lsp_completion_selected = row;
            self.accept_completion(ui.ctx(), cursor_offset);
        }
    }

    pub(in super::super) fn process_completion_navigation(
        &mut self,
        ctx: &egui::Context,
        edit_id: egui::Id,
    ) {
        let Some(matches) = self.focused_completion_match_count(ctx, edit_id) else {
            return;
        };
        ctx.input_mut(|i| {
            if !i.modifiers.is_none() || matches == 0 {
                return;
            }
            if i.key_pressed(egui::Key::ArrowDown) {
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                self.lsp_completion_selected = (self.lsp_completion_selected + 1) % matches;
            } else if i.key_pressed(egui::Key::ArrowUp) {
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
                self.lsp_completion_selected = self
                    .lsp_completion_selected
                    .checked_sub(1)
                    .unwrap_or(matches - 1);
            }
        });
    }

    pub(in super::super) fn consume_completion_accept(
        &self,
        ctx: &egui::Context,
        edit_id: egui::Id,
    ) -> bool {
        let Some(matches) = self.focused_completion_match_count(ctx, edit_id) else {
            return false;
        };
        if matches == 0 {
            return false;
        }
        ctx.input_mut(|i| {
            i.modifiers.is_none()
                && i.key_pressed(egui::Key::Enter)
                && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        })
    }

    pub(in super::super) fn dismiss_completion_on_escape(
        &mut self,
        ctx: &egui::Context,
        edit_id: egui::Id,
    ) {
        if !self.lsp_completion_open {
            return;
        }
        let escaped = ctx.input_mut(|i| {
            i.modifiers.is_none()
                && i.key_pressed(egui::Key::Escape)
                && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        if escaped {
            self.close_completion();
            Self::request_focus(ctx, edit_id);
        }
    }

    fn focused_completion_match_count(
        &self,
        ctx: &egui::Context,
        edit_id: egui::Id,
    ) -> Option<usize> {
        if !self.lsp_completion_open || ctx.memory(|m| m.focused()) != Some(edit_id) {
            return None;
        }
        let cursor = Self::editor_cursor_byte_offset(&self.code_text, ctx, edit_id)?;
        Some(self.completion_filtered(cursor).len())
    }

    fn draw_completion_window(
        &self,
        ui: &mut egui::Ui,
        shown: &[usize],
        anchor: egui::Pos2,
    ) -> Option<usize> {
        let mut pick = None;
        egui::Window::new("LSP completions")
            .fixed_pos(anchor)
            .constrain(true)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .show(ui, |ui| {
                ui.set_max_height(220.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (row, &i) in shown.iter().enumerate() {
                        let item = &self.lsp_completions[i];
                        let selected = row == self.lsp_completion_selected;
                        let resp = ui
                            .horizontal(|ui| {
                                let r = ui.selectable_label(selected, &item.label);
                                if !item.detail.is_empty() && (selected || r.hovered()) {
                                    ui.colored_label(crate::theme::FAINT, &item.detail);
                                }
                                r
                            })
                            .inner;
                        if selected {
                            ui.scroll_to_rect(resp.rect, None);
                        }
                        if resp.clicked() {
                            pick = Some(row);
                        }
                    }
                });
            });
        pick
    }
}

pub(super) fn cursor_popup_anchor(output: &egui::text_edit::TextEditOutput) -> Option<egui::Pos2> {
    output.cursor_range.map(|range| {
        output.galley_pos
            + output
                .galley
                .pos_from_cursor(range.primary)
                .left_bottom()
                .to_vec2()
            + egui::vec2(0.0, 4.0)
    })
}
