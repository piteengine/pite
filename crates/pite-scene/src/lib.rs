// SPDX-License-Identifier: MIT OR Apache-2.0
//! Scene serialization, node tree instantiation, validation, and binary caching
//! for the Pite game engine.
//!
//! Human-readable TOML files (`.ptscn`) serve as the canonical source of truth
//! for scene layouts, while derived binary snapshots (`_cache/*.bin`) accelerate
//! runtime loading. Depends solely on `pite-core`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pite_core::{Color, NodeDesc, NodeId, NodeTree, PropValue, Props, SchemaRegistry, ScriptRef};
use serde::{Deserialize, Serialize};

pub mod cache;
pub mod color;
mod error;
pub mod tilemap;

pub use cache::{CacheStatus, CACHE_VERSION};
pub use color::{format_hex_color, parse_hex_color};
pub use error::{Result, SceneError};
pub use tilemap::{
    load_tilemap, map_to_world, parse_tilemap_str, save_tilemap, world_to_map, TileCell,
    TileMapDoc, TileMapLayer,
};

/// Current scene format version. Bump = migrate or error loudly, never silent.
pub const FORMAT_VERSION: u32 = 1;

/// Canonical `.ptscn` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneDoc {
    pub format_version: u32,
    pub root: String,
    #[serde(default)]
    pub node: Vec<SceneNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance: Vec<SceneInstance>,
}

/// One flat node entry. `props` preserves unknown keys (forward compat).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneNode {
    pub id: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub name: String,
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, toml::Value>,
    pub script: Option<SceneScript>,
}

/// Attached script reference (project-relative path + class).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneScript {
    pub path: String,
    pub class: String,
}

/// An instantiation entry: load the referenced file, clone its subtree
/// under `parent`, remap ids with `prefix`, apply prop overrides.
/// Overrides are keyed `"node_id.prop"`; unknown targets fail loudly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneInstance {
    pub scene: String,
    pub parent: Option<String>,
    #[serde(default)]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, toml::Value>,
}

/// Format migration hook (§12). New fields are additive; breaking
/// change = version bump, never silent reinterpretation.
pub fn migrate(from: u32, _doc: &toml::Value) -> Result<()> {
    if from == FORMAT_VERSION {
        return Ok(());
    }
    Err(SceneError::UnsupportedFormatVersion {
        found: from,
        supported: FORMAT_VERSION,
    })
}

pub fn parse_scene_str(text: &str) -> Result<SceneDoc> {
    let raw: toml::Value = toml::from_str(text).map_err(SceneError::InvalidToml)?;
    let version = raw
        .get("format_version")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0);
    migrate(version as u32, &raw)?;
    let doc: SceneDoc = raw.try_into().map_err(SceneError::InvalidSchema)?;
    Ok(doc)
}

pub fn load_scene(path: &Path) -> Result<SceneDoc> {
    let text = pite_core::vfs::read_to_string(path).map_err(|source| SceneError::Io {
        op: "read",
        path: path.to_path_buf(),
        source,
    })?;
    parse_scene_str(&text).map_err(|e| SceneError::ParseFile {
        path: path.to_path_buf(),
        source: Box::new(e),
    })
}

/// Load with the binary cache: a valid cache wins; a missing cache parses
/// TOML and writes the cache; a corrupt or version-mismatched cache parses
/// TOML, rewrites the cache, and reports the fallback loudly via the
/// returned warning — never silently. TOML stays source of truth.
pub fn load_cached(path: &Path) -> Result<(SceneDoc, CacheStatus, Option<String>)> {
    if pite_core::vfs::strip_pack_rel(path).is_some() {
        return Ok((load_scene(path)?, CacheStatus::Miss, None));
    }
    let bytes = std::fs::read(path).map_err(|source| SceneError::Io {
        op: "read",
        path: path.to_path_buf(),
        source,
    })?;
    let source_hash = cache::fnv1a_u64(&bytes);
    let source_hex = format!("{source_hash:016x}");
    let cache_path = cache::cache_path_for(path, &source_hex);

    let mut rebuilt_reason: Option<String> = None;
    if cache_path.is_file() {
        match std::fs::read(&cache_path) {
            Ok(cached) => match cache::decode(&cached) {
                Ok((doc, header))
                    if header.source_hash == source_hash
                        && header.source_len == bytes.len() as u64 =>
                {
                    cache::prune_stale(path, &source_hex);
                    return Ok((doc, CacheStatus::Hit, None));
                }
                Ok(_) => {
                    rebuilt_reason = Some(format!(
                        "scene cache {} does not match {}",
                        cache_path.display(),
                        path.display()
                    ));
                }
                Err(e) => {
                    rebuilt_reason = Some(format!(
                        "scene cache {} ignored ({e}); rebuilding from TOML",
                        cache_path.display()
                    ));
                }
            },
            Err(e) => {
                rebuilt_reason = Some(format!(
                    "scene cache {} unreadable ({e}); rebuilding from TOML",
                    cache_path.display()
                ));
            }
        }
    }

    let text = std::str::from_utf8(&bytes).map_err(|source| SceneError::InvalidUtf8 {
        path: path.to_path_buf(),
        source,
    })?;
    let doc = parse_scene_str(text).map_err(|e| SceneError::ParseFile {
        path: path.to_path_buf(),
        source: Box::new(e),
    })?;

    let payload = cache::encode(&doc, source_hash, bytes.len() as u64);
    let mut warning = rebuilt_reason.clone();
    if let Some(dir) = cache_path.parent() {
        if let Err(e) =
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&cache_path, &payload))
        {
            let write_warn = format!("cannot write scene cache {} ({e:#})", cache_path.display());
            warning = Some(match warning {
                Some(w) => format!("{w}; {write_warn}"),
                None => write_warn,
            });
        } else {
            cache::prune_stale(path, &source_hex);
        }
    }

    let status = match rebuilt_reason {
        Some(reason) => CacheStatus::Rebuilt(reason),
        None => CacheStatus::Miss,
    };
    Ok((doc, status, warning))
}

/// Preferred entry point: [`load_cached`] with the fallback warning
/// surfaced loudly on stderr. Corruption anywhere falls back to TOML,
/// never silently.
pub fn load_scene_cached(path: &Path) -> Result<SceneDoc> {
    let (doc, _, warning) = load_cached(path)?;
    if let Some(w) = warning {
        tracing::warn!("{w}");
    }
    Ok(doc)
}

pub fn save_scene(doc: &SceneDoc) -> Result<String> {
    Ok(toml::to_string(doc)?)
}

/// Structural validation. Missing script = placeholder, never a load
/// failure; unknown props warn and are preserved on save.
pub fn validate(doc: &SceneDoc) -> Vec<String> {
    let mut issues = Vec::new();
    if doc.format_version != FORMAT_VERSION {
        issues.push(format!(
            "format_version {} != supported {FORMAT_VERSION}",
            doc.format_version
        ));
    }
    let ids: std::collections::HashSet<&str> = doc.node.iter().map(|n| n.id.as_str()).collect();
    if !ids.contains(doc.root.as_str()) {
        issues.push(format!("root {:?} not found in node list", doc.root));
    }
    for n in &doc.node {
        if let Some(parent) = &n.parent {
            if !ids.contains(parent.as_str()) {
                issues.push(format!("node {:?} has unknown parent {parent:?}", n.id));
            }
        }
    }
    issues
}

pub fn toml_to_prop(value: &toml::Value) -> PropValue {
    match value {
        toml::Value::String(s) => {
            if let Some(c) = parse_hex_color(s) {
                PropValue::Color(c.r, c.g, c.b, c.a)
            } else {
                PropValue::Str(s.clone())
            }
        }
        toml::Value::Integer(i) => PropValue::Int(*i),
        toml::Value::Float(f) => PropValue::Num(*f),
        toml::Value::Boolean(b) => PropValue::Bool(*b),
        toml::Value::Array(items) => {
            let nums: Vec<f64> = items
                .iter()
                .map(|v| match v {
                    toml::Value::Integer(i) => *i as f64,
                    toml::Value::Float(f) => *f,
                    _ => f64::NAN,
                })
                .collect();
            if nums.len() == 2 && nums.iter().all(|n| !n.is_nan()) {
                PropValue::Vec2(nums[0], nums[1])
            } else {
                PropValue::Str(value.to_string())
            }
        }
        _ => PropValue::Str(value.to_string()),
    }
}

/// Convert a `PropValue` back to its scene-file TOML shape. The inverse of
/// [`toml_to_prop`]: `Color` becomes `"#rrggbbaa"`, `Vec2` becomes `[x, y]`,
/// primitives map to their natural TOML types, and any unrecognized variant
/// (future) falls back to a string.
pub fn prop_to_toml(value: &PropValue) -> toml::Value {
    match value {
        PropValue::Str(s) => toml::Value::String(s.clone()),
        PropValue::Num(f) => toml::Value::Float(*f),
        PropValue::Int(i) => toml::Value::Integer(*i),
        PropValue::Bool(b) => toml::Value::Boolean(*b),
        PropValue::Vec2(x, y) => {
            toml::Value::Array(vec![toml::Value::Float(*x), toml::Value::Float(*y)])
        }
        PropValue::Color(r, g, b, a) => {
            toml::Value::String(format_hex_color(Color::new(*r, *g, *b, *a)))
        }
    }
}

/// Build `NodeDesc`s from a scene doc, filling schema defaults (inherited
/// props included) for every declared prop not present in the scene. Ids,
/// parents, and scripts copy verbatim; callers that remap (e.g.
/// `instantiate`) do so after.
///
/// After this, every schema prop for each node's type is present with a
/// compatible value — the invariant the runtime getters rely on.
fn descs_from_doc_with_schemas(doc: &SceneDoc, schemas: &SchemaRegistry) -> Vec<NodeDesc> {
    doc.node
        .iter()
        .map(|n| {
            let mut props = Props::default();
            for prop in schemas.all_props(&n.type_name) {
                props.insert(prop.key.as_ref(), prop.default_value.clone());
            }
            // Overlay scene-set values. Coerce integer literals into floats
            // when the schema expects `Num`, so `mass = 1` (integer syntax)
            // lands as `Num(1.0)` — matching `mass = 1.0`. Other shape
            // conversions (array → Vec2, hex → Color) already happen in
            // `toml_to_prop`.
            for (k, v) in &n.props {
                let raw = toml_to_prop(v);
                let coerced = match (props.get(k), raw) {
                    (Some(pite_core::PropValue::Num(_)), pite_core::PropValue::Int(i)) => {
                        pite_core::PropValue::Num(i as f64)
                    }
                    (_, other) => other,
                };
                props.insert(k.clone(), coerced);
            }
            NodeDesc {
                id: NodeId::from(n.id.clone()),
                type_name: n.type_name.clone(),
                name: n.name.clone(),
                parent: n.parent.clone().map(NodeId::from),
                props,
                script: n.script.as_ref().map(|s| ScriptRef {
                    path: s.path.clone(),
                    class_name: s.class.clone(),
                }),
            }
        })
        .collect()
}

/// Convert a scene document into a runtime [`NodeTree`] using built-in engine schemas.
pub fn to_node_tree(doc: &SceneDoc) -> Result<NodeTree> {
    to_node_tree_with_schemas(doc, &SchemaRegistry::new())
}

/// Convert a scene document into a runtime [`NodeTree`] with schema defaults
/// from `schemas` filled. Missing scripts are placeholders here, never a load failure.
pub fn to_node_tree_with_schemas(doc: &SceneDoc, schemas: &SchemaRegistry) -> Result<NodeTree> {
    let mut tree = NodeTree::new();
    for desc in descs_from_doc_with_schemas(doc, schemas) {
        let id_str = desc.id.to_string();
        tree.insert(desc).map_err(|source| SceneError::TreeInsert {
            context: format!("node {id_str:?}"),
            source,
        })?;
    }
    Ok(tree)
}

/// Load the referenced scene using built-in engine schemas, fill defaults,
/// remap ids with `prefix`, and apply prop overrides.
pub fn instantiate(
    scene_path: &Path,
    prefix: &str,
    overrides: &BTreeMap<String, toml::Value>,
) -> Result<(Vec<NodeDesc>, String)> {
    instantiate_with_schemas(scene_path, prefix, overrides, &SchemaRegistry::new())
}

/// Load the referenced scene using `schemas`, fill defaults, remap ids with `prefix`,
/// and apply prop overrides. Returns node records ready to insert into the host tree
/// plus the remapped id of the referenced scene's root.
pub fn instantiate_with_schemas(
    scene_path: &Path,
    prefix: &str,
    overrides: &BTreeMap<String, toml::Value>,
    schemas: &SchemaRegistry,
) -> Result<(Vec<NodeDesc>, String)> {
    let doc = load_scene_cached(scene_path)?;
    let mut descs = descs_from_doc_with_schemas(&doc, schemas);
    for desc in &mut descs {
        desc.id = NodeId::from(format!("{prefix}{}", desc.id.as_str()));
        desc.parent = desc
            .parent
            .as_ref()
            .map(|p| NodeId::from(format!("{prefix}{}", p.as_str())));
    }
    for (key, value) in overrides {
        let (node_id, prop) =
            key.split_once('.')
                .ok_or_else(|| SceneError::InvalidOverrideKey {
                    key: key.clone(),
                    path: scene_path.to_path_buf(),
                })?;
        let target = format!("{prefix}{node_id}");
        let desc = descs
            .iter_mut()
            .find(|d| d.id.as_str() == target)
            .ok_or_else(|| SceneError::UnknownOverrideTarget {
                target,
                path: scene_path.to_path_buf(),
            })?;
        desc.props.insert(prop.to_string(), toml_to_prop(value));
    }
    Ok((descs, format!("{prefix}{}", doc.root)))
}

pub fn resolve_scene_ref(
    scene_ref: &str,
    scene_dir: &Path,
    project_dir: Option<&Path>,
) -> Result<PathBuf> {
    Ok(pite_core::resolve_project_ref(
        project_dir,
        scene_dir,
        scene_ref,
    )?)
}

/// Build the full runtime tree using built-in engine schemas.
pub fn build_tree(
    doc: &SceneDoc,
    scene_dir: &Path,
    project_dir: Option<&Path>,
) -> Result<NodeTree> {
    build_tree_with_schemas(doc, scene_dir, project_dir, &SchemaRegistry::new())
}

/// Build the full runtime tree using `schemas`: host nodes plus every
/// `[[instance]]` subtree (loaded, id-remapped, overrides applied).
pub fn build_tree_with_schemas(
    doc: &SceneDoc,
    scene_dir: &Path,
    project_dir: Option<&Path>,
    schemas: &SchemaRegistry,
) -> Result<NodeTree> {
    let mut tree = to_node_tree_with_schemas(doc, schemas)?;
    let host_ids: std::collections::HashSet<&str> =
        doc.node.iter().map(|n| n.id.as_str()).collect();
    for inst in &doc.instance {
        let ref_path = resolve_scene_ref(&inst.scene, scene_dir, project_dir)?;
        let (mut descs, subtree_root) =
            instantiate_with_schemas(&ref_path, &inst.prefix, &inst.overrides, schemas)?;
        let attach_at = inst.parent.clone().unwrap_or_else(|| doc.root.clone());
        if !host_ids.contains(attach_at.as_str())
            && tree.get(&NodeId::from(attach_at.clone())).is_none()
        {
            return Err(pite_core::CoreError::MissingParent {
                child: format!("instance of {}", inst.scene),
                parent: attach_at,
            }
            .into());
        }
        for desc in descs.drain(..) {
            let mut desc = desc;
            if desc.id.as_str() == subtree_root {
                desc.parent = Some(NodeId::from(attach_at.clone()));
            }
            tree.insert(desc.clone())
                .map_err(|source| SceneError::TreeInsert {
                    context: format!("instance of {}", inst.scene),
                    source,
                })?;
        }
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = r#"
format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "player"
type = "Sprite2D"
name = "Player"
parent = "root"

[node.props]
texture = "res://assets/player.png"
position = [100.0, 200.0]
mystery = "kept"

[node.script]
path = "res://scripts/player.py"
class = "Player"
"#;

    #[test]
    fn round_trip_preserves_unknown_props() {
        let doc = parse_scene_str(HOST).unwrap();
        let saved = save_scene(&doc).unwrap();
        let again = parse_scene_str(&saved).unwrap();
        assert_eq!(doc, again);
        let player = again.node.iter().find(|n| n.id == "player").unwrap();
        assert_eq!(
            player.props.get("mystery"),
            Some(&toml::Value::String("kept".to_string()))
        );
    }

    #[test]
    fn version_bump_errors_loudly() {
        let err = parse_scene_str("format_version = 99\nroot = \"root\"\n").unwrap_err();
        assert!(err.to_string().contains("unsupported scene format_version"));
    }

    fn write_fixture(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn instantiate_clones_subtree_and_applies_overrides() {
        let dir = std::env::temp_dir().join(format!("pite-inst-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ref_path = write_fixture(
            &dir,
            "enemy.ptscn",
            r#"
format_version = 1
root = "enemy"

[[node]]
id = "enemy"
type = "Node2D"
name = "Enemy"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "enemy"

[node.props]
position = [0.0, 0.0]
"#,
        );
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "sprite.position".to_string(),
            toml::Value::Array(vec![toml::Value::Float(10.0), toml::Value::Float(20.0)]),
        );
        let (descs, root) = instantiate(&ref_path, "e1_", &overrides).unwrap();
        assert_eq!(root, "e1_enemy");
        assert_eq!(descs.len(), 2);
        let sprite = descs.iter().find(|d| d.id.as_str() == "e1_sprite").unwrap();
        assert_eq!(sprite.parent, Some(NodeId::from("e1_enemy".to_string())));
        assert_eq!(
            sprite.props.get("position"),
            Some(&PropValue::Vec2(10.0, 20.0))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn instantiate_unknown_override_target_fails() {
        let dir = std::env::temp_dir().join(format!("pite-inst-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ref_path = write_fixture(
            &dir,
            "tiny.ptscn",
            "format_version = 1\nroot = \"solo\"\n\n[[node]]\nid = \"solo\"\ntype = \"Node\"\nname = \"Solo\"\n",
        );
        let mut overrides = BTreeMap::new();
        overrides.insert("ghost.x".to_string(), toml::Value::Integer(1));
        let err = instantiate(&ref_path, "", &overrides).unwrap_err();
        assert!(err.to_string().contains("override target"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn color_round_trips_through_toml() {
        let hex = toml::Value::String("#4ADE80".to_string());
        let prop = toml_to_prop(&hex);
        assert_eq!(prop, PropValue::Color(0x4A, 0xDE, 0x80, 0xFF));
        let back = prop_to_toml(&prop);
        assert_eq!(back, toml::Value::String("#4ade80ff".to_string()));
    }

    #[test]
    fn to_node_tree_with_schemas_fills_plugin_defaults_and_coerces_numbers() {
        use std::borrow::Cow;
        let mut schemas = SchemaRegistry::new();
        schemas
            .register(pite_core::NodeSchema {
                type_name: Cow::Borrowed("DialogueBox"),
                description: Cow::Borrowed("Plugin dialogue node"),
                inherits: Some(Cow::Borrowed("Control")),
                props: vec![pite_core::PropDef {
                    key: Cow::Borrowed("typing_speed"),
                    label: Cow::Borrowed("Typing Speed"),
                    doc: Cow::Borrowed("Chars per sec"),
                    default_value: PropValue::Num(30.0),
                    hint: pite_core::PropHintSpec::Num {
                        speed: 1.0,
                        min: 1.0,
                        max: 200.0,
                    },
                    read_only: false,
                }],
                signals: Vec::new(),
                abstract_class: false,
                plugin_id: Some("dialogue".to_string()),
            })
            .unwrap();

        let doc = parse_scene_str(
            r#"
format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node"
name = "Root"

[[node]]
id = "dlg"
type = "DialogueBox"
name = "Dlg"
parent = "root"

[node.props]
typing_speed = 45
"#,
        )
        .unwrap();
        let tree = to_node_tree_with_schemas(&doc, &schemas).unwrap();
        let dlg = tree.get(&NodeId::from("dlg".to_string())).unwrap();
        // Inherited Control/Node2D props are populated from SchemaRegistry.
        assert_eq!(dlg.props.get("font_size"), Some(&PropValue::Num(16.0)));
        assert_eq!(dlg.props.get("position"), Some(&PropValue::Vec2(0.0, 0.0)));
        // Integer literal `45` coerces to `Num(45.0)` because schema default is `Num`.
        assert_eq!(dlg.props.get("typing_speed"), Some(&PropValue::Num(45.0)));
    }
}
