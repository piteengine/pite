// SPDX-License-Identifier: MIT OR Apache-2.0
//! Coordinates a running game session across scene tree, scripts, physics, and rendering.

mod physics;
mod rebuild;
mod render;
mod render_tilemap;
pub mod tilemap_cache;
mod update;
mod watcher;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(feature = "hot-reload")]
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
#[cfg(feature = "hot-reload")]
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use pite_core::{global_position, NodeId, NodeSchemaRegistry, NodeTree, PropValue};
use pite_physics::PhysicsWorld;
use pite_script::{Pyo3Backend, ScriptBackend, ScriptHost};

use crate::scenes::resolve_script;

use rebuild::InstanceSlot;
pub use tilemap_cache::BakedTileMap;

/// Configuration options for opening a [`GameSession`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionOptions {
    /// Disable filesystem watching and live hot reload.
    pub no_reload: bool,
    /// Safe Mode: build and render the scene tree without loading or executing Python scripts.
    pub safe_mode: bool,
    /// Record plugin load/runtime errors in `GameSession::plugin_errors` instead of failing `open`.
    pub allow_plugin_errors: bool,
}

/// Active game execution session managing scene nodes, script instances, physics simulation,
/// and live hot reload.
pub struct GameSession {
    host: Arc<ScriptHost>,
    schemas: Arc<NodeSchemaRegistry>,
    plugin_host: Arc<pite_script::PluginHost>,
    plugin_node_classes: HashMap<String, String>,
    pub plugin_errors: Vec<String>,
    allow_plugin_errors: bool,
    instances: Vec<InstanceSlot>,
    scene: PathBuf,
    scene_dir: PathBuf,
    project_dir: Option<PathBuf>,
    no_reload: bool,
    safe_mode: bool,
    #[cfg(feature = "hot-reload")]
    _watcher: Option<RecommendedWatcher>,
    #[cfg(feature = "hot-reload")]
    watch_rx: Option<Receiver<std::result::Result<notify::Event, notify::Error>>>,
    viewport: (u32, u32),
    physics: Arc<Mutex<PhysicsWorld>>,
    physics_accumulator: f64,
    pub pause_on_error: bool,
    pub last_error: Option<pite_script::ScriptError>,
    pub dirty_assets: HashSet<PathBuf>,
    animation_times: HashMap<String, f64>,
    atlas_cache: HashMap<PathBuf, pite_render::atlas::Atlas>,
    tilemap_cache: HashMap<String, BakedTileMap>,
    has_animated_sprites: bool,
    anim_manager: crate::anim::AnimationManager,
    pub(crate) particle_manager: crate::particles::ParticleManager,
    camera_pos: Option<(f64, f64)>,
    pub(crate) elapsed_time: f64,
}

impl GameSession {
    pub fn open(scene: &Path, no_reload: bool) -> Result<Self> {
        Self::open_with_options(
            scene,
            SessionOptions {
                no_reload,
                safe_mode: false,
                allow_plugin_errors: false,
            },
        )
    }

    pub fn open_with_options(scene: &Path, options: SessionOptions) -> Result<Self> {
        let scene_dir = scene
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let project_dir = pite_project::find_project_root(scene);
        let schemas = Arc::new(NodeSchemaRegistry::new());
        let host = Arc::new(ScriptHost::new(NodeTree::new()));
        host.set_schema_registry(schemas.clone());
        let physics = Arc::new(Mutex::new(PhysicsWorld::new()));
        let plugin_host = Arc::new(pite_script::PluginHost::new());
        let mut session = Self {
            host,
            schemas,
            plugin_host,
            plugin_node_classes: HashMap::new(),
            plugin_errors: Vec::new(),
            allow_plugin_errors: options.allow_plugin_errors,
            instances: Vec::new(),
            scene: scene.to_path_buf(),
            scene_dir,
            project_dir,
            no_reload: options.no_reload,
            safe_mode: options.safe_mode,
            #[cfg(feature = "hot-reload")]
            _watcher: None,
            #[cfg(feature = "hot-reload")]
            watch_rx: None,
            viewport: (800, 600),
            physics,
            physics_accumulator: 0.0,
            pause_on_error: false,
            last_error: None,
            dirty_assets: HashSet::new(),
            animation_times: HashMap::new(),
            atlas_cache: HashMap::new(),
            tilemap_cache: HashMap::new(),
            has_animated_sprites: false,
            anim_manager: crate::anim::AnimationManager::new(),
            particle_manager: crate::particles::ParticleManager::default(),
            camera_pos: None,
            elapsed_time: 0.0,
        };
        pite_script::set_current_host(session.host.clone());
        pite_script::set_current_physics(Some(session.physics.clone()));
        pite_audio::set_project_dir(session.project_dir.clone());
        pite_script::set_project_dir(session.project_dir.clone());
        let user_dir = session
            .project_dir
            .as_deref()
            .and_then(|dir| pite_project::load_manifest(dir).ok())
            .and_then(|m| pite_core::user_data_dir(&m.project.name).ok());
        pite_script::set_user_dir(user_dir);
        session.reload_input_map();
        session.load_project_plugins()?;
        session.rebuild()?;
        if !session.no_reload {
            session.start_watcher()?;
        }
        Ok(session)
    }

    /// Load `res://input.pite.toml` (if present) and install compiled action chords into `pite-script`.
    pub fn reload_input_map(&self) {
        let Some(dir) = self.project_dir.as_deref() else {
            pite_script::input_set_actions(HashMap::new());
            return;
        };
        let map = match pite_project::load_input_map(dir) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("failed to load {}: {e:#}", pite_project::INPUT_MAP_FILE);
                pite_script::input_set_actions(HashMap::new());
                return;
            }
        };
        let mut compiled: HashMap<String, Vec<Vec<String>>> = HashMap::new();
        for (action, bindings) in &map.actions {
            let mut chords = Vec::new();
            for b in bindings {
                match pite_project::parse_chord(b) {
                    Ok(chord) => chords.push(chord),
                    Err(err) => tracing::warn!("input action `{action}`: {err}"),
                }
            }
            compiled.insert(action.clone(), chords);
        }
        pite_script::input_set_actions(compiled);
    }

    /// Loads enabled plugin schemas, custom props, default node classes, and (when not in
    /// Safe Mode) runtime plugin entrypoints & autoload singletons.
    fn load_project_plugins(&mut self) -> Result<()> {
        self.plugin_errors.clear();
        self.plugin_node_classes.clear();
        let Some(dir) = self.project_dir.as_deref() else {
            return Ok(());
        };
        let Ok(manifest) = pite_project::load_manifest(dir) else {
            return Ok(());
        };
        let loaded = pite_project::load_enabled_plugins(dir, &manifest);
        let mut custom_props = manifest.props.clone();
        for (k, v) in loaded.custom_props {
            custom_props.entry(k).or_insert(v);
        }
        self.host.set_custom_prop_schema(custom_props);

        self.schemas = Arc::new(loaded.schemas);
        self.host.set_schema_registry(self.schemas.clone());

        for err in &loaded.errors {
            let msg = err.to_string();
            if !self.allow_plugin_errors {
                anyhow::bail!("{msg}");
            }
            tracing::warn!("{msg}");
            self.plugin_errors.push(msg);
        }

        for plugin in &loaded.plugins {
            for node in &plugin.manifest.nodes {
                if let Some(script_spec) = &node.script {
                    self.plugin_node_classes
                        .insert(node.type_name.clone(), script_spec.clone());
                }
            }
        }

        if !self.safe_mode && !loaded.plugins.is_empty() {
            let specs: Vec<pite_script::RuntimePluginSpec> = loaded
                .plugins
                .iter()
                .map(|p| pite_script::RuntimePluginSpec {
                    id: p.id.clone(),
                    runtime: p.manifest.runtime.clone(),
                    autoloads: p
                        .manifest
                        .autoloads
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                })
                .collect();
            let host_errors = self.plugin_host.load_plugins(&self.host, &specs);
            self.host.set_plugin_host(Some(self.plugin_host.clone()));
            for (plugin_id, msg) in host_errors {
                let formatted = format!("plugin {plugin_id}: {msg}");
                if !self.allow_plugin_errors {
                    anyhow::bail!("{formatted}");
                }
                tracing::error!("{formatted}");
                self.plugin_errors.push(formatted);
            }
        } else {
            self.host.set_plugin_host(None);
        }
        Ok(())
    }

    pub fn is_safe_mode(&self) -> bool {
        self.safe_mode
    }

    pub fn set_safe_mode(&mut self, safe_mode: bool) -> Result<()> {
        if self.safe_mode != safe_mode {
            self.safe_mode = safe_mode;
            self.load_project_plugins()?;
            self.rebuild()?;
        }
        Ok(())
    }

    pub fn host(&self) -> &Arc<ScriptHost> {
        &self.host
    }

    /// Returns the active [`NodeSchemaRegistry`] for this session.
    pub fn schemas(&self) -> &Arc<NodeSchemaRegistry> {
        &self.schemas
    }

    /// Installs an updated [`NodeSchemaRegistry`] and propagates it to the script host.
    pub fn set_schemas(&mut self, schemas: Arc<NodeSchemaRegistry>) {
        self.host.set_schema_registry(schemas.clone());
        self.schemas = schemas;
    }

    pub fn set_pause_on_error(&mut self, pause: bool) {
        self.pause_on_error = pause;
    }

    pub fn take_last_error(&mut self) -> Option<pite_script::ScriptError> {
        self.last_error.take()
    }

    pub fn resolve_path(&self, res_path: &str) -> PathBuf {
        resolve_script(res_path, &self.scene_dir, self.project_dir.as_deref())
            .unwrap_or_else(|| PathBuf::from(res_path))
    }

    pub fn errors(&self) -> Vec<String> {
        self.instances
            .iter()
            .filter_map(|s| s.backend.last_error())
            .collect()
    }

    pub fn tree_len(&self) -> usize {
        self.host.with_tree(|t| t.len())
    }

    pub fn scripted_count(&self) -> usize {
        self.instances.iter().filter(|s| s.file.is_some()).count()
    }

    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }

    pub fn set_viewport(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.viewport = (w, h);
        }
    }

    pub fn design_size(&self) -> Option<(u32, u32)> {
        let dir = self.project_dir.as_deref()?;
        pite_project::load_manifest(dir)
            .ok()
            .map(|m| (m.project.window_width, m.project.window_height))
    }

    pub fn effective_zoom(&self) -> f64 {
        let zoom = self.camera_zoom();
        let design = self.design_size().unwrap_or(self.viewport);
        zoom * pite_render::fit_scale(design, self.viewport)
    }

    fn camera_zoom(&self) -> f64 {
        self.host.with_tree(|tree| {
            tree.iter()
                .find(|n| n.type_name == "Camera2D")
                .and_then(|cam| match cam.props.get("zoom") {
                    Some(PropValue::Num(z)) => Some(*z),
                    _ => None,
                })
                .unwrap_or(1.0)
        })
    }

    pub(crate) fn update_camera(&mut self, delta: f64) {
        let design = self.design_size().unwrap_or(self.viewport);
        let eff_zoom = self.camera_zoom() * pite_render::fit_scale(design, self.viewport);
        let half_w = self.viewport.0 as f64 / (2.0 * eff_zoom.max(1e-6));
        let half_h = self.viewport.1 as f64 / (2.0 * eff_zoom.max(1e-6));

        let cam_info = self.host.with_tree(|tree| {
            tree.iter().find(|n| n.type_name == "Camera2D").map(|cam| {
                let target = global_position(tree, &cam.id);
                let smoothing = matches!(cam.props.get("smoothing"), Some(PropValue::Bool(true)));
                let speed = match cam.props.get("smoothing_speed") {
                    Some(PropValue::Num(s)) => *s,
                    _ => 5.0,
                };
                let limit_left = match cam.props.get("limit_left") {
                    Some(PropValue::Int(v)) => *v as f64,
                    _ => -10_000_000.0,
                };
                let limit_top = match cam.props.get("limit_top") {
                    Some(PropValue::Int(v)) => *v as f64,
                    _ => -10_000_000.0,
                };
                let limit_right = match cam.props.get("limit_right") {
                    Some(PropValue::Int(v)) => *v as f64,
                    _ => 10_000_000.0,
                };
                let limit_bottom = match cam.props.get("limit_bottom") {
                    Some(PropValue::Int(v)) => *v as f64,
                    _ => 10_000_000.0,
                };
                (
                    target,
                    smoothing,
                    speed,
                    (limit_left, limit_top, limit_right, limit_bottom),
                )
            })
        });

        let Some((target, smoothing, speed, (left, top, right, bottom))) = cam_info else {
            self.camera_pos = None;
            return;
        };

        let pos = if smoothing && delta > 0.0 {
            if let Some(prev) = self.camera_pos {
                let alpha = 1.0 - (-speed.max(0.01) * delta).exp();
                (
                    prev.0 + (target.0 - prev.0) * alpha,
                    prev.1 + (target.1 - prev.1) * alpha,
                )
            } else {
                target
            }
        } else {
            target
        };

        let clamped_x = clamp_axis(pos.0, left, right, half_w);
        let clamped_y = clamp_axis(pos.1, top, bottom, half_h);
        self.camera_pos = Some((clamped_x, clamped_y));
    }

    pub fn camera_view(&self) -> ((f64, f64), f64) {
        let zoom = self.camera_zoom();
        if let Some(pos) = self.camera_pos {
            return (pos, zoom);
        }
        let pos = self.host.with_tree(|tree| {
            tree.iter()
                .find(|n| n.type_name == "Camera2D")
                .map(|cam| global_position(tree, &cam.id))
                .unwrap_or((0.0, 0.0))
        });
        (pos, zoom)
    }

    pub fn frame(&mut self, delta: f64) {
        self.elapsed_time += delta.max(0.0);
        self.poll_watch();
        self.update(delta);
        self.host
            .with_tree(|tree| self.particle_manager.step(tree, delta));
        pite_script::input_begin_frame();
    }
}

fn clamp_axis(pos: f64, min_limit: f64, max_limit: f64, half_view: f64) -> f64 {
    let min_center = min_limit + half_view;
    let max_center = max_limit - half_view;
    if min_center > max_center {
        (min_limit + max_limit) * 0.5
    } else {
        pos.clamp(min_center, max_center)
    }
}
