// SPDX-License-Identifier: MIT OR Apache-2.0
//! Python scripting host managing node instances, property reflection, signal dispatch, and proxies.

mod props;
pub(crate) mod proxy;
mod signal;
mod signals;
mod tilemap;

pub use proxy::{proxy_for, resolve_caller, resolve_caller_py, NodeProxy};
pub use signal::{
    fire_animation_changed, fire_animation_finished, fire_animation_looped, fire_animation_started,
    fire_area_entered, fire_area_exited, fire_body_entered, fire_body_exited, BoundSignal,
};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use pite_core::{NodeId, NodeSchemaRegistry, NodeTree, SignalRegistry};
use pite_scene::TileMapDoc;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

static CURRENT_HOST: RwLock<Option<std::sync::Arc<ScriptHost>>> = RwLock::new(None);

#[cfg(test)]
pub(crate) static HOST_SERIAL: Mutex<()> = Mutex::new(());

pub(super) fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::error!("script host mutex poisoned; recovering");
        poisoned.into_inner()
    })
}

pub(super) fn read_or_recover<'a, T>(lock: &'a RwLock<T>) -> RwLockReadGuard<'a, T> {
    lock.read().unwrap_or_else(|poisoned| {
        tracing::error!("script host rwlock read poisoned; recovering");
        poisoned.into_inner()
    })
}

pub(super) fn write_or_recover<'a, T>(lock: &'a RwLock<T>) -> RwLockWriteGuard<'a, T> {
    lock.write().unwrap_or_else(|poisoned| {
        tracing::error!("script host rwlock write poisoned; recovering");
        poisoned.into_inner()
    })
}

/// Installs the active scripting host handle for the current runtime thread.
pub fn set_current_host(host: std::sync::Arc<ScriptHost>) {
    *write_or_recover(&CURRENT_HOST) = Some(host);
}

pub(crate) fn current_host() -> Option<std::sync::Arc<ScriptHost>> {
    read_or_recover(&CURRENT_HOST).clone()
}

pub(crate) fn with_current_host<R>(host: &std::sync::Arc<ScriptHost>, f: impl FnOnce() -> R) -> R {
    let prev = {
        let mut guard = write_or_recover(&CURRENT_HOST);
        let prev = guard.clone();
        *guard = Some(host.clone());
        prev
    };
    let out = f();
    *write_or_recover(&CURRENT_HOST) = prev;
    out
}

pub(crate) fn bound_target(callable: &Bound<'_, PyAny>) -> anyhow::Result<(String, String)> {
    let owner = callable
        .getattr("__self__")
        .map_err(|_| anyhow::anyhow!("connect needs a bound pite method"))?;
    let node_path: String = owner
        .getattr("node_path")
        .map_err(|_| anyhow::anyhow!("connect target is not a pite node method"))?
        .extract()?;
    let name: String = callable
        .getattr("__name__")
        .map_err(|_| anyhow::anyhow!("connect target has no method name"))?
        .extract()?;
    Ok((node_path, name))
}

type TileSet = std::collections::HashSet<(
    usize, // Layer
    i32,   // Column
    i32,   // Row
)>;
type PyInstanceRegistry = HashMap<String, Py<PyAny>>;
type SignalSource = (
    String, // Source
    String, // Signal Name
);
type SignalConnectionRegistry = HashMap<
    SignalSource,
    Vec<(
        String, // Target
        String, // Method Name
    )>,
>;

#[derive(Default)]
struct TilemapStore {
    docs: HashMap<String, TileMapDoc>,
    versions: HashMap<String, u64>,
    dirty_chunks: HashMap<String, TileSet>,
}

type CallableConnection = (Option<String>, Py<PyAny>);

/// Central host managing embedded Python script execution, node proxies, and signal routing.
pub struct ScriptHost {
    tree: Mutex<NodeTree>,
    instances: Mutex<PyInstanceRegistry>,
    signals: Mutex<HashMap<String, SignalRegistry>>,
    connections: Mutex<SignalConnectionRegistry>,
    callable_connections: Mutex<HashMap<SignalSource, Vec<CallableConnection>>>,
    proxy_cache: Mutex<HashMap<(String, String), Py<NodeProxy>>>,
    /// Declared custom props from `[props]`: `name -> type name`. Populated
    /// by `GameSession::open` from the project manifest. Read by
    /// `set_custom_property` to validate writes.
    custom_prop_schema: RwLock<HashMap<String, String>>,
    /// Active node schema registry (built-in engine types plus plugin nodes).
    schemas: RwLock<Arc<NodeSchemaRegistry>>,
    /// Active runtime plugin & autoload host (`None` in safe mode or when no plugins exist).
    plugin_host: RwLock<Option<Arc<crate::PluginHost>>>,
    tilemaps: Mutex<TilemapStore>,
    anim_commands: Mutex<Vec<AnimCommand>>,
    anim_snapshots: Mutex<HashMap<String, AnimPlayerSnapshot>>,
}

/// Control command queued from Python `AnimationPlayer` bindings to the runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimCommand {
    Play {
        node_id: String,
        name: Option<String>,
        custom_blend: f64,
        custom_speed: f64,
        from_end: bool,
    },
    PlayBackwards {
        node_id: String,
        name: Option<String>,
        custom_blend: f64,
    },
    Pause {
        node_id: String,
    },
    Stop {
        node_id: String,
        keep_state: bool,
    },
    Seek {
        node_id: String,
        seconds: f64,
        update: bool,
        fire_methods: bool,
    },
    Advance {
        node_id: String,
        delta: f64,
    },
    Queue {
        node_id: String,
        name: String,
    },
    ClearQueue {
        node_id: String,
    },
}

/// Read-only runtime state snapshot for an `AnimationPlayer`, synced from `pite-runtime`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimPlayerSnapshot {
    pub is_playing: bool,
    pub current_animation: String,
    pub position: f64,
    pub clip_lengths: HashMap<String, f64>,
    pub animation_list: Vec<String>,
}

impl ScriptHost {
    pub fn new(tree: NodeTree) -> Self {
        Self {
            tree: Mutex::new(tree),
            instances: Mutex::new(HashMap::new()),
            signals: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
            callable_connections: Mutex::new(HashMap::new()),
            proxy_cache: Mutex::new(HashMap::new()),
            custom_prop_schema: RwLock::new(HashMap::new()),
            schemas: RwLock::new(Arc::new(NodeSchemaRegistry::new())),
            plugin_host: RwLock::new(None),
            tilemaps: Mutex::new(TilemapStore::default()),
            anim_commands: Mutex::new(Vec::new()),
            anim_snapshots: Mutex::new(HashMap::new()),
        }
    }

    /// Attaches the active runtime plugin host (or `None` to clear).
    pub fn set_plugin_host(&self, plugin_host: Option<Arc<crate::PluginHost>>) {
        *write_or_recover(&self.plugin_host) = plugin_host;
    }

    /// Returns the active runtime plugin host, if attached.
    pub fn plugin_host(&self) -> Option<Arc<crate::PluginHost>> {
        read_or_recover(&self.plugin_host).clone()
    }

    /// Replaces the active node schema registry used for property validation and defaults.
    pub fn set_schema_registry(&self, schemas: Arc<NodeSchemaRegistry>) {
        *write_or_recover(&self.schemas) = schemas;
    }

    /// Returns a shared handle to the active node schema registry.
    pub fn schema_registry(&self) -> Arc<NodeSchemaRegistry> {
        read_or_recover(&self.schemas).clone()
    }

    /// Reads `key` from `node.props`, falling back to the node's schema default if present.
    pub fn get_node_position(&self, id: &str) -> Option<(f64, f64)> {
        use pite_core::PropValue;
        let tree = lock_or_recover(&self.tree);
        let node = tree.get(&NodeId::from(id.to_string()))?;
        match node.props.get("position") {
            Some(PropValue::Vec2(x, y)) => Some((*x, *y)),
            _ => None,
        }
    }

    pub fn resolve_proxy(
        self: &std::sync::Arc<Self>,
        py: Python<'_>,
        caller: &str,
        path: &str,
    ) -> anyhow::Result<Py<NodeProxy>> {
        let key = (caller.to_string(), path.to_string());
        {
            let cache = lock_or_recover(&self.proxy_cache);
            if let Some(proxy) = cache.get(&key) {
                return Ok(proxy.clone_ref(py));
            }
        }
        let target = self
            .resolve(caller, path)
            .ok_or_else(|| anyhow::anyhow!("{caller}: get_node({path:?}) found nothing"))?;
        let proxy = Py::new(py, proxy_for(self.clone(), target))?;
        lock_or_recover(&self.proxy_cache).insert(key, proxy.clone_ref(py));
        Ok(proxy)
    }

    pub fn register(&self, node: impl Into<String>, instance: Py<PyAny>) {
        lock_or_recover(&self.instances).insert(node.into(), instance);
    }

    pub fn unregister(&self, node: &str) {
        lock_or_recover(&self.instances).remove(node);
    }

    pub fn with_tree<R>(&self, f: impl FnOnce(&NodeTree) -> R) -> R {
        f(&lock_or_recover(&self.tree))
    }

    pub fn with_tree_mut<R>(&self, f: impl FnOnce(&mut NodeTree) -> R) -> R {
        f(&mut lock_or_recover(&self.tree))
    }

    pub fn resolve(&self, caller: &str, path: &str) -> Option<String> {
        let tree = lock_or_recover(&self.tree);
        if let Some(abs) = path.strip_prefix('/') {
            return tree
                .get(&NodeId::from(abs.to_string()))
                .map(|n| n.id.to_string());
        }
        let mut cursor = tree.get(&NodeId::from(caller.to_string()))?.clone();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    let parent = cursor.parent.clone()?;
                    cursor = tree.get(&parent)?.clone();
                }
                name => {
                    let child = cursor
                        .children
                        .iter()
                        .map(|id| tree.get(id))
                        .find(|n| n.map(|n| n.name == name).unwrap_or(false))?;
                    cursor = child?.clone();
                }
            }
        }
        Some(cursor.id.to_string())
    }

    pub fn lookup_instance(&self, py: Python<'_>, node: &str) -> Option<Py<PyAny>> {
        lock_or_recover(&self.instances)
            .get(node)
            .map(|inst| inst.clone_ref(py))
    }

    pub fn invalidate_proxy_cache(&self, node: &str) {
        lock_or_recover(&self.proxy_cache).retain(|(src, _), _| src != node);
    }

    /// Invokes a named Python method on the script instance registered for `node_path`.
    pub fn call_method(
        &self,
        node_path: &str,
        method: &str,
        args: &[pite_core::PropValue],
    ) -> anyhow::Result<()> {
        Python::attach(|py| {
            let inst = self
                .lookup_instance(py, node_path)
                .ok_or_else(|| anyhow::anyhow!("{node_path}: no script instance registered"))?;
            let callable = inst
                .bind(py)
                .getattr(method)
                .map_err(|_| anyhow::anyhow!("{node_path}: method {method:?} not found"))?;
            let mut py_args = Vec::with_capacity(args.len());
            for arg in args {
                py_args.push(crate::host::proxy::prop_val_to_py(py, arg)?);
            }
            let tuple = PyTuple::new(py, py_args).map_err(|e| anyhow::anyhow!("{e}"))?;
            if let Err(e) = callable.call(tuple, None) {
                e.print_and_set_sys_last_vars(py);
                anyhow::bail!("{node_path}.{method} raised: {e}");
            }
            Ok(())
        })
    }

    /// Enqueues an `AnimationPlayer` control command for the runtime to process.
    pub fn push_anim_command(&self, cmd: AnimCommand) {
        lock_or_recover(&self.anim_commands).push(cmd);
    }

    /// Drains all queued `AnimationPlayer` control commands.
    pub fn drain_anim_commands(&self) -> Vec<AnimCommand> {
        std::mem::take(&mut *lock_or_recover(&self.anim_commands))
    }

    /// Updates the synced runtime snapshot for an `AnimationPlayer` node.
    pub fn set_anim_snapshot(&self, node_id: &str, snapshot: AnimPlayerSnapshot) {
        lock_or_recover(&self.anim_snapshots).insert(node_id.to_string(), snapshot);
    }

    /// Returns the last synced runtime snapshot for an `AnimationPlayer` node.
    pub fn anim_snapshot(&self, node_id: &str) -> AnimPlayerSnapshot {
        lock_or_recover(&self.anim_snapshots)
            .get(node_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Clears all queued `AnimationPlayer` control commands.
    pub fn clear_anim_commands(&self) {
        lock_or_recover(&self.anim_commands).clear();
    }

    /// Clears all synced `AnimationPlayer` snapshots.
    pub fn clear_anim_snapshots(&self) {
        lock_or_recover(&self.anim_snapshots).clear();
    }
}
