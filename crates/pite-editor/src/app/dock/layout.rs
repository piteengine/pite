// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-data dock layout model, tab/slot types, and JSON persistence.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui_phosphor::regular;

use crate::icons::Icon;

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
    pub(crate) bottom_expanded: bool,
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
            bottom_expanded: false,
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
