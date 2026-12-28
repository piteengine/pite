// SPDX-License-Identifier: MIT OR Apache-2.0
//! `pite edit`: launch the graphical editor.

use anyhow::Result;
use serde::Serialize;

use crate::output::{Outcome, SCHEMA_VERSION};
use crate::text::Spans;
use crate::ui::Ui;

#[derive(Debug, Serialize)]
struct EditData {
    schema_version: u32,
    scene: String,
    status: &'static str,
}

pub fn run(ui: &mut Ui, scene: Option<&str>) -> Result<Outcome> {
    let path = crate::resolve_scene(scene)?;
    let label = path.to_string_lossy().to_string();
    ui.verbose_note(
        Spans::new()
            .info("Opening editor")
            .plain(" on ")
            .strong(&label),
    );
    pite_editor::launch_with_options(&path, Some(super::projects::scaffold_agent_files_hook))?;
    report_on_exit(label)
}

fn report_on_exit(label: String) -> Result<Outcome> {
    Outcome::completed(EditData {
        schema_version: SCHEMA_VERSION,
        scene: label,
        status: "exited",
    })
}
