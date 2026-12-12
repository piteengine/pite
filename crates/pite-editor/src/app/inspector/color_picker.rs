// SPDX-License-Identifier: MIT OR Apache-2.0
use eframe::egui;
use egui_phosphor::regular;

pub(super) fn parse_hex_color(hex: &str) -> Option<egui::Color32> {
    let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    let r = u8::from_str_radix(s.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(s.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(s.get(4..6)?, 16).ok()?;
    let a = if s.len() >= 8 {
        u8::from_str_radix(s.get(6..8)?, 16).ok()?
    } else {
        255
    };
    Some(egui::Color32::from_rgba_unmultiplied(r, g, b, a))
}

pub(super) fn format_hex_color(c: egui::Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a)
}

pub(super) fn contrast_color(c: egui::Color32) -> egui::Color32 {
    let lum = 0.299 * (c.r() as f32) + 0.587 * (c.g() as f32) + 0.114 * (c.b() as f32);
    if lum > 140.0 {
        egui::Color32::BLACK
    } else {
        egui::Color32::WHITE
    }
}

pub(super) fn render_color_picker_popup(ui: &mut egui::Ui, c: &mut egui::Color32) -> bool {
    let mut changed = false;
    let mut hsva = egui::ecolor::Hsva::from_srgba_unmultiplied(c.to_array());

    let picker_w = 210.0;
    ui.set_width(picker_w);
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);

    // 1. 2D Saturation / Value Canvas
    let (sv_rect, sv_resp) =
        ui.allocate_exact_size(egui::vec2(picker_w, 130.0), egui::Sense::click_and_drag());
    if let Some(mpos) = sv_resp.interact_pointer_pos() {
        hsva.s = ((mpos.x - sv_rect.left()) / sv_rect.width()).clamp(0.0, 1.0);
        hsva.v = (1.0 - (mpos.y - sv_rect.top()) / sv_rect.height()).clamp(0.0, 1.0);
        *c = egui::Color32::from(hsva);
        changed = true;
    }

    if ui.is_rect_visible(sv_rect) {
        let mut mesh = egui::Mesh::default();
        let c_pure = egui::Color32::from(egui::ecolor::Hsva::new(hsva.h, 1.0, 1.0, 1.0));
        mesh.colored_vertex(sv_rect.left_top(), egui::Color32::WHITE);
        mesh.colored_vertex(sv_rect.right_top(), c_pure);
        mesh.colored_vertex(sv_rect.left_bottom(), egui::Color32::BLACK);
        mesh.colored_vertex(sv_rect.right_bottom(), egui::Color32::BLACK);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(mesh);
        ui.painter().rect_stroke(
            sv_rect,
            2.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(50, 60, 70)),
            egui::StrokeKind::Inside,
        );

        let handle_pos = egui::pos2(
            sv_rect.left() + hsva.s * sv_rect.width(),
            sv_rect.top() + (1.0 - hsva.v) * sv_rect.height(),
        );
        ui.painter().circle(
            handle_pos,
            4.0,
            *c,
            egui::Stroke::new(1.5, contrast_color(*c)),
        );
    }

    ui.add_space(2.0);

    // 2. 1D Hue Slider
    let (hue_rect, hue_resp) =
        ui.allocate_exact_size(egui::vec2(picker_w, 14.0), egui::Sense::click_and_drag());
    if let Some(mpos) = hue_resp.interact_pointer_pos() {
        hsva.h = ((mpos.x - hue_rect.left()) / hue_rect.width()).clamp(0.0, 1.0);
        *c = egui::Color32::from(hsva);
        changed = true;
    }

    if ui.is_rect_visible(hue_rect) {
        let mut hue_mesh = egui::Mesh::default();
        let stops = 6;
        for i in 0..=stops {
            let t = i as f32 / stops as f32;
            let x = hue_rect.left() + t * hue_rect.width();
            let col = egui::Color32::from(egui::ecolor::Hsva::new(t, 1.0, 1.0, 1.0));
            hue_mesh.colored_vertex(egui::pos2(x, hue_rect.top()), col);
            hue_mesh.colored_vertex(egui::pos2(x, hue_rect.bottom()), col);
            if i > 0 {
                let base = (i as u32 - 1) * 2;
                hue_mesh.add_triangle(base, base + 1, base + 2);
                hue_mesh.add_triangle(base + 1, base + 3, base + 2);
            }
        }
        ui.painter().add(hue_mesh);
        ui.painter().rect_stroke(
            hue_rect,
            2.0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(50, 60, 70)),
            egui::StrokeKind::Inside,
        );

        let indicator_x = hue_rect.left() + hsva.h * hue_rect.width();
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(indicator_x - 2.0, hue_rect.top() - 1.0),
                egui::vec2(4.0, hue_rect.height() + 2.0),
            ),
            1.0,
            egui::Color32::WHITE,
        );
    }

    ui.add_space(4.0);

    // 3. RGB values each in a row: 0-255 and 0-1 beside each other for each channel
    let [mut r, mut g, mut b, mut a] = c.to_srgba_unmultiplied();
    let channels = [
        ("R", &mut r, egui::Color32::from_rgb(235, 80, 80)),
        ("G", &mut g, egui::Color32::from_rgb(80, 205, 80)),
        ("B", &mut b, egui::Color32::from_rgb(80, 145, 235)),
        ("A", &mut a, egui::Color32::from_rgb(180, 180, 180)),
    ];

    for (name, val, color) in channels {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
            ui.add_sized(
                [14.0, 18.0],
                egui::Label::new(egui::RichText::new(name).color(color).strong().size(12.0)),
            );

            let mut int_val = *val as i64;
            if ui
                .add(
                    egui::DragValue::new(&mut int_val)
                        .range(0..=255)
                        .speed(1.0)
                        .min_size(egui::vec2(85.0, 18.0)),
                )
                .changed()
            {
                *val = int_val.clamp(0, 255) as u8;
                changed = true;
            }

            let mut float_val = (*val as f64) / 255.0;
            if ui
                .add(
                    egui::DragValue::new(&mut float_val)
                        .range(0.0..=1.0)
                        .speed(0.01)
                        .max_decimals(3)
                        .min_size(egui::vec2(95.0, 18.0)),
                )
                .changed()
            {
                *val = (float_val.clamp(0.0, 1.0) * 255.0).round() as u8;
                changed = true;
            }
        });
    }

    if changed {
        *c = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
    }

    ui.add_space(2.0);

    // 4. Color Hex Code Line Edit with select-on-focus
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
        ui.add_sized(
            [30.0, 18.0],
            egui::Label::new(
                egui::RichText::new("Hex")
                    .color(crate::theme::FAINT)
                    .size(12.0),
            ),
        );
        let mut hex_str = format_hex_color(*c);
        let hex_resp = ui.add(egui::TextEdit::singleline(&mut hex_str).desired_width(125.0));
        if hex_resp.gained_focus() {
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), hex_resp.id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(
                    &hex_str,
                )));
            state.store(ui.ctx(), hex_resp.id);
        }
        if hex_resp.changed() {
            if let Some(parsed) = parse_hex_color(&hex_str) {
                *c = parsed;
                changed = true;
            }
        }

        let copy_btn = egui::Button::new(
            egui::RichText::new(regular::COPY)
                .size(12.0)
                .color(crate::theme::FAINT),
        )
        .frame(false);
        if ui.add(copy_btn).on_hover_text("Copy Hex").clicked() {
            ui.ctx().copy_text(hex_str);
        }
    });

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_hex_parse_and_format() {
        assert_eq!(
            parse_hex_color("#0b9387"),
            Some(egui::Color32::from_rgb(11, 147, 135))
        );
        assert_eq!(
            parse_hex_color("#0b9387ff"),
            Some(egui::Color32::from_rgb(11, 147, 135))
        );
        assert_eq!(
            format_hex_color(egui::Color32::from_rgb(11, 147, 135)),
            "#0b9387ff"
        );
        assert_eq!(parse_hex_color("invalid"), None);
        // 8-digit round-trip preserves alpha.
        let semi = parse_hex_color("#ff000080").unwrap();
        assert_eq!(format_hex_color(semi), "#ff000080");
    }
}
