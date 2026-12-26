// SPDX-License-Identifier: MIT OR Apache-2.0
//! Model Context Protocol (MCP) server for agentic game development in Pite.

pub mod bridge_client;
pub mod headless_mgr;
pub mod protocol;
pub mod resources;
pub mod tools;

use std::io::{self, BufRead, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use headless_mgr::HeadlessManager;
use protocol::{initialize_result, JsonRpcRequest, JsonRpcResponse};

/// Canonical Pite game-development skill embedded into the binary.
pub const SKILL_MD: &str = include_str!("../embedded/SKILL.md");

/// Canonical Pite scripting API overview embedded into the binary.
pub const SCRIPTING_API_MD: &str = include_str!("../embedded/scripting-api.md");

/// Shared server state passed to MCP tool handlers.
pub struct ServerContext {
    pub project_root: PathBuf,
    pub exe: PathBuf,
    pub headless: HeadlessManager,
}

impl ServerContext {
    pub fn new(project_root: PathBuf, exe: PathBuf) -> Self {
        Self {
            project_root,
            exe: exe.clone(),
            headless: HeadlessManager::new(exe),
        }
    }
}

/// Run the synchronous stdio JSON-RPC 2.0 MCP server loop for `project_root`.
pub fn run_stdio(project_root: PathBuf) -> Result<()> {
    let exe = std::env::current_exe().context("cannot determine current `pite` executable path")?;
    let mut ctx = ServerContext::new(project_root, exe);

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = line.context("failed reading MCP stdin")?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(req) => req,
            Err(e) => {
                let resp = JsonRpcResponse::err(Value::Null, -32700, format!("parse error: {e}"));
                write_rpc(&mut out, &resp)?;
                continue;
            }
        };
        if let Some(resp) = dispatch_request(&mut ctx, req) {
            write_rpc(&mut out, &resp)?;
        }
    }

    Ok(())
}

/// Handle a single JSON-RPC request. Returns `None` for notifications (no `id`).
pub fn dispatch_request(ctx: &mut ServerContext, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
    let id = req.id?;
    let params = req.params.unwrap_or_else(|| json!({}));

    let resp = match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(id, initialize_result(env!("CARGO_PKG_VERSION"))),
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": tools::list_tools() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(JsonRpcResponse::err(id, -32602, "missing tool `name`"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match tools::call_tool(ctx, name, &args) {
                Some(result) => match serde_json::to_value(result) {
                    Ok(v) => JsonRpcResponse::ok(id, v),
                    Err(e) => JsonRpcResponse::err(id, -32603, format!("serialize error: {e}")),
                },
                None => JsonRpcResponse::err(id, -32601, format!("unknown tool `{name}`")),
            }
        }
        "resources/list" => JsonRpcResponse::ok(id, resources::list_resources()),
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(JsonRpcResponse::err(id, -32602, "missing resource `uri`"));
            };
            match resources::read_resource(&ctx.project_root, uri) {
                Ok(v) => JsonRpcResponse::ok(id, v),
                Err(e) => JsonRpcResponse::err(id, -32602, format!("{e:#}")),
            }
        }
        other => JsonRpcResponse::err(id, -32601, format!("method not found: `{other}`")),
    };

    Some(resp)
}

/// Resolve a `res://` or project-relative path while confining it strictly inside `project_root`.
pub fn resolve_confined_path(project_root: &Path, raw: &str) -> Result<PathBuf, String> {
    let rel = if let Some(stripped) = raw.strip_prefix("res://") {
        stripped
    } else {
        raw
    };
    let candidate = Path::new(rel);
    if candidate.is_absolute() {
        return Err(format!(
            "absolute paths are forbidden (`{raw}`); use `res://`"
        ));
    }
    let mut normalized = PathBuf::new();
    for comp in candidate.components() {
        match comp {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(format!("path `{raw}` escapes project root"));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "absolute paths are forbidden (`{raw}`); use `res://`"
                ));
            }
        }
    }
    let joined = project_root.join(&normalized);
    if let (Ok(canon_root), Ok(canon_target)) = (project_root.canonicalize(), joined.canonicalize())
    {
        if !canon_target.starts_with(&canon_root) {
            return Err(format!("path `{raw}` escapes project root"));
        }
    }
    Ok(joined)
}

fn write_rpc(out: &mut impl Write, resp: &JsonRpcResponse) -> Result<()> {
    serde_json::to_writer(&mut *out, resp)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

/// Write `.mcp.json`, `.agents/skills/pite-gamedev/SKILL.md`, and `.gitignore` `.pite/` entry.
pub fn scaffold_agent_files(project_dir: &Path) -> Result<()> {
    let mcp_path = project_dir.join(".mcp.json");
    if !mcp_path.exists() {
        let mcp_json = serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "pite": {
                    "command": "pite",
                    "args": ["mcp"]
                }
            }
        }))?;
        std::fs::write(&mcp_path, format!("{mcp_json}\n"))
            .with_context(|| format!("failed to write {}", mcp_path.display()))?;
    }

    let skill_dir = project_dir
        .join(".agents")
        .join("skills")
        .join("pite-gamedev");
    std::fs::create_dir_all(&skill_dir)
        .with_context(|| format!("failed to create {}", skill_dir.display()))?;
    let skill_path = skill_dir.join("SKILL.md");
    std::fs::write(&skill_path, SKILL_MD)
        .with_context(|| format!("failed to write {}", skill_path.display()))?;

    let gitignore_path = project_dir.join(".gitignore");
    let existing = std::fs::read_to_string(&gitignore_path).unwrap_or_default();
    if !existing
        .lines()
        .any(|l| l.trim() == ".pite/" || l.trim() == ".pite")
    {
        let mut updated = existing;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(".pite/\n");
        std::fs::write(&gitignore_path, updated)
            .with_context(|| format!("failed to update {}", gitignore_path.display()))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_confinement_blocks_traversal_and_absolute_paths() {
        let root = PathBuf::from(".");
        assert!(resolve_confined_path(&root, "res://scenes/main.ptscn").is_ok());
        assert!(resolve_confined_path(&root, "res://../secret.txt").is_err());
        assert!(resolve_confined_path(&root, "../../etc/passwd").is_err());
        #[cfg(windows)]
        assert!(resolve_confined_path(&root, "C:\\Windows\\System32").is_err());
        #[cfg(unix)]
        assert!(resolve_confined_path(&root, "/etc/passwd").is_err());
    }

    #[test]
    fn mcp_initialize_and_tools_list_round_trip() {
        let mut ctx = ServerContext::new(PathBuf::from("."), PathBuf::from("pite"));
        let init = dispatch_request(
            &mut ctx,
            JsonRpcRequest {
                jsonrpc: Some("2.0".to_string()),
                id: Some(json!(1)),
                method: "initialize".to_string(),
                params: None,
            },
        )
        .unwrap();
        assert!(init.error.is_none());
        assert_eq!(
            init.result.as_ref().unwrap()["serverInfo"]["name"],
            "pite-mcp"
        );

        let list = dispatch_request(
            &mut ctx,
            JsonRpcRequest {
                jsonrpc: Some("2.0".to_string()),
                id: Some(json!(2)),
                method: "tools/list".to_string(),
                params: None,
            },
        )
        .unwrap();
        let tools = list.result.unwrap()["tools"].as_array().unwrap().clone();
        assert_eq!(tools.len(), 31);
    }
}
