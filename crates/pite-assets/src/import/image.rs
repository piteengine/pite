// SPDX-License-Identifier: MIT OR Apache-2.0
//! Validates raster image asset formats.

use crate::error::Result;

use super::{validate_bytes, Importer};

pub(crate) const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

pub struct PngImporter;

impl Importer for PngImporter {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("png")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "PNG", |bytes| bytes.starts_with(&PNG_SIG))
    }
}
