// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for the code editor pane, gutter, and LSP completion/event handling.

use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Mutex};

use eframe::egui;
use pite_core::TempStage;
use serde_json::{json, Value};

use crate::app::*;
use crate::lsp::{CompletionItem, LspClient, LspOutcome, RpcTransport};

#[test]
fn file_state_dirty_save_and_extensions() {
    let dir = TempStage::new("code", "state").unwrap();
    let scene_path = dir.path.join("main.ptscn");
    let py_path = dir.path.join("player.py");
    let toml_path = dir.path.join("config.toml");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&py_path, "x = 1\n").unwrap();
    std::fs::write(&toml_path, "title = 'hi'\n").unwrap();

    let mut app = EditorApp::new(&scene_path).unwrap();
    assert!(!app.code_is_dirty());
    assert!(app.current_file_errors().is_empty());
    assert!(app.code_uri().is_none());
    assert!(!app.code_is_python());

    app.save_code();
    assert!(app.console.iter().any(|l| l.contains("no script open")));

    app.open_asset(&py_path);
    assert!(app.code_is_python());
    assert!(app.code_uri().is_some());
    assert!(!app.code_is_dirty());

    app.code_text.push_str("y = 2\n");
    assert!(app.code_is_dirty());
    app.viewport_dirty = false;
    app.save_code();
    assert!(!app.code_is_dirty());
    assert!(app.viewport_dirty);

    app.open_asset(&toml_path);
    assert!(!app.code_is_python());
    app.viewport_dirty = false;
    app.code_text.push_str("k = 2\n");
    app.save_code();
    assert!(!app.viewport_dirty);

    app.code_file = Some(dir.path.join("missing.py"));
    assert!(app.code_is_dirty());

    app.code_file = Some(dir.path.join("no_such_dir").join("bad.py"));
    app.save_code();
    assert!(app.console.iter().any(|l| l.contains("save failed:")));

    for ext in ["py", "TOML", "cfg", "ini", "json", "yaml", "yml"] {
        assert!(EditorApp::editor_text_file(
            &dir.path.join(format!("a.{ext}"))
        ));
    }
    assert!(!EditorApp::editor_text_file(&dir.path.join("sprite.png")));
}

#[test]
fn lsp_startup_events_diagnostics_and_requests() {
    let dir = TempStage::new("code", "lsp").unwrap();
    let scene_path = dir.path.join("main.ptscn");
    let py_path = dir.path.join("player.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&py_path, "import pite\n").unwrap();

    let mut app = EditorApp::new(&scene_path).unwrap();
    app.open_asset(&py_path);
    let uri = app.code_uri().unwrap();

    app.request_completion_at(Some(0));
    app.request_hover_at(Some(0));
    assert!(app.console.iter().any(|l| l.contains("lsp: no server")));

    let (tx, rx) = mpsc::channel();
    app.lsp_starter = Some(rx);
    tx.send(LspOutcome::Failed("missing pyright".to_string()))
        .unwrap();
    app.poll_lsp();
    assert_eq!(app.lsp_status, "lsp: off (see console)");

    let mock = MockLsp::new();
    let (tx2, rx2) = mpsc::channel();
    app.lsp_starter = Some(rx2);
    tx2.send(LspOutcome::Ready {
        client: Box::new(LspClient::for_test(
            Box::new(mock.clone()),
            Some("1.1.411".to_string()),
        )),
        warning: Some("stub warning".to_string()),
    })
    .unwrap();
    app.poll_lsp();
    assert_eq!(app.lsp_status, "lsp: ready (1.1.411)");
    assert!(app.console.iter().any(|l| l.contains("stub warning")));

    app.code_text = "import pite\nfoo(1".to_string();
    app.code_changed(Some(app.code_text.len()));
    app.request_hover_at(Some(4));
    for _ in 0..18 {
        app.request_completion_at(Some(app.code_text.len()));
    }
    assert_eq!(app.lsp_completion_pending.len(), 16);

    let reqs = mock.take_sent();
    let comp_id = reqs
        .iter()
        .rev()
        .find(|v| v.get("method").and_then(Value::as_str) == Some("textDocument/completion"))
        .and_then(|v| v.get("id").and_then(Value::as_i64))
        .unwrap();
    let hover_id = reqs
        .iter()
        .find(|v| v.get("method").and_then(Value::as_str) == Some("textDocument/hover"))
        .and_then(|v| v.get("id").and_then(Value::as_i64))
        .unwrap();
    let sig_id = reqs
        .iter()
        .find(|v| v.get("method").and_then(Value::as_str) == Some("textDocument/signatureHelp"))
        .and_then(|v| v.get("id").and_then(Value::as_i64))
        .unwrap();

    mock.push_recv(json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": [{ "range": { "start": { "line": 1, "character": 0 } }, "message": "oops\ndetails" }]
        }
    }));
    mock.push_recv(json!({
        "jsonrpc": "2.0",
        "method": "window/showMessage",
        "params": { "message": "indexed" }
    }));
    mock.push_recv(json!({
        "jsonrpc": "2.0",
        "id": comp_id,
        "result": [{ "label": "foo_bar", "detail": "fn()" }]
    }));
    mock.push_recv(json!({
        "jsonrpc": "2.0",
        "id": hover_id,
        "result": { "contents": "doc text" }
    }));
    mock.push_recv(json!({
        "jsonrpc": "2.0",
        "id": sig_id,
        "result": { "signatures": [{ "label": "foo(x: int)" }] }
    }));
    app.poll_lsp();

    assert!(app.lsp_completion_open);
    assert_eq!(app.lsp_completions.len(), 1);
    assert_eq!(app.lsp_marks(), vec![(2, "[lsp] oops".to_string())]);
    assert_eq!(app.lsp_hint, "foo(x: int)");
    assert!(app.console.iter().any(|l| l.contains("lsp: indexed")));
    assert!(app.console.iter().any(|l| l.contains("hover: doc text")));

    mock.set_fail_send(true);
    app.code_changed(None);
    app.request_completion_at(Some(1));
    app.request_hover_at(Some(1));

    mock.set_alive(false);
    app.poll_lsp();
    assert!(app.lsp_client.is_none());
    assert_eq!(app.lsp_status, "lsp: off (see console)");

    app.open_asset(&dir.path.join("notes.toml"));
    app.code_changed(None);
    app.request_completion_at(Some(0));
    app.request_hover_at(Some(0));
}

#[test]
fn completion_keys_accept_and_popup() {
    let dir = TempStage::new("code", "comp").unwrap();
    let scene_path = dir.path.join("main.ptscn");
    let py_path = dir.path.join("player.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&py_path, "pl").unwrap();

    let mut app = EditorApp::new(&scene_path).unwrap();
    app.open_asset(&py_path);
    app.code_text = "pl_tail".to_string();
    app.lsp_completion_offset = 0;
    app.lsp_completions = vec![
        CompletionItem {
            label: "player".to_string(),
            detail: "Node2D".to_string(),
        },
        CompletionItem {
            label: "play".to_string(),
            detail: String::new(),
        },
    ];
    app.lsp_completion_open = true;

    let ctx = egui::Context::default();
    let edit_id = EditorApp::code_editor_id();

    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
        app.jump_to_line(ui.ctx(), 1);
        EditorApp::store_code_cursor(ui.ctx(), 2);
        app.show_completion_popup(ui, None, None);
    });
    assert!(!app.lsp_completion_open);

    app.lsp_completion_open = true;
    app.lsp_completion_offset = 0;
    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_completion_popup(ui, Some(2), None);
    });
    assert!(!app.lsp_completion_open);

    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
        ui.ctx().memory_mut(|m| m.request_focus(edit_id));
    });
    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
        EditorApp::store_code_cursor(ui.ctx(), 2);
    });
    app.lsp_completion_open = true;
    app.lsp_completion_offset = 0;
    assert_eq!(ctx.memory(|m| m.focused()), Some(edit_id));
    assert_eq!(
        EditorApp::editor_cursor_byte_offset(&app.code_text, &ctx, edit_id),
        Some(2)
    );
    run_ui_frame(&ctx, key_input(&[egui::Key::ArrowDown]), |ui| {
        EditorApp::store_code_cursor(ui.ctx(), 2);
        app.show_code(ui);
    });
    assert_eq!(app.lsp_completion_selected, 1);

    run_ui_frame(&ctx, key_input(&[egui::Key::ArrowUp]), |ui| {
        app.show_code(ui);
    });
    assert_eq!(app.lsp_completion_selected, 0);

    run_ui_frame(&ctx, key_input(&[egui::Key::Enter]), |ui| {
        app.show_code(ui);
    });
    assert_eq!(app.code_text, "player");
    assert!(!app.lsp_completion_open);

    app.lsp_completion_open = true;
    run_ui_frame(&ctx, key_input(&[egui::Key::Escape]), |ui| {
        app.show_code(ui);
    });
    assert!(!app.lsp_completion_open);
}

#[test]
fn show_code_renders_gutter_and_handles_editor_events() {
    let dir = TempStage::new("code", "ui").unwrap();
    let scene_path = dir.path.join("main.ptscn");
    let py_path = dir.path.join("player.py");
    let toml_path = dir.path.join("config.toml");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&py_path, "import pite\nx = 1\ny = 2\n").unwrap();
    std::fs::write(&toml_path, "k = 1\n").unwrap();

    let mut app = EditorApp::new(&scene_path).unwrap();
    app.open_asset(&py_path);
    app.lsp_hint = "sig(a)".to_string();

    let ctx = egui::Context::default();
    for _ in 0..2 {
        run_ui_frame(&ctx, Default::default(), |ui| {
            app.show_code(ui);
        });
    }
    assert_eq!(app.code_row_tops.len(), 4);

    let mock = MockLsp::new();
    app.lsp_client = Some(LspClient::for_test(Box::new(mock.clone()), None));

    let edit_id = EditorApp::code_editor_id();
    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
        ui.ctx().memory_mut(|m| m.request_focus(edit_id));
    });
    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
    });

    let mut input = egui::RawInput::default();
    input
        .events
        .push(egui::Event::Text("pite.foo(".to_string()));
    run_ui_frame(&ctx, input, |ui| {
        app.show_code(ui);
    });
    assert!(!mock.take_sent().is_empty());

    let mut space_input = egui::RawInput::default();
    space_input.events.push(egui::Event::Text(" ".to_string()));
    run_ui_frame(&ctx, space_input, |ui| {
        app.show_code(ui);
    });
    assert!(!app.lsp_completion_open);

    app.open_asset(&toml_path);
    run_ui_frame(&ctx, Default::default(), |ui| {
        app.show_code(ui);
    });
}

fn run_ui_frame(ctx: &egui::Context, mut input: egui::RawInput, f: impl FnMut(&mut egui::Ui)) {
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(800.0, 600.0),
    ));
    input.focused = true;
    let mut output = ctx.run_ui(input, f);
    output.textures_delta.clear();
}

fn key_input(keys: &[egui::Key]) -> egui::RawInput {
    let mut input = egui::RawInput::default();
    for &key in keys {
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    input
}

#[derive(Clone, Default)]
struct MockLsp {
    sent: Arc<Mutex<Vec<Value>>>,
    recv: Arc<Mutex<VecDeque<Value>>>,
    alive: Arc<Mutex<bool>>,
    fail_send: Arc<Mutex<bool>>,
}

impl MockLsp {
    fn new() -> Self {
        Self {
            alive: Arc::new(Mutex::new(true)),
            ..Self::default()
        }
    }

    fn push_recv(&self, value: Value) {
        self.recv.lock().unwrap().push_back(value);
    }

    fn take_sent(&self) -> Vec<Value> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }

    fn set_alive(&self, alive: bool) {
        *self.alive.lock().unwrap() = alive;
    }

    fn set_fail_send(&self, fail: bool) {
        *self.fail_send.lock().unwrap() = fail;
    }
}

impl RpcTransport for MockLsp {
    fn send(&mut self, body: &Value) -> anyhow::Result<()> {
        if *self.fail_send.lock().unwrap() {
            anyhow::bail!("mock send failure");
        }
        self.sent.lock().unwrap().push(body.clone());
        Ok(())
    }

    fn drain(&mut self) -> Vec<Value> {
        self.recv.lock().unwrap().drain(..).collect()
    }

    fn alive(&mut self) -> bool {
        *self.alive.lock().unwrap()
    }
}
