// SPDX-License-Identifier: MIT OR Apache-2.0
//! Godot-style dockable tab containers, floating panels, and layout persistence.

mod layout;
mod panels;
mod tabs;

use std::collections::HashMap;

use eframe::egui;

use super::{apply_menu_text_style, EditorApp, Tab};

pub(crate) use layout::{DockLayout, DockSlot, DockTab};

pub(super) enum DockAction {
    Select(DockSlot, usize),
    ToggleBottomCollapse,
    ToggleBottomExpand,
    Move(DockTab, DockSlot, Option<usize>),
    Float(DockTab),
    DockFloating(DockTab, Option<DockSlot>),
}

impl EditorApp {
    pub(super) fn switch_workspace_tab(&mut self, tab: Tab) {
        self.tab = tab;
        let dock_tab = match tab {
            Tab::Viewport => DockTab::Viewport,
            Tab::Code => DockTab::Code,
        };
        self.dock_layout.activate_tab(&dock_tab);
    }

    /// Reveal and focus the Atlas Editor, restoring its tab to the bottom dock
    /// if a saved layout no longer contains it.
    pub(super) fn focus_atlas_editor_tab(&mut self) {
        let tab = DockTab::AtlasEditor;
        if self.dock_layout.find_tab(&tab).is_none() {
            self.dock_layout.slots[DockSlot::Bottom.index()].push(tab.clone());
        }
        self.dock_layout.activate_tab(&tab);
    }

    /// Collapse the bottom dock when closing an editor tab docked there.
    pub(crate) fn collapse_dock_tab(&mut self, tab: &DockTab) {
        if matches!(self.dock_layout.find_tab(tab), Some((DockSlot::Bottom, _))) {
            self.dock_layout.bottom_collapsed = true;
            self.dock_layout.bottom_expanded = false;
            self.dock_layout.save();
        }
    }

    pub(super) fn show_top_center_tabs(&mut self, ui: &mut egui::Ui) {
        let plugin_tabs = self.editor_plugins.bottom_panel_tabs();
        let plugin_titles: HashMap<String, String> = plugin_tabs.into_iter().collect();
        let center_tabs = self.dock_layout.slot_tabs(DockSlot::Center).to_vec();
        let active_center_idx = self.dock_layout.active[DockSlot::Center.index()]
            .min(center_tabs.len().saturating_sub(1));

        let row_id = ui.scope_id().with("top_center_tabs_w");
        let last_w = ui.data(|d| d.get_temp::<f32>(row_id)).unwrap_or(160.0);
        let target_left = ui.max_rect().center().x - last_w * 0.5;
        let pad = (target_left - ui.cursor().left()).max(8.0);
        ui.add_space(pad);
        let start_x = ui.cursor().left();

        let mut actions: Vec<DockAction> = Vec::new();
        for (idx, tab) in center_tabs.iter().enumerate() {
            if idx > 0 {
                ui.add_space(14.0);
            }
            let active = idx == active_center_idx;
            let color = if active {
                crate::theme::ACCENT
            } else {
                crate::theme::FAINT
            };
            let label = format!("{} {}", tab.icon(), tab.title(&plugin_titles));
            let mut text = egui::RichText::new(label).color(color);
            if active {
                text = text.strong();
            }
            let resp = ui.add(
                egui::Button::new(text)
                    .frame(false)
                    .min_size(egui::vec2(0.0, 26.0))
                    .sense(egui::Sense::click_and_drag()),
            );
            self.handle_tab_interactions(
                ui,
                tabs::TabItem {
                    resp: &resp,
                    tab,
                    slot: DockSlot::Center,
                    idx,
                    plugin_titles: &plugin_titles,
                },
                &mut actions,
            );
            if resp.clicked() {
                actions.push(DockAction::Select(DockSlot::Center, idx));
            }
        }

        // Measure actual tabs width BEFORE any drag drop target so tabs never shift during drag.
        let tabs_w = (ui.cursor().left() - start_x - ui.spacing().item_spacing.x).max(0.0);
        ui.data_mut(|d| d.insert_temp(row_id, tabs_w));

        if let Some(payload) = egui::DragAndDrop::payload::<layout::DockTabDndPayload>(ui.ctx()) {
            let tail_left = ui.cursor().left() + 6.0;
            let tail_rect = egui::Rect::from_min_max(
                egui::Pos2::new(tail_left, ui.max_rect().top() + 2.0),
                egui::Pos2::new(
                    (tail_left + 48.0).min(ui.max_rect().right() - 72.0),
                    ui.max_rect().bottom() - 2.0,
                ),
            );
            if tail_rect.width() > 8.0 && ui.rect_contains_pointer(tail_rect) {
                ui.painter().line_segment(
                    [
                        egui::Pos2::new(tail_rect.left(), tail_rect.top()),
                        egui::Pos2::new(tail_rect.left(), tail_rect.bottom()),
                    ],
                    egui::Stroke::new(2.0, crate::theme::ACCENT),
                );
                if ui.input(|i| i.pointer.any_released()) {
                    actions.push(DockAction::Move(
                        payload.tab.clone(),
                        DockSlot::Center,
                        None,
                    ));
                }
            }
        }

        if !actions.is_empty() {
            self.apply_dock_actions(actions);
        }
    }

    pub(super) fn show_dock_workspace(&mut self, ui: &mut egui::Ui) {
        let plugin_tabs = self.editor_plugins.bottom_panel_tabs();
        self.dock_layout.sync_plugin_tabs(&plugin_tabs);
        let plugin_titles: HashMap<String, String> = plugin_tabs.into_iter().collect();

        let mut actions: Vec<DockAction> = Vec::new();

        // Left column: LeftTop + LeftBottom
        let has_lt = !self.dock_layout.slot_tabs(DockSlot::LeftTop).is_empty();
        let has_lb = !self.dock_layout.slot_tabs(DockSlot::LeftBottom).is_empty();
        if has_lt || has_lb {
            egui::Panel::left("dock_left")
                .default_size(250.0)
                .min_size(220.0)
                .max_size(420.0)
                .resizable(true)
                .show(ui, |ui| {
                    if has_lt && has_lb {
                        let top_h = (ui.available_height() * 0.52).max(140.0);
                        egui::Panel::top("dock_left_top")
                            .default_size(top_h)
                            .min_size(120.0)
                            .resizable(true)
                            .frame(egui::Frame::NONE)
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::LeftTop,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                                left: 0,
                                right: 0,
                                top: 6,
                                bottom: 0,
                            }))
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::LeftBottom,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                    } else if has_lt {
                        self.show_dock_slot(ui, DockSlot::LeftTop, &plugin_titles, &mut actions);
                    } else {
                        self.show_dock_slot(ui, DockSlot::LeftBottom, &plugin_titles, &mut actions);
                    }
                });
        }

        // Right column: RightTop + RightBottom
        let has_rt = !self.dock_layout.slot_tabs(DockSlot::RightTop).is_empty();
        let has_rb = !self.dock_layout.slot_tabs(DockSlot::RightBottom).is_empty();
        if has_rt || has_rb {
            let panel_id = ui.scope_id().with("dock_right");
            let resize_id = panel_id.with("__resize");
            let user_width_id = ui.make_persistent_id("inspector_user_width");
            let mut user_width = ui
                .data_mut(|d| d.get_temp::<f32>(user_width_id))
                .unwrap_or(350.0);
            if let Some(resize_resp) = ui.read_response(resize_id) {
                if resize_resp.dragged() || resize_resp.drag_stopped() {
                    if let Some(pointer) = resize_resp.interact_pointer_pos() {
                        user_width = (ui.max_rect().right() - pointer.x).clamp(310.0, 610.0);
                        ui.data_mut(|d| d.insert_temp(user_width_id, user_width));
                    }
                }
            }
            egui::Panel::right("dock_right")
                .exact_size(user_width)
                .resizable(true)
                .show(ui, |ui| {
                    if has_rt && has_rb {
                        let top_h = (ui.available_height() * 0.55).max(140.0);
                        egui::Panel::top("dock_right_top")
                            .default_size(top_h)
                            .min_size(120.0)
                            .resizable(true)
                            .frame(egui::Frame::NONE)
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::RightTop,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                                left: 0,
                                right: 0,
                                top: 6,
                                bottom: 0,
                            }))
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::RightBottom,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                    } else if has_rt {
                        self.show_dock_slot(ui, DockSlot::RightTop, &plugin_titles, &mut actions);
                    } else {
                        self.show_dock_slot(
                            ui,
                            DockSlot::RightBottom,
                            &plugin_titles,
                            &mut actions,
                        );
                    }
                });
        }

        // Bottom container (collapsible to its tab bar, or expandable to full center height)
        let has_bottom = !self.dock_layout.slot_tabs(DockSlot::Bottom).is_empty();
        if has_bottom && self.dock_layout.bottom_expanded && !self.dock_layout.bottom_collapsed {
            let bottom_frame = egui::Frame::NONE
                .fill(crate::theme::PANEL)
                .inner_margin(egui::Margin::symmetric(8, 2));
            egui::CentralPanel::default()
                .frame(bottom_frame)
                .show(ui, |ui| {
                    self.show_dock_slot(ui, DockSlot::Bottom, &plugin_titles, &mut actions);
                });
        } else {
            if has_bottom {
                let bottom_frame = egui::Frame::NONE
                    .fill(crate::theme::PANEL)
                    .inner_margin(egui::Margin::symmetric(8, 2));
                if self.dock_layout.bottom_collapsed {
                    egui::Panel::bottom("dock_bottom_collapsed")
                        .exact_size(30.0)
                        .resizable(false)
                        .frame(bottom_frame)
                        .show(ui, |ui| {
                            self.show_dock_slot(ui, DockSlot::Bottom, &plugin_titles, &mut actions);
                        });
                } else {
                    egui::Panel::bottom("dock_bottom")
                        .default_size(220.0)
                        .min_size(120.0)
                        .max_size(460.0)
                        .resizable(true)
                        .frame(bottom_frame)
                        .show(ui, |ui| {
                            self.show_dock_slot(ui, DockSlot::Bottom, &plugin_titles, &mut actions);
                        });
                }
            }

            egui::CentralPanel::default().show(ui, |ui| {
                self.show_center_container(ui, &mut actions);
            });
        }

        self.show_floating_panels(ui.ctx(), &plugin_titles, &mut actions);
        self.show_dock_tab_drag_preview(ui.ctx(), &plugin_titles);

        if !actions.is_empty() {
            self.apply_dock_actions(actions);
        }
    }

    fn apply_dock_actions(&mut self, actions: Vec<DockAction>) {
        for action in actions {
            match action {
                DockAction::Select(slot, idx) => {
                    if slot == DockSlot::Bottom && self.dock_layout.bottom_collapsed {
                        self.dock_layout.bottom_collapsed = false;
                        self.dock_layout.active[slot.index()] = idx;
                    } else if slot == DockSlot::Bottom
                        && self.dock_layout.active[slot.index()] == idx
                    {
                        self.dock_layout.bottom_collapsed = true;
                        self.dock_layout.bottom_expanded = false;
                    } else {
                        self.dock_layout.active[slot.index()] = idx;
                    }
                    if let Some(tab) = self.dock_layout.active_tab(slot).cloned() {
                        match tab {
                            DockTab::Viewport => self.tab = Tab::Viewport,
                            DockTab::Code => self.tab = Tab::Code,
                            _ => {}
                        }
                    }
                }
                DockAction::ToggleBottomCollapse => {
                    self.dock_layout.bottom_collapsed = !self.dock_layout.bottom_collapsed;
                    if self.dock_layout.bottom_collapsed {
                        self.dock_layout.bottom_expanded = false;
                    }
                }
                DockAction::ToggleBottomExpand => {
                    self.dock_layout.bottom_expanded = !self.dock_layout.bottom_expanded;
                    if self.dock_layout.bottom_expanded {
                        self.dock_layout.bottom_collapsed = false;
                    }
                }
                DockAction::Move(tab, target, idx) => {
                    self.dock_layout.move_tab_to_index(&tab, target, idx);
                    match tab {
                        DockTab::Viewport => self.tab = Tab::Viewport,
                        DockTab::Code => self.tab = Tab::Code,
                        _ => {}
                    }
                }
                DockAction::Float(tab) => {
                    self.dock_layout.float_tab(&tab);
                }
                DockAction::DockFloating(tab, target) => {
                    self.dock_layout.dock_floating(&tab, target);
                }
            }
        }
        self.dock_layout.save();
    }

    fn show_center_container(&mut self, ui: &mut egui::Ui, actions: &mut Vec<DockAction>) {
        let center_tabs = self.dock_layout.slot_tabs(DockSlot::Center).to_vec();
        let center_rect = ui.available_rect_before_wrap();

        if center_tabs.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("No panels docked in Center.").color(crate::theme::FAINT),
                );
            });
        } else {
            let active_idx = self.dock_layout.active[DockSlot::Center.index()]
                .min(center_tabs.len().saturating_sub(1));
            let active_tab = center_tabs[active_idx].clone();
            if !matches!(active_tab, DockTab::Viewport | DockTab::Code) {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.show_tab_header_actions(ui, &active_tab);
                    });
                });
            }
            self.show_tab_body(ui, &active_tab, DockSlot::Center);
        }

        if let Some(payload) = egui::DragAndDrop::payload::<layout::DockTabDndPayload>(ui.ctx()) {
            if ui.rect_contains_pointer(center_rect) {
                ui.painter().rect_stroke(
                    center_rect.shrink(3.0),
                    4.0,
                    egui::Stroke::new(2.0, crate::theme::ACCENT),
                    egui::StrokeKind::Middle,
                );
                if ui.input(|i| i.pointer.any_released()) {
                    actions.push(DockAction::Move(
                        payload.tab.clone(),
                        DockSlot::Center,
                        None,
                    ));
                }
            }
        }
    }

    fn show_floating_panels(
        &mut self,
        ctx: &egui::Context,
        plugin_titles: &HashMap<String, String>,
        actions: &mut Vec<DockAction>,
    ) {
        let floating = self.dock_layout.floating.clone();
        for panel in floating {
            let title = panel.tab.title(plugin_titles).to_string();
            let vp_id = egui::ViewportId::from_hash_of(format!("float_{}", panel.tab.key()));
            let builder = egui::ViewportBuilder::default()
                .with_title(title.clone())
                .with_inner_size(panel.size);
            ctx.show_viewport_immediate(vp_id, builder, |vp_ctx, class| {
                if class == egui::ViewportClass::EmbeddedWindow {
                    let mut open = true;
                    egui::Window::new(&title)
                        .id(egui::Id::unique(("float_win", panel.tab.key())))
                        .open(&mut open)
                        .default_size(panel.size)
                        .resizable(true)
                        .show(vp_ctx, |ui| {
                            self.show_floating_panel_contents(
                                ui,
                                &panel.tab,
                                panel.return_slot,
                                actions,
                            );
                        });
                    if !open {
                        actions.push(DockAction::DockFloating(panel.tab.clone(), None));
                    }
                    return;
                }

                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    actions.push(DockAction::DockFloating(panel.tab.clone(), None));
                }
                egui::CentralPanel::default().show(vp_ctx, |ui| {
                    self.show_floating_panel_contents(ui, &panel.tab, panel.return_slot, actions);
                });
            });
        }
    }

    fn show_floating_panel_contents(
        &mut self,
        ui: &mut egui::Ui,
        tab: &DockTab,
        return_slot: DockSlot,
        actions: &mut Vec<DockAction>,
    ) {
        ui.horizontal(|ui| {
            ui.menu_button("Dock", |ui| {
                apply_menu_text_style(ui);
                if let Some(target) = tabs::draw_dock_picker(ui, None) {
                    actions.push(DockAction::DockFloating(tab.clone(), Some(target)));
                    ui.close();
                }
                ui.separator();
                if ui
                    .button(format!("Return to {}", return_slot.label()))
                    .clicked()
                {
                    actions.push(DockAction::DockFloating(tab.clone(), Some(return_slot)));
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.show_tab_header_actions(ui, tab);
            });
        });
        ui.separator();
        self.show_tab_body(ui, tab, return_slot);
    }
}
