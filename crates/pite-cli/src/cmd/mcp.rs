// SPDX-License-Identifier: MIT OR Apache-2.0
//! `pite mcp` and `pite mcp init`: stdio MCP server and project agent scaffolding.

use anyhow::{Context, Result};
use clap::Subcommand;
use serde::Serialize;

use crate::output::{Outcome, SCHEMA_VERSION};
use crate::text::Spans;
use crate::ui::Ui;

#[derive(Debug, Subcommand)]
pub enum McpAction {
    /// Scaffold `.mcp.json` and `.agents/skills/pite-gamedev/SKILL.md` in a project.
    Init {
        /// Path to the project root directory; defaults to current directory.
        #[arg(long)]
        path: Option<String>,
    },
}

#[derive(Debug, Serialize)]
struct McpInitData {
    schema_version: u32,
    path: String,
    mcp_config: String,
    skill_path: String,
}

pub fn run(ui: &mut Ui, project: Option<&str>, action: Option<McpAction>) -> Result<Outcome> {
    match action {
        Some(McpAction::Init { path }) => run_init(ui, path.as_deref()),
        None => {
            let start = crate::resolve_start_dir(project)?;
            let project_root = pite_project::find_project_root(&start).unwrap_or(start);
            pite_mcp::run_stdio(project_root)?;
            Ok(Outcome::silent())
        }
    }
}

fn run_init(ui: &mut Ui, path: Option<&str>) -> Result<Outcome> {
    let start = crate::resolve_start_dir(path)?;
    let project_dir = pite_project::find_project_root(&start).unwrap_or(start);
    pite_mcp::scaffold_agent_files(&project_dir)
        .with_context(|| format!("cannot initialize MCP files in {}", project_dir.display()))?;

    let mcp_config = project_dir.join(".mcp.json").display().to_string();
    let skill_path = project_dir
        .join(".agents")
        .join("skills")
        .join("pite-gamedev")
        .join("SKILL.md")
        .display()
        .to_string();

    ui.success(
        Spans::new()
            .plain("Scaffolded ")
            .strong(".mcp.json")
            .plain(" and ")
            .strong(".agents/skills/pite-gamedev/SKILL.md")
            .plain("."),
    );

    Outcome::completed(McpInitData {
        schema_version: SCHEMA_VERSION,
        path: project_dir.display().to_string(),
        mcp_config,
        skill_path,
    })
}
