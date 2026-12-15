// SPDX-License-Identifier: MIT OR Apache-2.0
//! Scene inspection and byte-stable `.ptscn` mutation MCP tools.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pite_core::{NodeId, NodeSchemaRegistry, NodeTree, PropValue, ScriptRef};
use pite_scene::ops::{
    add_node_with_schemas, build_doc_with_schemas, move_node, remove_node, remove_prop,
    rename_node, set_prop, slugify, InstanceRefs,
};
use pite_scene::{
    load_scene, prop_to_toml, save_scene, to_node_tree_with_schemas, SceneDoc, SceneInstance,
};
use serde_json::{json, Value};

use crate::protocol::{ToolResult, ToolSpec};
use crate::{resolve_confined_path, ServerContext};

use super::{opt_str, req_str};

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "scene_read",
            description: "Read a .ptscn scene file and return its node tree, scripts, instances, and properties.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string", "description": "Scene path (res://... or project-relative)." }
                },
                "required": ["scene"]
            }),
        },
        ToolSpec {
            name: "scene_add_node",
            description: "Add a new node to a .ptscn scene and save it.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "parent": { "type": "string", "description": "Parent node ID (defaults to root)." },
                    "type_name": { "type": "string", "description": "Node class name (e.g. Sprite2D, CharacterBody2D)." },
                    "name": { "type": "string", "description": "Human-readable node name." },
                    "props": { "type": "object", "description": "Optional initial property overrides." }
                },
                "required": ["scene", "type_name", "name"]
            }),
        },
        ToolSpec {
            name: "scene_remove_node",
            description: "Remove a non-root node and its subtree from a .ptscn scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" }
                },
                "required": ["scene", "node"]
            }),
        },
        ToolSpec {
            name: "scene_rename_node",
            description: "Rename a node in a .ptscn scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" },
                    "new_name": { "type": "string" }
                },
                "required": ["scene", "node", "new_name"]
            }),
        },
        ToolSpec {
            name: "scene_reparent_node",
            description: "Move a node under a different parent in a .ptscn scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" },
                    "new_parent": { "type": "string" }
                },
                "required": ["scene", "node", "new_parent"]
            }),
        },
        ToolSpec {
            name: "scene_set_prop",
            description: "Set a property on a node (or override inside a [[instance]]) and save the .ptscn scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" },
                    "prop": { "type": "string" },
                    "value": { "description": "string, number, bool, [x, y], or [r, g, b, a]." }
                },
                "required": ["scene", "node", "prop", "value"]
            }),
        },
        ToolSpec {
            name: "scene_remove_prop",
            description: "Remove a property override from a node (reverting to schema default) and save.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" },
                    "prop": { "type": "string" }
                },
                "required": ["scene", "node", "prop"]
            }),
        },
        ToolSpec {
            name: "scene_attach_script",
            description: "Attach a res:// Python script and class name to a node in a .ptscn scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "node": { "type": "string" },
                    "script": { "type": "string", "description": "res:// path to .py script." },
                    "class_name": { "type": "string", "description": "Python class name inside the script." }
                },
                "required": ["scene", "node", "script", "class_name"]
            }),
        },
        ToolSpec {
            name: "scene_add_instance",
            description: "Add a [[instance]] sub-scene entry to a .ptscn scene with optional overrides.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string" },
                    "source_scene": { "type": "string", "description": "res:// path to the instanced .ptscn scene." },
                    "parent": { "type": "string", "description": "Parent node ID (defaults to root)." },
                    "prefix": { "type": "string", "description": "Optional unique node ID prefix." },
                    "overrides": { "type": "object", "description": "Map of \"child_id.prop\" -> value." }
                },
                "required": ["scene", "source_scene"]
            }),
        },
    ]
}

pub fn call(ctx: &mut ServerContext, name: &str, args: &Value) -> Option<ToolResult> {
    let res = match name {
        "scene_read" => tool_scene_read(ctx, args),
        "scene_add_node" => tool_scene_add_node(ctx, args),
        "scene_remove_node" => tool_scene_remove_node(ctx, args),
        "scene_rename_node" => tool_scene_rename_node(ctx, args),
        "scene_reparent_node" => tool_scene_reparent_node(ctx, args),
        "scene_set_prop" => tool_scene_set_prop(ctx, args),
        "scene_remove_prop" => tool_scene_remove_prop(ctx, args),
        "scene_attach_script" => tool_scene_attach_script(ctx, args),
        "scene_add_instance" => tool_scene_add_instance(ctx, args),
        _ => return None,
    };
    Some(res)
}

struct LoadedScene {
    path: PathBuf,
    doc: SceneDoc,
    tree: NodeTree,
    schemas: NodeSchemaRegistry,
}

fn load_for_edit(project_root: &Path, raw_scene: &str) -> Result<LoadedScene, ToolResult> {
    let path = resolve_confined_path(project_root, raw_scene).map_err(ToolResult::error)?;
    let doc = load_scene(&path).map_err(|e| ToolResult::error(format!("load failed: {e:#}")))?;
    let schemas = NodeSchemaRegistry::new();
    let tree = to_node_tree_with_schemas(&doc, &schemas)
        .map_err(|e| ToolResult::error(format!("scene tree build failed: {e:#}")))?;
    Ok(LoadedScene {
        path,
        doc,
        tree,
        schemas,
    })
}

fn save_edited(project_root: &Path, loaded: &LoadedScene) -> Result<(), ToolResult> {
    let scene_dir = loaded.path.parent().unwrap_or(project_root);
    let refs = InstanceRefs {
        scene_dir,
        project_dir: Some(project_root),
    };
    let out_doc =
        build_doc_with_schemas(&loaded.tree, Some(&loaded.doc), Some(refs), &loaded.schemas)
            .map_err(|e| ToolResult::error(format!("save planning failed: {e:#}")))?;
    let toml_text =
        save_scene(&out_doc).map_err(|e| ToolResult::error(format!("serialize failed: {e:#}")))?;
    std::fs::write(&loaded.path, toml_text)
        .map_err(|e| ToolResult::error(format!("write failed: {e}")))
}

fn tool_scene_read(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let nodes: Vec<Value> = loaded
        .tree
        .iter()
        .map(|n| {
            let mut props = BTreeMap::new();
            for (k, v) in &n.props.0 {
                props.insert(k.clone(), prop_to_json(v));
            }
            json!({
                "id": n.id.as_str(),
                "name": n.name,
                "type_name": n.type_name,
                "parent": n.parent.as_ref().map(ToString::to_string),
                "children": n.children.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "props": props,
                "script": n.script.as_ref().map(|s| json!({
                    "path": s.path,
                    "class": s.class_name,
                })),
            })
        })
        .collect();
    let instances: Vec<Value> = loaded
        .doc
        .instance
        .iter()
        .map(|i| {
            json!({
                "scene": i.scene,
                "parent": i.parent,
                "prefix": i.prefix,
                "overrides": i.overrides,
            })
        })
        .collect();
    ToolResult::json(&json!({
        "scene": raw_scene,
        "format_version": loaded.doc.format_version,
        "root": loaded.doc.root,
        "nodes": nodes,
        "instances": instances,
    }))
}

fn tool_scene_add_node(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let type_name = match req_str(args, "type_name") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let name = match req_str(args, "name") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let parent = opt_str(args, "parent").map(NodeId::from);
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let id = match add_node_with_schemas(&mut loaded.tree, parent, type_name, name, &loaded.schemas)
    {
        Ok(id) => id,
        Err(e) => return ToolResult::error(format!("{e:#}")),
    };
    if let Some(props_obj) = args.get("props").and_then(Value::as_object) {
        for (k, raw_v) in props_obj {
            let val = match json_to_prop(raw_v) {
                Ok(v) => v,
                Err(e) => return ToolResult::error(format!("prop `{k}`: {e}")),
            };
            if let Err(e) = set_prop(&mut loaded.tree, &id, k, val) {
                return ToolResult::error(format!("{e:#}"));
            }
        }
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "added": id.as_str(), "type_name": type_name, "name": name }))
}

fn tool_scene_remove_node(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = remove_node(&mut loaded.tree, &node) {
        return ToolResult::error(format!("{e:#}"));
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "removed": node.as_str() }))
}

fn tool_scene_rename_node(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let new_name = match req_str(args, "new_name") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = rename_node(&mut loaded.tree, &node, new_name) {
        return ToolResult::error(format!("{e:#}"));
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "renamed": node.as_str(), "new_name": new_name }))
}

fn tool_scene_reparent_node(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let new_parent = match req_str(args, "new_parent") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = move_node(&mut loaded.tree, &node, Some(new_parent.clone())) {
        return ToolResult::error(format!("{e:#}"));
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "node": node.as_str(), "new_parent": new_parent.as_str() }))
}

fn tool_scene_set_prop(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let prop = match req_str(args, "prop") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let Some(raw_val) = args.get("value") else {
        return ToolResult::error("missing required parameter `value`");
    };
    let val = match json_to_prop(raw_val) {
        Ok(v) => v,
        Err(e) => return ToolResult::error(e),
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = set_prop(&mut loaded.tree, &node, prop, val) {
        return ToolResult::error(format!("{e:#}"));
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "node": node.as_str(), "prop": prop, "updated": true }))
}

fn tool_scene_remove_prop(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let prop = match req_str(args, "prop") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = remove_prop(&mut loaded.tree, &node, prop) {
        return ToolResult::error(format!("{e:#}"));
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({ "node": node.as_str(), "prop": prop, "removed": true }))
}

fn tool_scene_attach_script(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let node_id = match req_str(args, "node") {
        Ok(s) => NodeId::from(s),
        Err(e) => return e,
    };
    let script_ref = match req_str(args, "script") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let class_name = match req_str(args, "class_name") {
        Ok(s) => s,
        Err(e) => return e,
    };
    if let Err(e) = resolve_confined_path(&ctx.project_root, script_ref) {
        return ToolResult::error(e);
    }
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let res = loaded.tree.get_mut(&node_id);
    match res {
        Some(n) => {
            n.script = Some(ScriptRef {
                path: script_ref.to_string(),
                class_name: class_name.to_string(),
            });
        }
        None => return ToolResult::error(format!("node `{node_id}` does not exist")),
    }
    if let Err(e) = save_edited(&ctx.project_root, &loaded) {
        return e;
    }
    ToolResult::json(&json!({
        "node": node_id.as_str(),
        "script": script_ref,
        "class_name": class_name,
    }))
}

fn tool_scene_add_instance(ctx: &ServerContext, args: &Value) -> ToolResult {
    let raw_scene = match req_str(args, "scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let source_scene = match req_str(args, "source_scene") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let source_path = match resolve_confined_path(&ctx.project_root, source_scene) {
        Ok(p) => p,
        Err(e) => return ToolResult::error(e),
    };
    let mut loaded = match load_for_edit(&ctx.project_root, raw_scene) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let parent = opt_str(args, "parent").map(str::to_string);
    if let Some(p) = &parent {
        if !loaded.tree.contains(&NodeId::from(p.clone())) {
            return ToolResult::error(format!("parent `{p}` does not exist"));
        }
    }
    let prefix = match opt_str(args, "prefix") {
        Some(p) => p.to_string(),
        None => {
            let stem = source_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("inst");
            let base = slugify(stem);
            let mut idx = 1usize;
            loop {
                let candidate = format!("{base}_{idx}_");
                if !loaded.doc.instance.iter().any(|i| i.prefix == candidate) {
                    break candidate;
                }
                idx += 1;
            }
        }
    };
    let mut overrides = BTreeMap::new();
    if let Some(obj) = args.get("overrides").and_then(Value::as_object) {
        for (k, v) in obj {
            let prop = match json_to_prop(v) {
                Ok(p) => p,
                Err(e) => return ToolResult::error(format!("override `{k}`: {e}")),
            };
            overrides.insert(k.clone(), prop_to_toml(&prop));
        }
    }
    loaded.doc.instance.push(SceneInstance {
        scene: source_scene.to_string(),
        parent,
        prefix: prefix.clone(),
        overrides,
    });
    let toml_text = match save_scene(&loaded.doc) {
        Ok(t) => t,
        Err(e) => return ToolResult::error(format!("serialize failed: {e:#}")),
    };
    if let Err(e) = std::fs::write(&loaded.path, toml_text) {
        return ToolResult::error(format!("write failed: {e}"));
    }
    ToolResult::json(&json!({
        "instanced": source_scene,
        "prefix": prefix,
    }))
}

fn prop_to_json(v: &PropValue) -> Value {
    match v {
        PropValue::Str(s) => Value::String(s.clone()),
        PropValue::Num(n) => json!(n),
        PropValue::Int(i) => json!(i),
        PropValue::Bool(b) => Value::Bool(*b),
        PropValue::Vec2(x, y) => json!([x, y]),
        PropValue::Color(r, g, b, a) => json!([r, g, b, a]),
    }
}

fn json_to_prop(v: &Value) -> Result<PropValue, String> {
    match v {
        Value::String(s) => Ok(PropValue::Str(s.clone())),
        Value::Bool(b) => Ok(PropValue::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(PropValue::Int(i))
            } else if let Some(f) = n.as_f64() {
                Ok(PropValue::Num(f))
            } else {
                Err("invalid numeric property value".to_string())
            }
        }
        Value::Array(arr) if arr.len() == 2 => {
            let x = arr[0].as_f64().ok_or("Vec2 x must be a number")?;
            let y = arr[1].as_f64().ok_or("Vec2 y must be a number")?;
            Ok(PropValue::Vec2(x, y))
        }
        Value::Array(arr) if arr.len() == 4 => {
            let mut c = [0u8; 4];
            for (i, item) in arr.iter().enumerate() {
                c[i] = item
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or("Color channels must be 0..=255")?;
            }
            Ok(PropValue::Color(c[0], c[1], c[2], c[3]))
        }
        _ => Err(
            "unsupported property value (expected string, number, bool, [x, y], or [r, g, b, a])"
                .to_string(),
        ),
    }
}
