// SPDX-License-Identifier: MIT OR Apache-2.0
//! `pite projects`: launch the graphical Project Manager.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::output::{Outcome, SCHEMA_VERSION};
use crate::ui::Ui;

#[derive(Debug, Serialize)]
struct ProjectsData {
    schema_version: u32,
    status: &'static str,
}

pub(crate) fn scaffold_agent_files_hook(dir: &Path) -> Result<()> {
    pite_mcp::scaffold_agent_files(dir)?;
    Ok(())
}

pub fn run(_ui: &mut Ui) -> Result<Outcome> {
    pite_editor::launch_project_manager(Some(scaffold_agent_files_hook))?;
    Outcome::completed(ProjectsData {
        schema_version: SCHEMA_VERSION,
        status: "exited",
    })
}
