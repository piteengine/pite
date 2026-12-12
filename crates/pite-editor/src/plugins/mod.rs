// SPDX-License-Identifier: MIT OR Apache-2.0
//! Editor-only plugin host (EditorUI, EditorContext, bottom tabs, inspector sections, menus,
//! and viewport hooks), gated strictly behind workspace_trusted == true.

mod context;
mod ui;

pub use context::{EditorAction, EditorSnapshot, PyEditorContext};
pub use ui::{EditorUiScope, PyEditorUI};

use std::path::Path;

use eframe::egui;
use pite_script::pyo3::{self, prelude::*};
struct LoadedEditorPlugin {
    id: String,
    name: String,
    instance: Py<PyAny>,
    has_bottom_panel: bool,
    has_inspector: bool,
    has_viewport_overlay: bool,
    has_viewport_pointer: bool,
    menu_items: Vec<String>,
    errored: bool,
}

/// Pointer event forwarded to editor viewport pointer hooks when not playing.
#[derive(Debug, Clone, Copy)]
pub struct ViewportPointerEvent {
    pub kind: &'static str,
    pub x: f64,
    pub y: f64,
    pub button: &'static str,
}

/// Manages editor-only Python plugin extensions (`manifest.editor`).
#[derive(Default)]
pub struct EditorPluginHost {
    plugins: Vec<LoadedEditorPlugin>,
}

fn format_py_err(py: Python<'_>, err: &PyErr) -> String {
    let tb = err
        .traceback(py)
        .and_then(|t| t.format().ok())
        .unwrap_or_default();
    if tb.is_empty() {
        err.to_string()
    } else {
        format!("{tb}{err}")
    }
}

impl EditorPluginHost {
    /// Clears all loaded editor plugins (used on Safe Mode or scene/project switches).
    pub fn clear(&mut self) {
        self.plugins.clear();
    }

    /// Loads `editor` entrypoints for enabled plugins in `project_dir`, returning
    /// `(errors, actions)` so the caller can log errors to Console and keep the editor open.
    pub fn load_from_project(
        &mut self,
        project_dir: &Path,
        snapshot: EditorSnapshot,
    ) -> (Vec<String>, Vec<EditorAction>) {
        self.plugins.clear();
        let mut errors = Vec::new();
        let mut actions = Vec::new();

        let Ok(manifest) = pite_project::load_manifest(project_dir) else {
            return (errors, actions);
        };
        let loaded = pite_project::load_enabled_plugins(project_dir, &manifest);
        for err in &loaded.errors {
            errors.push(err.to_string());
        }

        let editor_plugins: Vec<_> = loaded
            .plugins
            .into_iter()
            .filter(|p| p.manifest.editor.is_some())
            .collect();
        if editor_plugins.is_empty() {
            return (errors, actions);
        }

        let (ctx, queue) = PyEditorContext::new(snapshot);
        pite_script::ensure_python_init();
        Python::attach(|py| {
            let plugins_dir = project_dir.join("plugins");
            if plugins_dir.is_dir() {
                if let Ok(sys) = py.import("sys") {
                    if let Ok(path) = sys.getattr("path") {
                        let dir_str = plugins_dir.to_string_lossy().to_string();
                        let already = path
                            .call_method1("__contains__", (dir_str.as_str(),))
                            .and_then(|v| v.extract::<bool>())
                            .unwrap_or(false);
                        if !already {
                            let _ = path.call_method1("insert", (0, dir_str.as_str()));
                        }
                    }
                }
            }

            let ctx_py = match Bound::new(py, ctx) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(format_py_err(py, &e));
                    return;
                }
            };

            for plugin in editor_plugins {
                let Some(spec) = plugin.manifest.editor.as_deref() else {
                    continue;
                };
                match pite_script::instantiate_entrypoint(py, spec) {
                    Ok(inst) => {
                        let enable_res = if inst.hasattr("on_enable").unwrap_or(false) {
                            inst.call_method1("on_enable", (&ctx_py,))
                        } else if inst.hasattr("on_ready").unwrap_or(false) {
                            inst.call_method1("on_ready", (&ctx_py,))
                        } else {
                            Ok(py.None().into_bound(py))
                        };
                        if let Err(e) = enable_res {
                            errors.push(format!(
                                "editor plugin {}: {}",
                                plugin.id,
                                format_py_err(py, &e)
                            ));
                            continue;
                        }
                        let menu_items = if inst.hasattr("menu_items").unwrap_or(false) {
                            inst.call_method0("menu_items")
                                .and_then(|v| v.extract::<Vec<String>>())
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let title = if plugin.manifest.name.is_empty() {
                            plugin.id.clone()
                        } else {
                            plugin.manifest.name.clone()
                        };
                        self.plugins.push(LoadedEditorPlugin {
                            id: plugin.id,
                            name: title,
                            has_bottom_panel: inst.hasattr("on_bottom_panel").unwrap_or(false),
                            has_inspector: inst.hasattr("on_inspector").unwrap_or(false),
                            has_viewport_overlay: inst
                                .hasattr("on_viewport_overlay")
                                .unwrap_or(false),
                            has_viewport_pointer: inst
                                .hasattr("on_viewport_pointer")
                                .unwrap_or(false),
                            menu_items,
                            instance: inst.unbind(),
                            errored: false,
                        });
                    }
                    Err(e) => {
                        errors.push(format!(
                            "editor plugin {}: {}",
                            plugin.id,
                            format_py_err(py, &e)
                        ));
                    }
                }
            }
        });

        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (errors, actions)
    }

    /// Lists `(plugin_id, tab_title)` for every active plugin providing `on_bottom_panel`.
    pub fn bottom_panel_tabs(&self) -> Vec<(String, String)> {
        self.plugins
            .iter()
            .filter(|p| !p.errored && p.has_bottom_panel)
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect()
    }

    /// Lists `(plugin_id, menu_label)` for every active plugin menu action.
    pub fn menu_actions(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if p.errored {
                continue;
            }
            for item in &p.menu_items {
                out.push((p.id.clone(), item.clone()));
            }
        }
        out
    }

    /// Draws the active bottom panel tab for `plugin_id`.
    pub fn draw_bottom_panel(
        &mut self,
        plugin_id: &str,
        ui: &mut egui::Ui,
        snapshot: EditorSnapshot,
    ) -> (Vec<String>, Vec<EditorAction>) {
        let mut errors = Vec::new();
        let mut actions = Vec::new();
        let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|p| p.id == plugin_id && !p.errored && p.has_bottom_panel)
        else {
            return (errors, actions);
        };
        let (ctx, queue) = PyEditorContext::new(snapshot);
        let (_scope, ui_py) = EditorUiScope::enter(ui);
        Python::attach(|py| {
            if let Err(e) = plugin
                .instance
                .bind(py)
                .call_method1("on_bottom_panel", (ui_py, ctx))
            {
                plugin.errored = true;
                errors.push(format!(
                    "editor plugin {} on_bottom_panel: {}",
                    plugin.id,
                    format_py_err(py, &e)
                ));
            }
        });
        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (errors, actions)
    }

    /// Draws all active plugin inspector sections below the selected node's properties.
    pub fn draw_inspector_sections(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: EditorSnapshot,
        node_id: &str,
        node_type: &str,
    ) -> (Vec<String>, Vec<EditorAction>) {
        let mut errors = Vec::new();
        let mut actions = Vec::new();
        if !self.plugins.iter().any(|p| !p.errored && p.has_inspector) {
            return (errors, actions);
        }
        let (ctx, queue) = PyEditorContext::new(snapshot);
        let (_scope, ui_py) = EditorUiScope::enter(ui);
        pite_script::ensure_python_init();
        Python::attach(|py| {
            for plugin in &mut self.plugins {
                if plugin.errored || !plugin.has_inspector {
                    continue;
                }
                if let Err(e) = plugin
                    .instance
                    .bind(py)
                    .call_method1("on_inspector", (ui_py, ctx.clone(), node_id, node_type))
                {
                    plugin.errored = true;
                    errors.push(format!(
                        "editor plugin {} on_inspector: {}",
                        plugin.id,
                        format_py_err(py, &e)
                    ));
                }
            }
        });
        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (errors, actions)
    }

    /// Dispatches a clicked menu action to the owning plugin.
    pub fn trigger_menu_action(
        &mut self,
        plugin_id: &str,
        label: &str,
        snapshot: EditorSnapshot,
    ) -> (Vec<String>, Vec<EditorAction>) {
        let mut errors = Vec::new();
        let mut actions = Vec::new();
        let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|p| p.id == plugin_id && !p.errored)
        else {
            return (errors, actions);
        };
        let (ctx, queue) = PyEditorContext::new(snapshot);
        pite_script::ensure_python_init();
        Python::attach(|py| {
            if let Err(e) = plugin
                .instance
                .bind(py)
                .call_method1("on_menu_action", (label, ctx))
            {
                plugin.errored = true;
                errors.push(format!(
                    "editor plugin {} on_menu_action: {}",
                    plugin.id,
                    format_py_err(py, &e)
                ));
            }
        });
        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (errors, actions)
    }

    /// Draws viewport overlays for all active plugins (only called when not playing).
    pub fn draw_viewport_overlays(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: EditorSnapshot,
    ) -> (Vec<String>, Vec<EditorAction>) {
        let mut errors = Vec::new();
        let mut actions = Vec::new();
        if !self
            .plugins
            .iter()
            .any(|p| !p.errored && p.has_viewport_overlay)
        {
            return (errors, actions);
        }
        let (ctx, queue) = PyEditorContext::new(snapshot);
        let (_scope, ui_py) = EditorUiScope::enter(ui);
        pite_script::ensure_python_init();
        Python::attach(|py| {
            for plugin in &mut self.plugins {
                if plugin.errored || !plugin.has_viewport_overlay {
                    continue;
                }
                if let Err(e) = plugin
                    .instance
                    .bind(py)
                    .call_method1("on_viewport_overlay", (ui_py, ctx.clone()))
                {
                    plugin.errored = true;
                    errors.push(format!(
                        "editor plugin {} on_viewport_overlay: {}",
                        plugin.id,
                        format_py_err(py, &e)
                    ));
                }
            }
        });
        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (errors, actions)
    }

    /// Dispatches a viewport pointer event to active plugins until one returns `True` (`consumed`).
    pub fn dispatch_viewport_pointer(
        &mut self,
        event: ViewportPointerEvent,
        snapshot: EditorSnapshot,
    ) -> (bool, Vec<String>, Vec<EditorAction>) {
        let mut consumed = false;
        let mut errors = Vec::new();
        let mut actions = Vec::new();
        if !self
            .plugins
            .iter()
            .any(|p| !p.errored && p.has_viewport_pointer)
        {
            return (consumed, errors, actions);
        }
        let (ctx, queue) = PyEditorContext::new(snapshot);
        pite_script::ensure_python_init();
        Python::attach(|py| {
            let ev_dict = pyo3::types::PyDict::new(py);
            let _ = ev_dict.set_item("kind", event.kind);
            let _ = ev_dict.set_item("x", event.x);
            let _ = ev_dict.set_item("y", event.y);
            let _ = ev_dict.set_item("button", event.button);
            for plugin in &mut self.plugins {
                if plugin.errored || !plugin.has_viewport_pointer {
                    continue;
                }
                match plugin
                    .instance
                    .bind(py)
                    .call_method1("on_viewport_pointer", (&ev_dict, ctx.clone()))
                {
                    Ok(res) => {
                        if res.extract::<bool>().unwrap_or(false) {
                            consumed = true;
                            break;
                        }
                    }
                    Err(e) => {
                        plugin.errored = true;
                        errors.push(format!(
                            "editor plugin {} on_viewport_pointer: {}",
                            plugin.id,
                            format_py_err(py, &e)
                        ));
                    }
                }
            }
        });
        if let Ok(mut guard) = queue.lock() {
            actions.append(&mut *guard);
        }
        (consumed, errors, actions)
    }
}
