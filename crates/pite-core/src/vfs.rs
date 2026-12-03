// SPDX-License-Identifier: MIT OR Apache-2.0
//! Virtual filesystem (VFS) abstraction for packed single-file exports.
//!
//! When running from a packed executable, `pite-runtime` installs a [`VfsProvider`]
//! backed by the in-memory zip payload. All engine crates route project/asset
//! reads through [`read_bytes`], [`read_to_string`], and [`exists`], which
//! transparently serve files from the VFS when a path is rooted at
//! [`PACK_ROOT_SENTINEL`] (`__pite_pack__`) and fall back to `std::fs` otherwise.

use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

/// Magic footer bytes at the end of a packed Pite executable (`[zip_offset: u64 LE][PACK_MAGIC]`).
pub const PACK_MAGIC: &[u8; 8] = b"PITEPCK1";

/// Virtual project root path used when running from a packed executable.
pub const PACK_ROOT_SENTINEL: &str = "__pite_pack__";

/// Read-only virtual filesystem provider for packed game archives.
pub trait VfsProvider: Send + Sync {
    /// Returns the raw bytes for a normalized forward-slash relative path inside `game/`.
    fn read_bytes(&self, rel_path: &str) -> Option<Vec<u8>>;

    /// Returns `true` if `rel_path` exists as a file inside `game/`.
    fn exists(&self, rel_path: &str) -> bool;
}

static VFS: RwLock<Option<Arc<dyn VfsProvider>>> = RwLock::new(None);

/// Installs the global VFS provider (used by packed player runs).
pub fn set_vfs(provider: Option<Arc<dyn VfsProvider>>) {
    let mut guard = VFS.write().unwrap_or_else(|e| e.into_inner());
    *guard = provider;
}

/// Returns `true` if a VFS provider is currently installed.
pub fn is_active() -> bool {
    VFS.read().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Returns the virtual project root [`PathBuf`] (`__pite_pack__`).
pub fn pack_root() -> PathBuf {
    PathBuf::from(PACK_ROOT_SENTINEL)
}

/// If `path` is inside the virtual pack root (`__pite_pack__/...`), returns the
/// normalized forward-slash relative path inside the pack's `game/` directory.
pub fn strip_pack_rel(path: &Path) -> Option<String> {
    let mut comps = path.components();
    let first = comps.next()?;
    if first != Component::Normal(PACK_ROOT_SENTINEL.as_ref()) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for c in comps {
        match c {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

/// Reads a file's bytes from the active VFS (if `path` is under [`PACK_ROOT_SENTINEL`])
/// or from the host filesystem.
pub fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    if let Some(rel) = strip_pack_rel(path) {
        let guard = VFS.read().unwrap_or_else(|e| e.into_inner());
        if let Some(provider) = guard.as_ref() {
            return provider.read_bytes(&rel).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("packed asset not found: {rel}"),
                )
            });
        }
    }
    std::fs::read(path)
}

/// Reads a UTF-8 file from the active VFS (if `path` is under [`PACK_ROOT_SENTINEL`])
/// or from the host filesystem.
pub fn read_to_string(path: &Path) -> io::Result<String> {
    let bytes = read_bytes(path)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Returns `true` if `path` exists as a file in the active VFS or on disk.
pub fn is_file(path: &Path) -> bool {
    if let Some(rel) = strip_pack_rel(path) {
        let guard = VFS.read().unwrap_or_else(|e| e.into_inner());
        if let Some(provider) = guard.as_ref() {
            return provider.exists(&rel);
        }
    }
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_pack_rel_normalizes_and_rejects_traversal() {
        assert_eq!(
            strip_pack_rel(Path::new("__pite_pack__/scenes/main.ptscn")).as_deref(),
            Some("scenes/main.ptscn")
        );
        assert_eq!(
            strip_pack_rel(Path::new("__pite_pack__/./scripts/player.py")).as_deref(),
            Some("scripts/player.py")
        );
        assert_eq!(strip_pack_rel(Path::new("other/scenes/main.ptscn")), None);
        assert_eq!(
            strip_pack_rel(Path::new("__pite_pack__/../secret.txt")),
            None
        );
        assert_eq!(
            strip_pack_rel(Path::new("__pite_pack__/scenes/../../secret.txt")),
            None
        );
    }
}
