// SPDX-License-Identifier: MIT OR Apache-2.0
//! LSP lifecycle polling, diagnostics, signature help, and completion/hover requests.

use crate::lsp::{self, CompletionItem, LspClient, LspOutcome};

use super::super::EditorApp;

const MAX_PENDING_COMPLETIONS: usize = 16;

struct LspRequestTarget {
    uri: String,
    cursor_offset: usize,
    line: u32,
    column: u32,
}

#[derive(Default)]
struct LspEventBatch {
    completions: Vec<(i64, Vec<CompletionItem>)>,
    hovers: Vec<String>,
    signatures: Vec<String>,
    notices: Vec<String>,
    dead: Option<String>,
}

impl EditorApp {
    pub(in crate::app) fn ensure_lsp(&mut self) {
        if self.has_active_or_pending_lsp() {
            return;
        }
        let Some(script) = self.code_file.clone() else {
            return;
        };
        self.lsp_status = "lsp: starting…".to_string();
        self.lsp_starter = Some(lsp::spawn_lsp(self.project_dir.clone(), &script));
    }

    pub(in crate::app) fn poll_lsp(&mut self) {
        self.poll_lsp_startup();
        let batch = self.collect_lsp_batch();
        self.apply_lsp_batch(batch);
    }

    pub(in crate::app) fn lsp_marks(&self) -> Vec<(usize, String)> {
        let (Some(uri), Some(client)) = (self.code_uri(), self.lsp_client.as_ref()) else {
            return Vec::new();
        };
        client
            .diagnostics_for_uri(&uri)
            .iter()
            .map(|d| {
                let first = d.message.lines().next().unwrap_or("").to_string();
                (d.line as usize + 1, format!("[lsp] {first}"))
            })
            .collect()
    }

    pub(in crate::app) fn code_changed(&mut self, open_paren_offset: Option<usize>) {
        if !self.code_is_python() {
            return;
        }
        let Some(uri) = self.code_uri() else {
            return;
        };
        let text = self.code_text.clone();
        let signature_position = open_paren_offset.map(|off| lsp::offset_to_position(&text, off));
        let Some(client) = self.lsp_client.as_mut() else {
            return;
        };
        if let Err(e) = client.did_change(&uri, &text) {
            self.log(format!("lsp: {e:#}"));
            return;
        }
        if let Some((line, ch)) = signature_position {
            if let Err(e) = client.request_signature(&uri, line, ch) {
                self.log(format!("lsp: {e:#}"));
            }
        }
    }

    pub(in crate::app) fn request_completion_at(&mut self, cursor_offset: Option<usize>) {
        let Some(target) = self.prepare_python_lsp_target(cursor_offset) else {
            return;
        };
        let Some(client) = self.lsp_client.as_mut() else {
            self.log_missing_lsp();
            return;
        };
        match client.request_completion(&target.uri, target.line, target.column) {
            Ok(id) => self.push_pending_completion(id, target.cursor_offset),
            Err(e) => self.log(format!("lsp: {e:#}")),
        }
    }

    pub(in crate::app) fn request_hover_at(&mut self, cursor_offset: Option<usize>) {
        let Some(target) = self.prepare_python_lsp_target(cursor_offset) else {
            return;
        };
        let Some(client) = self.lsp_client.as_mut() else {
            self.log_missing_lsp();
            return;
        };
        if let Err(e) = client.request_hover(&target.uri, target.line, target.column) {
            self.log(format!("lsp: {e:#}"));
        }
    }

    fn has_active_or_pending_lsp(&self) -> bool {
        self.lsp_client.is_some() || self.lsp_starter.is_some()
    }

    fn prepare_python_lsp_target(&self, cursor_offset: Option<usize>) -> Option<LspRequestTarget> {
        if !self.code_is_python() {
            return None;
        }
        let cursor_offset = cursor_offset?;
        let uri = self.code_uri()?;
        let (line, column) = lsp::offset_to_position(&self.code_text, cursor_offset);
        Some(LspRequestTarget {
            uri,
            cursor_offset,
            line,
            column,
        })
    }

    fn push_pending_completion(&mut self, id: i64, cursor_offset: usize) {
        self.lsp_completion_offset = cursor_offset;
        if self.lsp_completion_pending.len() >= MAX_PENDING_COMPLETIONS {
            self.lsp_completion_pending.remove(0);
        }
        self.lsp_completion_pending.push((id, cursor_offset));
    }

    fn log_missing_lsp(&mut self) {
        self.log("lsp: no server (see console for the prerequisite).".to_string());
    }

    fn poll_lsp_startup(&mut self) {
        let Some(rx) = &self.lsp_starter else {
            return;
        };
        let Ok(outcome) = rx.try_recv() else {
            return;
        };
        self.lsp_starter = None;
        match outcome {
            LspOutcome::Ready { client, warning } => self.apply_ready_lsp(client, warning),
            LspOutcome::Failed(msg) => self.mark_lsp_failed(msg),
        }
    }

    fn apply_ready_lsp(&mut self, mut client: Box<LspClient>, warning: Option<String>) {
        if let Some(w) = warning {
            self.log(w);
        }
        self.lsp_status = match &client.server_version {
            Some(v) => format!("lsp: ready ({v})"),
            None => "lsp: ready".to_string(),
        };
        if let Some(uri) = self.code_uri() {
            if self.code_is_python() {
                if let Err(e) = client.did_open(&uri, &self.code_text) {
                    self.log(format!("lsp: {e:#}"));
                }
            }
        }
        self.lsp_client = Some(*client);
    }

    fn mark_lsp_failed(&mut self, message: String) {
        self.log(message);
        self.lsp_status = "lsp: off (see console)".to_string();
    }

    fn collect_lsp_batch(&mut self) -> LspEventBatch {
        let mut batch = LspEventBatch::default();
        let Some(client) = self.lsp_client.as_mut() else {
            return batch;
        };
        batch.dead = client.poll();
        while let Some(pair) = client.take_completion() {
            batch.completions.push(pair);
        }
        while let Some((_, text)) = client.take_hover() {
            if !text.is_empty() {
                batch.hovers.push(text);
            }
        }
        while let Some((_, sigs)) = client.take_signature() {
            batch.signatures.extend(sigs);
        }
        while let Some(notice) = client.take_notice() {
            batch.notices.push(notice);
        }
        batch
    }

    fn apply_lsp_batch(&mut self, batch: LspEventBatch) {
        for (id, items) in batch.completions {
            self.accept_lsp_completion_response(id, items);
        }
        for notice in batch.notices {
            self.log(format!("lsp: {notice}"));
        }
        for hover in batch.hovers {
            self.log(format!("hover: {hover}"));
        }
        if !batch.signatures.is_empty() {
            self.lsp_hint = batch.signatures.join(" | ");
        }
        if let Some(msg) = batch.dead {
            self.mark_lsp_failed(msg);
            self.lsp_client = None;
        }
    }

    fn accept_lsp_completion_response(&mut self, id: i64, items: Vec<CompletionItem>) {
        let Some(pos) = self
            .lsp_completion_pending
            .iter()
            .position(|(pending, _)| *pending == id)
        else {
            return;
        };
        let (_, anchor) = self.lsp_completion_pending.remove(pos);
        if anchor >= self.lsp_completion_offset {
            self.lsp_completion_offset = anchor;
            self.lsp_completion_selected = 0;
            self.lsp_completions = items;
            self.lsp_completion_open = !self.lsp_completions.is_empty();
        }
    }
}
