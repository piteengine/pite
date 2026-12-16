// SPDX-License-Identifier: MIT OR Apache-2.0
//! Collects reachable scenes, scripts, assets, and plugin files for export.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use pite_assets::played_assets;
use pite_render::atlas::{sheet_for_sidecar, SIDECAR_EXT};

use super::error::io_err;
use super::{ExportError, Result};
pub(super) fn stage_plugin_tree(
    plugin_root: &Path,
    dir: &Path,
    editor_root: Option<&str>,
    out: &mut std::collections::HashSet<PathBuf>,
) -> Result<()> {
    for entry in
        std::fs::read_dir(dir).map_err(|e| io_err(format!("cannot read {}", dir.display()), e))?
    {
        let path = entry
            .map_err(|e| io_err(format!("cannot list entry in {}", dir.display()), e))?
            .path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if matches!(name, ".git" | "__pycache__" | "_cache") {
            continue;
        }
        if dir == plugin_root {
            if let Some(ed) = editor_root {
                if name == ed || name == format!("{ed}.py") {
                    continue;
                }
            }
        }
        if path.is_dir() {
            stage_plugin_tree(plugin_root, &path, editor_root, out)?;
        } else if path.is_file() {
            out.insert(path);
        }
    }
    Ok(())
}

pub(super) fn collect_referenced(
    root: &Path,
    manifest: &pite_project::PiteManifest,
) -> Result<Vec<PathBuf>> {
    let mut files = HashSet::new();
    let mut scenes = vec![manifest.project.main_scene.clone()];
    let mut visited: HashSet<String> = HashSet::new();
    while let Some(scene_ref) = scenes.pop() {
        if !visited.insert(scene_ref.clone()) {
            continue;
        }
        let scene_path = resolve_ref(root, None, &scene_ref).ok_or_else(|| {
            ExportError::UnresolvedReference {
                kind: "scene",
                reference: scene_ref.clone(),
            }
        })?;
        files.insert(scene_path.clone());
        let scene_dir = scene_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.to_path_buf());
        let doc = pite_scene::load_scene(&scene_path)?;
        for node in &doc.node {
            if let Some(script) = &node.script {
                let p = resolve_ref(root, Some(&scene_dir), &script.path).ok_or_else(|| {
                    ExportError::UnresolvedReference {
                        kind: "script",
                        reference: script.path.clone(),
                    }
                })?;
                files.insert(p.clone());
                let script_text = std::fs::read_to_string(&p)
                    .map_err(|e| io_err(format!("export cannot read {}", p.display()), e))?;
                for audio in played_assets(&script_text) {
                    files.insert(resolve_ref(root, Some(&scene_dir), audio).ok_or_else(|| {
                        ExportError::UnresolvedReference {
                            kind: "audio",
                            reference: audio.to_string(),
                        }
                    })?);
                }
                for scene_ref in pite_assets::changed_scenes(&script_text) {
                    scenes.push(scene_ref.to_string());
                }
            }
            for value in node.props.values() {
                if let toml::Value::String(s) = value {
                    if s.starts_with("res://") {
                        let asset = resolve_ref(root, Some(&scene_dir), s).ok_or_else(|| {
                            ExportError::UnresolvedReference {
                                kind: "asset",
                                reference: s.clone(),
                            }
                        })?;
                        if let Some(sheet) = atlas_sheet(&asset) {
                            if let Some(normal) =
                                pite_core::normal_map_candidate(&sheet).filter(|n| n.is_file())
                            {
                                files.insert(normal);
                            }
                            files.insert(sheet);
                        }
                        if let Some(normal) =
                            pite_core::normal_map_candidate(&asset).filter(|n| n.is_file())
                        {
                            files.insert(normal);
                        }
                        files.insert(asset);
                    }
                }
            }
        }
        for inst in &doc.instance {
            scenes.push(inst.scene.clone());
        }
    }
    for extra in &manifest.export.include {
        files.insert(root.join(extra));
    }
    if !manifest.project.default_font.trim().is_empty() {
        let font = resolve_ref(root, None, &manifest.project.default_font).ok_or_else(|| {
            ExportError::UnresolvedReference {
                kind: "default_font",
                reference: manifest.project.default_font.clone(),
            }
        })?;
        files.insert(font);
    }
    // Vendored third-party wheels ship as `.whl` files: the lock pins them,
    // the runtime puts them on sys.path in dev and export alike.
    let vendor_dir = root.join("vendor");
    if vendor_dir.is_dir() {
        let entries = std::fs::read_dir(&vendor_dir).map_err(|source| ExportError::Io {
            context: format!("reading {}", vendor_dir.display()),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| ExportError::Io {
                context: format!("reading {}", vendor_dir.display()),
                source,
            })?;
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|e| e == "whl") {
                files.insert(path);
            }
        }
    }

    // Stage enabled plugins' runtime files while stripping disabled plugins
    // and editor-only entrypoints so `pite-player` bundles stay lean.
    let loaded_plugins = pite_project::load_enabled_plugins(root, manifest);
    if let Some(err) = loaded_plugins.errors.first() {
        return Err(ExportError::Message(format!("plugin error: {err}")));
    }
    for plug in &loaded_plugins.plugins {
        let editor_root = plug
            .manifest
            .editor
            .as_deref()
            .and_then(|ep| ep.split(':').next())
            .and_then(|m| m.split('.').next())
            .filter(|s| !s.is_empty());
        stage_plugin_tree(&plug.dir, &plug.dir, editor_root, &mut files)?;
    }
    let mut files: Vec<PathBuf> = files.into_iter().collect();
    for f in &files {
        if !f.is_file() {
            return Err(ExportError::MissingReferencedFile { path: f.clone() });
        }
    }
    files.sort();
    Ok(files)
}

pub(super) fn resolve_ref(root: &Path, scene_dir: Option<&Path>, r: &str) -> Option<PathBuf> {
    let base = scene_dir.unwrap_or(root);
    pite_core::resolve_project_ref(Some(root), base, r).ok()
}

/// An atlas sidecar is only half an asset: without its sheet the runtime draws
/// its magenta fallback. Resolved through the same helper `pite_runtime` uses,
/// so an export can never ship a different file than the game looks for.
fn atlas_sheet(atlas: &Path) -> Option<PathBuf> {
    atlas
        .file_name()?
        .to_str()?
        .ends_with(SIDECAR_EXT)
        .then(|| sheet_for_sidecar(atlas))
}
