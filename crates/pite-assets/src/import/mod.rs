// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines the asset importer trait and groups built-in format importers.

pub mod audio;
pub mod font;
pub mod image;

// Leaf submodules only export importer types; keep shared helpers/constants `pub(super)`/`pub(crate)` here.
pub use audio::*;
pub use font::*;
pub use image::*;

use std::path::PathBuf;

use crate::error::{AssetError, Result};

pub trait Importer: Send + Sync {
    /// Case-insensitive extension match.
    fn match_ext(&self, extension: &str) -> bool;

    fn import(&self, path: &str) -> Result<()>;
}

pub(crate) fn validate_bytes(
    path: &str,
    format: &'static str,
    is_valid: impl FnOnce(&[u8]) -> bool,
) -> Result<()> {
    let bytes = std::fs::read(path).map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            AssetError::NotFound(PathBuf::from(path))
        } else {
            AssetError::Io {
                op: "read",
                path: PathBuf::from(path),
                source,
            }
        }
    })?;
    if !is_valid(&bytes) {
        return Err(AssetError::InvalidFormat {
            format,
            path: PathBuf::from(path),
        });
    }
    Ok(())
}

pub fn default_importers() -> Vec<Box<dyn Importer>> {
    vec![
        Box::new(PngImporter),
        Box::new(WavImporter),
        Box::new(OggImporter),
        Box::new(Mp3Importer),
        Box::new(FlacImporter),
        Box::new(FontImporter),
    ]
}
