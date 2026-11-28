// SPDX-License-Identifier: MIT OR Apache-2.0
//! Wheel naming, inspection, RECORD parsing, and deterministic hashing helpers.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

/// PEP 503-ish normalization for comparing distribution names.
pub fn normalize_dist(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut dash = false;
    for c in name.chars() {
        if c == '-' || c == '_' || c == '.' {
            if !dash {
                out.push('-');
            }
            dash = true;
        } else {
            out.push(c.to_ascii_lowercase());
            dash = false;
        }
    }
    out
}

/// `(distribution, version)` from a wheel filename, or `None` when the name
/// doesn't parse. Wheel layout: `{dist}-{ver}(-{build})?-…`.
pub fn parse_wheel_filename(file_name: &str) -> Option<(String, String)> {
    let stem = file_name.strip_suffix(".whl")?;
    let mut parts = stem.split('-');
    let dist = parts.next()?.to_string();
    let version = parts.next()?.to_string();
    if dist.is_empty() || version.is_empty() {
        return None;
    }
    Some((dist, version))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(hex_hash(&bytes))
}

fn hex_hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Wheel file matching distribution + version exactly.
pub fn find_wheel(vendor_dir: &Path, dist: &str, version: &str) -> Result<PathBuf> {
    let mut hits = Vec::new();
    let entries = std::fs::read_dir(vendor_dir)
        .with_context(|| format!("cannot list {}", vendor_dir.display()))?;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("cannot list entry in {}", vendor_dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".whl") {
            continue;
        }
        if let Some((d, v)) = parse_wheel_filename(&name) {
            if normalize_dist(&d) == dist && v == version {
                hits.push(entry.path());
            }
        }
    }
    match hits.len() {
        0 => anyhow::bail!("no {dist} {version} wheel in {}", vendor_dir.display()),
        1 => Ok(hits.remove(0)),
        _ => anyhow::bail!("ambiguous {dist} {version} wheels: {hits:?}"),
    }
}

/// True when `module` resolves inside a zipped wheel in `vendor_dir`.
/// Used by `pite check` so vendored imports stay silent.
pub fn vendor_provides(vendor_dir: &Path, module: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(vendor_dir) else {
        return false;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        if !entry.path().extension().is_some_and(|e| e == "whl") {
            continue;
        }
        let Ok(file) = std::fs::File::open(entry.path()) else {
            continue;
        };
        let Ok(mut zip) = zip::ZipArchive::new(file) else {
            continue;
        };
        for i in 0..zip.len() {
            if let Ok(item) = zip.by_index(i) {
                if let Ok(name) = item.name() {
                    if name == format!("{module}.py") || name.starts_with(&format!("{module}/")) {
                        return true;
                    }
                }
            }
        }
    }
    false
}
