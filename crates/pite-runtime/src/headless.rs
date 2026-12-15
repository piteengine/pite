// SPDX-License-Identifier: MIT OR Apache-2.0
//! Headless newline-delimited JSON IPC loop for `GameSession` (`pite run --headless`).

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use image::ImageEncoder;
use pite_core::{global_position, NodeId, NodeTree, PropValue};
use pite_render::{OffscreenRenderer, Renderer2D};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{GameSession, SessionOptions};

const MAX_FRAMES_PER_STEP: u32 = 3600;
const DEFAULT_DT: f64 = 1.0 / 60.0;
const DEFAULT_WIDTH: u32 = 800;
const DEFAULT_HEIGHT: u32 = 600;

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum HeadlessRequest {
    Step {
        frames: Option<u32>,
        dt: Option<f64>,
    },
    InspectTree,
    GetNode {
        path: String,
    },
    InjectInput {
        kind: String,
        name: Option<String>,
        pressed: Option<bool>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Logs,
    Screenshot {
        width: Option<u32>,
        height: Option<u32>,
    },
    Reload,
    Quit,
}

#[derive(Debug, Serialize)]
struct HeadlessResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl HeadlessResponse {
    fn ok(data: Value) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(msg.into()),
        }
    }
}

/// Runs `scene` headlessly, reading newline-delimited JSON commands on `stdin`
/// and writing JSON responses to `stdout`.
pub fn run_headless_ipc(scene: &Path, no_reload: bool) -> Result<()> {
    let mut session = GameSession::open_with_options(
        scene,
        SessionOptions {
            no_reload,
            safe_mode: false,
            allow_plugin_errors: true,
        },
    )?;
    session.set_pause_on_error(true);

    let mut state = HeadlessState {
        session,
        renderer: None,
        total_frames: 0,
        elapsed: 0.0,
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = line.context("failed reading headless IPC stdin")?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: HeadlessRequest = match serde_json::from_str(trimmed) {
            Ok(req) => req,
            Err(e) => {
                write_response(
                    &mut out,
                    &HeadlessResponse::err(format!("invalid JSON: {e}")),
                )?;
                continue;
            }
        };
        let is_quit = matches!(req, HeadlessRequest::Quit);
        let resp = state.handle(req);
        write_response(&mut out, &resp)?;
        if is_quit {
            break;
        }
    }

    Ok(())
}

struct HeadlessState {
    session: GameSession,
    renderer: Option<(u32, u32, OffscreenRenderer)>,
    total_frames: u64,
    elapsed: f64,
}

impl HeadlessState {
    fn handle(&mut self, req: HeadlessRequest) -> HeadlessResponse {
        match req {
            HeadlessRequest::Step { frames, dt } => self.cmd_step(frames, dt),
            HeadlessRequest::InspectTree => self.cmd_inspect_tree(),
            HeadlessRequest::GetNode { path } => self.cmd_get_node(&path),
            HeadlessRequest::InjectInput {
                kind,
                name,
                pressed,
                x,
                y,
            } => self.cmd_inject_input(&kind, name.as_deref(), pressed, x, y),
            HeadlessRequest::Logs => {
                let errors = self.session.errors();
                HeadlessResponse::ok(json!({ "script_errors": errors }))
            }
            HeadlessRequest::Screenshot { width, height } => self.cmd_screenshot(width, height),
            HeadlessRequest::Reload => match self.session.rebuild() {
                Ok(()) => HeadlessResponse::ok(json!({ "reloaded": true })),
                Err(e) => HeadlessResponse::err(format!("reload failed: {e:#}")),
            },
            HeadlessRequest::Quit => HeadlessResponse::ok(json!({ "quit": true })),
        }
    }

    fn cmd_step(&mut self, frames: Option<u32>, dt: Option<f64>) -> HeadlessResponse {
        let frames = frames.unwrap_or(1);
        if frames == 0 || frames > MAX_FRAMES_PER_STEP {
            return HeadlessResponse::err(format!(
                "frames must be between 1 and {MAX_FRAMES_PER_STEP}, got {frames}"
            ));
        }
        let dt = dt.unwrap_or(DEFAULT_DT);
        if !dt.is_finite() || dt <= 0.0 || dt > 1.0 {
            return HeadlessResponse::err(format!("dt must be in (0.0, 1.0], got {dt}"));
        }

        let mut frames_run = 0u32;
        for _ in 0..frames {
            self.session.frame(dt);
            self.total_frames += 1;
            self.elapsed += dt;
            frames_run += 1;
            if self.session.last_error.is_some() {
                break;
            }
        }
        let last_error = self.session.take_last_error().map(|e| {
            json!({
                "message": e.message,
                "file": e.file,
                "line": e.line,
                "traceback": e.traceback,
            })
        });
        HeadlessResponse::ok(json!({
            "frames_run": frames_run,
            "total_frames": self.total_frames,
            "elapsed": self.elapsed,
            "last_error": last_error,
        }))
    }

    fn cmd_inspect_tree(&self) -> HeadlessResponse {
        let data = self.session.host().with_tree(|tree| {
            let nodes: Vec<Value> = tree.iter().map(|n| serialize_node(tree, &n.id)).collect();
            json!({
                "root": tree.root().map(ToString::to_string),
                "node_count": tree.len(),
                "nodes": nodes,
            })
        });
        HeadlessResponse::ok(data)
    }

    fn cmd_get_node(&self, path: &str) -> HeadlessResponse {
        let result = self.session.host().with_tree(|tree| {
            let id = resolve_node_id(tree, path)?;
            Ok::<Value, String>(serialize_node(tree, &id))
        });
        match result {
            Ok(v) => HeadlessResponse::ok(v),
            Err(e) => HeadlessResponse::err(e),
        }
    }

    fn cmd_inject_input(
        &self,
        kind: &str,
        name: Option<&str>,
        pressed: Option<bool>,
        x: Option<f64>,
        y: Option<f64>,
    ) -> HeadlessResponse {
        let held = pressed.unwrap_or(true);
        match kind {
            "action" => {
                let Some(action) = name else {
                    return HeadlessResponse::err("`name` is required for kind = 'action'");
                };
                if !pite_script::input_set_action(action, held) {
                    return HeadlessResponse::err(format!("unknown input action `{action}`"));
                }
            }
            "key" => {
                let Some(key) = name else {
                    return HeadlessResponse::err("`name` is required for kind = 'key'");
                };
                pite_script::input_set_key(key, held);
            }
            "mouse_button" => {
                let btn = match name.unwrap_or("left") {
                    "left" | "MouseLeft" => "MouseLeft",
                    "right" | "MouseRight" => "MouseRight",
                    "middle" | "MouseMiddle" => "MouseMiddle",
                    other => {
                        return HeadlessResponse::err(format!("unknown mouse button `{other}`"))
                    }
                };
                pite_script::input_set_key(btn, held);
            }
            "mouse_move" => {
                let (Some(mx), Some(my)) = (x, y) else {
                    return HeadlessResponse::err(
                        "`x` and `y` are required for kind = 'mouse_move'",
                    );
                };
                pite_script::input_set_mouse(mx, my);
            }
            other => {
                return HeadlessResponse::err(format!(
                    "unknown input kind `{other}` (expected action, key, mouse_button, mouse_move)"
                ))
            }
        }
        HeadlessResponse::ok(json!({ "injected": kind }))
    }

    fn cmd_screenshot(&mut self, width: Option<u32>, height: Option<u32>) -> HeadlessResponse {
        let w = width.unwrap_or(DEFAULT_WIDTH).clamp(16, 4096);
        let h = height.unwrap_or(DEFAULT_HEIGHT).clamp(16, 4096);

        let needs_new = self
            .renderer
            .as_ref()
            .is_none_or(|(rw, rh, _)| *rw != w || *rh != h);
        if needs_new {
            match OffscreenRenderer::new_offscreen(w, h) {
                Ok(r) => self.renderer = Some((w, h, r)),
                Err(e) => {
                    return HeadlessResponse::err(format!(
                        "offscreen GPU renderer unavailable: {e:#}"
                    ))
                }
            }
        }

        self.session.set_viewport(w, h);
        let Some((_, _, renderer)) = self.renderer.as_mut() else {
            return HeadlessResponse::err("offscreen renderer missing");
        };
        let rgba = match renderer.begin_frame().and_then(|()| {
            self.session.draw_into(renderer)?;
            renderer.render_to_rgba()
        }) {
            Ok(rgba) => rgba,
            Err(e) => return HeadlessResponse::err(format!("headless render failed: {e:#}")),
        };

        let mut png_bytes = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        if let Err(e) = encoder.write_image(&rgba, w, h, image::ExtendedColorType::Rgba8) {
            return HeadlessResponse::err(format!("PNG encode failed: {e}"));
        }
        HeadlessResponse::ok(json!({
            "width": w,
            "height": h,
            "mime_type": "image/png",
            "png_base64": encode_base64(&png_bytes),
        }))
    }
}

fn resolve_node_id(tree: &NodeTree, path: &str) -> std::result::Result<NodeId, String> {
    let direct = NodeId::from(path);
    if tree.contains(&direct) {
        return Ok(direct);
    }
    if let Some(root) = tree.root() {
        if path == "." || path == "/" {
            return Ok(root.clone());
        }
        let mut cursor = root.clone();
        let mut matched_all = true;
        for segment in path
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
        {
            let next = tree.children_of(&cursor).into_iter().find(|cid| {
                tree.get(cid)
                    .is_some_and(|n| n.name == segment || n.id.as_str() == segment)
            });
            match next {
                Some(id) => cursor = id,
                None => {
                    matched_all = false;
                    break;
                }
            }
        }
        if matched_all {
            return Ok(cursor);
        }
    }
    if let Some(node) = tree.iter().find(|n| n.name == path) {
        return Ok(node.id.clone());
    }
    Err(format!("node `{path}` not found"))
}

fn serialize_node(tree: &NodeTree, id: &NodeId) -> Value {
    let Some(node) = tree.get(id) else {
        return Value::Null;
    };
    let (gx, gy) = global_position(tree, id);
    let mut props = BTreeMap::new();
    for (k, v) in &node.props.0 {
        props.insert(k.clone(), prop_to_json(v));
    }
    let children: Vec<String> = node.children.iter().map(ToString::to_string).collect();
    json!({
        "id": node.id.as_str(),
        "name": node.name,
        "type_name": node.type_name,
        "parent": node.parent.as_ref().map(ToString::to_string),
        "children": children,
        "global_position": [gx, gy],
        "props": props,
        "script": node.script.as_ref().map(|s| json!({
            "path": s.path,
            "class_name": s.class_name,
        })),
    })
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

fn write_response(out: &mut impl Write, resp: &HeadlessResponse) -> Result<()> {
    serde_json::to_writer(&mut *out, resp)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

/// Encode bytes as standard base64 without adding an external crate dependency.
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3F] as char);
        out.push(TABLE[(triple >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode_base64;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
