// SPDX-License-Identifier: MIT OR Apache-2.0
//! Packed single-file archive loader (`[zip][offset: u64 LE][PITEPCK1]`).

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use pite_core::vfs::{PackSliceReader, VfsProvider};
use zip::ZipArchive;

/// In-memory VFS backed by the `game/` entries of a packed executable's appended zip.
pub struct ZipVfsProvider {
    files: HashMap<String, Vec<u8>>,
}

impl ZipVfsProvider {
    /// Reads the `game/` entries from the zip appended to `pack_exe`.
    pub fn from_packed_exe(pack_exe: &Path) -> Result<Self> {
        let f = std::fs::File::open(pack_exe)
            .with_context(|| format!("cannot open packed executable {}", pack_exe.display()))?;
        let slice = PackSliceReader::open(f)
            .with_context(|| format!("invalid packed payload in {}", pack_exe.display()))?;

        let mut archive = ZipArchive::new(BufReader::new(slice))
            .context("cannot open zip payload in packed executable")?;
        let mut files = HashMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name()?.replace('\\', "/");
            if let Some(rel) = name.strip_prefix("game/") {
                let mut buf = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut buf)?;
                files.insert(rel.to_string(), buf);
            }
        }
        Ok(Self { files })
    }
}

impl VfsProvider for ZipVfsProvider {
    fn read_bytes(&self, rel_path: &str) -> Option<Vec<u8>> {
        self.files.get(rel_path).cloned()
    }

    fn exists(&self, rel_path: &str) -> bool {
        self.files.contains_key(rel_path)
    }
}

/// Installs the global in-memory VFS from a packed executable's appended zip.
pub fn install_pack(pack_exe: &Path) -> Result<()> {
    let provider = ZipVfsProvider::from_packed_exe(pack_exe)?;
    pite_core::vfs::set_vfs(Some(Arc::new(provider)));
    Ok(())
}
