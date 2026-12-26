// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines error types for project manifests, input maps, plugins, and workspace trust.

use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("failed to access {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot parse {path}: {source}")]
    TomlParse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("cannot encode manifest as TOML: {0}")]
    TomlEncode(#[from] toml::ser::Error),

    #[error("cannot extract project template archive: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("{} already exists", path.display())]
    AlreadyExists { path: PathBuf },

    #[error("unknown template {name:?} (supported: \"minimal-2d\", \"gem-collector\", \"lantern-stack\", or omit for blank)")]
    UnknownTemplate { name: String },

    #[error(transparent)]
    ResPath(#[from] pite_core::PathError),

    #[error("{0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, ProjectError>;
