// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::Path;

use crate::text::Spans;

use super::{Finding, Kind, Location};

impl Finding {
    // ---- Project-level -------------------------------------------------

    pub fn animation_library_issue(
        file: impl Into<String>,
        message: impl Into<String>,
        why: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self::error(
            Kind::Asset,
            Location::file(file),
            Spans::text(message),
            Spans::text(why),
            Spans::text(fix),
        )
    }

    pub fn missing_project_root(start: &Path) -> Self {
        Self::error(
            Kind::Project,
            Location::default(),
            Spans::text("Not a Pite project."),
            Spans::new()
                .strong("pite check")
                .plain(" must run inside a game project, but no ")
                .info(pite_project::MANIFEST_FILE)
                .plain(" was found above ")
                .strong(start.display().to_string())
                .plain("."),
            Spans::new()
                .plain("Run inside a project, pass the project path with ")
                .info("--path")
                .plain(", or create one with ")
                .strong("pite new")
                .plain("."),
        )
    }

    pub fn icon_missing(icon: &str) -> Self {
        Self::warning(
            Kind::Manifest,
            Location::file(pite_project::MANIFEST_FILE),
            Spans::new()
                .plain("Project icon ")
                .strong(icon)
                .plain(" is missing."),
            Spans::new()
                .plain("The icon named by ")
                .info("project.icon")
                .plain(" in ")
                .info("pite.toml")
                .plain(" is not on disk."),
            Spans::new()
                .plain("Add the icon at that path, or point ")
                .info("project.icon")
                .plain(" at another image."),
        )
    }

    pub fn default_font_missing(font: &str) -> Self {
        Self::warning(
            Kind::Manifest,
            Location::file(pite_project::MANIFEST_FILE),
            Spans::new()
                .plain("Default font ")
                .strong(font)
                .plain(" is missing."),
            Spans::new()
                .plain("The font named by ")
                .info("project.default_font")
                .plain(" in ")
                .info("pite.toml")
                .plain(" is not on disk."),
            Spans::new()
                .plain("Add the font at that path, or point ")
                .info("project.default_font")
                .plain(" at another .ttf/.otf file."),
        )
    }

    pub fn input_map_error(error: &str) -> Self {
        Self::error(
            Kind::Manifest,
            Location::file(pite_project::INPUT_MAP_FILE),
            Spans::new()
                .info(pite_project::INPUT_MAP_FILE)
                .plain(" has an invalid configuration."),
            Spans::text(error),
            Spans::new()
                .plain("Fix the action or chord bindings in ")
                .info(pite_project::INPUT_MAP_FILE)
                .plain(" (or edit them in Project Settings → Input Map)."),
        )
    }

    pub fn plugin_load_error(id: &str, error: &str) -> Self {
        Self::error(
            Kind::Plugin,
            Location::file(format!("plugins/{id}/plugin.toml")),
            Spans::new()
                .plain("Plugin ")
                .strong(id)
                .plain(" could not be loaded."),
            Spans::text(error),
            Spans::new()
                .plain("Fix the plugin manifest or disable it under ")
                .info("[plugins]")
                .plain(" in ")
                .info("pite.toml")
                .plain("."),
        )
    }

    pub fn plugin_missing_dependency(id: &str, pkg: &str, spec: &str) -> Self {
        Self::warning(
            Kind::Plugin,
            Location::file(format!("plugins/{id}/plugin.toml")),
            Spans::new()
                .plain("Plugin ")
                .strong(id)
                .plain(" requires ")
                .info(format!("{pkg}{spec}"))
                .plain(" (not vendored)."),
            Spans::new()
                .plain("Third-party packages outside ")
                .info("vendor/")
                .plain(" are excluded from standalone exports."),
            Spans::new()
                .plain("Run ")
                .info(format!("pite vendor add {pkg}{spec}"))
                .plain("."),
        )
    }

    pub fn asset_scan_failed(error: &str) -> Self {
        Self::warning(
            Kind::Asset,
            Location::default(),
            Spans::text("Asset scan failed."),
            Spans::new()
                .plain("The engine could not list project files: ")
                .faded(error),
            Spans::new()
                .plain("Check file permissions, then rerun ")
                .strong("pite check")
                .plain("."),
        )
    }

    pub fn reimport_failed(asset: &str) -> Self {
        Self::error(
            Kind::Reimport,
            Location::file(asset),
            Spans::new()
                .plain("Could not reimport ")
                .strong(asset)
                .plain("."),
            Spans::text("The importer could not parse the file or update its manifest entry."),
            Spans::new()
                .plain("Make sure the file is readable and not corrupted, then rerun ")
                .info("pite check --reimport-assets")
                .plain("."),
        )
    }

    pub fn assets_manifest_missing() -> Self {
        Self::warning(
            Kind::Asset,
            Location::file(pite_assets::MANIFEST_FILE),
            Spans::new()
                .plain("Asset manifest ")
                .strong(pite_assets::MANIFEST_FILE)
                .plain(" is missing."),
            Spans::new()
                .plain("Pite tracks asset content hashes in ")
                .info(pite_assets::MANIFEST_FILE)
                .plain(" to enable rename detection and keep references synchronized."),
            Spans::new()
                .plain("Run ")
                .info("pite check --reimport-assets")
                .plain(" to generate it, and commit it to version control."),
        )
    }

    pub fn assets_manifest_stale() -> Self {
        Self::warning(
            Kind::Asset,
            Location::file(pite_assets::MANIFEST_FILE),
            Spans::new()
                .plain("Asset manifest ")
                .strong(pite_assets::MANIFEST_FILE)
                .plain(" is out of sync with files on disk."),
            Spans::new()
                .plain("One or more assets have been added, modified, renamed, or deleted since ")
                .info(pite_assets::MANIFEST_FILE)
                .plain(" was last updated."),
            Spans::new()
                .plain("Run ")
                .info("pite check --reimport-assets")
                .plain(" to update it, and commit the changes."),
        )
    }

    pub fn orphan_asset(asset: &str) -> Self {
        Self::warning(
            Kind::Asset,
            Location::file(asset),
            Spans::new()
                .plain("Asset ")
                .strong(asset)
                .plain(" is never referenced by any reachable scene."),
            Spans::new()
                .plain("Only scenes reachable from ")
                .info("main_scene")
                .plain(" count as references."),
            Spans::text("Reference it from a scene, or delete it if it is no longer needed."),
        )
    }

    pub fn legacy_atlas_sidecar(rel_path: &str) -> Self {
        Self::warning(
            Kind::Atlas,
            Location::file(rel_path),
            Spans::new()
                .plain("Legacy atlas sidecar format ")
                .info(rel_path)
                .plain("."),
            Spans::text(
                "Pite uses `.ptatlas` (TOML) for sprite-sheet sidecars instead of legacy `.atlas.json`.",
            ),
            Spans::new()
                .plain("Run ")
                .info("pite check --reimport-assets")
                .plain(" to automatically migrate to `.ptatlas`."),
        )
    }

    // ---- Scene walk ----------------------------------------------------
}
