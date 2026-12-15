// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adapts lower-crate manifest, asset, and atlas issues into structured CLI findings.

use std::path::Path;

use pite_assets::{AssetError, AtlasIssue, SpriteSourceError};
use pite_core::PYTHON_VERSION;
use pite_project::ManifestIssue;

use crate::text::Spans;

use super::{format_path_rel, Finding, Kind, Location, Severity};

impl Finding {
    pub fn manifest_load_failed(error: &pite_project::ProjectError) -> Self {
        Self::error(
            Kind::Manifest,
            Location::file(pite_project::MANIFEST_FILE),
            Spans::text(format!("Manifest error: {error}.")),
            Spans::text("The project manifest could not be read or parsed."),
            Spans::new()
                .plain("Check ")
                .info(pite_project::MANIFEST_FILE)
                .plain(" syntax and permissions."),
        )
    }

    pub fn manifest_issue(severity: Severity, issue: &ManifestIssue) -> Self {
        let (message, why, fix) = match issue {
            ManifestIssue::EmptyPython => (
                Spans::new().info("project.python").plain(" is empty."),
                Spans::text("The engine needs a Python version to select the right runtime."),
                Spans::new()
                    .plain("Set ")
                    .info(format!("python = \"{}\"", PYTHON_VERSION))
                    .plain(" under ")
                    .info("[project]")
                    .plain(" in ")
                    .info("pite.toml")
                    .plain("."),
            ),
            ManifestIssue::InvalidWindowDimensions { width, height } => (
                Spans::text("Window dimensions are invalid."),
                Spans::new()
                    .plain("The window cannot open with zero or negative size: ")
                    .faded(format!("{width}x{height}"))
                    .plain("."),
                Spans::new()
                    .plain("Set positive integers for ")
                    .info("window_width")
                    .plain(" and ")
                    .info("window_height")
                    .plain("."),
            ),
            ManifestIssue::InvalidIconPath { icon } => (
                Spans::new()
                    .plain("Project icon ")
                    .strong(icon)
                    .plain(" must be a ")
                    .info("res://")
                    .plain(" path or empty."),
                Spans::text("Absolute paths are forbidden; asset references use res:// URIs."),
                Spans::new()
                    .plain("Change it to a ")
                    .info("res://")
                    .plain(" URI (for example ")
                    .strong("res://assets/icon.png")
                    .plain("), or leave it empty."),
            ),
            ManifestIssue::UnknownCustomPropType { name, ty } => (
                Spans::new()
                    .plain("Custom property ")
                    .info(name)
                    .plain(" has unsupported type ")
                    .info(ty)
                    .plain("."),
                Spans::text("The declared type is not one the engine knows."),
                Spans::new()
                    .plain("Use one of ")
                    .info("string")
                    .plain(", ")
                    .info("int")
                    .plain(", ")
                    .info("number")
                    .plain(", ")
                    .info("bool")
                    .plain(", ")
                    .info("vec2")
                    .plain(", or ")
                    .info("color")
                    .plain("."),
            ),
            ManifestIssue::CollidingCustomProp { name } => (
                Spans::new()
                    .plain("Custom property ")
                    .info(name)
                    .plain(" collides with a schema property."),
                Spans::text("Schema property names are reserved by node types."),
                Spans::new()
                    .plain("Pick a different name under ")
                    .info("[props]")
                    .plain(" in ")
                    .info("pite.toml")
                    .plain("."),
            ),
            ManifestIssue::DeprecatedIgnored { field, removed_in } => (
                Spans::new()
                    .plain("Deprecated manifest field ")
                    .info(field)
                    .plain(" is ignored."),
                Spans::text(format!("This field was removed in {removed_in}.")),
                Spans::new()
                    .plain("Remove ")
                    .info(field)
                    .plain(" from ")
                    .info("pite.toml")
                    .plain("."),
            ),
            ManifestIssue::DeprecatedReplacement { field, replacement } => (
                Spans::new()
                    .plain("Deprecated manifest field ")
                    .info(field)
                    .plain("."),
                Spans::new()
                    .plain("Use ")
                    .info(*replacement)
                    .plain(" instead."),
                Spans::new()
                    .plain("Replace ")
                    .info(field)
                    .plain(" with ")
                    .info(*replacement)
                    .plain(" in ")
                    .info("pite.toml")
                    .plain("."),
            ),
            ManifestIssue::UnknownField { field } => (
                Spans::new()
                    .plain("Unknown manifest field ")
                    .info(field)
                    .plain("."),
                Spans::text("The field is not part of the project manifest schema."),
                Spans::new()
                    .plain("Remove or correct ")
                    .info(field)
                    .plain(" in ")
                    .info("pite.toml")
                    .plain("."),
            ),
        };
        Self::new(
            severity,
            Kind::Manifest,
            Location::file(pite_project::MANIFEST_FILE),
            message,
            why,
            fix,
        )
    }

    pub fn atlas_issue(root: &Path, severity: Severity, issue: &AtlasIssue) -> Self {
        match issue {
            AtlasIssue::InvalidFrame {
                scene,
                node,
                atlas,
                message,
            }
            | AtlasIssue::InvalidAnimation {
                scene,
                node,
                atlas,
                message,
            } => Self::new(
                severity,
                Kind::Atlas,
                Location::node(scene, node),
                Spans::new()
                    .plain("Atlas reference ")
                    .strong(atlas)
                    .plain(" is invalid."),
                Spans::new()
                    .plain("The frame or animation is not defined in the sidecar: ")
                    .faded(message),
                Spans::text("Define it in the atlas sidecar, or update the node property."),
            ),
            AtlasIssue::LoadFailed {
                scene,
                node,
                atlas,
                message,
            } => Self::new(
                severity,
                Kind::Atlas,
                Location::node(scene, node),
                Spans::new()
                    .plain("Atlas ")
                    .strong(atlas)
                    .plain(" cannot be loaded."),
                Spans::new().faded(message),
                Spans::new()
                    .plain("Inspect the ")
                    .info(".ptatlas")
                    .plain(" sidecar and ensure the file exists and is valid TOML."),
            ),
            AtlasIssue::UnusedFrame { atlas, frame } => Self::new(
                severity,
                Kind::Atlas,
                Location::file(format_path_rel(root, atlas)),
                Spans::new()
                    .plain("Unused atlas frame ")
                    .info(frame)
                    .plain("."),
                Spans::text(
                    "The frame is defined in the atlas but no scene, tilemap, or animation uses it.",
                ),
                Spans::text(
                    "Reference it from a sprite or tilemap, or remove it from the atlas sidecar.",
                ),
            ),
            AtlasIssue::UnusedAnimation { atlas, animation } => Self::new(
                severity,
                Kind::Atlas,
                Location::file(format_path_rel(root, atlas)),
                Spans::new()
                    .plain("Unused atlas animation ")
                    .info(animation)
                    .plain("."),
                Spans::text("The animation is defined in the sidecar but no node plays it."),
                Spans::text(
                    "Reference it from an AnimatedSprite2D, or remove it from the atlas sidecar.",
                ),
            ),
        }
    }

    pub fn scene_load_failed(scene: &str, error: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::file(scene),
            Spans::new()
                .plain("Scene ")
                .strong(scene)
                .plain(" cannot load."),
            Spans::new()
                .faded(error)
                .plain(" The scene file could not be read or parsed."),
            Spans::new()
                .plain("Check the scene TOML, or delete ")
                .info("_cache/")
                .plain(" to force a rebuild."),
        )
    }

    pub fn sprite_source_invalid(scene: &str, node: &str, error: &AssetError) -> Self {
        let (message, why, fix) = match error {
            AssetError::SpriteSource(SpriteSourceError::TextureAndAtlasConflict) => (
                Spans::new()
                    .plain("Sprite2D sets both ")
                    .info("texture")
                    .plain(" and ")
                    .info("atlas")
                    .plain("."),
                Spans::text(
                    "A sprite draws either a standalone image or an atlas frame, never both.",
                ),
                Spans::new()
                    .plain("Remove either ")
                    .info("texture")
                    .plain(" or ")
                    .info("atlas")
                    .plain(" from the node."),
            ),
            AssetError::SpriteSource(
                SpriteSourceError::AtlasRequiresFrame | SpriteSourceError::FrameRequiresAtlas,
            ) => (
                Spans::text("Incomplete atlas setup on Sprite2D."),
                Spans::new()
                    .plain("When using an atlas, ")
                    .info("atlas")
                    .plain(" and ")
                    .info("frame")
                    .plain(" must be set together."),
                Spans::new()
                    .plain("Set both ")
                    .info("atlas")
                    .plain(" and ")
                    .info("frame")
                    .plain(", or use ")
                    .info("texture")
                    .plain(" instead."),
            ),
            other => (
                Spans::text(other.to_string()),
                Spans::text("The Sprite2D asset configuration is invalid."),
                Spans::text("Inspect the node's texture, atlas, and frame properties."),
            ),
        };
        Self::error(Kind::Scene, Location::node(scene, node), message, why, fix)
    }
}
