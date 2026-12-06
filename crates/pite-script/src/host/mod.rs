// SPDX-License-Identifier: MIT OR Apache-2.0
//! Python scripting host managing node instances, property reflection, signal dispatch, and proxies.

pub(crate) mod proxy;
mod signal;

pub use proxy::{proxy_for, resolve_caller, resolve_caller_py, NodeProxy};
pub use signal::{
    fire_animation_changed, fire_animation_finished, fire_animation_looped, fire_animation_started,
    fire_area_entered, fire_area_exited, fire_body_entered, fire_body_exited, BoundSignal,
};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use anyhow::Context as _;
use pite_core::{NodeId, NodeTree, SchemaRegistry, SignalRegistry, Vec2};
use pite_scene::TileMapDoc;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

static CURRENT_HOST: RwLock<Option<std::sync::Arc<ScriptHost>>> = RwLock::new(None);

#[cfg(test)]
pub(crate) static HOST_SERIAL: Mutex<()> = Mutex::new(());

fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::error!("script host mutex poisoned; recovering");
        poisoned.into_inner()
    })
}

fn read_or_recover<'a, T>(lock: &'a RwLock<T>) -> RwLockReadGuard<'a, T> {
    lock.read().unwrap_or_else(|poisoned| {
        tracing::error!("script host rwlock read poisoned; recovering");
        poisoned.into_inner()
    })
}

fn write_or_recover<'a, T>(lock: &'a RwLock<T>) -> RwLockWriteGuard<'a, T> {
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

/// Central host managing embedded Python script execution, node proxies, and signal routing.
pub struct ScriptHost {
    tree: Mutex<NodeTree>,
    instances: Mutex<PyInstanceRegistry>,
    signals: Mutex<HashMap<String, SignalRegistry>>,
    connections: Mutex<SignalConnectionRegistry>,
    callable_connections: Mutex<HashMap<SignalSource, Vec<Py<PyAny>>>>,
    proxy_cache: Mutex<HashMap<(String, String), Py<NodeProxy>>>,
    /// Declared custom props from `[props]`: `name -> type name`. Populated
    /// by `GameSession::open` from the project manifest. Read by
    /// `set_custom_property` to validate writes.
    custom_prop_schema: RwLock<HashMap<String, String>>,
    /// Active node schema registry (built-in engine types plus plugin nodes).
    schemas: RwLock<Arc<SchemaRegistry>>,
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

/// Permitted primitive types for signal argument payloads.
pub const SIGNAL_TYPES: &[&str] = &["int", "float", "str", "bool"];

/// Strongly-typed payload value passed during signal emissions.
#[derive(Debug, Clone, PartialEq)]
pub enum PayloadValue {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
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
            schemas: RwLock::new(Arc::new(SchemaRegistry::new())),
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
    pub fn set_schema_registry(&self, schemas: Arc<SchemaRegistry>) {
        *write_or_recover(&self.schemas) = schemas;
    }

    /// Returns a shared handle to the active node schema registry.
    pub fn schema_registry(&self) -> Arc<SchemaRegistry> {
        read_or_recover(&self.schemas).clone()
    }

    /// Reads `key` from `node.props`, falling back to the node's schema default if present.
    pub(crate) fn prop_value_or_default(
        &self,
        node: &str,
        key: &str,
    ) -> Option<pite_core::PropValue> {
        let (existing, type_name) = self.with_tree(|tree| {
            tree.get(&NodeId::from(node.to_string()))
                .map(|n| (n.props.get(key).cloned(), n.type_name.clone()))
        })?;
        if let Some(val) = existing {
            return Some(val);
        }
        let schemas = self.schema_registry();
        schemas
            .all_props(&type_name)
            .into_iter()
            .find(|p| p.key == key)
            .map(|p| p.default_value.clone())
    }

    /// Read a prop, trusting the `to_node_tree` invariant that every schema
    /// prop exists on every node from creation.
    ///
    /// Missing **node** is a normal runtime scenario — a script or the editor
    /// can drop a node mid-play, and `pite-runtime` still holds slots for it
    /// until the next `rebuild`. Returning `T::default()` and logging keeps
    /// that recoverable (`dropped_button_disconnects_silently` depends on it).
    ///
    /// Missing **prop** on an *existing* node is the invariant violation that
    /// `to_node_tree` / `add_node` filling was introduced to eliminate, so
    /// debug builds of any *consumer* crate (`pite-runtime`, `pite-editor`,
    /// ...) panic. Gated to `cfg(not(test))` because `pite-script`'s own
    /// unit tests build minimal `NodeDesc` fixtures — only the props the
    /// test reads — which is the one scenario where the invariant doesn't
    /// apply. Release builds (either side) log and fall back to the schema
    /// default so a player never sees a crash.
    fn get_or_schema_default<T, F>(&self, node: &str, key: &str, extract: F) -> T
    where
        T: Default,
        F: Fn(&pite_core::PropValue) -> Option<T>,
    {
        let fallback_type = self.with_tree(|t| {
            let node_id = NodeId::from(node.to_string());
            let Some(n) = t.get(&node_id) else {
                tracing::error!(node = %node, key = %key, "node missing; returning type default");
                return Ok(None);
            };
            if let Some(v) = n.props.get(key).and_then(&extract) {
                return Ok(Some(v));
            }
            #[cfg(not(test))]
            debug_assert!(
                false,
                "prop {key:?} missing/mistyped on {node:?} (type {:?}); \
                 to_node_tree should have filled it",
                n.type_name
            );
            tracing::error!(
                node = %node,
                key = %key,
                ty = %n.type_name,
                "prop missing or wrong type; using schema default"
            );
            Err(n.type_name.clone())
        });
        match fallback_type {
            Ok(Some(v)) => v,
            Ok(None) => T::default(),
            Err(type_name) => self
                .schema_registry()
                .all_props(&type_name)
                .into_iter()
                .find(|p| p.key == key)
                .and_then(|p| extract(&p.default_value))
                .unwrap_or_default(),
        }
    }

    pub fn get_f64(&self, node: &str, key: &str) -> f64 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Num(f) => Some(*f),
            pite_core::PropValue::Int(i) => Some(*i as f64),
            _ => None,
        })
    }

    pub fn get_i64(&self, node: &str, key: &str) -> i64 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Int(i) => Some(*i),
            pite_core::PropValue::Num(f) => Some(*f as i64),
            _ => None,
        })
    }

    pub fn get_bool(&self, node: &str, key: &str) -> bool {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Bool(b) => Some(*b),
            _ => None,
        })
    }

    pub fn get_string(&self, node: &str, key: &str) -> String {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Str(s) => Some(s.clone()),
            _ => None,
        })
    }

    pub fn get_color_tuple(&self, node: &str, key: &str) -> (u8, u8, u8, u8) {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Color(r, g, b, a) => Some((*r, *g, *b, *a)),
            _ => None,
        })
    }

    pub fn get_vec2(&self, node: &str, key: &str) -> Vec2 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Vec2(x, y) => Some(Vec2 { x: *x, y: *y }),
            _ => None,
        })
    }

    pub fn set_prop(&self, node: &str, key: &str, value: pite_core::PropValue) {
        let mut tree = lock_or_recover(&self.tree);
        if let Some(n) = tree.get_mut(&NodeId::from(node.to_string())) {
            n.props.insert(key.to_string(), value);
        }
    }

    /// Update one axis of a `Vec2` property under a single `NodeTree` lock, returning `(x, y)`.
    pub fn set_vec2_axis(&self, node: &str, key: &str, is_x: bool, val: f64) -> (f64, f64) {
        let mut tree = lock_or_recover(&self.tree);
        if let Some(n) = tree.get_mut(&NodeId::from(node.to_string())) {
            let (cx, cy) = match n.props.get(key) {
                Some(pite_core::PropValue::Vec2(x, y)) => (*x, *y),
                _ => (0.0, 0.0),
            };
            let next = if is_x { (val, cy) } else { (cx, val) };
            n.props
                .insert(key.to_string(), pite_core::PropValue::Vec2(next.0, next.1));
            return next;
        }
        if is_x {
            (val, 0.0)
        } else {
            (0.0, val)
        }
    }

    /// Install the project's `[props]` declarations. Called once by
    /// `GameSession::open` from the manifest; subsequent reloads must
    /// re-call if the manifest changed.
    pub fn set_custom_prop_schema(&self, schema: HashMap<String, String>) {
        *write_or_recover(&self.custom_prop_schema) = schema;
    }

    /// Whether `key` names a schema prop (inherited included) on a node of
    /// `type_name`. A prop that is schema-backed has its own typed accessor
    /// and must not go through the custom-prop API.
    fn is_schema_prop(&self, type_name: &str, key: &str) -> bool {
        self.schema_registry()
            .all_props(type_name)
            .iter()
            .any(|p| p.key == key)
    }

    /// Read a custom (non-schema) prop. `Ok(None)` when unset.
    ///
    /// Errors when the node doesn't exist, or when `key` names a schema
    /// prop (schema props live behind typed accessors — mixing routes would
    /// let a caller dodge `PropValue` type checks).
    pub fn get_custom_property(
        &self,
        node: &str,
        key: &str,
    ) -> anyhow::Result<Option<pite_core::PropValue>> {
        let tree = lock_or_recover(&self.tree);
        let n = tree
            .get(&NodeId::from(node.to_string()))
            .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
        if self.is_schema_prop(&n.type_name, key) {
            anyhow::bail!(
                "`{key}` is a schema prop on {}; use the typed accessor instead",
                n.type_name
            );
        }
        Ok(n.props.get(key).cloned())
    }

    /// Write a custom (non-schema) prop. The key must be declared in
    /// `[props]` with a type compatible with `value`; both errors surface
    /// as `anyhow::Error` (converted to `ValueError` by the Python wrapper).
    pub fn set_custom_property(
        &self,
        node: &str,
        key: &str,
        value: pite_core::PropValue,
    ) -> anyhow::Result<()> {
        let type_name = {
            let tree = lock_or_recover(&self.tree);
            let n = tree
                .get(&NodeId::from(node.to_string()))
                .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
            if self.is_schema_prop(&n.type_name, key) {
                anyhow::bail!(
                    "`{key}` is a schema prop on {}; use the typed setter instead",
                    n.type_name
                );
            }
            n.type_name.clone()
        };
        let declared = {
            let schema = read_or_recover(&self.custom_prop_schema);
            schema.get(key).cloned()
        };
        let declared = declared.ok_or_else(|| {
            anyhow::anyhow!(
                "`{key}` is not declared in [props]; add `{key} = \"<type>\"` to pite.toml"
            )
        })?;
        pite_core::validate_custom_prop_type(&declared, &value)
            .map_err(|e| anyhow::anyhow!("`{key}` on {type_name}: {e}"))?;
        self.set_prop(node, key, value);
        Ok(())
    }

    /// Remove a custom (non-schema) prop. Returns `true` if it was present.
    pub fn remove_custom_property(&self, node: &str, key: &str) -> anyhow::Result<bool> {
        let mut tree = lock_or_recover(&self.tree);
        let n = tree
            .get_mut(&NodeId::from(node.to_string()))
            .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
        if self.is_schema_prop(&n.type_name, key) {
            anyhow::bail!(
                "`{key}` is a schema prop on {}; use the reset button in the inspector instead",
                n.type_name
            );
        }
        Ok(n.props.0.remove(key).is_some())
    }

    pub fn get_node_position(&self, id: &str) -> Option<(f64, f64)> {
        use pite_core::PropValue;
        let tree = lock_or_recover(&self.tree);
        let node = tree.get(&NodeId::from(id.to_string()))?;
        match node.props.get("position") {
            Some(PropValue::Vec2(x, y)) => Some((*x, *y)),
            _ => None,
        }
    }

    pub fn get_tilemap_cell(
        &self,
        node_id: &str,
        layer: usize,
        col: i32,
        row: i32,
    ) -> Option<String> {
        let store = lock_or_recover(&self.tilemaps);
        let doc = store.docs.get(node_id)?;
        doc.get_cell(layer, col, row).map(|s| s.to_string())
    }

    pub fn set_tilemap_cell(&self, node_id: &str, layer: usize, col: i32, row: i32, frame: &str) {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            doc.set_cell(layer, col, row, frame);
            let chunk_col = col.div_euclid(16);
            let chunk_row = row.div_euclid(16);
            store
                .dirty_chunks
                .entry(node_id.to_string())
                .or_default()
                .insert((layer, chunk_col, chunk_row));
            *store.versions.entry(node_id.to_string()).or_default() += 1;
        }
    }

    pub fn erase_tilemap_cell(&self, node_id: &str, layer: usize, col: i32, row: i32) -> bool {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            let res = doc.erase_cell(layer, col, row);
            if res {
                let chunk_col = col.div_euclid(16);
                let chunk_row = row.div_euclid(16);
                store
                    .dirty_chunks
                    .entry(node_id.to_string())
                    .or_default()
                    .insert((layer, chunk_col, chunk_row));
                *store.versions.entry(node_id.to_string()).or_default() += 1;
            }
            res
        } else {
            false
        }
    }

    pub fn clear_tilemap(&self, node_id: &str, layer: Option<usize>) {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            if let Some(l) = layer {
                doc.clear_layer(l);
            } else {
                for l in 0..doc.layers.len() {
                    doc.clear_layer(l);
                }
            }
            *store.versions.entry(node_id.to_string()).or_default() += 1;
            store.dirty_chunks.remove(node_id);
        }
    }

    pub fn get_tilemap_used_cells(&self, node_id: &str, layer: usize) -> Vec<(i32, i32)> {
        let store = lock_or_recover(&self.tilemaps);
        let Some(doc) = store.docs.get(node_id) else {
            return Vec::new();
        };
        doc.used_cells(layer)
    }

    pub fn get_tilemap_layers(&self, node_id: &str) -> Vec<String> {
        let store = lock_or_recover(&self.tilemaps);
        let Some(doc) = store.docs.get(node_id) else {
            return Vec::new();
        };
        doc.layers.iter().map(|l| l.name.clone()).collect()
    }

    pub fn get_tilemap_tile_size(&self, node_id: &str) -> (f64, f64) {
        let store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get(node_id) {
            (doc.tile_size[0] as f64, doc.tile_size[1] as f64)
        } else {
            (16.0, 16.0)
        }
    }

    pub fn set_tilemap_doc(&self, node_id: &str, doc: pite_scene::TileMapDoc) {
        let mut store = lock_or_recover(&self.tilemaps);
        store.docs.insert(node_id.to_string(), doc);
        *store.versions.entry(node_id.to_string()).or_default() += 1;
        store.dirty_chunks.remove(node_id);
    }

    pub fn get_tilemap_doc(&self, node_id: &str) -> Option<pite_scene::TileMapDoc> {
        lock_or_recover(&self.tilemaps).docs.get(node_id).cloned()
    }

    pub fn get_tilemap_version(&self, node_id: &str) -> u64 {
        lock_or_recover(&self.tilemaps)
            .versions
            .get(node_id)
            .copied()
            .unwrap_or(0)
    }

    pub fn take_dirty_tile_chunks(
        &self,
        node_id: &str,
    ) -> Option<std::collections::HashSet<(usize, i32, i32)>> {
        lock_or_recover(&self.tilemaps).dirty_chunks.remove(node_id)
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

    pub fn declare_signals(
        &self,
        node: &str,
        defs: Vec<(String, Vec<String>)>,
    ) -> anyhow::Result<()> {
        for (name, payload) in &defs {
            for ty in payload {
                if !SIGNAL_TYPES.contains(&ty.as_str()) {
                    anyhow::bail!(
                        "{node}: signal {name:?} has unknown payload type {ty:?} (want one of {SIGNAL_TYPES:?})"
                    );
                }
            }
        }
        let mut signals = lock_or_recover(&self.signals);
        let registry = signals.entry(node.to_string()).or_default();
        for (name, payload) in defs {
            registry.register(name, payload);
        }
        Ok(())
    }

    pub fn connect(
        &self,
        source: &str,
        signal: &str,
        target: &str,
        handler: &str,
    ) -> anyhow::Result<()> {
        let signals = lock_or_recover(&self.signals);
        if signals
            .get(source)
            .and_then(|reg| reg.get(signal))
            .is_none()
        {
            anyhow::bail!("{source}: connect to unknown signal {signal:?}");
        }
        drop(signals);
        self.with_tree(|tree| {
            if tree.get(&NodeId::from(target.to_string())).is_none() {
                anyhow::bail!("connect target node {target:?} does not exist");
            }
            Ok(())
        })?;
        lock_or_recover(&self.connections)
            .entry((source.to_string(), signal.to_string()))
            .or_default()
            .push((target.to_string(), handler.to_string()));
        Ok(())
    }

    pub fn connect_callable(
        &self,
        _py: Python<'_>,
        source: &str,
        signal: &str,
        callable: Py<PyAny>,
    ) -> anyhow::Result<()> {
        let signals = lock_or_recover(&self.signals);
        if signals
            .get(source)
            .and_then(|reg| reg.get(signal))
            .is_none()
        {
            anyhow::bail!("{source}: connect to unknown signal {signal:?}");
        }
        drop(signals);
        lock_or_recover(&self.callable_connections)
            .entry((source.to_string(), signal.to_string()))
            .or_default()
            .push(callable);
        Ok(())
    }

    pub fn emit(
        &self,
        py: Python<'_>,
        source: &str,
        signal: &str,
        args: &Bound<'_, PyTuple>,
    ) -> anyhow::Result<()> {
        let expected = lock_or_recover(&self.signals)
            .get(source)
            .and_then(|reg| reg.get(signal).cloned())
            .ok_or_else(|| anyhow::anyhow!("{source}: emit of unknown signal {signal:?}"))?;
        if args.len() != expected.payload.len() {
            anyhow::bail!(
                "{source}: signal {signal:?} wants {} values, got {}",
                expected.payload.len(),
                args.len()
            );
        }
        let mut values = Vec::with_capacity(args.len());
        for (i, (want, arg)) in expected.payload.iter().zip(args.iter()).enumerate() {
            let value = coerce_payload(want, &arg)
                .with_context(|| format!("{source}: signal {signal:?} arg {i} wants {want}"))?;
            values.push(value);
        }
        let callables: Vec<Py<PyAny>> = lock_or_recover(&self.callable_connections)
            .get(&(source.to_string(), signal.to_string()))
            .map(|list| list.iter().map(|c| c.clone_ref(py)).collect())
            .unwrap_or_default();
        if !callables.is_empty() {
            let py_args: Vec<Py<PyAny>> = values.iter().map(|v| v.to_object(py)).collect();
            let tuple = PyTuple::new(py, py_args).map_err(|e| anyhow::anyhow!("{e}"))?;
            for c in callables {
                if let Err(e) = c.bind(py).call(tuple.clone(), None) {
                    tracing::error!(source = %source, signal = %signal, "signal handler error: {e:#}");
                    e.print_and_set_sys_last_vars(py);
                    anyhow::bail!("callable raised: {e}");
                }
            }
        }
        let targets: Vec<(String, String)> = lock_or_recover(&self.connections)
            .get(&(source.to_string(), signal.to_string()))
            .cloned()
            .unwrap_or_default();
        for (target, handler) in targets {
            let Some(inst) = self.lookup_instance(py, &target) else {
                continue;
            };
            let callable = inst.bind(py).getattr(handler.as_str()).map_err(|_| {
                anyhow::anyhow!("{target}: handler {handler:?} missing for signal {signal:?}")
            })?;
            let py_args: Vec<Py<PyAny>> = values.iter().map(|v| v.to_object(py)).collect();
            if let Err(e) = callable.call(
                PyTuple::new(py, py_args).map_err(|e| anyhow::anyhow!("{e}"))?,
                None,
            ) {
                tracing::error!(target = %target, handler = %handler, signal = %signal, "signal handler error: {e:#}");
                e.print_and_set_sys_last_vars(py);
                anyhow::bail!("{target}.{handler} raised: {e}");
            }
        }
        Ok(())
    }

    pub fn has_signal(&self, node: &str, signal: &str) -> bool {
        lock_or_recover(&self.signals)
            .get(node)
            .and_then(|reg| reg.get(signal))
            .is_some()
    }

    pub fn disconnect_node(&self, node: &str) {
        lock_or_recover(&self.signals).remove(node);
        lock_or_recover(&self.connections).retain(|(src, _), targets| {
            if src == node {
                return false;
            }
            targets.retain(|(t, _)| t != node);
            !targets.is_empty()
        });
        lock_or_recover(&self.callable_connections).retain(|(src, _), _| src != node);
        lock_or_recover(&self.proxy_cache).retain(|(src, _), _| src != node);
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
                py_args.push(crate::python::prop_value_to_py(py, arg)?);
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

fn coerce_payload(want: &str, arg: &Bound<'_, PyAny>) -> anyhow::Result<PayloadValue> {
    use pyo3::types::{PyBool, PyInt, PyString};
    match want {
        "bool" => {
            if arg.is_instance_of::<PyBool>() {
                Ok(PayloadValue::Bool(arg.extract()?))
            } else {
                anyhow::bail!("not a bool")
            }
        }
        "int" => {
            if arg.is_instance_of::<PyBool>() || !arg.is_instance_of::<PyInt>() {
                anyhow::bail!("not an int");
            }
            Ok(PayloadValue::Int(arg.extract()?))
        }
        "float" => {
            if arg.is_instance_of::<PyBool>() {
                anyhow::bail!("not a float");
            }
            if let Ok(f) = arg.extract::<f64>() {
                Ok(PayloadValue::Float(f))
            } else {
                anyhow::bail!("not a float");
            }
        }
        "str" => {
            if arg.is_instance_of::<PyString>() {
                Ok(PayloadValue::Str(arg.extract()?))
            } else {
                anyhow::bail!("not a str");
            }
        }
        other => anyhow::bail!("unknown payload type {other:?}"),
    }
}

impl PayloadValue {
    fn to_object(&self, py: Python<'_>) -> Py<PyAny> {
        match self {
            PayloadValue::Int(i) => i.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Float(f) => f.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Str(s) => s.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Bool(b) => pyo3::types::PyBool::new(py, *b)
                .to_owned()
                .unbind()
                .into_any(),
        }
    }
}
