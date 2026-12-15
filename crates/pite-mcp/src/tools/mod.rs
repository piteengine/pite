// SPDX-License-Identifier: MIT OR Apache-2.0
//! MCP tool registry and dispatch.

pub mod editor;
pub mod headless;
pub mod project;
pub mod scene;

use crate::protocol::{ToolResult, ToolSpec};
use crate::ServerContext;
use serde_json::Value;

/// Return all registered MCP tool specifications.
pub fn list_tools() -> Vec<ToolSpec> {
    let mut specs = Vec::new();
    specs.extend(project::specs());
    specs.extend(scene::specs());
    specs.extend(headless::specs());
    specs.extend(editor::specs());
    specs
}

/// Dispatch an MCP `tools/call` invocation by tool name.
pub fn call_tool(ctx: &mut ServerContext, name: &str, args: &Value) -> Option<ToolResult> {
    if let Some(res) = project::call(ctx, name, args) {
        return Some(res);
    }
    if let Some(res) = scene::call(ctx, name, args) {
        return Some(res);
    }
    if let Some(res) = headless::call(ctx, name, args) {
        return Some(res);
    }
    editor::call(ctx, name, args)
}

pub(crate) fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolResult> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ToolResult::error(format!("missing required string parameter `{key}`")))
}

pub(crate) fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}
