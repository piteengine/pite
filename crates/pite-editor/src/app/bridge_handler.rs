// SPDX-License-Identifier: MIT OR Apache-2.0
//! Handles incoming live-editor bridge requests on the `EditorApp` UI thread.

use std::collections::BTreeMap;

use image::ImageEncoder;
use pite_core::{global_position, NodeId, PropValue};
use pite_render::{OffscreenRenderer, Renderer2D};
use pite_runtime::headless::encode_base64;
use serde_json::{json, Value};

use crate::bridge::{BridgeCommand, BridgeResponse, EditorBridge};
use crate::ops;

use super::EditorApp;

impl EditorApp {
    /// Start the localhost TCP bridge if a project root is available.
    pub(super) fn enable_bridge(&mut self) {
        let Some(project_dir) = &self.project_dir else {
            return;
        };
        match EditorBridge::start(project_dir, &self.scene_path) {
            Ok(bridge) => self.bridge = Some(bridge),
            Err(e) => self.log(format!("editor bridge disabled: {e:#}")),
        }
    }

    /// Drain and execute pending bridge requests non-blockingly.
    pub(super) fn poll_bridge(&mut self) {
        let mut pending = Vec::new();
        if let Some(bridge) = &self.bridge {
            while let Some(job) = bridge.try_recv() {
                pending.push(job);
            }
        }
        for job in pending {
            let resp = self.handle_bridge_command(job.cmd);
            let _ = job.reply.send(resp);
        }
    }

    fn handle_bridge_command(&mut self, cmd: BridgeCommand) -> BridgeResponse {
        match cmd {
            BridgeCommand::Status => self.bridge_status(),
            BridgeCommand::GetScene => self.bridge_get_scene(),
            BridgeCommand::MutateScene { ops } => self.bridge_mutate_scene(ops),
            BridgeCommand::Playtest { action } => self.bridge_playtest(&action),
            BridgeCommand::ConsoleLogs { limit } => self.bridge_console_logs(limit),
            BridgeCommand::LspDiagnostics { path } => self.bridge_lsp_diagnostics(path.as_deref()),
            BridgeCommand::Screenshot => self.bridge_screenshot(),
        }
    }

    fn bridge_status(&self) -> BridgeResponse {
        let playtest_state = if self.playing {
            "playing"
        } else if self.play_session_active {
            "paused"
        } else {
            "stopped"
        };
        BridgeResponse::ok(json!({
            "connected": true,
            "pid": std::process::id(),
            "scene": self.scene_path.display().to_string(),
            "dirty": self.undo_history.is_dirty(),
            "playtest_state": playtest_state,
            "selected_node": self.selected,
        }))
    }

    fn bridge_get_scene(&self) -> BridgeResponse {
        let data = self.session.host().with_tree(|tree| {
            let nodes: Vec<Value> = tree
                .iter()
                .map(|n| {
                    let (gx, gy) = global_position(tree, &n.id);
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
                        "global_position": [gx, gy],
                        "props": props,
                        "script": n.script.as_ref().map(|s| json!({
                            "path": s.path,
                            "class_name": s.class_name,
                        })),
                    })
                })
                .collect();
            json!({
                "scene": self.scene_path.display().to_string(),
                "root": tree.root().map(ToString::to_string),
                "selected_node": self.selected,
                "nodes": nodes,
            })
        });
        BridgeResponse::ok(data)
    }

    fn bridge_mutate_scene(&mut self, ops_list: Vec<Value>) -> BridgeResponse {
        let mut results = Vec::new();
        for op in ops_list {
            let Some(kind) = op.get("op").and_then(Value::as_str) else {
                return BridgeResponse::err("each op must have a string `op` field");
            };
            let res = match kind {
                "add_node" => {
                    let type_name = op.get("type_name").and_then(Value::as_str).unwrap_or("");
                    let name = op.get("name").and_then(Value::as_str).unwrap_or("Node");
                    let parent = op.get("parent").and_then(Value::as_str).map(NodeId::from);
                    let schemas = self.session.schemas().clone();
                    let added = self.session.host().with_tree_mut(|t| {
                        ops::add_node_with_schemas(t, parent, type_name, name, &schemas)
                    });
                    match added {
                        Ok(id) => {
                            self.viewport_dirty = true;
                            Ok(json!({ "op": "add_node", "id": id.as_str() }))
                        }
                        Err(e) => Err(e),
                    }
                }
                "remove_node" => {
                    let id = NodeId::from(op.get("node").and_then(Value::as_str).unwrap_or(""));
                    match self
                        .session
                        .host()
                        .with_tree_mut(|t| ops::remove_node(t, &id))
                    {
                        Ok(()) => {
                            self.viewport_dirty = true;
                            Ok(json!({ "op": "remove_node", "id": id.as_str() }))
                        }
                        Err(e) => Err(e),
                    }
                }
                "rename_node" => {
                    let id = NodeId::from(op.get("node").and_then(Value::as_str).unwrap_or(""));
                    let new_name = op.get("new_name").and_then(Value::as_str).unwrap_or("");
                    match self.rename_node_recorded(&id, new_name) {
                        Ok(()) => Ok(json!({ "op": "rename_node", "id": id.as_str() })),
                        Err(e) => Err(e),
                    }
                }
                "set_prop" => {
                    let id = NodeId::from(op.get("node").and_then(Value::as_str).unwrap_or(""));
                    let prop = op.get("prop").and_then(Value::as_str).unwrap_or("");
                    let Some(raw) = op.get("value") else {
                        return BridgeResponse::err("set_prop requires `value`");
                    };
                    let val = match json_to_prop(raw) {
                        Ok(v) => v,
                        Err(e) => return BridgeResponse::err(e),
                    };
                    match self.set_prop_recorded(&id, prop, val, None) {
                        Ok(()) => Ok(json!({ "op": "set_prop", "id": id.as_str(), "prop": prop })),
                        Err(e) => Err(e),
                    }
                }
                "remove_prop" => {
                    let id = NodeId::from(op.get("node").and_then(Value::as_str).unwrap_or(""));
                    let prop = op.get("prop").and_then(Value::as_str).unwrap_or("");
                    match self.remove_prop_recorded(&id, prop) {
                        Ok(()) => {
                            Ok(json!({ "op": "remove_prop", "id": id.as_str(), "prop": prop }))
                        }
                        Err(e) => Err(e),
                    }
                }
                "save" => {
                    self.save_all();
                    Ok(json!({ "op": "save" }))
                }
                other => return BridgeResponse::err(format!("unknown editor op `{other}`")),
            };
            match res {
                Ok(v) => results.push(v),
                Err(e) => return BridgeResponse::err(format!("{kind} failed: {e:#}")),
            }
        }
        BridgeResponse::ok(json!({ "applied": results }))
    }

    fn bridge_playtest(&mut self, action: &str) -> BridgeResponse {
        match action {
            "start" => {
                if !self.playing {
                    self.toggle_play();
                }
            }
            "pause" => {
                if self.playing {
                    self.toggle_play();
                }
            }
            "stop" => {
                self.stop();
            }
            "step" => {
                self.session.frame(1.0 / 60.0);
                self.viewport_dirty = true;
            }
            other => {
                return BridgeResponse::err(format!(
                    "unknown playtest action `{other}` (expected start, pause, stop, step)"
                ))
            }
        }
        BridgeResponse::ok(json!({
            "playing": self.playing,
            "play_session_active": self.play_session_active,
        }))
    }

    fn bridge_console_logs(&self, limit: Option<usize>) -> BridgeResponse {
        let limit = limit.unwrap_or(50).min(500);
        let start = self.console.len().saturating_sub(limit);
        BridgeResponse::ok(json!({
            "total": self.console.len(),
            "lines": &self.console[start..],
        }))
    }

    fn bridge_lsp_diagnostics(&self, path_filter: Option<&str>) -> BridgeResponse {
        let Some(client) = &self.lsp_client else {
            return BridgeResponse::ok(json!({
                "lsp_status": self.lsp_status,
                "files": {},
            }));
        };
        let mut files = BTreeMap::new();
        for (uri, diags) in client.all_diagnostics() {
            if let Some(filter) = path_filter {
                if !uri.contains(filter) {
                    continue;
                }
            }
            let items: Vec<Value> = diags
                .iter()
                .map(|d| {
                    json!({
                        "line": d.line + 1,
                        "character": d.character + 1,
                        "severity": d.severity,
                        "message": d.message,
                    })
                })
                .collect();
            files.insert(uri.clone(), items);
        }
        BridgeResponse::ok(json!({
            "lsp_status": self.lsp_status,
            "files": files,
        }))
    }

    fn bridge_screenshot(&mut self) -> BridgeResponse {
        let (w, h) = self.view_size;
        if self.viewport.is_none() && !self.viewport_failed {
            match OffscreenRenderer::new_offscreen(w, h) {
                Ok(r) => self.viewport = Some(r),
                Err(e) => {
                    self.viewport_failed = true;
                    return BridgeResponse::err(format!("viewport GPU unavailable: {e:#}"));
                }
            }
        }
        let Some(renderer) = self.viewport.as_mut() else {
            return BridgeResponse::err("viewport renderer unavailable");
        };
        self.session.set_viewport(w, h);
        let rgba = match renderer.begin_frame().and_then(|()| {
            self.session.draw_into(renderer)?;
            renderer.render_to_rgba()
        }) {
            Ok(rgba) => rgba,
            Err(e) => return BridgeResponse::err(format!("screenshot render failed: {e:#}")),
        };
        let mut png_bytes = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        if let Err(e) = encoder.write_image(&rgba, w, h, image::ExtendedColorType::Rgba8) {
            return BridgeResponse::err(format!("PNG encode failed: {e}"));
        }
        BridgeResponse::ok(json!({
            "width": w,
            "height": h,
            "mime_type": "image/png",
            "png_base64": encode_base64(&png_bytes),
        }))
    }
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

fn json_to_prop(v: &Value) -> std::result::Result<PropValue, String> {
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
            let x = arr[0]
                .as_f64()
                .ok_or_else(|| "Vec2 x must be a number".to_string())?;
            let y = arr[1]
                .as_f64()
                .ok_or_else(|| "Vec2 y must be a number".to_string())?;
            Ok(PropValue::Vec2(x, y))
        }
        Value::Array(arr) if arr.len() == 4 => {
            let mut c = [0u8; 4];
            for (i, item) in arr.iter().enumerate() {
                let n = item
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or_else(|| "Color channels must be 0..=255".to_string())?;
                c[i] = n;
            }
            Ok(PropValue::Color(c[0], c[1], c[2], c[3]))
        }
        _ => Err(
            "unsupported property value (expected string, number, bool, [x, y], or [r, g, b, a])"
                .to_string(),
        ),
    }
}
