// SPDX-License-Identifier: MIT OR Apache-2.0
//! Project, schema, scripting API, validation, and asset MCP tools.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use pite_core::NodeSchemaRegistry;
use serde_json::{json, Value};

use crate::protocol::{ToolResult, ToolSpec};
use crate::{resolve_confined_path, ServerContext};

use super::{opt_str, req_str};

const SCRIPTING_API_MD: &str = include_str!("../../../../docs/reference/scripting/index.md");

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "project_info",
            description: "Inspect the Pite project manifest (pite.toml), scenes, scripts, plugins, and vendored Python packages.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "check_project",
            description: "Run static validation (`pite check --json`) across manifests, scenes, assets, and Python scripts.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "strict": { "type": "boolean", "description": "Treat warnings as errors." }
                }
            }),
        },
        ToolSpec {
            name: "list_node_types",
            description: "List all registered Pite node types from NodeSchemaRegistry.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "include_abstract": { "type": "boolean", "description": "Include abstract base classes like Node, Node2D, Control." }
                }
            }),
        },
        ToolSpec {
            name: "get_node_schema",
            description: "Get the full property schema (keys, types, defaults) and inheritance chain for a Pite node type.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "type_name": { "type": "string", "description": "Node type name (e.g. Sprite2D, CharacterBody2D, Button)." }
                },
                "required": ["type_name"]
            }),
        },
        ToolSpec {
            name: "get_scripting_api",
            description: "Read Pite's Python 3.12 scripting API reference, optionally filtered by symbol or section.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "description": "Optional symbol or keyword filter (e.g. tween, signal, action, CharacterBody2D)." }
                }
            }),
        },
        ToolSpec {
            name: "asset_list",
            description: "List project assets tracked in assets.pite.toml and files under the project root.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "description": "Optional extension/kind filter (e.g. png, wav, ptscn, py, ptatlas, ptmap)." }
                }
            }),
        },
        ToolSpec {
            name: "asset_reimport",
            description: "Re-scan project assets, reconcile assets.pite.toml, and rewrite moved res:// references by content hash.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

pub fn call(ctx: &mut ServerContext, name: &str, args: &Value) -> Option<ToolResult> {
    let res = match name {
        "project_info" => tool_project_info(ctx),
        "check_project" => tool_check_project(ctx, args),
        "list_node_types" => tool_list_node_types(args),
        "get_node_schema" => tool_get_node_schema(args),
        "get_scripting_api" => tool_get_scripting_api(args),
        "asset_list" => tool_asset_list(ctx, args),
        "asset_reimport" => tool_asset_reimport(ctx),
        _ => return None,
    };
    Some(res)
}

fn tool_project_info(ctx: &ServerContext) -> ToolResult {
    let manifest_path = ctx.project_root.join(pite_project::MANIFEST_FILE);
    let manifest = match pite_project::load_manifest(&ctx.project_root) {
        Ok(m) => m,
        Err(e) => {
            return ToolResult::error(format!("failed to load {}: {e:#}", manifest_path.display()))
        }
    };
    let mut scenes = Vec::new();
    let mut scripts = Vec::new();
    collect_files(
        &ctx.project_root,
        &ctx.project_root,
        &mut scenes,
        &mut scripts,
    );

    ToolResult::json(&json!({
        "project_root": ctx.project_root.display().to_string(),
        "manifest": manifest,
        "scenes": scenes,
        "scripts": scripts,
    }))
}

fn collect_files(root: &Path, dir: &Path, scenes: &mut Vec<String>, scripts: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(
            name,
            "_cache" | ".pite" | ".git" | "target" | "dist" | "__pycache__"
        ) {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, scenes, scripts);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let res_path = format!("res://{}", rel.to_string_lossy().replace('\\', "/"));
            match path.extension().and_then(|e| e.to_str()) {
                Some("ptscn") => scenes.push(res_path),
                Some("py") => scripts.push(res_path),
                _ => {}
            }
        }
    }
}

fn tool_check_project(ctx: &ServerContext, args: &Value) -> ToolResult {
    let strict = args.get("strict").and_then(Value::as_bool).unwrap_or(false);
    let mut cmd = Command::new(&ctx.exe);
    cmd.arg("--json")
        .arg("check")
        .arg("--path")
        .arg(&ctx.project_root);
    if strict {
        cmd.arg("--strict");
    }
    let output = match cmd.output() {
        Ok(o) => o,
        Err(e) => return ToolResult::error(format!("failed to execute `pite check`: {e}")),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    match serde_json::from_str::<Value>(stdout.trim()) {
        Ok(v) => ToolResult::json(&v),
        Err(_) => ToolResult::json(&json!({
            "exit_code": output.status.code(),
            "stdout": stdout.as_ref(),
            "stderr": String::from_utf8_lossy(&output.stderr).as_ref(),
        })),
    }
}

fn tool_list_node_types(args: &Value) -> ToolResult {
    let include_abstract = args
        .get("include_abstract")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let registry = NodeSchemaRegistry::new();
    let types: Vec<Value> = registry
        .iter()
        .filter(|s| include_abstract || !s.abstract_class)
        .map(|s| {
            json!({
                "type_name": s.type_name.as_ref(),
                "inherits": s.inherits.as_deref(),
                "abstract": s.abstract_class,
                "description": s.description.as_ref(),
            })
        })
        .collect();
    ToolResult::json(&json!({ "node_types": types }))
}

fn tool_get_node_schema(args: &Value) -> ToolResult {
    let type_name = match req_str(args, "type_name") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let registry = NodeSchemaRegistry::new();
    let Some(schema) = registry.get(type_name) else {
        return ToolResult::error(format!("unknown node type `{type_name}`"));
    };
    let chain = registry.inheritance_chain(type_name);
    let props: Vec<Value> = registry
        .all_props(type_name)
        .into_iter()
        .map(|p| {
            json!({
                "key": p.key.as_ref(),
                "label": p.label.as_ref(),
                "default_value": format!("{:?}", p.default_value),
                "doc": p.doc.as_ref(),
                "read_only": p.read_only,
            })
        })
        .collect();
    ToolResult::json(&json!({
        "type_name": schema.type_name.as_ref(),
        "inherits": schema.inherits.as_deref(),
        "abstract": schema.abstract_class,
        "inheritance_chain": chain,
        "description": schema.description.as_ref(),
        "signals": schema.signals.iter().map(|s| s.name.as_ref()).collect::<Vec<_>>(),
        "props": props,
    }))
}

fn tool_get_scripting_api(args: &Value) -> ToolResult {
    let Some(symbol) = opt_str(args, "symbol") else {
        return ToolResult::text(SCRIPTING_API_MD);
    };
    let needle = symbol.to_ascii_lowercase();
    let mut matches = Vec::new();
    let mut current_section = String::new();
    for line in SCRIPTING_API_MD.lines() {
        if line.starts_with('#') {
            current_section = line.to_string();
        }
        if line.to_ascii_lowercase().contains(&needle) {
            matches.push(format!("[{current_section}] {line}"));
        }
    }
    if matches.is_empty() {
        ToolResult::text(format!(
            "No exact match for `{symbol}` in scripting-api.md. Call `get_scripting_api` with no arguments or `get_node_schema` for node properties."
        ))
    } else {
        ToolResult::text(matches.join("\n"))
    }
}

fn tool_asset_list(ctx: &ServerContext, args: &Value) -> ToolResult {
    let kind = opt_str(args, "kind").map(|k| k.trim_start_matches('.').to_ascii_lowercase());
    let tracked = pite_assets::load_registry(&ctx.project_root)
        .map(|r| r.len())
        .unwrap_or(0);
    let mut files = BTreeMap::new();
    collect_assets(
        &ctx.project_root,
        &ctx.project_root,
        kind.as_deref(),
        &mut files,
    );
    ToolResult::json(&json!({
        "tracked_in_manifest": tracked,
        "files": files.into_keys().collect::<Vec<_>>(),
    }))
}

fn collect_assets(
    root: &Path,
    dir: &Path,
    ext_filter: Option<&str>,
    out: &mut BTreeMap<String, ()>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(
            name,
            "_cache" | ".pite" | ".git" | "target" | "dist" | "__pycache__" | ".agents"
        ) {
            continue;
        }
        if path.is_dir() {
            collect_assets(root, &path, ext_filter, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            if let Some(filter) = ext_filter {
                if ext.as_deref() != Some(filter) {
                    continue;
                }
            }
            let res_path = format!("res://{}", rel.to_string_lossy().replace('\\', "/"));
            let _ = resolve_confined_path(root, &res_path);
            out.insert(res_path, ());
        }
    }
}

fn tool_asset_reimport(ctx: &ServerContext) -> ToolResult {
    match pite_assets::reimport_project(&ctx.project_root) {
        Ok((reg, report)) => ToolResult::json(&json!({
            "tracked": reg.len(),
            "report": report,
        })),
        Err(e) => ToolResult::error(format!("asset reimport failed: {e:#}")),
    }
}
