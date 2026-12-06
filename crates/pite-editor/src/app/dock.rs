// SPDX-License-Identifier: MIT OR Apache-2.0
//! Godot-style dockable tab containers, floating panels, and layout persistence.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui;
use egui_phosphor::regular;
use pite_core::NodeId;

use crate::icons::{self, Icon};

use super::{assets, ops, tree, EditorApp, Tab};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum DockSlot {
    LeftTop,
    LeftBottom,
    RightTop,
    RightBottom,
    Bottom,
    Center,
}

impl DockSlot {
    pub(crate) const ALL: [DockSlot; 6] = [
        Self::LeftTop,
        Self::LeftBottom,
        Self::RightTop,
        Self::RightBottom,
        Self::Bottom,
        Self::Center,
    ];

    pub(crate) fn index(self) -> usize {
        match self {
            Self::LeftTop => 0,
            Self::LeftBottom => 1,
            Self::RightTop => 2,
            Self::RightBottom => 3,
            Self::Bottom => 4,
            Self::Center => 5,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::LeftTop => "left_top",
            Self::LeftBottom => "left_bottom",
            Self::RightTop => "right_top",
            Self::RightBottom => "right_bottom",
            Self::Bottom => "bottom",
            Self::Center => "center",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::LeftTop => "Left Top",
            Self::LeftBottom => "Left Bottom",
            Self::RightTop => "Right Top",
            Self::RightBottom => "Right Bottom",
            Self::Bottom => "Bottom",
            Self::Center => "Center",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum DockTab {
    Scene,
    Assets,
    Inspector,
    Console,
    Animation,
    AtlasEditor,
    Viewport,
    Code,
    PluginBottom(String),
}

impl DockTab {
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Scene => "scene".to_string(),
            Self::Assets => "assets".to_string(),
            Self::Inspector => "inspector".to_string(),
            Self::Console => "console".to_string(),
            Self::Animation => "animation".to_string(),
            Self::AtlasEditor => "atlas_editor".to_string(),
            Self::Viewport => "viewport".to_string(),
            Self::Code => "code".to_string(),
            Self::PluginBottom(id) => format!("plugin:{id}"),
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        match key {
            "scene" => Some(Self::Scene),
            "assets" => Some(Self::Assets),
            "inspector" => Some(Self::Inspector),
            "console" => Some(Self::Console),
            "animation" => Some(Self::Animation),
            "atlas_editor" => Some(Self::AtlasEditor),
            "viewport" => Some(Self::Viewport),
            "code" => Some(Self::Code),
            _ => key
                .strip_prefix("plugin:")
                .map(|id| Self::PluginBottom(id.to_string())),
        }
    }

    pub(crate) fn title<'a>(&'a self, plugin_titles: &'a HashMap<String, String>) -> &'a str {
        match self {
            Self::Scene => "Scene",
            Self::Assets => "Assets",
            Self::Inspector => "Inspector",
            Self::Console => "Console",
            Self::Animation => "Animation",
            Self::AtlasEditor => "Atlas Editor",
            Self::Viewport => "Viewport",
            Self::Code => "Code",
            Self::PluginBottom(id) => plugin_titles
                .get(id)
                .map(String::as_str)
                .unwrap_or(id.as_str()),
        }
    }

    pub(crate) fn icon(&self) -> &'static str {
        match self {
            Self::Scene => regular::TREE_STRUCTURE,
            Self::Assets => Icon::Folder.as_str(),
            Self::Inspector => regular::SLIDERS_HORIZONTAL,
            Self::Console => regular::TERMINAL,
            Self::Animation => regular::FILM_STRIP,
            Self::AtlasEditor => Icon::Image.as_str(),
            Self::Viewport => Icon::Node2D.as_str(),
            Self::Code => Icon::Script.as_str(),
            Self::PluginBottom(_) => regular::PUZZLE_PIECE,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DockTabDndPayload {
    pub(crate) tab: DockTab,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct FloatingPanel {
    pub(crate) tab: DockTab,
    pub(crate) return_slot: DockSlot,
    pub(crate) size: [f32; 2],
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct DockLayout {
    pub(crate) slots: [Vec<DockTab>; 6],
    pub(crate) active: [usize; 6],
    pub(crate) bottom_collapsed: bool,
    pub(crate) floating: Vec<FloatingPanel>,
}

impl Default for DockLayout {
    fn default() -> Self {
        let mut slots: [Vec<DockTab>; 6] = Default::default();
        slots[DockSlot::LeftTop.index()] = vec![DockTab::Scene];
        slots[DockSlot::LeftBottom.index()] = vec![DockTab::Assets];
        slots[DockSlot::RightTop.index()] = vec![DockTab::Inspector];
        slots[DockSlot::RightBottom.index()] = Vec::new();
        slots[DockSlot::Bottom.index()] =
            vec![DockTab::Console, DockTab::Animation, DockTab::AtlasEditor];
        slots[DockSlot::Center.index()] = vec![DockTab::Viewport, DockTab::Code];
        Self {
            slots,
            active: [0; 6],
            bottom_collapsed: false,
            floating: Vec::new(),
        }
    }
}

impl DockLayout {
    pub(crate) fn layout_file() -> Option<PathBuf> {
        pite_project::config_dir().map(|dir| dir.join("dock_layout.json"))
    }

    pub(crate) fn load() -> Self {
        let mut layout = Self::layout_file()
            .and_then(|p| Self::read_file(&p))
            .unwrap_or_default();
        let has_anim = layout
            .slots
            .iter()
            .flatten()
            .any(|t| *t == DockTab::Animation)
            || layout.floating.iter().any(|f| f.tab == DockTab::Animation);
        if !has_anim {
            layout.slots[DockSlot::Bottom.index()].push(DockTab::Animation);
        }
        layout
    }

    pub(crate) fn save(&self) {
        if let Some(path) = Self::layout_file() {
            let _ = self.write_file(&path);
        }
    }

    pub(crate) fn read_file(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
        Self::from_json_value(&val)
    }

    pub(crate) fn write_file(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.to_json_value())?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub(crate) fn to_json_value(&self) -> serde_json::Value {
        let mut slots_obj = serde_json::Map::new();
        let mut active_obj = serde_json::Map::new();
        for slot in DockSlot::ALL {
            let tabs: Vec<serde_json::Value> = self.slots[slot.index()]
                .iter()
                .map(|t| serde_json::Value::String(t.key()))
                .collect();
            slots_obj.insert(slot.key().to_string(), serde_json::Value::Array(tabs));
            active_obj.insert(
                slot.key().to_string(),
                serde_json::Value::from(self.active[slot.index()]),
            );
        }
        let floating: Vec<serde_json::Value> = self
            .floating
            .iter()
            .map(|f| {
                serde_json::json!({
                    "tab": f.tab.key(),
                    "return_slot": f.return_slot.key(),
                    "size": f.size,
                })
            })
            .collect();
        serde_json::json!({
            "slots": slots_obj,
            "active": active_obj,
            "bottom_collapsed": self.bottom_collapsed,
            "floating": floating,
        })
    }

    pub(crate) fn from_json_value(val: &serde_json::Value) -> Option<Self> {
        let obj = val.as_object()?;
        let slots_obj = obj.get("slots")?.as_object()?;
        let mut layout = Self::default();
        for slot in DockSlot::ALL {
            layout.slots[slot.index()].clear();
        }
        let mut seen: HashSet<DockTab> = HashSet::new();
        for slot in DockSlot::ALL {
            if let Some(arr) = slots_obj.get(slot.key()).and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(tab) = item.as_str().and_then(DockTab::from_key) {
                        if seen.insert(tab.clone()) {
                            layout.slots[slot.index()].push(tab);
                        }
                    }
                }
            }
            if let Some(idx) = obj
                .get("active")
                .and_then(|a| a.get(slot.key()))
                .and_then(|v| v.as_u64())
            {
                layout.active[slot.index()] = idx as usize;
            }
        }
        if let Some(arr) = obj.get("floating").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(tab) = item
                    .get("tab")
                    .and_then(|v| v.as_str())
                    .and_then(DockTab::from_key)
                else {
                    continue;
                };
                if !seen.insert(tab.clone()) {
                    continue;
                }
                let return_slot = item
                    .get("return_slot")
                    .and_then(|v| v.as_str())
                    .and_then(DockSlot::from_key)
                    .unwrap_or(DockSlot::Center);
                let size = item
                    .get("size")
                    .and_then(|v| v.as_array())
                    .filter(|s| s.len() == 2)
                    .and_then(|s| Some([s[0].as_f64()? as f32, s[1].as_f64()? as f32]))
                    .unwrap_or([480.0, 360.0]);
                layout.floating.push(FloatingPanel {
                    tab,
                    return_slot,
                    size,
                });
            }
        }
        // Ensure all built-in tabs exist somewhere.
        for (builtin, default_slot) in [
            (DockTab::Scene, DockSlot::LeftTop),
            (DockTab::Assets, DockSlot::LeftBottom),
            (DockTab::Inspector, DockSlot::RightTop),
            (DockTab::Console, DockSlot::Bottom),
            (DockTab::AtlasEditor, DockSlot::Bottom),
            (DockTab::Viewport, DockSlot::Center),
            (DockTab::Code, DockSlot::Center),
        ] {
            if !seen.contains(&builtin) {
                layout.slots[default_slot.index()].push(builtin);
            }
        }
        layout.bottom_collapsed = obj
            .get("bottom_collapsed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        layout.clamp_active();
        Some(layout)
    }

    pub(crate) fn clamp_active(&mut self) {
        for slot in DockSlot::ALL {
            let len = self.slots[slot.index()].len();
            if len == 0 {
                self.active[slot.index()] = 0;
            } else if self.active[slot.index()] >= len {
                self.active[slot.index()] = len - 1;
            }
        }
    }

    pub(crate) fn slot_tabs(&self, slot: DockSlot) -> &[DockTab] {
        &self.slots[slot.index()]
    }

    pub(crate) fn find_tab(&self, tab: &DockTab) -> Option<(DockSlot, usize)> {
        for slot in DockSlot::ALL {
            if let Some(idx) = self.slots[slot.index()].iter().position(|t| t == tab) {
                return Some((slot, idx));
            }
        }
        None
    }

    pub(crate) fn active_tab(&self, slot: DockSlot) -> Option<&DockTab> {
        let tabs = &self.slots[slot.index()];
        tabs.get(self.active[slot.index()]).or_else(|| tabs.first())
    }

    pub(crate) fn activate_tab(&mut self, tab: &DockTab) {
        if let Some((slot, idx)) = self.find_tab(tab) {
            self.active[slot.index()] = idx;
            if slot == DockSlot::Bottom {
                self.bottom_collapsed = false;
            }
        }
    }

    pub(crate) fn move_tab_to_index(
        &mut self,
        tab: &DockTab,
        target: DockSlot,
        target_idx: Option<usize>,
    ) {
        let insert_idx = target_idx;
        if let Some((from_slot, idx)) = self.find_tab(tab) {
            if from_slot == target {
                if let Some(ti) = insert_idx {
                    let len = self.slots[target.index()].len();
                    let clamped = ti.min(len.saturating_sub(1));
                    if idx != clamped {
                        let item = self.slots[target.index()].remove(idx);
                        self.slots[target.index()].insert(clamped, item);
                        self.active[target.index()] = clamped;
                    } else {
                        self.active[target.index()] = idx;
                    }
                } else {
                    self.active[target.index()] = idx;
                }
                return;
            }
            self.slots[from_slot.index()].remove(idx);
        }
        self.floating.retain(|f| &f.tab != tab);
        let dest = &mut self.slots[target.index()];
        let at = insert_idx.map(|i| i.min(dest.len())).unwrap_or(dest.len());
        dest.insert(at, tab.clone());
        self.active[target.index()] = at;
        if target == DockSlot::Bottom {
            self.bottom_collapsed = false;
        }
        self.clamp_active();
    }

    pub(crate) fn move_tab(&mut self, tab: &DockTab, target: DockSlot) {
        self.move_tab_to_index(tab, target, None);
    }

    pub(crate) fn float_tab(&mut self, tab: &DockTab) {
        if self.floating.iter().any(|f| &f.tab == tab) {
            return;
        }
        let return_slot = if let Some((slot, idx)) = self.find_tab(tab) {
            self.slots[slot.index()].remove(idx);
            slot
        } else {
            DockSlot::Center
        };
        let size = match tab {
            DockTab::Viewport | DockTab::Code | DockTab::AtlasEditor => [760.0, 460.0],
            _ => [360.0, 460.0],
        };
        self.floating.push(FloatingPanel {
            tab: tab.clone(),
            return_slot,
            size,
        });
        self.clamp_active();
    }

    pub(crate) fn dock_floating(&mut self, tab: &DockTab, target: Option<DockSlot>) {
        let fallback = self
            .floating
            .iter()
            .find(|f| &f.tab == tab)
            .map(|f| f.return_slot)
            .unwrap_or(DockSlot::Center);
        let slot = target.unwrap_or(fallback);
        self.move_tab(tab, slot);
    }

    pub(crate) fn sync_plugin_tabs(&mut self, plugin_tabs: &[(String, String)]) {
        let active_ids: HashSet<&str> = plugin_tabs.iter().map(|(id, _)| id.as_str()).collect();
        for slot in DockSlot::ALL {
            self.slots[slot.index()].retain(|t| match t {
                DockTab::PluginBottom(id) => active_ids.contains(id.as_str()),
                _ => true,
            });
        }
        self.floating.retain(|f| match &f.tab {
            DockTab::PluginBottom(id) => active_ids.contains(id.as_str()),
            _ => true,
        });
        for (id, _) in plugin_tabs {
            let tab = DockTab::PluginBottom(id.clone());
            let exists =
                self.find_tab(&tab).is_some() || self.floating.iter().any(|f| f.tab == tab);
            if !exists {
                self.slots[DockSlot::Bottom.index()].push(tab);
            }
        }
        self.clamp_active();
    }
}

enum DockAction {
    Select(DockSlot, usize),
    ToggleBottomCollapse,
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
                &resp,
                tab,
                DockSlot::Center,
                idx,
                &plugin_titles,
                &mut actions,
            );
            if resp.clicked() {
                actions.push(DockAction::Select(DockSlot::Center, idx));
            }
        }

        // Measure actual tabs width BEFORE any drag drop target so tabs never shift during drag.
        let tabs_w = (ui.cursor().left() - start_x - ui.spacing().item_spacing.x).max(0.0);
        ui.data_mut(|d| d.insert_temp(row_id, tabs_w));

        if let Some(payload) = egui::DragAndDrop::payload::<DockTabDndPayload>(ui.ctx()) {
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
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::LeftTop,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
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
                            .show(ui, |ui| {
                                self.show_dock_slot(
                                    ui,
                                    DockSlot::RightTop,
                                    &plugin_titles,
                                    &mut actions,
                                );
                            });
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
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

        // Bottom container (collapsible to its tab bar)
        if !self.dock_layout.slot_tabs(DockSlot::Bottom).is_empty() {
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

        // Center container
        egui::CentralPanel::default().show(ui, |ui| {
            self.show_center_container(ui, &mut actions);
        });

        // Floating panels (native viewports with embedded fallback)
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

        if let Some(payload) = egui::DragAndDrop::payload::<DockTabDndPayload>(ui.ctx()) {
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

    fn show_dock_slot(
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
                        slot,
                        &tabs,
                        active_idx,
                        is_bottom_collapsed,
                        plugin_titles,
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
            slot,
            &tabs,
            active_idx,
            is_bottom_collapsed,
            plugin_titles,
            actions,
        );
        if !is_bottom_collapsed {
            self.show_tab_body(ui, &active_tab, slot);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_slot_tab_bar(
        &mut self,
        ui: &mut egui::Ui,
        slot: DockSlot,
        tabs: &[DockTab],
        active_idx: usize,
        is_bottom_collapsed: bool,
        plugin_titles: &HashMap<String, String>,
        actions: &mut Vec<DockAction>,
    ) {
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
                self.handle_tab_interactions(ui, &resp, tab, slot, idx, plugin_titles, actions);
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
                }
                if !is_bottom_collapsed {
                    self.show_tab_header_actions(ui, active_tab);
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_tab_interactions(
        &self,
        ui: &egui::Ui,
        resp: &egui::Response,
        tab: &DockTab,
        slot: DockSlot,
        idx: usize,
        plugin_titles: &HashMap<String, String>,
        actions: &mut Vec<DockAction>,
    ) {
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
            super::apply_menu_text_style(ui);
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

    fn show_dock_tab_drag_preview(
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

    fn show_tab_header_actions(&mut self, ui: &mut egui::Ui, tab: &DockTab) {
        match tab {
            DockTab::Scene => {
                if icons::icon_button(ui, Icon::Scene, "Instantiate Child Scene… (Ctrl+Shift+A)")
                    .clicked()
                {
                    let parent = self.selected.clone().map(NodeId::from);
                    self.open_instance_modal(parent);
                }
                if icons::icon_button(ui, Icon::Add, "Add Child Node… (Ctrl+A)").clicked() {
                    let parent = self.selected.clone().map(NodeId::from);
                    self.open_add_node_modal(parent);
                }
            }
            DockTab::Assets => {
                if icons::icon_button(ui, Icon::FilePlus, "New File…").clicked() {
                    self.open_new_file_modal("", assets::NewFileKind::Script);
                }
                if icons::icon_button(ui, Icon::FolderPlus, "New Folder…").clicked() {
                    self.open_new_folder_modal("");
                }
            }
            DockTab::Console => {
                if icons::icon_button(ui, Icon::Trash, "Clear console output").clicked() {
                    self.clear_console();
                }
            }
            DockTab::Viewport | DockTab::Code => {
                if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                    self.save_all();
                }
            }
            DockTab::AtlasEditor => {
                if self.atlas_editor.is_some()
                    && icons::icon_button(ui, Icon::Save, "Save atlas").clicked()
                {
                    self.save_atlas_editor();
                }
            }
            DockTab::Animation => {
                if self.anim_editor.library.is_some()
                    && icons::icon_button(ui, Icon::Save, "Save animation library").clicked()
                {
                    self.save_anim_library();
                }
            }
            DockTab::Inspector | DockTab::PluginBottom(_) => {}
        }
    }

    fn show_tab_body(&mut self, ui: &mut egui::Ui, tab: &DockTab, slot: DockSlot) {
        match tab {
            DockTab::Scene => self.show_scene_panel_body(ui, slot),
            DockTab::Assets => self.show_assets_panel_body(ui, slot),
            DockTab::Inspector => {
                egui::ScrollArea::vertical()
                    .id_salt(("inspector_scroll", slot))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        apply_inspector_style(ui);
                        match self.selected.clone() {
                            Some(id) => self.show_inspector(ui, &id),
                            None => {
                                ui.label("Select a node to inspect.");
                            }
                        }
                    });
            }
            DockTab::AtlasEditor => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 6,
                        top: 4,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        if self.atlas_editor.is_some() {
                            self.show_atlas_editor(ui);
                        } else {
                            ui.horizontal(|ui| {
                                ui.label("Double-click a .ptatlas in Assets, or");
                                if ui.button("Open Atlas…").clicked() {
                                    self.open_atlas_picker();
                                }
                            });
                        }
                    });
            }
            DockTab::Animation => {
                self.show_animation_panel(ui);
            }
            DockTab::Console => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 4,
                        right: 4,
                        top: 4,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("console_scroll", slot))
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.console {
                                    ui.monospace(line);
                                }
                                ui.add_space(4.0);
                            });
                    });
            }
            DockTab::Viewport => {
                ui.horizontal(|ui| {
                    ui.label(self.scene_path.to_string_lossy().as_ref());
                    if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                        self.save_all();
                    }
                });
                ui.separator();
                self.show_viewport(ui);
            }
            DockTab::Code => {
                ui.horizontal(|ui| {
                    if let Some(file) = self.code_file.clone() {
                        let label = if self.code_is_dirty() {
                            format!("{}*", file.to_string_lossy())
                        } else {
                            file.to_string_lossy().to_string()
                        };
                        ui.label(label);
                        if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                            self.save_all();
                        }
                    } else {
                        ui.label("Open a .py file from Assets.");
                    }
                });
                ui.separator();
                self.show_code(ui);
            }
            DockTab::PluginBottom(plugin_id) => {
                let snapshot = self.editor_snapshot();
                let (errors, actions) = self
                    .editor_plugins
                    .draw_bottom_panel(plugin_id, ui, snapshot);
                self.apply_plugin_feedback(errors, actions);
            }
        }
    }

    fn show_scene_panel_body(&mut self, ui: &mut egui::Ui, slot: DockSlot) {
        egui::ScrollArea::vertical()
            .id_salt(("tree_scroll", slot))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let root = self.session.host().with_tree(|t| t.root().cloned());
                if let Some(root) = root {
                    self.show_node(ui, &root);
                }
                let avail = ui.available_size();
                if avail.y > 8.0 {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(avail.x.max(1.0), avail.y),
                        egui::Sense::hover(),
                    );
                    let has_node_dnd =
                        egui::DragAndDrop::has_payload_of_type::<tree::NodeDndPayload>(ui.ctx());
                    if has_node_dnd && resp.contains_pointer() {
                        self.hovered_node_target =
                            Some(("Root".to_string(), tree::DropZone::Under));
                        ui.painter().rect_filled(
                            rect,
                            2.0,
                            egui::Color32::from_rgba_unmultiplied(11, 147, 135, 40),
                        );
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(11, 147, 135)),
                            egui::StrokeKind::Middle,
                        );
                    }
                    if let Some(dragged) = resp.dnd_release_payload::<tree::NodeDndPayload>() {
                        if let Some(root) = self.session.host().with_tree(|t| t.root().cloned()) {
                            let dragged_id = NodeId::from(dragged.id.as_str());
                            let result = self.session.host().with_tree_mut(|t| {
                                let len = t.children_of(&root).len();
                                ops::place_node(t, &dragged_id, &root, len)
                            });
                            match result {
                                Ok(()) => {
                                    self.viewport_dirty = true;
                                    self.log(format!("moved {dragged_id}."));
                                }
                                Err(e) => self.log(format!("Move failed: {e:#}")),
                            }
                        }
                    }
                }
            });
    }

    fn show_assets_panel_body(&mut self, ui: &mut egui::Ui, slot: DockSlot) {
        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        egui::ScrollArea::vertical()
            .id_salt(("assets_scroll", slot))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.show_asset_dir(ui, &root, "");
                let avail = ui.available_size();
                if avail.y > 8.0 {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(avail.x.max(1.0), avail.y),
                        egui::Sense::hover(),
                    );
                    let is_drop_target_root = if let Some(dragged) =
                        egui::DragAndDrop::payload::<assets::AssetDndPayload>(ui.ctx())
                    {
                        let parent = Path::new(&dragged.rel_path)
                            .parent()
                            .unwrap_or(Path::new(""));
                        !parent.as_os_str().is_empty()
                    } else {
                        false
                    };
                    if egui::DragAndDrop::has_any_payload(ui.ctx()) && resp.contains_pointer() {
                        if is_drop_target_root {
                            self.hovered_asset_folder = Some(String::new());
                            ui.painter().rect_filled(
                                rect,
                                2.0,
                                egui::Color32::from_rgba_unmultiplied(11, 147, 135, 45),
                            );
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(11, 147, 135)),
                                egui::StrokeKind::Middle,
                            );
                        } else {
                            ui.painter().rect_filled(
                                rect,
                                2.0,
                                egui::Color32::from_rgba_unmultiplied(220, 80, 80, 30),
                            );
                            ui.painter().rect_stroke(
                                rect,
                                2.0,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(220, 80, 80)),
                                egui::StrokeKind::Middle,
                            );
                        }
                    }
                    if let Some(dragged) = resp.dnd_release_payload::<assets::AssetDndPayload>() {
                        let parent = Path::new(&dragged.rel_path)
                            .parent()
                            .unwrap_or(Path::new(""));
                        if !parent.as_os_str().is_empty() {
                            self.execute_asset_move(&dragged.rel_path, "");
                        }
                    }
                }
            });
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
                super::apply_menu_text_style(ui);
                if let Some(target) = draw_dock_picker(ui, None) {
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

fn apply_inspector_style(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.visuals.widgets.inactive.bg_fill = crate::theme::BG;
    style.visuals.widgets.inactive.weak_bg_fill = crate::theme::BG;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(6.0, 3.0);
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(12.0, egui::FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
    );
}

/// Godot-style mini 2D dock-slot picker:
/// ```text
/// [ LT ] [        ] [ RT ]
/// [ LB ] [ Center ] [ RB ]
/// [        Bottom        ]
/// ```
fn draw_dock_picker(ui: &mut egui::Ui, current: Option<DockSlot>) -> Option<DockSlot> {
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
