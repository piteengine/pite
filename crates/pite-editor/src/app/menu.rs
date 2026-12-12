// SPDX-License-Identifier: MIT OR Apache-2.0
//! Menu styling and separator-tracking helpers.

use eframe::egui;

/// Helper for menus to ensure separators appear only between non-empty sections,
/// avoiding double separators or trailing separators.
pub(crate) struct MenuSeparatorTracker<'a> {
    pub ui: &'a mut egui::Ui,
    pub(super) has_previous_items: bool,
    pub(super) needs_separator: bool,
}

pub(crate) fn apply_menu_text_style(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
    );
}

impl<'a> MenuSeparatorTracker<'a> {
    pub fn new(ui: &'a mut egui::Ui) -> Self {
        apply_menu_text_style(ui);
        Self {
            ui,
            has_previous_items: false,
            needs_separator: false,
        }
    }

    pub fn start_section(&mut self) {
        if self.has_previous_items {
            self.needs_separator = true;
        }
    }

    fn ensure_separator(&mut self) {
        if self.needs_separator {
            self.ui.separator();
            self.needs_separator = false;
        }
    }

    pub fn button(&mut self, text: impl Into<egui::WidgetText>) -> egui::Response {
        self.ensure_separator();
        self.has_previous_items = true;
        self.ui.button(text)
    }

    /// Add a menu item whose keyboard shortcut is shown greyed out and
    /// right-aligned.
    pub fn shortcut_button(
        &mut self,
        text: impl Into<egui::WidgetText>,
        shortcut: &str,
    ) -> egui::Response {
        self.ensure_separator();
        self.has_previous_items = true;
        self.ui.add(egui::Button::new(text).shortcut_text(shortcut))
    }

    /// Add a submenu button, keeping section separators consistent.
    pub fn menu_button<R>(
        &mut self,
        text: &str,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::Response {
        self.ensure_separator();
        self.has_previous_items = true;
        self.ui.menu_button(text, add_contents).response
    }

    pub fn add_enabled(&mut self, enabled: bool, widget: impl egui::Widget) -> egui::Response {
        self.ensure_separator();
        self.has_previous_items = true;
        self.ui.add_enabled(enabled, widget)
    }

    pub fn close(&mut self) {
        self.ui.close();
    }

    pub fn ctx(&self) -> &egui::Context {
        self.ui.ctx()
    }
}
