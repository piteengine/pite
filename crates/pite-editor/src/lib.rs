// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hosts the interactive desktop scene, asset, inspector, and code editor.

mod app;
pub mod bridge;
mod highlight;
mod icons;
pub mod lsp;
pub mod ops;
pub mod plugins;
pub mod theme;

use anyhow::Result;

pub use app::{launch, launch_project_manager, launch_with_options, AgentScaffoldHook, EditorApp};

pub trait Panel {
    fn title(&self) -> &str;
    fn draw(&self) -> Result<()>;
}

#[derive(Debug, Default)]
pub struct PanelRegistry {
    panels: Vec<String>,
}

impl PanelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, title: impl Into<String>) {
        self.panels.push(title.into());
    }

    pub fn titles(&self) -> &[String] {
        &self.panels
    }
}

#[derive(Debug, Default)]
pub struct Editor {
    pub panels: PanelRegistry,
}

impl Editor {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod docs_tests {
    use pite_core::NODE_SCHEMAS;

    /// Every concrete schema type must have a generated `.md` on disk. If
    /// this fails, `crates/pite-editor/build.rs` didn't run (`cargo build -p
    /// pite-editor` regenerates), or someone deleted a docs file by hand.
    #[test]
    fn generated_node_docs_cover_all_types() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = root.join("docs").join("reference").join("nodes");
        assert!(
            dir.is_dir(),
            "docs dir missing: {} (run `cargo build -p pite-editor` once to generate)",
            dir.display()
        );
        for schema in NODE_SCHEMAS {
            let has_children = NODE_SCHEMAS
                .iter()
                .any(|s| s.inherits == Some(schema.type_name));
            let path = if has_children {
                dir.join(schema.type_name).join("index.md")
            } else {
                dir.join(format!("{}.md", schema.type_name))
            };
            assert!(
                path.is_file(),
                "missing doc for {}: {}",
                schema.type_name,
                path.display()
            );
        }
        assert!(
            dir.join("index.md").is_file(),
            "docs index missing: {}",
            dir.join("index.md").display()
        );
    }
}
