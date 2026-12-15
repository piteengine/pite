// SPDX-License-Identifier: MIT OR Apache-2.0
//! Connects to a live `pite edit` bridge via `<project_root>/.pite/bridge.json`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeDiscovery {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub scene: String,
}

/// Read `.pite/bridge.json` if a live editor is running for `project_root`.
pub fn discover(project_root: &Path) -> Result<BridgeDiscovery> {
    let path = project_root.join(".pite").join("bridge.json");
    if !path.exists() {
        bail!(
            "no live editor bridge found at {} (start `pite edit` or call `editor_launch`)",
            path.display()
        );
    }
    let raw =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let info: BridgeDiscovery = serde_json::from_str(&raw)
        .with_context(|| format!("invalid bridge metadata in {}", path.display()))?;
    Ok(info)
}

/// Send one command to the live editor bridge and return `data`.
pub fn send(project_root: &Path, mut payload: Value) -> Result<Value> {
    let info = discover(project_root)?;
    let mut stream = TcpStream::connect(("127.0.0.1", info.port)).with_context(|| {
        format!(
            "cannot connect to live editor bridge on 127.0.0.1:{} (editor may have exited)",
            info.port
        )
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    if let Some(obj) = payload.as_object_mut() {
        obj.insert("token".to_string(), Value::String(info.token));
    }
    serde_json::to_writer(&mut stream, &payload)?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let n = reader
        .read_line(&mut line)
        .context("live editor bridge closed connection")?;
    if n == 0 {
        bail!("live editor bridge returned empty response");
    }
    let resp: Value = serde_json::from_str(line.trim())
        .with_context(|| format!("invalid JSON from editor bridge: {line}"))?;
    if resp.get("ok").and_then(Value::as_bool) != Some(true) {
        let msg = resp
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("editor bridge error");
        bail!("{msg}");
    }
    Ok(resp.get("data").cloned().unwrap_or(Value::Null))
}

/// Launch `pite edit` detached and wait up to `wait_ms` for `.pite/bridge.json` to appear.
pub fn launch_editor(
    exe: &Path,
    project_root: &Path,
    scene: Option<&str>,
    wait_ms: u64,
) -> Result<Value> {
    if let Ok(info) = discover(project_root) {
        if TcpStream::connect(("127.0.0.1", info.port)).is_ok() {
            return Ok(json!({
                "already_running": true,
                "pid": info.pid,
                "port": info.port,
                "scene": info.scene,
            }));
        }
    }

    let mut cmd = Command::new(exe);
    cmd.arg("edit");
    if let Some(s) = scene {
        cmd.arg(s);
    }
    cmd.current_dir(project_root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = cmd
        .spawn()
        .with_context(|| format!("failed to launch {}", exe.display()))?;
    let pid = child.id();

    let deadline = Instant::now() + Duration::from_millis(wait_ms.min(15_000));
    while Instant::now() < deadline {
        if let Ok(info) = discover(project_root) {
            if info.pid == pid && TcpStream::connect(("127.0.0.1", info.port)).is_ok() {
                return Ok(json!({
                    "launched": true,
                    "connected": true,
                    "pid": info.pid,
                    "port": info.port,
                    "scene": info.scene,
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    Ok(json!({
        "launched": true,
        "connected": false,
        "pid": pid,
        "note": "editor spawned; call `editor_status` shortly to confirm bridge readiness",
    }))
}
