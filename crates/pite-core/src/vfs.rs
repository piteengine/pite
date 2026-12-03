// SPDX-License-Identifier: MIT OR Apache-2.0
//! Virtual filesystem (VFS) abstraction for packed single-file exports.
//!
//! When running from a packed executable, `pite-runtime` installs a [`VfsProvider`]
//! backed by the in-memory zip payload. All engine crates route project/asset
//! reads through [`read_bytes`], [`read_to_string`], and [`is_file`], which
//! transparently serve files from the VFS when a path is rooted at
//! [`PACK_ROOT_SENTINEL`] (`__pite_pack__`) and fall back to `std::fs` otherwise.

use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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

/// Parses the `[zip][offset: u64 LE][PITEPCK1]` trailer and returns `(zip_offset, zip_len)`.
pub fn read_pack_footer<R: Read + Seek>(r: &mut R) -> io::Result<(u64, u64)> {
    let file_len = r.seek(SeekFrom::End(0))?;
    if file_len < 16 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "packed file is too small to contain PITEPCK1 footer",
        ));
    }
    r.seek(SeekFrom::End(-16))?;
    let mut footer = [0u8; 16];
    r.read_exact(&mut footer)?;
    if &footer[8..16] != PACK_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid PITEPCK1 magic in footer",
        ));
    }
    let offset = u64::from_le_bytes(footer[0..8].try_into().expect("8-byte slice"));
    let zip_len = file_len
        .checked_sub(16)
        .and_then(|end| end.checked_sub(offset))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid zip offset"))?;
    Ok((offset, zip_len))
}

/// Bounded `Read + Seek` view over the appended zip slice `[offset, offset + len)` in a packed file.
pub struct PackSliceReader<R> {
    inner: R,
    offset: u64,
    len: u64,
    pos: u64,
}

impl<R: Read + Seek> PackSliceReader<R> {
    /// Validates the `PITEPCK1` footer on `inner` and returns a bounded reader over the zip payload.
    pub fn open(mut inner: R) -> io::Result<Self> {
        let (offset, len) = read_pack_footer(&mut inner)?;
        inner.seek(SeekFrom::Start(offset))?;
        Ok(Self {
            inner,
            offset,
            len,
            pos: 0,
        })
    }
}

impl<R: Read + Seek> Read for PackSliceReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.len.saturating_sub(self.pos);
        if remaining == 0 {
            return Ok(0);
        }
        let max_read = buf.len().min(remaining.min(usize::MAX as u64) as usize);
        let n = self.inner.read(&mut buf[..max_read])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for PackSliceReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target: i128 = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        if target < 0 || target > self.len as i128 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek out of packed zip bounds",
            ));
        }
        let new_pos = target as u64;
        self.inner.seek(SeekFrom::Start(self.offset + new_pos))?;
        self.pos = new_pos;
        Ok(new_pos)
    }
}

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Atomically writes `bytes` to `path` via a sibling temporary file and rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp-{}-{seq}", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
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

    #[test]
    fn pack_slice_reader_bounds_and_validates_footer() {
        let mut bad = io::Cursor::new(b"short".to_vec());
        assert!(PackSliceReader::open(&mut bad).is_err());

        let mut payload = b"STUB".to_vec();
        let offset = payload.len() as u64;
        payload.extend_from_slice(b"ZIP_DATA");
        payload.extend_from_slice(&offset.to_le_bytes());
        payload.extend_from_slice(PACK_MAGIC);

        let mut reader = PackSliceReader::open(io::Cursor::new(payload)).unwrap();
        let mut out = String::new();
        reader.read_to_string(&mut out).unwrap();
        assert_eq!(out, "ZIP_DATA");
        assert_eq!(reader.seek(SeekFrom::End(-4)).unwrap(), 4);
        assert!(reader.seek(SeekFrom::Start(99)).is_err());
    }

    #[test]
    fn write_atomic_creates_and_overwrites_without_leaving_temp_files() {
        let dir = std::env::temp_dir().join(format!("pite_atomic_test_{}", std::process::id()));
        let target = dir.join("nested").join("assets.pite.toml");
        write_atomic(&target, b"first").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        write_atomic(&target, b"second").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
        let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
