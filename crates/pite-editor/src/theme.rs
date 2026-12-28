// SPDX-License-Identifier: MIT OR Apache-2.0
//! Editor visual theme, color palette, and typography configurations.

use eframe::egui;

pub(crate) const CORNER_RADIUS: f32 = 4.0;
pub(crate) const ACCENT: egui::Color32 = egui::Color32::from_rgb(11, 147, 135);
pub(crate) const BG: egui::Color32 = egui::Color32::from_rgb(11, 14, 17);
pub(crate) const PANEL: egui::Color32 = egui::Color32::from_rgb(20, 24, 29);
pub(crate) const PANEL_STROKE: egui::Color32 = egui::Color32::from_rgb(42, 49, 56);
pub(crate) const TEXT: egui::Color32 = egui::Color32::from_rgb(230, 233, 236);
pub(crate) const FAINT: egui::Color32 = egui::Color32::from_rgb(154, 163, 173);
const INACTIVE: egui::Color32 = egui::Color32::from_rgb(23, 28, 34);
const HOVERED: egui::Color32 = egui::Color32::from_rgb(31, 38, 46);
pub(crate) const SELECTED_ROW: egui::Color32 = egui::Color32::from_rgb(46, 54, 66);
const ACTIVE: egui::Color32 = egui::Color32::from_rgb(30, 58, 53);
const TOGGLE_ON_BG: egui::Color32 = egui::Color32::from_rgb(18, 48, 44);
pub(crate) const TOGGLE_HEIGHT: f32 = 22.0;

pub(crate) fn check_box(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    let box_size = 16.0;
    let gap = 7.0;
    let text = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        TEXT,
    );
    let total_size = egui::vec2(box_size + gap + text.size().x, box_size.max(text.size().y));
    let (rect, mut response) = ui.allocate_exact_size(total_size, egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let box_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + box_size * 0.5, rect.center().y),
            egui::vec2(box_size, box_size),
        );
        let hovered = response.hovered();
        let (fill, stroke) = if *value {
            (ACCENT, egui::Stroke::new(1.0, ACCENT))
        } else if hovered {
            (HOVERED, egui::Stroke::new(1.0, FAINT))
        } else {
            (INACTIVE, egui::Stroke::new(1.0, PANEL_STROKE))
        };
        let painter = ui.painter();
        painter.rect(
            box_rect,
            CORNER_RADIUS,
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        if *value {
            let tick = egui::Stroke::new(1.8, TEXT);
            let p1 = egui::pos2(box_rect.left() + 3.8, box_rect.center().y + 0.2);
            let p2 = egui::pos2(box_rect.left() + 6.8, box_rect.bottom() - 4.0);
            let p3 = egui::pos2(box_rect.right() - 3.6, box_rect.top() + 4.4);
            painter.line_segment([p1, p2], tick);
            painter.line_segment([p2, p3], tick);
        }
        let text_pos = egui::pos2(
            rect.left() + box_size + gap,
            rect.center().y - text.size().y * 0.5,
        );
        painter.galley(text_pos, text, TEXT);
    }

    response
}

pub(crate) fn bool_pill(ui: &mut egui::Ui, current: bool, width: f32) -> bool {
    let label = if current { "On" } else { "Off" };
    let text = format!("{} {label}", toggle_icon(current));
    ui.add_sized(
        egui::vec2(width, TOGGLE_HEIGHT),
        toggle_button(current, text),
    )
    .clicked()
}

fn toggle_icon(active: bool) -> &'static str {
    if active {
        egui_phosphor::regular::CHECK
    } else {
        egui_phosphor::regular::X
    }
}

fn toggle_button(active: bool, text: String) -> egui::Button<'static> {
    let (fg, bg, stroke) = if active {
        (ACCENT, TOGGLE_ON_BG, egui::Stroke::new(1.0, ACCENT))
    } else {
        (FAINT, INACTIVE, egui::Stroke::new(1.0, PANEL_STROKE))
    };
    egui::Button::new(egui::RichText::new(text).size(12.0).color(fg))
        .fill(bg)
        .stroke(stroke)
        .min_size(egui::vec2(0.0, TOGGLE_HEIGHT))
}

/// Applies the canonical Pite dark theme, custom fonts, and styling rules to an `egui` context.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals(visuals());
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.indent = 20.0;
        style.spacing.scroll.bar_width = 10.0;
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(15.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(15.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(20.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::new(14.0, egui::FontFamily::Monospace),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(12.0, egui::FontFamily::Proportional),
        );
    });
}

fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_string(),
        egui::FontData::from_static(pite_render::text::FONT_BYTES).into(),
    );
    fonts.font_data.insert(
        "JetBrainsMono".to_string(),
        egui::FontData::from_static(include_bytes!("../fonts/JetBrainsMono-Regular.ttf")).into(),
    );
    fonts
        .families
        .insert(egui::FontFamily::Proportional, vec!["Inter".to_string()]);
    fonts.families.insert(
        egui::FontFamily::Monospace,
        vec!["JetBrainsMono".to_string()],
    );
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    if let Some(mono_keys) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        let at = mono_keys.len().min(1);
        mono_keys.insert(at, "phosphor".into());
    }
    fonts
}

fn widget(fill: egui::Color32) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: egui::Stroke::new(1.0_f32, PANEL_STROKE),
        fg_stroke: egui::Stroke::new(1.0_f32, TEXT),
        corner_radius: CORNER_RADIUS.into(),
        expansion: 0.0,
    }
}

fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(FAINT);
    visuals.faint_bg_color = PANEL;
    visuals.extreme_bg_color = BG;
    visuals.code_bg_color = BG;
    visuals.window_fill = PANEL;
    visuals.panel_fill = PANEL;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, PANEL_STROKE);
    visuals.hyperlink_color = ACCENT;
    // Selection = palette `dark` fill with near-white glyphs (simulated 7.9;
    // the allow-listed `dark -> white` pair). Solid `dark` beats the old
    // 20%-tint wash for region visibility while staying quieter than solid
    // primary; egui paints selected glyphs with `selection.stroke.color`.
    visuals.selection.bg_fill = egui::Color32::from_rgb(18, 77, 73);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive = widget(PANEL);
    visuals.widgets.inactive = widget(INACTIVE);
    visuals.widgets.hovered = widget(HOVERED);
    visuals.widgets.active = widget(ACTIVE);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open = widget(INACTIVE);
    visuals.window_corner_radius = CORNER_RADIUS.into();
    visuals.menu_corner_radius = CORNER_RADIUS.into();
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_applies_cleanly() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let style = ctx.global_style();
        assert!(style.visuals.dark_mode);
        assert_eq!(style.visuals.window_fill, PANEL);
        assert_eq!(style.text_styles[&egui::TextStyle::Body].size, 15.0);
        assert_eq!(style.visuals.selection.stroke.color, TEXT);
    }
}
