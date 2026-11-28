// SPDX-License-Identifier: MIT OR Apache-2.0
//! Packed single-file archive loader (`[zip][offset: u64 LE][PITEPCK1]`).

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use pite_core::vfs::{VfsProvider, PACK_MAGIC};
use zip::ZipArchive;

/// In-memory VFS backed by the `game/` entries of a packed executable's appended zip.
pub struct ZipVfsProvider {
    files: HashMap<String, Vec<u8>>,
}

impl ZipVfsProvider {
    /// Reads the `game/` entries from the zip appended to `pack_exe`.
    pub fn from_packed_exe(pack_exe: &Path) -> Result<Self> {
        let mut f = std::fs::File::open(pack_exe)
            .with_context(|| format!("cannot open packed executable {}", pack_exe.display()))?;
        let file_len = f.metadata()?.len();
        if file_len < 16 {
            bail!(
                "{} is too small to contain a packed payload",
                pack_exe.display()
            );
        }
        f.seek(SeekFrom::End(-16))?;
        let mut footer = [0u8; 16];
        f.read_exact(&mut footer)?;
        if &footer[8..16] != PACK_MAGIC {
            bail!(
                "{} does not end with PITEPCK1 pack footer",
                pack_exe.display()
            );
        }
        let zip_offset = u64::from_le_bytes(footer[0..8].try_into().expect("8-byte slice"));
        let zip_len = file_len
            .checked_sub(16)
            .and_then(|end| end.checked_sub(zip_offset))
            .with_context(|| "invalid zip offset in pack footer")?;
        f.seek(SeekFrom::Start(zip_offset))?;
        let mut zip_bytes = vec![0u8; zip_len as usize];
        f.read_exact(&mut zip_bytes)?;

        let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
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
