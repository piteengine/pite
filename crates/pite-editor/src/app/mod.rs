// SPDX-License-Identifier: MIT OR Apache-2.0
mod assets;
mod assets_fs;
mod code;
mod inspector;
mod scene;
mod settings;
#[cfg(test)]
mod tests;
mod tree;
mod undo;
mod viewport;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::Result;
use eframe::egui;
use pite_core::NodeId;
use pite_render::OffscreenRenderer;
use pite_runtime::{GameSession, SessionOptions};

use crate::icons::{self, Icon};
use crate::lsp::{self, LspClient, LspOutcome};
use crate::ops;

use settings::SettingsDraft;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Viewport,
    Code,
}

/// Helper for menus to ensure separators appear only between non-empty sections,
/// avoiding double separators or trailing separators.
pub(crate) struct MenuSeparatorTracker<'a> {
    pub ui: &'a mut egui::Ui,
    has_previous_items: bool,
    needs_separator: bool,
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

pub fn launch(scene: &Path) -> Result<()> {
    let app = EditorApp::new(scene)?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_maximized(true)
            .with_icon(
                eframe::icon_data::from_png_bytes(pite_runtime::DEFAULT_ICON_PNG)
                    .expect("default window icon must be a valid PNG"),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "Pite Editor",
        options,
        Box::new(|cc| {
            crate::theme::apply(&cc.egui_ctx);
            Ok(Box::new(app) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| anyhow::anyhow!("editor failed: {e}"))?;
    Ok(())
}

pub struct EditorApp {
    pub(super) session: GameSession,
    pub(super) scene_path: PathBuf,
    pub(super) project_dir: Option<PathBuf>,
    pub(super) selected: Option<String>,
    pub(super) console: Vec<String>,
    pub(super) seen_errors: HashSet<String>,
    pub(super) code_file: Option<PathBuf>,
    pub(super) code_text: String,
    pub(super) lsp: Option<LspClient>,
    pub(super) lsp_starter: Option<Receiver<LspOutcome>>,
    pub(super) lsp_status: String,
    pub(super) lsp_hint: String,
    pub(super) lsp_completions: Vec<lsp::CompletionItem>,
    pub(super) lsp_completion_open: bool,
    pub(super) lsp_completion_offset: usize,
    pub(super) lsp_completion_pending: Vec<(i64, usize)>,
    pub(super) lsp_completion_selected: usize,
    /// Previous frame's galley row tops (galley space) for the code editor:
    /// pixel-snapped, so the gutter tiles exactly instead of drifting on an
    /// assumed pitch. Empty until the first paint.
    pub(super) code_row_tops: Vec<f32>,
    /// `galley_pos.y - widget_top.y`: scroll-invariant content offset of the
    /// galley origin, paired with `code_row_tops`.
    pub(super) code_galley_dy: f32,
    pub(super) playing: bool,
    pub(super) last_frame: Instant,
    pub(super) add_node_modal: Option<tree::AddNodeModal>,
    pub(super) rename_node_modal: Option<tree::RenameNodeModal>,
    pub(super) instance_modal: Option<tree::InstanceSceneModal>,
    pub(super) hovered_node_target: Option<(String, tree::DropZone)>,
    pub(super) settings: Option<SettingsDraft>,
    pub(super) open_nodes: HashSet<String>,
    pub(super) open_seen: HashSet<String>,
    pub(super) viewport: Option<OffscreenRenderer>,
    pub(super) viewport_failed: bool,
    pub(super) viewport_tex: Option<egui::TextureHandle>,
    pub(super) viewport_dirty: bool,
    /// Pointer was over the viewport last frame: game input goes to the
    /// running scene only then, so editing text and shortcuts keep priority.
    pub(super) viewport_hovered: bool,
    pub(super) viewport_rect: Option<egui::Rect>,
    pub(super) viewport_pan: egui::Vec2,
    pub(super) viewport_zoom: f32,
    /// Bound to the project's window size: the viewport must frame the scene the
    /// way the game window does.
    pub(super) view_size: (u32, u32),
    pub(super) tab: Tab,
    pub(super) recent: Vec<PathBuf>,
    pub(super) about_open: bool,
    pub(super) selected_asset: Option<String>,
    pub(super) asset_modal: Option<assets::AssetModal>,
    pub(super) asset_clipboard: Option<assets::AssetClipboardEntry>,
    pub(super) hovered_asset_folder: Option<String>,
    pub(super) custom_props: std::collections::HashMap<String, String>,
    pub(super) tilemap_active_layer: usize,
    pub(super) tilemap_selected_frame: Option<String>,
    pub(super) tilemap_eraser: bool,
    pub(super) atlas_editor: Option<inspector::AtlasEditorState>,
    pub(super) trust_store: Option<PathBuf>,
    pub(super) workspace_root: PathBuf,
    pub(super) workspace_trusted: bool,
    pub(super) trust_modal_open: bool,
    pub(super) editor_plugins: crate::plugins::EditorPluginHost,
    pub(super) active_bottom_tab: Option<String>,
    pub(in crate::app) undo_history: undo::UndoHistory,
    pub(super) pointer_down: bool,
    pub(super) gizmo_snap_enabled: bool,
    pub(super) gizmo_snap_step: f64,
    pub(super) gizmo_drag: Option<viewport::GizmoDragState>,
}

impl EditorApp {
    pub fn new(scene: &Path) -> Result<Self> {
        Self::new_with_trust_store(scene, pite_project::trust_store_path())
    }

    pub(crate) fn new_with_trust_store(scene: &Path, trust_store: Option<PathBuf>) -> Result<Self> {
        let project_dir = pite_project::find_project_root(scene);
        let workspace_root = pite_project::workspace_root(scene, project_dir.as_deref());
        let workspace_trusted = Self::is_trusted_in_store(trust_store.as_deref(), &workspace_root);
        let mut session = GameSession::open_with_options(
            scene,
            SessionOptions {
                no_reload: false,
                safe_mode: !workspace_trusted,
                allow_plugin_errors: true,
            },
        )?;
        session.set_pause_on_error(true);
        let view_size = project_dir
            .as_deref()
            .and_then(|dir| pite_project::load_manifest(dir).ok())
            .map_or_else(
                || {
                    let d = pite_project::ProjectMeta::default();
                    (d.window_width, d.window_height)
                },
                |m| (m.project.window_width, m.project.window_height),
            );
        let custom_props = Self::load_custom_props(project_dir.as_deref());
        if let Some(dir) = &project_dir {
            let _ = pite_assets::reimport_project(dir);
        }
        let initial_log = if workspace_trusted {
            "Pite editor ready.".to_string()
        } else {
            format!(
                "Pite editor ready (Safe Mode: untrusted workspace {} — Python scripts disabled).",
                workspace_root.display()
            )
        };
        let mut app = Self {
            session,
            scene_path: scene.to_path_buf(),
            project_dir,
            selected: None,
            console: vec![initial_log],
            seen_errors: HashSet::new(),
            code_file: None,
            code_text: String::new(),
            lsp: None,
            lsp_starter: None,
            lsp_status: "lsp: off".to_string(),
            lsp_hint: String::new(),
            lsp_completions: Vec::new(),
            lsp_completion_open: false,
            lsp_completion_offset: 0,
            lsp_completion_pending: Vec::new(),
            lsp_completion_selected: 0,
            code_row_tops: Vec::new(),
            code_galley_dy: 0.0,
            playing: false,
            last_frame: Instant::now(),
            add_node_modal: None,
            rename_node_modal: None,
            instance_modal: None,
            hovered_node_target: None,
            settings: None,
            open_nodes: HashSet::new(),
            open_seen: HashSet::new(),
            viewport: None,
            viewport_failed: false,
            viewport_tex: None,
            viewport_hovered: false,
            viewport_rect: None,
            viewport_pan: egui::Vec2::ZERO,
            viewport_zoom: 1.0,
            view_size,
            viewport_dirty: true,
            tab: Tab::Viewport,
            recent: Self::load_recent(),
            about_open: false,
            selected_asset: None,
            asset_modal: None,
            asset_clipboard: None,
            hovered_asset_folder: None,
            custom_props,
            tilemap_active_layer: 0,
            tilemap_selected_frame: None,
            tilemap_eraser: false,
            atlas_editor: None,
            trust_store,
            workspace_root,
            workspace_trusted,
            trust_modal_open: false,
            editor_plugins: crate::plugins::EditorPluginHost::default(),
            active_bottom_tab: None,
            undo_history: undo::UndoHistory::default(),
            pointer_down: false,
            gizmo_snap_enabled: false,
            gizmo_snap_step: 16.0,
            gizmo_drag: None,
        };
        let plugin_errs = app.session.plugin_errors.clone();
        for err in plugin_errs {
            app.log(err);
        }
        app.reload_editor_plugins();
        Ok(app)
    }

    pub(super) fn editor_snapshot(&self) -> crate::plugins::EditorSnapshot {
        let node_ids = self.session.host().with_tree(|tree| {
            tree.iter()
                .map(|n| n.id.as_str().to_string())
                .collect::<Vec<_>>()
        });
        crate::plugins::EditorSnapshot {
            selected_node: self.selected.clone(),
            scene_path: self.scene_path.to_string_lossy().into_owned(),
            node_ids,
        }
    }

    pub(super) fn reload_editor_plugins(&mut self) {
        self.editor_plugins.clear();
        self.active_bottom_tab = None;
        if !self.workspace_trusted {
            return;
        }
        let Some(dir) = self.project_dir.clone() else {
            return;
        };
        let snapshot = self.editor_snapshot();
        let (errors, actions) = self.editor_plugins.load_from_project(&dir, snapshot);
        self.apply_plugin_feedback(errors, actions);
    }

    pub(super) fn apply_plugin_feedback(
        &mut self,
        errors: Vec<String>,
        actions: Vec<crate::plugins::EditorAction>,
    ) {
        for err in errors {
            self.log(err);
        }
        for action in actions {
            match action {
                crate::plugins::EditorAction::Log(msg) => self.log(msg),
                crate::plugins::EditorAction::SetProp {
                    node_id,
                    key,
                    value,
                } => {
                    let changed = self.session.host().with_tree_mut(|tree| {
                        if let Some(node) = tree.get_mut(&pite_core::NodeId::from(node_id.clone()))
                        {
                            node.props.insert(key.clone(), value.clone());
                            true
                        } else {
                            false
                        }
                    });
                    if changed {
                        self.viewport_dirty = true;
                    } else {
                        self.log(format!("plugin set_prop: node {node_id:?} not found"));
                    }
                }
                crate::plugins::EditorAction::AddNode {
                    type_name,
                    name,
                    parent_id,
                } => {
                    let parent = parent_id
                        .map(pite_core::NodeId::from)
                        .or_else(|| self.session.host().with_tree(|t| t.root().cloned()));
                    let schemas = self.session.schemas().clone();
                    let res = self.session.host().with_tree_mut(|tree| {
                        ops::add_node_with_schemas(tree, parent, &type_name, &name, &schemas)
                    });
                    match res {
                        Ok(new_id) => {
                            self.record_inserted_subtree(&new_id);
                            self.viewport_dirty = true;
                            self.selected = Some(new_id.as_str().to_string());
                        }
                        Err(e) => self.log(format!("plugin add_node failed: {e}")),
                    }
                }
                crate::plugins::EditorAction::OpenScene(path) => {
                    let resolved = if let Some(dir) = &self.project_dir {
                        let rel = path.strip_prefix("res://").unwrap_or(&path);
                        dir.join(rel)
                    } else {
                        PathBuf::from(&path)
                    };
                    self.open_scene_file(&resolved);
                }
                crate::plugins::EditorAction::SaveScene => {
                    self.save_scene();
                }
            }
        }
    }

    pub(super) fn log(&mut self, line: impl Into<String>) {
        self.console.push(line.into());
        if self.console.len() > 500 {
            self.console.drain(..self.console.len() - 500);
        }
    }

    pub(super) fn clear_console(&mut self) {
        self.console.clear();
    }

    pub(super) fn drain_script_errors(&mut self) {
        if let Some(err) = self.session.take_last_error() {
            self.playing = false;
            let log_msg = if !err.traceback.is_empty() {
                format!("{}\n{}", err.message, err.traceback)
            } else {
                err.message.clone()
            };
            self.log(log_msg);
            if let Some(file) = &err.file {
                let p = Path::new(file);
                if p.exists() {
                    self.open_asset(p);
                }
            }
        }
        for err in self.session.errors() {
            if self.seen_errors.insert(err.clone()) {
                self.log(err);
            }
        }
    }

    pub(super) fn is_open(&mut self, id: &str) -> bool {
        if !self.open_seen.contains(id) {
            self.open_seen.insert(id.to_string());
            self.open_nodes.insert(id.to_string());
            return true;
        }
        self.open_nodes.contains(id)
    }

    pub(super) fn debug_info(&mut self, ctx: &egui::Context) {
        let lines = [
            format!("pite {}", env!("CARGO_PKG_VERSION")),
            format!("scene {}", self.scene_path.display()),
            format!(
                "project {}",
                self.project_dir
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "-".to_string())
            ),
            format!("lsp {}", self.lsp_status),
        ];
        for line in &lines {
            self.log(line.clone());
        }
        ctx.copy_text(lines.join("\n"));
        self.log("debug info copied to clipboard.".to_string());
    }

    /// Undo the most recent non-code-editor mutation.
    pub(super) fn undo(&mut self) {
        let Some(cmd) = self.undo_history.pop_undo() else {
            return;
        };
        match self.apply_undo_command(&cmd, true) {
            Ok(()) => {
                self.undo_history.push_redo(cmd);
                self.viewport_dirty = true;
            }
            Err(e) => self.log(format!("undo failed: {e}")),
        }
    }

    /// Redo the most recently undone non-code-editor mutation.
    pub(super) fn redo(&mut self) {
        let Some(cmd) = self.undo_history.pop_redo() else {
            return;
        };
        match self.apply_undo_command(&cmd, false) {
            Ok(()) => {
                self.undo_history.push_undo_without_clearing_redo(cmd);
                self.viewport_dirty = true;
            }
            Err(e) => self.log(format!("redo failed: {e}")),
        }
    }

    fn apply_undo_command(&mut self, cmd: &undo::UndoCommand, is_undo: bool) -> Result<()> {
        match cmd {
            undo::UndoCommand::SetProp {
                id, key, old, new, ..
            } => {
                let target = if is_undo { old } else { new };
                self.session.host().with_tree_mut(|t| match target {
                    Some(v) => ops::set_prop(t, id, key, v.clone()),
                    None => ops::remove_prop(t, id, key),
                })?;
            }
            undo::UndoCommand::RenameNode {
                id,
                old_name,
                new_name,
            } => {
                let target_name = if is_undo { old_name } else { new_name };
                self.session
                    .host()
                    .with_tree_mut(|t| ops::rename_node(t, id, target_name))?;
            }
            undo::UndoCommand::MoveNode {
                id,
                old_parent,
                old_index,
                new_parent,
                new_index,
            } => {
                let (parent, index) = if is_undo {
                    (old_parent, *old_index)
                } else {
                    (new_parent, *new_index)
                };
                self.session.host().with_tree_mut(|t| {
                    if let Some(p) = parent {
                        ops::place_node(t, id, p, index)
                    } else {
                        ops::move_node(t, id, None)
                    }
                })?;
            }
            undo::UndoCommand::InsertSubtree { snapshot } => {
                if is_undo {
                    self.session
                        .host()
                        .with_tree_mut(|t| ops::remove_node(t, &snapshot.root_id))?;
                    if self.selected.as_deref() == Some(snapshot.root_id.as_str()) {
                        self.selected = None;
                    }
                } else {
                    self.session
                        .host()
                        .with_tree_mut(|t| undo::restore_subtree(t, snapshot))?;
                    self.selected = Some(snapshot.root_id.to_string());
                }
            }
            undo::UndoCommand::RemoveSubtree { snapshot } => {
                if is_undo {
                    self.session
                        .host()
                        .with_tree_mut(|t| undo::restore_subtree(t, snapshot))?;
                    self.selected = Some(snapshot.root_id.to_string());
                } else {
                    self.session
                        .host()
                        .with_tree_mut(|t| ops::remove_node(t, &snapshot.root_id))?;
                    if self.selected.as_deref() == Some(snapshot.root_id.as_str()) {
                        self.selected = None;
                    }
                }
            }
            undo::UndoCommand::TileMapStroke {
                node_id,
                path,
                layer,
                cells,
                ..
            } => {
                let mut doc = pite_scene::load_tilemap(path)?;
                for c in cells {
                    let target = if is_undo { &c.old } else { &c.new };
                    match target {
                        Some(cell) => {
                            doc.set_cell(*layer, c.x, c.y, cell.clone());
                        }
                        None => {
                            doc.erase_cell(*layer, c.x, c.y);
                        }
                    }
                }
                pite_scene::save_tilemap(path, &doc)?;
                self.session.host().set_tilemap_doc(node_id, doc);
                self.session.rebuild_physics();
            }
            undo::UndoCommand::AtlasEdit { path, old, new, .. } => {
                let target = if is_undo { old } else { new };
                pite_render::atlas::save_atlas(path, target)?;
                if let Some(ed) = self.atlas_editor.as_mut() {
                    if &ed.path == path {
                        ed.atlas = target.clone();
                        ed.dirty = false;
                    }
                }
                self.session.dirty_assets.insert(path.clone());
            }
        }
        Ok(())
    }

    /// Set a node property and push a typed undo command (coalesced when `coalesce_key` is active).
    pub(super) fn set_prop_recorded(
        &mut self,
        id: &NodeId,
        key: &str,
        value: pite_core::PropValue,
        coalesce_key: Option<String>,
    ) -> Result<()> {
        let old = self
            .session
            .host()
            .with_tree(|t| t.get(id).and_then(|n| n.props.get(key).cloned()));
        if old.as_ref() == Some(&value) {
            return Ok(());
        }
        self.session
            .host()
            .with_tree_mut(|t| ops::set_prop(t, id, key, value.clone()))?;
        self.undo_history.push(undo::UndoCommand::SetProp {
            id: id.clone(),
            key: key.to_string(),
            old,
            new: Some(value),
            coalesce_key,
        });
        self.viewport_dirty = true;
        Ok(())
    }

    /// Remove a node property and push a typed undo command.
    pub(super) fn remove_prop_recorded(&mut self, id: &NodeId, key: &str) -> Result<()> {
        let old = self
            .session
            .host()
            .with_tree(|t| t.get(id).and_then(|n| n.props.get(key).cloned()));
        if old.is_none() {
            return Ok(());
        }
        self.session
            .host()
            .with_tree_mut(|t| ops::remove_prop(t, id, key))?;
        self.undo_history.push(undo::UndoCommand::SetProp {
            id: id.clone(),
            key: key.to_string(),
            old,
            new: None,
            coalesce_key: None,
        });
        self.viewport_dirty = true;
        Ok(())
    }

    /// Rename a node and push a typed undo command.
    pub(super) fn rename_node_recorded(&mut self, id: &NodeId, new_name: &str) -> Result<()> {
        let trimmed = new_name.trim().to_string();
        let old_name = self
            .session
            .host()
            .with_tree(|t| t.get(id).map(|n| n.name.clone()))
            .ok_or_else(|| anyhow::anyhow!("node `{id}` does not exist"))?;
        if old_name == trimmed {
            return Ok(());
        }
        self.session
            .host()
            .with_tree_mut(|t| ops::rename_node(t, id, &trimmed))?;
        self.undo_history.push(undo::UndoCommand::RenameNode {
            id: id.clone(),
            old_name,
            new_name: trimmed,
        });
        self.viewport_dirty = true;
        Ok(())
    }

    /// Place `id` under `new_parent` at `index` and push a typed undo command.
    pub(super) fn place_node_recorded(
        &mut self,
        id: &NodeId,
        new_parent: &NodeId,
        index: usize,
    ) -> Result<()> {
        let (old_parent, old_index) = self.session.host().with_tree(|t| {
            let p = t.get(id).and_then(|n| n.parent.clone());
            let idx = p
                .as_ref()
                .and_then(|pid| t.children_of(pid).iter().position(|c| c == id))
                .unwrap_or(0);
            (p, idx)
        });
        self.session
            .host()
            .with_tree_mut(|t| ops::place_node(t, id, new_parent, index))?;
        let (actual_parent, actual_index) = self.session.host().with_tree(|t| {
            let p = t.get(id).and_then(|n| n.parent.clone());
            let idx = p
                .as_ref()
                .and_then(|pid| t.children_of(pid).iter().position(|c| c == id))
                .unwrap_or(0);
            (p, idx)
        });
        if old_parent != actual_parent || old_index != actual_index {
            self.undo_history.push(undo::UndoCommand::MoveNode {
                id: id.clone(),
                old_parent,
                old_index,
                new_parent: actual_parent,
                new_index: actual_index,
            });
        }
        self.viewport_dirty = true;
        Ok(())
    }

    /// Remove `id` (and its subtree) and push a typed undo command.
    pub(super) fn remove_node_recorded(&mut self, id: &NodeId) -> Result<()> {
        let snapshot = self
            .session
            .host()
            .with_tree(|t| undo::capture_subtree(t, id));
        self.session
            .host()
            .with_tree_mut(|t| ops::remove_node(t, id))?;
        if let Some(snapshot) = snapshot {
            self.undo_history
                .push(undo::UndoCommand::RemoveSubtree { snapshot });
        }
        if self.selected.as_deref() == Some(id.as_str()) {
            self.selected = None;
        }
        self.viewport_dirty = true;
        Ok(())
    }

    /// Record a newly inserted subtree (`add_node`, `duplicate_node`, `instantiate_scene`).
    pub(super) fn record_inserted_subtree(&mut self, root_id: &NodeId) {
        if let Some(snapshot) = self
            .session
            .host()
            .with_tree(|t| undo::capture_subtree(t, root_id))
        {
            self.undo_history
                .push(undo::UndoCommand::InsertSubtree { snapshot });
        }
    }
}

impl eframe::App for EditorApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let cmd = |key: egui::Key| {
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(key))
        };
        let cmd_shift = |key: egui::Key| {
            ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(key))
        };
        if cmd(egui::Key::S) {
            self.save_all();
        }
        if cmd(egui::Key::N) {
            self.new_scene_via_dialog();
        }
        if cmd(egui::Key::O) {
            self.open_scene_via_dialog();
        }
        if cmd_shift(egui::Key::S) {
            self.save_scene_as_via_dialog();
        }
        if cmd(egui::Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F5)) {
            self.stop();
        } else if ctx.input(|i| i.key_pressed(egui::Key::F5)) || cmd(egui::Key::R) {
            self.toggle_play();
        }

        let root = self
            .project_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        self.show_asset_modals(ctx, &root);
        self.show_node_modals(ctx);
        self.show_trust_modal(ctx);
        self.handle_os_drop(ctx, &root);

        self.pointer_down = ctx.input(|i| i.pointer.any_down());
        if !self.pointer_down {
            self.undo_history.end_coalesce();
        }
        if self.tab != Tab::Code && !ctx.egui_wants_keyboard_input() {
            if cmd(egui::Key::Z) {
                self.undo();
            } else if cmd(egui::Key::Y) || cmd_shift(egui::Key::Z) {
                self.redo();
            }
        }
        if self.tab != Tab::Code {
            if cmd(egui::Key::A) {
                let parent = self.selected.clone().map(NodeId::from);
                self.open_add_node_modal(parent);
            }
            if cmd_shift(egui::Key::A) {
                let parent = self.selected.clone().map(NodeId::from);
                self.open_instance_modal(parent);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.open_rename_modal(&sel);
                } else if let Some(sel) = self.selected.clone().map(NodeId::from) {
                    self.open_rename_node_modal(sel);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(sel) = self.selected_asset.clone() {
                    let is_dir = root
                        .join(sel.replace('/', std::path::MAIN_SEPARATOR_STR))
                        .is_dir();
                    self.open_delete_modal(&sel, is_dir);
                } else if let Some(sel) = self.selected.clone().map(NodeId::from) {
                    self.delete_node(&sel);
                }
            }
            if cmd(egui::Key::ArrowUp) {
                if let Some(sel) = self.selected.clone().map(NodeId::from) {
                    self.move_sibling(&sel, -1);
                }
            }
            if cmd(egui::Key::ArrowDown) {
                if let Some(sel) = self.selected.clone().map(NodeId::from) {
                    self.move_sibling(&sel, 1);
                }
            }
            if cmd(egui::Key::C) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.asset_clipboard = Some(assets::AssetClipboardEntry {
                        rel_path: sel,
                        is_cut: false,
                    });
                }
            }
            if cmd(egui::Key::X) {
                if let Some(sel) = self.selected_asset.clone() {
                    self.asset_clipboard = Some(assets::AssetClipboardEntry {
                        rel_path: sel,
                        is_cut: true,
                    });
                }
            }
            if cmd(egui::Key::V) {
                let target_dir = match &self.selected_asset {
                    Some(sel) => {
                        let fs = root.join(sel.replace('/', std::path::MAIN_SEPARATOR_STR));
                        if fs.is_dir() {
                            sel.clone()
                        } else {
                            Path::new(sel)
                                .parent()
                                .and_then(|p| p.to_str())
                                .unwrap_or("")
                                .to_string()
                        }
                    }
                    None => String::new(),
                };
                self.execute_asset_paste(&target_dir);
            }
            if cmd(egui::Key::D) {
                if self.selected_asset.is_none() && self.selected.is_some() {
                    self.duplicate_selected_node();
                } else if let Some(sel) = self.selected_asset.clone() {
                    self.execute_asset_duplicate(&sel);
                }
            }
        }
        if self.playing {
            let delta = self.last_frame.elapsed().as_secs_f64().min(0.1);
            self.last_frame = Instant::now();
            self.pump_game_input(ctx);
            self.session.frame(delta);
            self.drain_script_errors();
            ctx.request_repaint();
        } else if self.session.poll_watch() {
            self.viewport_dirty = true;
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.hovered_asset_folder = None;
        self.hovered_node_target = None;

        egui::Panel::top("menu").show(ui, |ui| {
            // Everything lives inside the MenuBar scope: MenuBar claims the
            // full row width, so siblings after it in an outer horizontal
            // row get zero space and vanish.
            egui::MenuBar::new().ui(ui, |ui| {
                ui.style_mut().spacing.button_padding = egui::vec2(8.0, 4.0);
                ui.menu_button("Scene", |ui| {
                    apply_menu_text_style(ui);
                    if ui.button("New Scene  Ctrl+N").clicked() {
                        self.new_scene_via_dialog();
                        ui.close();
                    }
                    if ui.button("Open Scene…  Ctrl+O").clicked() {
                        self.open_scene_via_dialog();
                        ui.close();
                    }
                    if self.recent.is_empty() {
                        ui.add_enabled(false, egui::Button::new("Open Recent"));
                    } else {
                        ui.menu_button("Open Recent", |ui| {
                            apply_menu_text_style(ui);
                            let recent = self.recent.clone();
                            for path in &recent {
                                if ui.button(path.display().to_string()).clicked() {
                                    let path = path.clone();
                                    self.open_scene_file(&path);
                                    ui.close();
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui.button("Save  Ctrl+S").clicked() {
                        self.save_all();
                        ui.close();
                    }
                    if ui.button("Save Scene As…  Ctrl+Shift+S").clicked() {
                        self.save_scene_as_via_dialog();
                        ui.close();
                    }
                    ui.separator();
                    let play_menu_label = if self.playing {
                        "Pause  F5 / Ctrl+R"
                    } else {
                        "Play  F5 / Ctrl+R"
                    };
                    if ui.button(play_menu_label).clicked() {
                        self.toggle_play();
                        ui.close();
                    }
                    if ui.button("Stop  Shift+F5").clicked() {
                        self.stop();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit  Ctrl+Q").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    apply_menu_text_style(ui);
                    let undo_label = match self.undo_history.undo_label() {
                        Some(l) => format!("Undo {l}  Ctrl+Z"),
                        None => "Undo  Ctrl+Z".to_string(),
                    };
                    if ui
                        .add_enabled(self.undo_history.can_undo(), egui::Button::new(undo_label))
                        .clicked()
                    {
                        self.undo();
                        ui.close();
                    }
                    let redo_label = match self.undo_history.redo_label() {
                        Some(l) => format!("Redo {l}  Ctrl+Y"),
                        None => "Redo  Ctrl+Y".to_string(),
                    };
                    if ui
                        .add_enabled(self.undo_history.can_redo(), egui::Button::new(redo_label))
                        .clicked()
                    {
                        self.redo();
                        ui.close();
                    }
                });
                ui.menu_button("Project", |ui| {
                    apply_menu_text_style(ui);
                    if ui.button("Project Settings…").clicked() {
                        self.open_settings();
                        ui.close();
                    }
                });
                let menu_actions = self.editor_plugins.menu_actions();
                if !menu_actions.is_empty() {
                    let mut clicked_action: Option<(String, String)> = None;
                    ui.menu_button("Plugins", |ui| {
                        apply_menu_text_style(ui);
                        for (plugin_id, label) in &menu_actions {
                            if ui.button(label).clicked() {
                                clicked_action = Some((plugin_id.clone(), label.clone()));
                                ui.close();
                            }
                        }
                    });
                    if let Some((plugin_id, label)) = clicked_action {
                        let snapshot = self.editor_snapshot();
                        let (errors, actions) = self
                            .editor_plugins
                            .trigger_menu_action(&plugin_id, &label, snapshot);
                        self.apply_plugin_feedback(errors, actions);
                    }
                }
                ui.menu_button("Help", |ui| {
                    apply_menu_text_style(ui);
                    if ui.button("Repository").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab("https://github.com/piteengine/pite"));
                    }
                    if ui.button("Issues").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://github.com/piteengine/pite/issues",
                        ));
                    }
                    ui.separator();
                    if ui.button("About Pite").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                    if ui.button("Copy Debug Info").clicked() {
                        self.debug_info(ui.ctx());
                        ui.close();
                    }
                });
                // Centered Godot-style workspace switcher (Viewport / Code).
                let row_id = ui.scope_id().with("top_center_tabs_w");
                let last_w = ui.data(|d| d.get_temp::<f32>(row_id)).unwrap_or(160.0);
                let target_left = ui.max_rect().center().x - last_w * 0.5;
                let pad = (target_left - ui.cursor().left()).max(8.0);
                ui.add_space(pad);
                let start_x = ui.cursor().left();
                let tabs = [
                    (Tab::Viewport, Icon::Node2D.as_str(), "Viewport"),
                    (Tab::Code, Icon::Script.as_str(), "Code"),
                ];
                for (idx, (target, icon, label)) in tabs.into_iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(14.0);
                    }
                    let active = self.tab == target;
                    let color = if active {
                        crate::theme::ACCENT
                    } else {
                        crate::theme::FAINT
                    };
                    let mut text = egui::RichText::new(format!("{icon} {label}")).color(color);
                    if active {
                        text = text.strong();
                    }
                    if ui.add(egui::Button::new(text).frame(false)).clicked() {
                        self.tab = target;
                    }
                }
                let tabs_w = (ui.cursor().left() - start_x - ui.spacing().item_spacing.x).max(0.0);
                ui.data_mut(|d| d.insert_temp(row_id, tabs_w));

                // Transport controls pinned to the right end, Godot-style:
                // the same actions as the Run menu, always visible.
                // Right-to-left places the first widget rightmost, so Stop
                // comes first to keep the Play, Stop order.
                let (play_icon, play_tip) = if self.playing {
                    (Icon::Pause, "Pause the scene (F5 / Ctrl+R)")
                } else {
                    (Icon::Play, "Run the scene (F5 / Ctrl+R)")
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_button(ui, Icon::Stop, "Stop and reset the scene (Shift+F5)")
                        .clicked()
                    {
                        self.stop();
                    }
                    if icons::icon_button(ui, play_icon, play_tip).clicked() {
                        self.toggle_play();
                    }
                });
            });
        });

        self.show_safe_mode_banner(ui);

        if self.about_open {
            egui::Window::new("About Pite")
                .open(&mut self.about_open)
                .show(ui, |ui| {
                    ui.label(format!("Pite game engine {}", env!("CARGO_PKG_VERSION")));
                    ui.label("Scene-tree 2D engine: Rust core, embedded Python, egui editor.");
                    ui.horizontal(|ui| {
                        if ui.button("Repository").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                "https://github.com/piteengine/pite",
                            ));
                        }
                        if ui.button("Issues").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                "https://github.com/piteengine/pite/issues",
                            ));
                        }
                    });
                });
        }

        egui::Panel::left("left")
            .default_size(240.0)
            .min_size(240.0)
            .max_size(360.0)
            .resizable(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Scene");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(
                            ui,
                            Icon::Scene,
                            "Instantiate Child Scene… (Ctrl+Shift+A)",
                        )
                        .clicked()
                        {
                            let parent = self.selected.clone().map(NodeId::from);
                            self.open_instance_modal(parent);
                        }
                        if icons::icon_button(ui, Icon::Add, "Add Child Node… (Ctrl+A)").clicked()
                        {
                            let parent = self.selected.clone().map(NodeId::from);
                            self.open_add_node_modal(parent);
                        }
                    });
                });
                let tree_h = (ui.available_height() * 0.52).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("tree")
                    .max_height(tree_h)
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
                            let has_node_dnd = egui::DragAndDrop::has_payload_of_type::<
                                tree::NodeDndPayload,
                            >(ui.ctx());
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
                                    egui::Stroke::new(
                                        1.5_f32,
                                        egui::Color32::from_rgb(11, 147, 135),
                                    ),
                                    egui::StrokeKind::Middle,
                                );
                            }
                            if let Some(dragged) =
                                resp.dnd_release_payload::<tree::NodeDndPayload>()
                            {
                                if let Some(root) =
                                    self.session.host().with_tree(|t| t.root().cloned())
                                {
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
                                        Err(e) => self.log(format!("move failed: {e:#}")),
                                    }
                                }
                            }
                        }
                    });
                ui.separator();
                let root = self
                    .project_dir
                    .clone()
                    .unwrap_or_else(|| PathBuf::from("."));
                ui.horizontal(|ui| {
                    ui.heading("Assets");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(ui, icons::Icon::FolderPlus, "New Folder…").clicked()
                        {
                            let parent_rel = match &self.selected_asset {
                                Some(sel) => {
                                    let fs =
                                        root.join(sel.replace('/', std::path::MAIN_SEPARATOR_STR));
                                    if fs.is_dir() {
                                        sel.clone()
                                    } else {
                                        Path::new(sel)
                                            .parent()
                                            .and_then(|p| p.to_str())
                                            .unwrap_or("")
                                            .to_string()
                                    }
                                }
                                None => String::new(),
                            };
                            self.open_new_folder_modal(&parent_rel);
                        }
                        if icons::icon_button(ui, icons::Icon::FilePlus, "New File…").clicked() {
                            let parent_rel = match &self.selected_asset {
                                Some(sel) => {
                                    let fs =
                                        root.join(sel.replace('/', std::path::MAIN_SEPARATOR_STR));
                                    if fs.is_dir() {
                                        sel.clone()
                                    } else {
                                        Path::new(sel)
                                            .parent()
                                            .and_then(|p| p.to_str())
                                            .unwrap_or("")
                                            .to_string()
                                    }
                                }
                                None => String::new(),
                            };
                            self.open_new_file_modal(&parent_rel, assets::NewFileKind::Empty);
                        }
                    });
                });
                egui::ScrollArea::new([true, true])
                    .id_salt("assets")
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
                            if egui::DragAndDrop::has_any_payload(ui.ctx())
                                && resp.contains_pointer()
                            {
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
                                        egui::Stroke::new(
                                            1.5_f32,
                                            egui::Color32::from_rgb(11, 147, 135),
                                        ),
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
                                        egui::Stroke::new(
                                            1.5_f32,
                                            egui::Color32::from_rgb(220, 80, 80),
                                        ),
                                        egui::StrokeKind::Middle,
                                    );
                                }
                            }
                            if let Some(dragged) =
                                resp.dnd_release_payload::<assets::AssetDndPayload>()
                            {
                                let parent = Path::new(&dragged.rel_path)
                                    .parent()
                                    .unwrap_or(Path::new(""));
                                if !parent.as_os_str().is_empty() {
                                    self.execute_asset_move(&dragged.rel_path, "");
                                }
                            }
                        }
                    });
            });

        let panel_id = ui.scope_id().with("inspector");
        let resize_id = panel_id.with("__resize");
        let user_width_id = ui.make_persistent_id("inspector_user_width");
        let mut user_width = ui
            .data_mut(|d| d.get_temp::<f32>(user_width_id))
            .unwrap_or(320.0);

        if let Some(resize_resp) = ui.read_response(resize_id) {
            if resize_resp.dragged() || resize_resp.drag_stopped() {
                if let Some(pointer) = resize_resp.interact_pointer_pos() {
                    user_width = (ui.max_rect().right() - pointer.x).clamp(260.0, 560.0);
                    ui.data_mut(|d| d.insert_temp(user_width_id, user_width));
                }
            }
        }

        egui::Panel::right("inspector")
            .exact_size(user_width)
            .resizable(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("inspector")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading("Inspector");
                        match self.selected.clone() {
                            Some(id) => self.show_inspector(ui, &id),
                            None if self.atlas_editor.is_some() => {
                                self.show_atlas_editor(ui, true);
                            }
                            None => {
                                ui.label("Select a node or double-click a .ptatlas file.");
                            }
                        }
                    })
            });

        egui::Panel::bottom("console")
            .default_size(120.0)
            .min_size(120.0)
            .max_size(240.0)
            .resizable(true)
            .show(ui, |ui| {
                let plugin_tabs = self.editor_plugins.bottom_panel_tabs();
                ui.horizontal(|ui| {
                    if plugin_tabs.is_empty() {
                        ui.heading("Console");
                    } else {
                        if ui
                            .selectable_label(self.active_bottom_tab.is_none(), "Console")
                            .clicked()
                        {
                            self.active_bottom_tab = None;
                        }
                        for (id, title) in &plugin_tabs {
                            let active = self.active_bottom_tab.as_deref() == Some(id.as_str());
                            if ui.selectable_label(active, title).clicked() {
                                self.active_bottom_tab = Some(id.clone());
                            }
                        }
                    }
                    if self.active_bottom_tab.is_none() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icons::icon_button(ui, Icon::Trash, "Clear console output").clicked()
                            {
                                self.clear_console();
                            }
                        });
                    }
                });
                if let Some(plugin_id) = self.active_bottom_tab.clone() {
                    let snapshot = self.editor_snapshot();
                    let (errors, actions) = self
                        .editor_plugins
                        .draw_bottom_panel(&plugin_id, ui, snapshot);
                    self.apply_plugin_feedback(errors, actions);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("console")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.console {
                                ui.monospace(line);
                            }
                        });
                }
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| match self.tab {
                Tab::Viewport => {
                    ui.label(self.scene_path.to_string_lossy().as_ref());
                    if icons::icon_button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                        self.save_all();
                    }
                }
                Tab::Code => {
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
                }
            });
            ui.separator();
            match self.tab {
                Tab::Viewport => self.show_viewport(ui),
                Tab::Code => self.show_code(ui),
            }
        });

        self.show_settings(&ctx);
        self.show_asset_drag_preview(&ctx);
        self.show_node_drag_preview(&ctx);
    }
}
