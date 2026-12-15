// SPDX-License-Identifier: MIT OR Apache-2.0
//! Localhost TCP JSON-line bridge for live editor inspection and control by `pite mcp`.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const BRIDGE_DIR: &str = ".pite";
const BRIDGE_FILE: &str = "bridge.json";

/// Discovery metadata written to `<project_root>/.pite/bridge.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub scene: String,
}

#[derive(Debug, Deserialize)]
pub struct BridgeEnvelope {
    pub token: String,
    #[serde(flatten)]
    pub cmd: BridgeCommand,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum BridgeCommand {
    Status,
    GetScene,
    MutateScene { ops: Vec<Value> },
    Playtest { action: String },
    ConsoleLogs { limit: Option<usize> },
    LspDiagnostics { path: Option<String> },
    Screenshot,
}

#[derive(Debug, Serialize)]
pub struct BridgeResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl BridgeResponse {
    pub fn ok(data: Value) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(msg.into()),
        }
    }
}

pub struct BridgeJob {
    pub cmd: BridgeCommand,
    pub reply: SyncSender<BridgeResponse>,
}

/// Active localhost TCP bridge owned by `EditorApp`.
pub struct EditorBridge {
    rx: Receiver<BridgeJob>,
    info_path: PathBuf,
}

impl EditorBridge {
    /// Bind `127.0.0.1:0` (OS-assigned ephemeral port), write `.pite/bridge.json`,
    /// and spawn the background listener thread.
    pub fn start(project_dir: &Path, scene_path: &Path) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .context("failed to bind live editor bridge on 127.0.0.1:0")?;
        let port = listener
            .local_addr()
            .context("failed to read local bridge address")?
            .port();
        let token = generate_token();
        let info = BridgeInfo {
            pid: std::process::id(),
            port,
            token: token.clone(),
            scene: scene_path.display().to_string(),
        };

        let dir = project_dir.join(BRIDGE_DIR);
        fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
        let info_path = dir.join(BRIDGE_FILE);
        let json = serde_json::to_string_pretty(&info)?;
        fs::write(&info_path, json)
            .with_context(|| format!("failed to write {}", info_path.display()))?;

        let (tx, rx) = mpsc::channel::<BridgeJob>();
        std::thread::Builder::new()
            .name("pite-editor-bridge".to_string())
            .spawn(move || accept_loop(listener, token, tx))
            .context("failed to spawn editor bridge thread")?;

        Ok(Self { rx, info_path })
    }

    /// Non-blocking poll for pending requests from MCP clients.
    pub fn try_recv(&self) -> Option<BridgeJob> {
        self.rx.try_recv().ok()
    }
}

impl Drop for EditorBridge {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.info_path);
    }
}

fn accept_loop(listener: TcpListener, expected_token: String, tx: mpsc::Sender<BridgeJob>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            break;
        };
        let token = expected_token.clone();
        let tx = tx.clone();
        std::thread::spawn(move || handle_client(stream, &token, &tx));
    }
}

fn handle_client(stream: TcpStream, expected_token: &str, tx: &mpsc::Sender<BridgeJob>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer_stream;
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<BridgeEnvelope>(trimmed) {
            Ok(env) if env.token != expected_token => BridgeResponse::err("invalid bridge token"),
            Ok(env) => {
                let (reply_tx, reply_rx) = mpsc::sync_channel(1);
                if tx
                    .send(BridgeJob {
                        cmd: env.cmd,
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    break;
                }
                reply_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap_or_else(|_| BridgeResponse::err("editor timed out handling request"))
            }
            Err(e) => BridgeResponse::err(format!("invalid bridge request: {e}")),
        };
        if serde_json::to_writer(&mut writer, &resp).is_err() {
            break;
        }
        if writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}

fn generate_token() -> String {
    let mut buf = String::with_capacity(32);
    for salt in [0u64, 1u64] {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        hasher.write_u64(salt);
        hasher.write_u128(Instant::now().elapsed().as_nanos());
        buf.push_str(&format!("{:016x}", hasher.finish()));
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn bridge_rejects_invalid_token_and_forwards_valid_request() {
        let tmp = std::env::temp_dir().join(format!("pite_bridge_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let scene = tmp.join("main.ptscn");

        let bridge = EditorBridge::start(&tmp, &scene).unwrap();
        let info: BridgeInfo =
            serde_json::from_str(&fs::read_to_string(tmp.join(".pite/bridge.json")).unwrap())
                .unwrap();
        assert_ne!(info.port, 0);
        assert_eq!(info.token.len(), 32);

        let mut stream = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());

        // Bad token
        writeln!(stream, r#"{{"token":"wrong","cmd":"status"}}"#).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["ok"], false);

        // Valid token
        writeln!(stream, r#"{{"token":"{}","cmd":"status"}}"#, info.token).unwrap();
        let job = bridge.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(job.cmd, BridgeCommand::Status));
        job.reply
            .send(BridgeResponse::ok(serde_json::json!({ "alive": true })))
            .unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["data"]["alive"], true);

        drop(bridge);
        assert!(!tmp.join(".pite/bridge.json").exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
