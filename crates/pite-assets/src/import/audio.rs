// SPDX-License-Identifier: MIT OR Apache-2.0
//! Validates audio asset formats.

use crate::error::Result;

use super::{validate_bytes, Importer};

pub struct WavImporter;

impl Importer for WavImporter {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("wav")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "WAV", |bytes| {
            bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
        })
    }
}

pub struct OggImporter;

impl Importer for OggImporter {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("ogg")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "OGG", |bytes| bytes.starts_with(b"OggS"))
    }
}

pub struct Mp3Importer;

impl Importer for Mp3Importer {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("mp3")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "MP3", |bytes| {
            bytes.starts_with(b"ID3")
                || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
        })
    }
}

pub struct FlacImporter;

impl Importer for FlacImporter {
    fn match_ext(&self, extension: &str) -> bool {
        extension.eq_ignore_ascii_case("flac")
    }

    fn import(&self, path: &str) -> Result<()> {
        validate_bytes(path, "FLAC", |bytes| bytes.starts_with(b"fLaC"))
    }
}
