// SPDX-License-Identifier: MIT OR Apache-2.0
//! One module per `pite` subcommand.

use std::{fs, path::Path};

use anyhow::{Context, Result};

pub mod check;
pub mod edit;
pub mod export;
pub mod mcp;
pub mod new;
pub mod plugin;
pub mod projects;
pub mod run;
pub mod toolchain;
pub mod vendor;

pub(super) use pite_core::TempStage;

pub(super) fn try_create_dir_all(path: &Path, context: &str) -> Result<()> {
    fs::create_dir_all(path)
        .with_context(|| format!("cannot create {context} directory {}", path.display()))
}
