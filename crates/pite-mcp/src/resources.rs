// SPDX-License-Identifier: MIT OR Apache-2.0
//! MCP Resources (`resources/list` and `resources/read`).

use std::fs;
use std::path::Path;

use anyhow::{bail, Result};
use pite_core::NodeSchemaRegistry;
use serde_json::{json, Value};

use crate::SKILL_MD;

const SCRIPTING_API_MD: &str = include_str!("../../../docs/reference/scripting/index.md");

pub fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": "pite://project/manifest",
                "name": "Project Manifest",
                "description": "Contents of the current project's pite.toml manifest.",
                "mimeType": "application/toml"
            },
            {
                "uri": "pite://schemas/nodes",
                "name": "Node Schemas",
                "description": "JSON catalog of all built-in Pite node types, properties, defaults, and signals.",
                "mimeType": "application/json"
            },
            {
                "uri": "pite://scripting/stubs",
                "name": "Python Scripting Reference",
                "description": "Authoritative Python 3.12 `pite` module API reference.",
                "mimeType": "text/markdown"
            },
            {
                "uri": "pite://skill/gamedev",
                "name": "Pite Game-Dev Skill",
                "description": "Canonical SKILL.md guide for agentic game development in Pite.",
                "mimeType": "text/markdown"
            }
        ]
    })
}

pub fn read_resource(project_root: &Path, uri: &str) -> Result<Value> {
    let (mime_type, text) = match uri {
        "pite://project/manifest" => {
            let manifest_path = project_root.join(pite_project::MANIFEST_FILE);
            let content = fs::read_to_string(&manifest_path)
                .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", manifest_path.display()))?;
            ("application/toml", content)
        }
        "pite://schemas/nodes" => {
            let registry = NodeSchemaRegistry::new();
            let schemas: Vec<Value> = registry
                .iter()
                .map(|s| {
                    let props: Vec<Value> = registry
                        .all_props(s.type_name.as_ref())
                        .into_iter()
                        .map(|p| {
                            json!({
                                "key": p.key.as_ref(),
                                "label": p.label.as_ref(),
                                "doc": p.doc.as_ref(),
                                "default": format!("{:?}", p.default_value),
                                "read_only": p.read_only,
                            })
                        })
                        .collect();
                    json!({
                        "type_name": s.type_name.as_ref(),
                        "inherits": s.inherits.as_deref(),
                        "abstract": s.abstract_class,
                        "description": s.description.as_ref(),
                        "props": props,
                    })
                })
                .collect();
            ("application/json", serde_json::to_string_pretty(&schemas)?)
        }
        "pite://scripting/stubs" => ("text/markdown", SCRIPTING_API_MD.to_string()),
        "pite://skill/gamedev" => ("text/markdown", SKILL_MD.to_string()),
        _ => bail!("unknown resource URI `{uri}`"),
    };

    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": mime_type,
            "text": text
        }]
    }))
}
