// SPDX-License-Identifier: MIT OR Apache-2.0
//! Owns top-level editor application state, docking layout, and frame orchestration.
mod animation;
mod animation_curve;
mod assets;
mod assets_fs;
mod bridge_handler;
mod code;
mod dock;
mod frame;
mod inspector;
mod menu;
mod project_manager;
mod scene;
mod settings;
#[cfg(test)]
mod tests;
mod tree;
mod undo;
mod undo_ops;
mod viewport;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::Result;
use eframe::egui;
use pite_core::{Node, NodeId};
use pite_render::OffscreenRenderer;
use pite_runtime::{GameSession, SessionOptions};

#[cfg(test)]
use crate::icons;
use crate::lsp::{self, LspClient, LspOutcome};
use crate::ops;

pub(crate) use menu::{apply_menu_text_style, MenuSeparatorTracker};
pub use project_manager::AgentScaffoldHook;
use project_manager::{ManagerAction, ProjectManager};
use settings::SettingsDraft;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Viewport,
    Code,
}

/// Which save action was blocked by the playtest state guard, so the warning
/// modal can retry it when the user chooses to save anyway.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PlaytestSaveAction {
    Save,
    SaveAs,
}

enum ShellMode {
    Manager(Box<ProjectManager>),
    Editor(Box<EditorApp>),
}

struct PiteShell {
    mode: ShellMode,
    agent_scaffold: Option<AgentScaffoldHook>,
}

impl eframe::App for PiteShell {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let ShellMode::Editor(editor) = &mut self.mode {
            editor.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let transition = match &mut self.mode {
            ShellMode::Manager(manager) => manager.show(ui).map(|act| match act {
                ManagerAction::OpenScene(scene) => ShellTransition::OpenScene(scene),
            }),
            ShellMode::Editor(editor) => {
                editor.ui(ui, frame);
                editor
                    .return_to_manager_requested
                    .then_some(ShellTransition::ReturnToManager)
            }
        };

        match transition {
            Some(ShellTransition::OpenScene(scene)) => match open_editor_app(&scene) {
                Ok(editor) => {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Title("Pite Editor".into()));
                    self.mode = ShellMode::Editor(Box::new(editor));
                }
                Err(err) => {
                    if let ShellMode::Manager(manager) = &mut self.mode {
                        manager.set_error(format!("Cannot open scene: {err:#}"));
                    }
                }
            },
            Some(ShellTransition::ReturnToManager) => {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title("Pite Projects".into()));
                self.mode = ShellMode::Manager(Box::new(ProjectManager::new(self.agent_scaffold)));
            }
            None => {}
        }
    }
}

enum ShellTransition {
    OpenScene(PathBuf),
    ReturnToManager,
}

fn open_editor_app(scene: &Path) -> Result<EditorApp> {
    let mut app = EditorApp::new(scene)?;
    app.enable_bridge();
    if let Some(dir) = app.project_dir.clone() {
        if let Err(err) = pite_project::record_project_open(&dir) {
            app.log(format!("cannot record recent project: {err:#}"));
        }
    }
    Ok(app)
}

fn run_shell(title: &str, shell: PiteShell) -> Result<()> {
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
        title,
        options,
        Box::new(|cc| {
            crate::theme::apply(&cc.egui_ctx);
            Ok(Box::new(shell) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| anyhow::anyhow!("editor failed: {e}"))?;
    Ok(())
}

pub fn launch(scene: &Path) -> Result<()> {
    launch_with_options(scene, None)
}

pub fn launch_with_options(scene: &Path, agent_scaffold: Option<AgentScaffoldHook>) -> Result<()> {
    let app = open_editor_app(scene)?;
    run_shell(
        "Pite Editor",
        PiteShell {
            mode: ShellMode::Editor(Box::new(app)),
            agent_scaffold,
        },
    )
}

pub fn launch_project_manager(agent_scaffold: Option<AgentScaffoldHook>) -> Result<()> {
    run_shell(
        "Pite Projects",
        PiteShell {
            mode: ShellMode::Manager(Box::new(ProjectManager::new(agent_scaffold))),
            agent_scaffold,
        },
    )
}

const KEYS_MAP: &[(egui::Key, &str)] = &[
    (egui::Key::Space, "Space"),
    (egui::Key::Enter, "Enter"),
    (egui::Key::Escape, "Escape"),
    (egui::Key::Tab, "Tab"),
    (egui::Key::Backspace, "Backspace"),
    (egui::Key::ArrowLeft, "ArrowLeft"),
    (egui::Key::ArrowRight, "ArrowRight"),
    (egui::Key::ArrowUp, "ArrowUp"),
    (egui::Key::ArrowDown, "ArrowDown"),
    (egui::Key::A, "A"),
    (egui::Key::B, "B"),
    (egui::Key::C, "C"),
    (egui::Key::D, "D"),
    (egui::Key::E, "E"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::I, "I"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::L, "L"),
    (egui::Key::M, "M"),
    (egui::Key::N, "N"),
    (egui::Key::O, "O"),
    (egui::Key::P, "P"),
    (egui::Key::Q, "Q"),
    (egui::Key::R, "R"),
    (egui::Key::S, "S"),
    (egui::Key::T, "T"),
    (egui::Key::U, "U"),
    (egui::Key::V, "V"),
    (egui::Key::W, "W"),
    (egui::Key::X, "X"),
    (egui::Key::Y, "Y"),
    (egui::Key::Z, "Z"),
    (egui::Key::Num0, "0"),
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
    (egui::Key::Num4, "4"),
    (egui::Key::Num5, "5"),
    (egui::Key::Num6, "6"),
    (egui::Key::Num7, "7"),
    (egui::Key::Num8, "8"),
    (egui::Key::Num9, "9"),
];

pub struct EditorApp {
    pub(super) session: GameSession,
    pub(super) scene_path: PathBuf,
    pub(super) project_dir: Option<PathBuf>,
    pub(super) selected: Option<String>,
    pub(super) console: Vec<String>,
    pub(super) seen_errors: HashSet<String>,
    pub(super) code_file: Option<PathBuf>,
    pub(super) code_text: String,
    pub(super) lsp_client: Option<LspClient>,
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
    /// True from the first Play until Stop. The session may be paused, but it
    /// still holds playtest state and must not be written back as scene data.
    pub(super) play_session_active: bool,
    pub(super) playtest_save_modal_open: bool,
    pub(super) playtest_save_action: Option<PlaytestSaveAction>,
    /// Focus the non-destructive Skip button when the warning first appears.
    pub(super) playtest_save_focus_default: bool,
    pub(super) last_frame: Instant,
    pub(super) add_node_modal: Option<tree::AddNodeModal>,
    pub(super) rename_node_modal: Option<tree::RenameNodeModal>,
    pub(super) instance_modal: Option<tree::InstanceSceneModal>,
    pub(super) tilemap_setup_modal: Option<tree::TilemapSetupModal>,
    pub(super) tilemap_layer_rename_modal: Option<tree::TilemapLayerRenameModal>,
    pub(super) tilemap_layer_delete_modal: Option<tree::TilemapLayerDeleteModal>,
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
    pub(super) tilemap_recent_frames: Vec<String>,
    pub(super) tilemap_pen: bool,
    pub(super) tilemap_eraser: bool,
    pub(super) tilemap_current_layer_only: bool,
    pub(super) tilemap_sheet_tex: Option<(String, egui::TextureHandle)>,
    pub(super) atlas_editor: Option<inspector::AtlasEditorState>,
    pub(super) anim_editor: animation::AnimEditorState,
    pub(super) trust_store: Option<PathBuf>,
    pub(super) workspace_root: PathBuf,
    pub(super) workspace_trusted: bool,
    pub(super) trust_modal_open: bool,
    pub(super) editor_plugins: crate::plugins::EditorPluginHost,
    pub(super) dock_layout: dock::DockLayout,
    pub(in crate::app) undo_history: undo::UndoHistory,
    pub(super) pointer_down: bool,
    pub(super) gizmo_snap_enabled: bool,
    pub(super) gizmo_snap_step: f64,
    pub(super) gizmo_drag: Option<viewport::GizmoDragState>,
    pub(super) viewport_tool: viewport::ViewportTool,
    pub(super) viewport_pick_menu: Option<(egui::Pos2, Vec<(String, String)>)>,
    pub(super) bridge: Option<crate::bridge::EditorBridge>,
    pub(super) return_to_manager_requested: bool,
    pub(super) confirm_manager_modal: bool,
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
            lsp_client: None,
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
            play_session_active: false,
            playtest_save_modal_open: false,
            playtest_save_action: None,
            playtest_save_focus_default: false,
            last_frame: Instant::now(),
            add_node_modal: None,
            rename_node_modal: None,
            instance_modal: None,
            tilemap_setup_modal: None,
            tilemap_layer_rename_modal: None,
            tilemap_layer_delete_modal: None,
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
            tilemap_recent_frames: Vec::new(),
            tilemap_pen: true,
            tilemap_eraser: false,
            tilemap_current_layer_only: false,
            tilemap_sheet_tex: None,
            atlas_editor: None,
            anim_editor: animation::AnimEditorState::default(),
            trust_store,
            workspace_root,
            workspace_trusted,
            trust_modal_open: false,
            editor_plugins: crate::plugins::EditorPluginHost::default(),
            dock_layout: dock::DockLayout::load(),
            undo_history: undo::UndoHistory::default(),
            pointer_down: false,
            gizmo_snap_enabled: false,
            gizmo_snap_step: 16.0,
            gizmo_drag: None,
            viewport_tool: viewport::ViewportTool::Select,
            viewport_pick_menu: None,
            bridge: None,
            return_to_manager_requested: false,
            confirm_manager_modal: false,
        };
        let plugin_errs = app.session.plugin_errors.clone();
        for err in plugin_errs {
            app.log(err);
        }
        pite_script::ensure_python_init();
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
                        if let Some(node) = tree.get_mut(&NodeId::from(node_id.clone())) {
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
                        .map(NodeId::from)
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

    pub(super) fn code_editor_id() -> egui::Id {
        egui::Id::unique("code-editor")
    }

    pub(super) fn request_focus(ctx: &egui::Context, id: egui::Id) {
        ctx.memory_mut(|m| m.request_focus(id));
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

    pub(super) fn with_selected_node_mut<R>(
        &mut self,
        f: impl FnOnce(&mut Node) -> R,
    ) -> Option<R> {
        let sel = self.selected_node_id()?;

        self.session
            .host()
            .with_tree_mut(|tree| tree.get_mut(&sel).map(f))
    }

    pub(super) fn selected_node_id(&self) -> Option<NodeId> {
        self.selected.as_ref().map(NodeId::from)
    }

    pub(super) fn is_node_selected(&self, node: &impl ToString) -> bool {
        self.selected.as_deref() == Some(&node.to_string())
    }
}

pub(in crate::app) struct DragPreview {
    pub(in crate::app) icon: &'static str,
    pub(in crate::app) icon_color: egui::Color32,
    pub(in crate::app) name: String,
    pub(in crate::app) target: Option<String>,
}

/// Renders a floating drag-and-drop preview tooltip near the pointer when `P` is being dragged.
pub(in crate::app) fn show_drag_preview<P: Send + Sync + 'static>(
    ctx: &egui::Context,
    id_salt: &str,
    describe: impl FnOnce(&P) -> DragPreview,
) {
    let Some(payload) = egui::DragAndDrop::payload::<P>(ctx) else {
        return;
    };
    let Some(pos) = ctx
        .input(|i| i.pointer.latest_pos())
        .or_else(|| ctx.pointer_interact_pos())
    else {
        return;
    };
    let preview = describe(&payload);

    egui::Area::new(egui::Id::unique(id_salt))
        .fixed_pos(pos + egui::vec2(16.0, 16.0))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(egui::Color32::from_rgb(20, 24, 29))
                .stroke(egui::Stroke::new(1.0, crate::theme::ACCENT))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(preview.icon).color(preview.icon_color));
                        ui.label(egui::RichText::new(&preview.name).strong());
                        if let Some(target) = &preview.target {
                            ui.label(egui::RichText::new("->").weak());
                            ui.label(egui::RichText::new(target).color(crate::theme::ACCENT));
                        }
                    });
                });
        });
}
