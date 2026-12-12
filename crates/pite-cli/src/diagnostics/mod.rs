// SPDX-License-Identifier: MIT OR Apache-2.0
//! Structured findings for `pite check`.
//!
//! Findings are built directly from typed diagnostics and domain enums
//! (`pite_project::ManifestIssue`, `pite_assets::AtlasIssue`, etc.).
//! Rendering and JSON both consume this one type, so the human card and
//! the machine payload can never drift apart.
//!
//! Each text field is a [`Spans`]: plain prose plus the pieces that deserve
//! emphasis (bold paths and commands, cyan identifiers, dim error detail).
//! JSON serializes the concatenated plain text, so styling never reaches
//! machine consumers.

mod from_issues;
mod project_assets;
mod scene;

#[cfg(test)]
mod tests;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::text::Spans;

/// How serious a finding is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// The project domain a finding belongs to.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Project,
    Manifest,
    Plugin,
    Scene,
    Asset,
    Audio,
    Script,
    Atlas,
    Reimport,
}

/// Where a finding points, when it points anywhere.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Location {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
}

impl Location {
    pub fn file(file: impl Into<String>) -> Self {
        Self {
            file: Some(file.into()),
            node: None,
        }
    }

    pub fn node(file: impl Into<String>, node: impl Into<String>) -> Self {
        Self {
            file: Some(file.into()),
            node: Some(node.into()),
        }
    }

    /// Human form: `scenes/main.ptscn › node "sprite"`.
    pub fn render(&self) -> Option<String> {
        match (&self.file, &self.node) {
            (Some(file), Some(node)) => Some(format!("{file} › node \"{node}\"")),
            (Some(file), None) => Some(file.clone()),
            (None, Some(node)) => Some(format!("node \"{node}\"")),
            (None, None) => None,
        }
    }
}

/// One check result: what went wrong, why it matters, and how to fix it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub kind: Kind,
    pub location: Location,
    pub message: Spans,
    pub why: Spans,
    pub fix: Spans,
}

impl Finding {
    fn new(
        severity: Severity,
        kind: Kind,
        location: Location,
        message: Spans,
        why: Spans,
        fix: Spans,
    ) -> Self {
        Self {
            severity,
            kind,
            location,
            message,
            why,
            fix,
        }
    }

    fn error(kind: Kind, location: Location, message: Spans, why: Spans, fix: Spans) -> Self {
        Self::new(Severity::Error, kind, location, message, why, fix)
    }

    fn warning(kind: Kind, location: Location, message: Spans, why: Spans, fix: Spans) -> Self {
        Self::new(Severity::Warning, kind, location, message, why, fix)
    }

    /// Whether running `pite check --reimport-assets` would resolve this
    /// finding: its fix points at that command and the finding is not a
    /// failure of reimport itself.
    pub fn fixed_by_reimport(&self) -> bool {
        self.kind != Kind::Reimport
            && self
                .fix
                .to_string()
                .contains("pite check --reimport-assets")
    }
}

/// Project-relative, `/`-separated path for display and JSON.
pub fn format_path_rel(root: &Path, raw_path: &str) -> String {
    let raw = raw_path.trim().trim_matches('"');
    let raw = raw.strip_prefix("res://").unwrap_or(raw);
    let p = Path::new(raw);
    if let Ok(rel) = p.strip_prefix(root) {
        rel.to_string_lossy().replace('\\', "/")
    } else {
        raw.replace('\\', "/")
    }
}
