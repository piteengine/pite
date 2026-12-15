// SPDX-License-Identifier: MIT OR Apache-2.0
//! Crash-isolated headless `GameSession` MCP tools (`pite run --headless`).

use serde_json::{json, Value};

use crate::protocol::{ToolResult, ToolSpec};
use crate::{resolve_confined_path, ServerContext};

use super::{opt_str, req_str};

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "headless_start",
            description: "Spawn a crash-isolated `pite run --headless` simulation process on a scene.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scene": { "type": "string", "description": "Scene path (defaults to main_scene in pite.toml)." },
                    "no_reload": { "type": "boolean" }
                }
            }),
        },
        ToolSpec {
            name: "headless_step",
            description: "Step an active headless simulation by N frames.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "frames": { "type": "integer", "minimum": 1, "maximum": 3600 },
                    "dt": { "type": "number", "description": "Delta seconds per frame (default 1/60)." }
                },
                "required": ["session_id"]
            }),
        },
        ToolSpec {
            name: "headless_inspect_tree",
            description: "Inspect the live runtime node tree (or a single node) of a headless session.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "node": { "type": "string", "description": "Optional node ID or path to inspect." }
                },
                "required": ["session_id"]
            }),
        },
        ToolSpec {
            name: "headless_inject_input",
            description: "Inject an action, key, mouse button, or mouse move into a headless session.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "kind": { "type": "string", "enum": ["action", "key", "mouse_button", "mouse_move"] },
                    "name": { "type": "string" },
                    "pressed": { "type": "boolean" },
                    "x": { "type": "number" },
                    "y": { "type": "number" }
                },
                "required": ["session_id", "kind"]
            }),
        },
        ToolSpec {
            name: "headless_logs",
            description: "Read buffered Python print() output, tracebacks, and engine logs from a headless session.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500 },
                    "clear": { "type": "boolean" }
                },
                "required": ["session_id"]
            }),
        },
        ToolSpec {
            name: "headless_screenshot",
            description: "Render the current headless GameSession frame via OffscreenRenderer and return a PNG image.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "width": { "type": "integer", "minimum": 16, "maximum": 4096 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 4096 }
                },
                "required": ["session_id"]
            }),
        },
        ToolSpec {
            name: "headless_stop",
            description: "Stop and clean up a headless simulation session.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" }
                },
                "required": ["session_id"]
            }),
        },
    ]
}

pub fn call(ctx: &mut ServerContext, name: &str, args: &Value) -> Option<ToolResult> {
    let res = match name {
        "headless_start" => tool_start(ctx, args),
        "headless_step" => tool_step(ctx, args),
        "headless_inspect_tree" => tool_inspect(ctx, args),
        "headless_inject_input" => tool_inject(ctx, args),
        "headless_logs" => tool_logs(ctx, args),
        "headless_screenshot" => tool_screenshot(ctx, args),
        "headless_stop" => tool_stop(ctx, args),
        _ => return None,
    };
    Some(res)
}

fn tool_start(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let scene_ref = match opt_str(args, "scene") {
        Some(s) => s.to_string(),
        None => match pite_project::load_manifest(&ctx.project_root) {
            Ok(m) => m.project.main_scene,
            Err(e) => return ToolResult::error(format!("cannot load pite.toml: {e:#}")),
        },
    };
    let scene_path = match resolve_confined_path(&ctx.project_root, &scene_ref) {
        Ok(p) => p,
        Err(e) => return ToolResult::error(e),
    };
    let no_reload = args
        .get("no_reload")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    match ctx
        .headless
        .start(&ctx.project_root, &scene_path, no_reload)
    {
        Ok(session_id) => ToolResult::json(&json!({
            "session_id": session_id,
            "scene": scene_ref,
        })),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_step(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let payload = json!({
        "cmd": "step",
        "frames": args.get("frames").and_then(Value::as_u64),
        "dt": args.get("dt").and_then(Value::as_f64),
    });
    match ctx.headless.send(session_id, &payload) {
        Ok(data) => ToolResult::json(&data),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_inspect(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let payload = match opt_str(args, "node") {
        Some(path) => json!({ "cmd": "get_node", "path": path }),
        None => json!({ "cmd": "inspect_tree" }),
    };
    match ctx.headless.send(session_id, &payload) {
        Ok(data) => ToolResult::json(&data),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_inject(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let kind = match req_str(args, "kind") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let payload = json!({
        "cmd": "inject_input",
        "kind": kind,
        "name": args.get("name").cloned().unwrap_or(Value::Null),
        "pressed": args.get("pressed").cloned().unwrap_or(Value::Null),
        "x": args.get("x").cloned().unwrap_or(Value::Null),
        "y": args.get("y").cloned().unwrap_or(Value::Null),
    });
    match ctx.headless.send(session_id, &payload) {
        Ok(data) => ToolResult::json(&data),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_logs(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
    let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
    match ctx.headless.logs(session_id, limit, clear) {
        Ok(data) => ToolResult::json(&data),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_screenshot(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let payload = json!({
        "cmd": "screenshot",
        "width": args.get("width").and_then(Value::as_u64),
        "height": args.get("height").and_then(Value::as_u64),
    });
    match ctx.headless.send(session_id, &payload) {
        Ok(data) => {
            let b64 = data
                .get("png_base64")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let w = data.get("width").and_then(Value::as_u64).unwrap_or(0);
            let h = data.get("height").and_then(Value::as_u64).unwrap_or(0);
            ToolResult::image(
                "image/png",
                b64,
                Some(format!("Headless screenshot ({w}x{h})")),
            )
        }
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}

fn tool_stop(ctx: &mut ServerContext, args: &Value) -> ToolResult {
    let session_id = match req_str(args, "session_id") {
        Ok(s) => s,
        Err(e) => return e,
    };
    match ctx.headless.stop(session_id) {
        Ok(()) => ToolResult::json(&json!({ "stopped": session_id })),
        Err(e) => ToolResult::error(format!("{e:#}")),
    }
}
