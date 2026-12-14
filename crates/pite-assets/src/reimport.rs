// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rewrites asset references across project files and migrates legacy atlases.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AssetError, Result};
use crate::import::default_importers;
use crate::{res_path_for, save_registry, scan_project, AssetRegistry};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenameRewrite {
    pub old: String,
    pub new: String,
    pub references: usize,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReimportReport {
    pub reimported: Vec<String>,
    pub failed: Vec<String>,
    pub refs_updated: Vec<String>,
    #[serde(default)]
    pub rewrites: Vec<RenameRewrite>,
}

/// Replaces only quote-wrapped occurrences (`"old"` / `'old'`); bare occurrences are untouched.
pub fn replace_res_ref(text: &str, old: &str, new: &str) -> (String, usize) {
    let dq_old = format!("\"{old}\"");
    let dq_new = format!("\"{new}\"");
    let sq_old = format!("'{old}'");
    let sq_new = format!("'{new}'");
    let dq_count = text.matches(dq_old.as_str()).count();
    let after_dq = text.replace(dq_old.as_str(), dq_new.as_str());
    let sq_count = after_dq.matches(sq_old.as_str()).count();
    let out = after_dq.replace(sq_old.as_str(), sq_new.as_str());
    (out, dq_count + sq_count)
}

/// Rewrites matching `*.ptscn` and `*.py` files under `root`, returning sorted `res://` paths of touched files.
pub fn apply_renames(root: &Path, renames: &[(String, String)]) -> Result<Vec<String>> {
    let mut touched: Vec<String> = apply_renames_detailed(root, renames)?
        .into_iter()
        .flat_map(|rewrite| rewrite.files)
        .collect();
    touched.sort();
    touched.dedup();
    Ok(touched)
}

pub fn apply_renames_detailed(
    root: &Path,
    renames: &[(String, String)],
) -> Result<Vec<RenameRewrite>> {
    let mut rewrites: Vec<RenameRewrite> = renames
        .iter()
        .map(|(old, new)| RenameRewrite {
            old: old.clone(),
            new: new.clone(),
            references: 0,
            files: Vec::new(),
        })
        .collect();
    if renames.is_empty() {
        return Ok(rewrites);
    }
    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    crate::walk_project_files(root, true, |fs_path, _| {
        let ext = crate::lower_ext(fs_path);
        if matches!(ext.as_str(), "ptscn" | "py" | "ptmap") {
            targets.push((res_path_for(root, fs_path)?, fs_path.to_path_buf()));
        }
        Ok(())
    })?;
    targets.sort_by(|a, b| a.0.cmp(&b.0));

    for (res_path, fs_path) in &targets {
        let text = match std::fs::read_to_string(fs_path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let mut current = text;
        let mut counts = Vec::with_capacity(renames.len());
        let mut total = 0usize;
        for (old, new) in renames {
            let (next_text, count) = replace_res_ref(&current, old, new);
            current = next_text;
            counts.push(count);
            total += count;
        }
        if total == 0 {
            continue;
        }
        std::fs::write(fs_path, current).map_err(|source| AssetError::Io {
            op: "write",
            path: fs_path.clone(),
            source,
        })?;
        for (rewrite, count) in rewrites.iter_mut().zip(counts) {
            if count > 0 {
                rewrite.references += count;
                rewrite.files.push(res_path.clone());
            }
        }
    }
    for rewrite in &mut rewrites {
        rewrite.files.sort();
    }
    Ok(rewrites)
}

pub fn find_legacy_atlases(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let _ = crate::walk_project_files(root, false, |path, name| {
        if name.ends_with(".atlas.json") {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                found.push(rel_str);
            }
        }
        Ok(())
    });
    found.sort();
    found
}

/// Migrates `.atlas.json` sidecars to `.ptatlas` and returns `("res://...atlas.json", "res://...ptatlas")` pairs.
pub fn migrate_legacy_atlases(root: &Path) -> Result<Vec<(String, String)>> {
    let mut renames = Vec::new();
    crate::walk_project_files(root, false, |path, name| {
        let Some(stem) = name.strip_suffix(".atlas.json") else {
            return Ok(());
        };
        let text = std::fs::read_to_string(path).map_err(|source| AssetError::Io {
            op: "read legacy atlas",
            path: path.to_path_buf(),
            source,
        })?;
        let toml_text =
            pite_render::atlas::migrate_legacy_json_to_toml(&text).map_err(|source| {
                AssetError::Atlas {
                    context: format!("migrate legacy atlas {}", path.display()),
                    message: format!("{source:#}"),
                }
            })?;
        let ptatlas_path = path.with_file_name(format!("{stem}.ptatlas"));
        std::fs::write(&ptatlas_path, toml_text).map_err(|source| AssetError::Io {
            op: "write migrated atlas",
            path: ptatlas_path.clone(),
            source,
        })?;
        let _ = std::fs::remove_file(path);
        let old_res = res_path_for(root, path)?;
        let new_res = res_path_for(root, &ptatlas_path)?;
        renames.push((old_res, new_res));
        Ok(())
    })?;
    renames.sort();
    Ok(renames)
}

/// Re-imports changed/added assets (one failure never aborts the rest), rewrites renames, and saves.
pub fn reimport_project(root: &Path) -> Result<(AssetRegistry, ReimportReport)> {
    let atlas_renames = migrate_legacy_atlases(root)?;
    let (reg, scan) = scan_project(root)?;
    let importers = default_importers();
    let mut targets: Vec<&String> = scan.changed.iter().chain(scan.added.iter()).collect();
    targets.sort();

    let mut reimported = Vec::new();
    let mut failed = Vec::new();
    for res_path in targets {
        let Ok(fs_path) = pite_core::resolve_res_uri(root, res_path) else {
            failed.push(res_path.clone());
            continue;
        };
        let ext = fs_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let importer = importers.iter().find(|i| i.match_ext(&ext));
        match importer {
            Some(importer) => match importer.import(fs_path.to_string_lossy().as_ref()) {
                Ok(()) => reimported.push(res_path.clone()),
                Err(_) => failed.push(res_path.clone()),
            },
            None if ext == "ptanim" => continue,
            None => failed.push(res_path.clone()),
        }
    }
    reimported.sort();
    failed.sort();

    let mut all_renames = scan.renamed.clone();
    all_renames.extend(atlas_renames);
    let rewrites = apply_renames_detailed(root, &all_renames)?;
    let refs_updated: Vec<String> = {
        let mut files: Vec<String> = rewrites
            .iter()
            .flat_map(|rewrite| rewrite.files.iter().cloned())
            .collect();
        files.sort();
        files.dedup();
        files
    };
    save_registry(root, &reg)?;
    Ok((
        reg,
        ReimportReport {
            reimported,
            failed,
            refs_updated,
            rewrites,
        },
    ))
}

/// Scans same-line `pite.play("...")` string literals outside `#` comments.
pub fn played_assets(text: &str) -> Vec<&str> {
    call_string_literals(text, "pite.play")
}

/// Scans same-line `change_scene("...")` string literals outside `#` comments.
pub fn changed_scenes(text: &str) -> Vec<&str> {
    call_string_literals(text, "change_scene")
}

fn call_string_literals<'a>(text: &'a str, fn_name: &str) -> Vec<&'a str> {
    let double = format!("{fn_name}(\"");
    let single = format!("{fn_name}('");
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        for marker in [double.as_str(), single.as_str()] {
            let mut rest = line;
            while let Some(pos) = rest.find(marker) {
                let before = &rest[..pos];
                if before.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    rest = &rest[pos + marker.len()..];
                    continue;
                }
                let quote = marker.as_bytes()[marker.len() - 1] as char;
                rest = &rest[pos + marker.len()..];
                if let Some(end) = rest.find(quote) {
                    out.push(&rest[..end]);
                    rest = &rest[end + 1..];
                } else {
                    break;
                }
            }
        }
    }
    out
}
