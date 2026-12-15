// SPDX-License-Identifier: MIT OR Apache-2.0
//! Manages crash-isolated `pite run --headless` child processes.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

const MAX_LOG_LINES: usize = 500;

struct HeadlessSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    logs: Arc<Mutex<VecDeque<String>>>,
}

impl Drop for HeadlessSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Pool of active headless `pite run --headless` child processes.
pub struct HeadlessManager {
    exe: PathBuf,
    sessions: HashMap<String, HeadlessSession>,
    next_id: u64,
}

impl HeadlessManager {
    pub fn new(exe: PathBuf) -> Self {
        Self {
            exe,
            sessions: HashMap::new(),
            next_id: 1,
        }
    }

    /// Spawn a new `pite run --headless` child process on `scene`.
    pub fn start(&mut self, project_root: &Path, scene: &Path, no_reload: bool) -> Result<String> {
        let mut cmd = Command::new(&self.exe);
        cmd.arg("run").arg("--headless");
        if no_reload {
            cmd.arg("--no-reload");
        }
        cmd.arg(scene)
            .current_dir(project_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {}", self.exe.display()))?;
        let stdin = child.stdin.take().context("child missing stdin pipe")?;
        let stdout = child.stdout.take().context("child missing stdout pipe")?;
        let stderr = child.stderr.take().context("child missing stderr pipe")?;

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
        let logs_bg = Arc::clone(&logs);
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                let mut guard = logs_bg.lock().unwrap_or_else(|p| p.into_inner());
                if guard.len() >= MAX_LOG_LINES {
                    guard.pop_front();
                }
                guard.push_back(line);
            }
        });

        let id = format!("hs_{}", self.next_id);
        self.next_id += 1;
        self.sessions.insert(
            id.clone(),
            HeadlessSession {
                child,
                stdin,
                stdout: BufReader::new(stdout),
                logs,
            },
        );
        Ok(id)
    }

    /// Send a JSON command to an active headless session and await its response.
    pub fn send(&mut self, session_id: &str, payload: &Value) -> Result<Value> {
        let sess = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| anyhow::anyhow!("unknown headless session `{session_id}`"))?;

        serde_json::to_writer(&mut sess.stdin, payload)?;
        sess.stdin.write_all(b"\n")?;
        sess.stdin.flush()?;

        let mut line = String::new();
        let read = sess
            .stdout
            .read_line(&mut line)
            .context("headless child closed stdout unexpectedly")?;
        if read == 0 {
            bail!("headless session `{session_id}` exited unexpectedly");
        }
        let resp: Value = serde_json::from_str(line.trim())
            .with_context(|| format!("invalid JSON from headless session: {line}"))?;
        if resp.get("ok").and_then(Value::as_bool) != Some(true) {
            let msg = resp
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown headless error");
            bail!("{msg}");
        }
        Ok(resp.get("data").cloned().unwrap_or(Value::Null))
    }

    /// Return buffered stderr/Python/engine logs from `session_id`.
    pub fn logs(&mut self, session_id: &str, limit: usize, clear: bool) -> Result<Value> {
        let runtime_errors = self.send(session_id, &json!({ "cmd": "logs" }))?;
        let sess = self
            .sessions
            .get(session_id)
            .ok_or_else(|| anyhow::anyhow!("unknown headless session `{session_id}`"))?;
        let mut guard = sess.logs.lock().unwrap_or_else(|p| p.into_inner());
        let len = guard.len();
        let start = len.saturating_sub(limit.min(MAX_LOG_LINES));
        let lines: Vec<String> = guard.iter().skip(start).cloned().collect();
        if clear {
            guard.clear();
        }
        Ok(json!({
            "stderr_lines": lines,
            "script_errors": runtime_errors.get("script_errors").cloned().unwrap_or(json!([])),
        }))
    }

    /// Cleanly stop and remove a headless session.
    pub fn stop(&mut self, session_id: &str) -> Result<()> {
        if let Some(mut sess) = self.sessions.remove(session_id) {
            let _ = serde_json::to_writer(&mut sess.stdin, &json!({ "cmd": "quit" }));
            let _ = sess.stdin.write_all(b"\n");
            let _ = sess.stdin.flush();
            let _ = sess.child.wait();
            Ok(())
        } else {
            bail!("unknown headless session `{session_id}`")
        }
    }
}
