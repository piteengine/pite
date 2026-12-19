// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tab bar rendering, drag-and-drop interactions, and mini dock-slot picker.

use std::collections::HashMap;

use eframe::egui;
use egui_phosphor::regular;

use super::super::{apply_menu_text_style, EditorApp};
use super::layout::{DockSlot, DockTab, DockTabDndPayload};
use super::DockAction;

pub(super) struct SlotTabBarCtx<'a> {
    pub(super) slot: DockSlot,
    pub(super) tabs: &'a [DockTab],
    pub(super) active_idx: usize,
    pub(super) is_bottom_collapsed: bool,
    pub(super) plugin_titles: &'a HashMap<String, String>,
}

pub(super) struct TabItem<'a> {
    pub(super) resp: &'a egui::Response,
    pub(super) tab: &'a DockTab,
    pub(super) slot: DockSlot,
    pub(super) idx: usize,
    pub(super) plugin_titles: &'a HashMap<String, String>,
}

impl EditorApp {
    /// Draw a borderless underline tab button matching dock panel tab styling.
    pub(crate) fn draw_underline_tab(ui: &mut egui::Ui, selected: bool, label: &str) -> bool {
        let color = if selected {
            crate::theme::TEXT
        } else {
            crate::theme::FAINT
        };
        let mut text = egui::RichText::new(label).size(13.0).color(color);
        if selected {
            text = text.strong();
        }
        let resp = ui.add(
            egui::Button::new(text)
                .frame(false)
                .min_size(egui::vec2(0.0, 24.0)),
        );
        if selected {
            let r = resp.rect;
            ui.painter().line_segment(
                [
                    egui::Pos2::new(r.left(), r.bottom() - 1.0),
                    egui::Pos2::new(r.right(), r.bottom() - 1.0),
                ],
                egui::Stroke::new(2.0, crate::theme::ACCENT),
            );
        }
        resp.clicked()
    }

    pub(super) fn show_dock_slot(
        &mut self,
        ui: &mut egui::Ui,
        slot: DockSlot,
        plugin_titles: &HashMap<String, String>,
        actions: &mut Vec<DockAction>,
    ) {
        let tabs = self.dock_layout.slot_tabs(slot).to_vec();
        if tabs.is_empty() {
            return;
        }
        let active_idx = self.dock_layout.active[slot.index()].min(tabs.len() - 1);
        let active_tab = tabs[active_idx].clone();
        let is_bottom_collapsed = slot == DockSlot::Bottom && self.dock_layout.bottom_collapsed;

        if slot == DockSlot::Bottom && !is_bottom_collapsed {
            egui::Panel::bottom("dock_bottom_tab_bar")
                .exact_size(26.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    self.show_slot_tab_bar(
                        ui,
                        &SlotTabBarCtx {
                            slot,
                            tabs: &tabs,
                            active_idx,
                            is_bottom_collapsed,
                            plugin_titles,
                        },
                        actions,
                    );
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    self.show_tab_body(ui, &active_tab, slot);
                });
            return;
        }

        self.show_slot_tab_bar(
            ui,
            &SlotTabBarCtx {
                slot,
                tabs: &tabs,
                active_idx,
                is_bottom_collapsed,
                plugin_titles,
            },
            actions,
        );
        if !is_bottom_collapsed {
            self.show_tab_body(ui, &active_tab, slot);
        }
    }

    fn show_slot_tab_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &SlotTabBarCtx<'_>,
        actions: &mut Vec<DockAction>,
    ) {
        let SlotTabBarCtx {
            slot,
            tabs,
            active_idx,
            is_bottom_collapsed,
            plugin_titles,
        } = *ctx;
        let active_tab = &tabs[active_idx];
        ui.horizontal(|ui| {
            for (idx, tab) in tabs.iter().enumerate() {
                let is_active = idx == active_idx && !is_bottom_collapsed;
                let color = if is_active {
                    crate::theme::TEXT
                } else {
                    crate::theme::FAINT
                };
                let label = format!("{} {}", tab.icon(), tab.title(plugin_titles));
                let mut text = egui::RichText::new(label).size(14.0).color(color);
                if is_active {
                    text = text.strong();
                }
                let resp = ui.add(
                    egui::Button::new(text)
                        .frame(false)
                        .min_size(egui::vec2(0.0, 26.0))
                        .sense(egui::Sense::click_and_drag()),
                );
                if is_active && slot != DockSlot::Center {
                    let r = resp.rect;
                    let y = if slot == DockSlot::Bottom {
                        r.top() + 1.0
                    } else {
                        r.bottom() - 1.0
                    };
                    ui.painter().line_segment(
                        [egui::Pos2::new(r.left(), y), egui::Pos2::new(r.right(), y)],
                        egui::Stroke::new(2.0, crate::theme::ACCENT),
                    );
                }
                self.handle_tab_interactions(
                    ui,
                    TabItem {
                        resp: &resp,
                        tab,
                        slot,
                        idx,
                        plugin_titles,
                    },
                    actions,
                );
                if resp.clicked() {
                    actions.push(DockAction::Select(slot, idx));
                }
            }

            self.handle_tab_bar_drop_tail(ui, slot, actions);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if slot == DockSlot::Bottom {
                    let caret = if is_bottom_collapsed {
                        regular::CARET_UP
                    } else {
                        regular::CARET_DOWN
                    };
                    let tip = if is_bottom_collapsed {
                        "Expand bottom panel"
                    } else {
                        "Collapse bottom panel"
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(caret).color(crate::theme::FAINT),
                            )
                            .frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        actions.push(DockAction::ToggleBottomCollapse);
                    }
                    let (expand_icon, expand_tip) = if self.dock_layout.bottom_expanded {
                        (regular::ARROWS_IN_SIMPLE, "Restore bottom panel")
                    } else {
                        (regular::ARROWS_OUT_SIMPLE, "Expand bottom panel")
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(expand_icon).color(crate::theme::FAINT),
                            )
                            .frame(false),
                        )
                        .on_hover_text(expand_tip)
                        .clicked()
                    {
                        actions.push(DockAction::ToggleBottomExpand);
                    }
                }
                if !is_bottom_collapsed {
                    self.show_tab_header_actions(ui, active_tab);
                }
            });
        });
    }

    pub(super) fn handle_tab_interactions(
        &self,
        ui: &egui::Ui,
        item: TabItem<'_>,
        actions: &mut Vec<DockAction>,
    ) {
        let TabItem {
            resp,
            tab,
            slot,
            idx,
            plugin_titles,
        } = item;
        if resp.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), DockTabDndPayload { tab: tab.clone() });
        }
        if let Some(payload) = egui::DragAndDrop::payload::<DockTabDndPayload>(ui.ctx()) {
            if &payload.tab != tab && resp.contains_pointer() {
                let r = resp.rect;
                ui.painter().line_segment(
                    [
                        egui::Pos2::new(r.left(), r.top()),
                        egui::Pos2::new(r.left(), r.bottom()),
                    ],
                    egui::Stroke::new(2.0, crate::theme::ACCENT),
                );
            }
        }
        if let Some(payload) = resp.dnd_release_payload::<DockTabDndPayload>() {
            if &payload.tab != tab {
                actions.push(DockAction::Move(payload.tab.clone(), slot, Some(idx)));
            }
        }
        resp.context_menu(|ui| {
            apply_menu_text_style(ui);
            ui.label(
                egui::RichText::new(format!("Move {}", tab.title(plugin_titles)))
                    .small()
                    .color(crate::theme::FAINT),
            );
            if let Some(target) = draw_dock_picker(ui, Some(slot)) {
                actions.push(DockAction::Move(tab.clone(), target, None));
                ui.close();
            }
            ui.separator();
            if ui
                .button(format!("{} Make Floating", regular::ARROW_SQUARE_OUT))
                .clicked()
            {
                actions.push(DockAction::Float(tab.clone()));
                ui.close();
            }
        });
    }

    fn handle_tab_bar_drop_tail(
        &self,
        ui: &mut egui::Ui,
        slot: DockSlot,
        actions: &mut Vec<DockAction>,
    ) {
        let Some(payload) = egui::DragAndDrop::payload::<DockTabDndPayload>(ui.ctx()) else {
            return;
        };
        let avail_w = (ui.available_width() - 76.0).max(0.0);
        if avail_w < 16.0 {
            return;
        }
        let tail_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(avail_w, 26.0));
        if ui.rect_contains_pointer(tail_rect) {
            ui.painter().line_segment(
                [
                    egui::Pos2::new(tail_rect.left() + 2.0, tail_rect.top() + 2.0),
                    egui::Pos2::new(tail_rect.left() + 2.0, tail_rect.bottom() - 2.0),
                ],
                egui::Stroke::new(2.0, crate::theme::ACCENT),
            );
            if ui.input(|i| i.pointer.any_released()) {
                actions.push(DockAction::Move(payload.tab.clone(), slot, None));
            }
        }
    }

    pub(super) fn show_dock_tab_drag_preview(
        &self,
        ctx: &egui::Context,
        plugin_titles: &HashMap<String, String>,
    ) {
        let Some(payload) = egui::DragAndDrop::payload::<DockTabDndPayload>(ctx) else {
            return;
        };
        let Some(pos) = ctx.pointer_latest_pos() else {
            return;
        };
        egui::Area::new(egui::Id::unique("dock_tab_drag_preview"))
            .fixed_pos(pos + egui::vec2(12.0, 12.0))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(crate::theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, crate::theme::ACCENT))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                payload.tab.icon(),
                                payload.tab.title(plugin_titles)
                            ))
                            .size(13.0)
                            .color(crate::theme::TEXT),
                        );
                    });
            });
    }
}

/// Godot-style mini 2D dock-slot picker:
/// ```text
/// [ LT ] [        ] [ RT ]
/// [ LB ] [ Center ] [ RB ]
/// [        Bottom        ]
/// ```
pub(super) fn draw_dock_picker(ui: &mut egui::Ui, current: Option<DockSlot>) -> Option<DockSlot> {
    let mut picked = None;
    let col_w = 42.0;
    let center_w = 56.0;
    let half_h = 22.0;
    let gap = 3.0;
    let bottom_h = 20.0;
    let total_w = col_w * 2.0 + center_w + gap * 2.0;

    let mut slot_btn = |ui: &mut egui::Ui, slot: DockSlot, size: egui::Vec2, text: &str| {
        let is_current = current == Some(slot);
        let btn = egui::Button::new(egui::RichText::new(text).small()).selected(is_current);
        let resp = ui
            .add_enabled_ui(!is_current, |ui| ui.add_sized(size, btn))
            .inner
            .on_hover_text(slot.label());
        if resp.clicked() {
            picked = Some(slot);
        }
    };

    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            slot_btn(ui, DockSlot::LeftTop, egui::vec2(col_w, half_h), "LT");
            slot_btn(ui, DockSlot::LeftBottom, egui::vec2(col_w, half_h), "LB");
        });
        slot_btn(
            ui,
            DockSlot::Center,
            egui::vec2(center_w, half_h * 2.0 + gap),
            "Center",
        );
        ui.vertical(|ui| {
            slot_btn(ui, DockSlot::RightTop, egui::vec2(col_w, half_h), "RT");
            slot_btn(ui, DockSlot::RightBottom, egui::vec2(col_w, half_h), "RB");
        });
    });
    slot_btn(
        ui,
        DockSlot::Bottom,
        egui::vec2(total_w, bottom_h),
        "Bottom",
    );
    picked
}
