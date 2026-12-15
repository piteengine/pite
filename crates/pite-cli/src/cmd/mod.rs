// SPDX-License-Identifier: MIT OR Apache-2.0
//! One module per `pite` subcommand.

use anyhow::{Context, Result};
use std::{fs, path::PathBuf};

pub mod check;
pub mod edit;
pub mod export;
pub mod new;
pub mod plugin;
pub mod run;
pub mod toolchain;
pub mod vendor;

struct TempStage {
    path: PathBuf,
}

impl TempStage {
    fn new(prefix: &str, tag: &str) -> Result<Self> {
        let timestamp = Self::unique_timestamp();
        let process_id = std::process::id();
        let path =
            std::env::temp_dir().join(format!("pite-{prefix}-{tag}-{process_id}-{timestamp}"));
        try_create_dir_all(&path, "staging")?;
        Ok(Self { path })
    }

    fn unique_timestamp() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    }
}

fn try_create_dir_all(path: &PathBuf, context: &str) -> Result<()> {
    fs::create_dir_all(path)
        .with_context(|| format!("cannot create {} directory {}", &context, path.display()))
}

impl Drop for TempStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
