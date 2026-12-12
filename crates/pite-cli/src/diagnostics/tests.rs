// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for diagnostic finding construction, spans, and JSON rendering.

use pite_assets::{AssetError, SpriteSourceError};
use pite_project::ManifestIssue;

use super::*;
use crate::ui::COLOR_ENABLED;

#[test]
fn manifest_issue_is_structured() {
    let finding = Finding::manifest_issue(Severity::Error, &ManifestIssue::EmptyPython);
    assert_eq!(finding.kind, Kind::Manifest);
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.location.file.as_deref(), Some("pite.toml"));
    assert!(finding.message.to_string().contains("project.python"));
}

#[test]
fn unknown_parent_keeps_node_location() {
    let finding = Finding::unknown_parent("scenes/main.ptscn", "sprite", "ghost");
    assert_eq!(finding.kind, Kind::Scene);
    assert_eq!(finding.location.file.as_deref(), Some("scenes/main.ptscn"));
    assert_eq!(finding.location.node.as_deref(), Some("sprite"));
    assert!(finding.message.to_string().contains("ghost"));
}

#[test]
fn moved_asset_fix_mentions_reimport() {
    let finding = Finding::moved_asset("scenes/main.ptscn", "sprite", "res://a.png", "res://b.png");
    assert!(finding.fix.to_string().contains("--reimport-assets"));
    assert!(finding.fixed_by_reimport());
    assert!(finding
        .fix
        .render(&COLOR_ENABLED)
        .contains("\u{1b}[1;36mpite check --reimport-assets\u{1b}[0m"));
}

#[test]
fn missing_asset_is_not_fixed_by_reimport() {
    let finding = Finding::missing_asset("scenes/main.ptscn", "sprite", "res://a.png");
    assert!(!finding.fixed_by_reimport());
}

#[test]
fn sprite_source_conflict_is_typed() {
    let err: AssetError = SpriteSourceError::TextureAndAtlasConflict.into();
    let finding = Finding::sprite_source_invalid("scenes/main.ptscn", "sprite", &err);
    assert_eq!(finding.kind, Kind::Scene);
    assert_eq!(finding.location.node.as_deref(), Some("sprite"));
    assert!(finding.message.to_string().contains("texture"));
    assert!(finding.message.to_string().contains("atlas"));
}

#[test]
fn typed_missing_asset_has_node_location() {
    let finding = Finding::missing_asset("scenes/main.ptscn", "sprite", "res://a.png");
    assert_eq!(finding.kind, Kind::Asset);
    assert_eq!(
        finding.location.render().as_deref(),
        Some("scenes/main.ptscn › node \"sprite\"")
    );
}

#[test]
fn json_is_plain_sentences_without_escapes() {
    let finding = Finding::missing_project_root(Path::new("C:/work"));
    let json = serde_json::to_string(&finding).expect("serialize");
    assert!(
        !json.contains("\\u{1b}"),
        "escapes leaked into JSON: {json}"
    );
    assert!(
        !json.contains('<'),
        "styling syntax leaked into JSON: {json}"
    );
    assert!(json.contains("pite.toml"));
    assert!(json.contains("--path"));
}

#[test]
fn paths_and_identifiers_are_curated_spans() {
    let finding = Finding::missing_asset("scenes/main.ptscn", "sprite", "res://a.png");
    assert!(
        finding
            .message
            .render(&crate::ui::COLOR_ENABLED)
            .contains("\u{1b}[1mres://a.png\u{1b}[0m"),
        "paths must be bold"
    );
    let finding = Finding::unknown_prop("scenes/main.ptscn", "sprite", "texture");
    assert!(
        finding
            .message
            .render(&crate::ui::COLOR_ENABLED)
            .contains("\u{1b}[1;36mtexture\u{1b}[0m"),
        "identifiers must be cyan"
    );
}
