// SPDX-License-Identifier: MIT OR Apache-2.0
//! Validates font asset formats.

use crate::error::Result;

use super::{validate_bytes, Importer};

pub struct FontImporter;

impl Importer for FontImporter {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("ttf") || extension.eq_ignore_ascii_case("otf")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "TTF/OTF", |bytes| {
            bytes.len() >= 4
                && matches!(
                    &bytes[0..4],
                    [0x00, 0x01, 0x00, 0x00] | b"true" | b"typ1" | b"OTTO"
                )
        })
    }
}
