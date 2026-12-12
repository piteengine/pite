// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines error types for asset scanning, importing, and atlas validation.

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SpriteSourceError {
    #[error("`texture` and `atlas` are mutually exclusive")]
    TextureAndAtlasConflict,

    #[error("`atlas` requires a `frame`")]
    AtlasRequiresFrame,

    #[error("`frame` requires an `atlas`")]
    FrameRequiresAtlas,
}

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("cannot {op} {}: {source}", path.display())]
    Io {
        op: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("asset not found: {0}")]
    NotFound(PathBuf),

    #[error("not a {format} asset: {}", path.display())]
    InvalidFormat { format: &'static str, path: PathBuf },

    #[error("path {} outside root {}", path.display(), root.display())]
    OutsideRoot { path: PathBuf, root: PathBuf },

    #[error("cannot parse {}: {source}", path.display())]
    TomlParse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("cannot serialize asset manifest: {0}")]
    TomlEncode(#[from] toml::ser::Error),

    #[error(transparent)]
    ResPath(#[from] pite_core::ResPathError),

    #[error(transparent)]
    SpriteSource(#[from] SpriteSourceError),

    #[error("{context}: {message}")]
    Atlas { context: String, message: String },
}

pub type Result<T> = std::result::Result<T, AssetError>;
