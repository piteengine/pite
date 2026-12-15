// SPDX-License-Identifier: MIT OR Apache-2.0
//! Live `pite edit` bridge MCP tools (auto-discovers `.pite/bridge.json`).

use serde_json::{json, Value};

use crate::bridge_client;
use crate::protocol::{ToolResult, ToolSpec};
use crate::ServerContext;

use super::{opt_str, req_str};

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "editor_launch",
            description: "Launch `pite edit` detached on the project and wait briefly for `.pite/bridge.json`.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string", "description": "Optional scene to open initially." },
                    "wait_ms": { "type": "integer", "minimum": 0, "maximum": 15000 }
                }
            }),
        },
        ToolSpec {
            name: "editor_status",
            description: "Check whether a live `pite edit` instance is connected and return its scene, dirty flag, playtest state, and selection.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "editor_get_scene",
            description: "Read the live scene tree (including unsaved edits) from the running `pite edit` window.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "editor_mutate_scene",
            description: "Apply undoable scene mutations (add_node, remove_node, rename_node, set_prop, remove_prop, save) in the live editor.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ops": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "List of operations, each with an `op` field."
                    }
                },
                "required": ["ops"]
            }),
        },
        ToolSpec {
            name: "editor_playtest",
            description: "Control playtest execution in the live editor (`start`, `pause`, `stop`, `step`).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["start", "pause", "stop", "step"] }
                },
                "required": ["action"]
            }),
        },
        ToolSpec {
            name: "editor_console_logs",
            description: "Read recent console and script error lines from the live editor.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500 }
                }
            }),
        },
        ToolSpec {
            name: "editor_lsp_diagnostics",
            description: "Read current Pyright LSP diagnostics (errors and warnings) from the live editor.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional filename/URI substring filter." }
                }
            }),
        },
        ToolSpec {
            name: "editor_screenshot",
            description: "Capture the live editor viewport as a PNG image.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

pub fn call(ctx: &mut ServerContext, name: &str, args: &Value) -> Option<ToolResult> {
    let res = match name {
        "editor_launch" => {
            let scene = opt_str(args, "scene");
            let wait_ms = args.get("wait_ms").and_then(Value::as_u64).unwrap_or(5000);
            match bridge_client::launch_editor(&ctx.exe, &ctx.project_root, scene, wait_ms) {
                Ok(v) => ToolResult::json(&v),
                Err(e) => ToolResult::error(format!("{e:#}")),
            }
        }
        "editor_status" => send_json(ctx, json!({ "cmd": "status" })),
        "editor_get_scene" => send_json(ctx, json!({ "cmd": "get_scene" })),
        "editor_mutate_scene" => {
            let Some(ops) = args.get("ops").and_then(Value::as_array) else {
                return Some(ToolResult::error("missing required array parameter `ops`"));
            };
            send_json(ctx, json!({ "cmd": "mutate_scene", "ops": ops }))
        }
        "editor_playtest" => {
            let action = match req_str(args, "action") {
                Ok(a) => a,
                Err(e) => return Some(e),
            };
            send_json(ctx, json!({ "cmd": "playtest", "action": action }))
        }
        "editor_console_logs" => {
            let limit = args.get("limit").and_then(Value::as_u64);
            send_json(ctx, json!({ "cmd": "console_logs", "limit": limit }))
        }
        "editor_lsp_diagnostics" => {
            let path = opt_str(args, "path");
            send_json(ctx, json!({ "cmd": "lsp_diagnostics", "path": path }))
        }
        "editor_screenshot" => {
            match bridge_client::send(&ctx.project_root, json!({ "cmd": "screenshot" })) {
                Ok(data) => {
                    let b64 = data
                        .get("png_base64")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let w = data.get("width").and_then(Value::as_u64).unwrap_or(0);
                    let h = data.get("height").and_then(Value::as_u64).unwrap_or(0);
                    ToolResult::image("image/png", b64, Some(format!("Editor viewport ({w}x{h})")))
                }
                Err(e) => ToolResult::error(format!("{e:#}")),
            }
        }
        _ => return None,
    };
    Some(res)
}

fn send_json(ctx: &ServerContext, payload: Value) -> ToolResult {
    match bridge_client::send(&ctx.project_root, payload) {
        Ok(data) => ToolResult::json(&data),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}
