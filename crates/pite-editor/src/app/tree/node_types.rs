// SPDX-License-Identifier: MIT OR Apache-2.0
//! Categorizes built-in and plugin node types for the Add Node dialog.
use std::collections::{HashMap, HashSet};

use pite_core::{NodeId, NodeSchemaRegistry, RuntimeNodeTypeSchema};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropZone {
    None,
    Before,
    Under,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeDndPayload {
    pub id: String,
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone)]
pub struct AddNodeModal {
    pub parent: Option<NodeId>,
    pub selected_type: String,
    pub name: String,
    pub search: String,
    pub expanded: HashSet<String>,
}

#[derive(Debug, Clone)]
pub struct RenameNodeModal {
    pub id: NodeId,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct TilemapSetupModal {
    pub node_id: NodeId,
    pub ptmap_res: String,
    pub ptmap_fs: Option<std::path::PathBuf>,
    pub is_new: bool,
    pub atlas_res: String,
    pub tile_w: u32,
    pub tile_h: u32,
    pub error: Option<String>,
}

impl TilemapSetupModal {
    pub fn new(node_id: NodeId) -> Self {
        Self {
            node_id,
            ptmap_res: String::new(),
            ptmap_fs: None,
            is_new: false,
            atlas_res: String::new(),
            tile_w: 32,
            tile_h: 32,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TilemapLayerRenameModal {
    pub node_id: NodeId,
    pub layer_idx: usize,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct TilemapLayerDeleteModal {
    pub node_id: NodeId,
    pub layer_idx: usize,
    pub layer_name: String,
}

#[derive(Debug, Clone)]
pub struct InstanceSceneModal {
    pub parent: Option<NodeId>,
}

pub struct NodeTypeInfo {
    pub type_name: String,
    pub description: String,
    pub abstract_class: bool,
    pub children: Vec<NodeTypeInfo>,
}

/// Add-node tree derived from a [`NodeSchemaRegistry`]: includes both concrete
/// and abstract node types along their `inherits` chain, pruning abstract
/// branches that have no concrete descendants.
pub fn build_node_hierarchy_from(schemas: &NodeSchemaRegistry) -> Vec<NodeTypeInfo> {
    let mut by_parent: HashMap<&str, Vec<&RuntimeNodeTypeSchema>> = HashMap::new();
    let mut roots: Vec<&RuntimeNodeTypeSchema> = Vec::new();
    for schema in schemas.iter() {
        match schema
            .inherits
            .as_deref()
            .filter(|p| schemas.get(p).is_some())
        {
            Some(parent) => by_parent.entry(parent).or_default().push(schema),
            None => roots.push(schema),
        }
    }
    roots
        .into_iter()
        .filter_map(|schema| build_branch(schema, &by_parent))
        .collect()
}

fn build_branch(
    schema: &RuntimeNodeTypeSchema,
    by_parent: &HashMap<&str, Vec<&RuntimeNodeTypeSchema>>,
) -> Option<NodeTypeInfo> {
    let children: Vec<NodeTypeInfo> = by_parent
        .get(schema.type_name.as_ref())
        .map(|kids| {
            kids.iter()
                .filter_map(|s| build_branch(s, by_parent))
                .collect()
        })
        .unwrap_or_default();
    if schema.abstract_class && children.is_empty() {
        return None;
    }
    Some(NodeTypeInfo {
        type_name: schema.type_name.to_string(),
        description: schema.description.to_string(),
        abstract_class: schema.abstract_class,
        children,
    })
}

pub(super) fn node_type_self_matches(info: &NodeTypeInfo, query: &str) -> bool {
    info.type_name.to_lowercase().contains(query) || info.description.to_lowercase().contains(query)
}

pub(super) fn node_type_matches_search(info: &NodeTypeInfo, query: &str) -> bool {
    node_type_self_matches(info, query)
        || info
            .children
            .iter()
            .any(|child| node_type_matches_search(child, query))
}

/// Returns the set of node type names that start expanded in the Add Node
/// tree: levels 1 and 2 (`depth < 2`) are expanded, so anything under level 3
/// starts collapsed.
pub fn default_expanded_node_types(hierarchy: &[NodeTypeInfo]) -> HashSet<String> {
    fn collect(items: &[NodeTypeInfo], depth: usize, out: &mut HashSet<String>) {
        if depth >= 2 {
            return;
        }
        for item in items {
            if !item.children.is_empty() {
                out.insert(item.type_name.clone());
                collect(&item.children, depth + 1, out);
            }
        }
    }
    let mut out = HashSet::new();
    collect(hierarchy, 0, &mut out);
    out
}
