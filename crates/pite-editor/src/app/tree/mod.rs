// SPDX-License-Identifier: MIT OR Apache-2.0
//! Renders the scene hierarchy tree panel and node selection controls.
mod modals;
mod node_row;
mod node_types;

#[cfg(test)]
pub(super) use node_types::{build_node_hierarchy_from, default_expanded_node_types};
pub(super) use node_types::{
    AddNodeModal, DropZone, InstanceSceneModal, NodeDndPayload, RenameNodeModal,
    TilemapLayerDeleteModal, TilemapLayerRenameModal, TilemapSetupModal,
};

use pite_core::NodeId;

use crate::ops;

use super::EditorApp;

impl EditorApp {
    pub(super) fn delete_node(&mut self, id: &NodeId) {
        match self.remove_node_recorded(id) {
            Ok(()) => self.log(format!("deleted {id}.")),
            Err(e) => self.log(format!("delete failed: {e:#}")),
        }
    }

    pub(super) fn move_sibling(&mut self, id: &NodeId, delta: i32) {
        let target = self.session.host().with_tree(|t| {
            let node = t
                .get(id)
                .ok_or_else(|| anyhow::anyhow!("node `{id}` does not exist"))?;
            let parent = node
                .parent
                .clone()
                .ok_or_else(|| anyhow::anyhow!("node `{id}` has no parent to reorder in"))?;
            let siblings = t.children_of(&parent);
            let pos = siblings
                .iter()
                .position(|s| s == id)
                .ok_or_else(|| anyhow::anyhow!("node `{id}` is not listed under its parent"))?;
            let len = siblings.len() as i32;
            let at = (pos as i32 + delta).clamp(0, len - 1) as usize;
            Ok::<_, anyhow::Error>((parent, at))
        });
        let result = target.and_then(|(parent, at)| self.place_node_recorded(id, &parent, at));
        match result {
            Ok(()) => self.log(format!("moved {id}.")),
            Err(e) => self.log(format!("move failed: {e:#}")),
        }
    }

    pub(super) fn duplicate_selected_node(&mut self) {
        let Some(sel) = self.selected.clone().map(NodeId::from) else {
            return;
        };
        let is_root = self.session.host().with_tree(|t| t.root() == Some(&sel));
        if is_root {
            self.log("Cannot duplicate the root node.");
            return;
        }
        match self
            .session
            .host()
            .with_tree_mut(|t| ops::duplicate_node(t, &sel))
        {
            Ok(new_id) => {
                self.record_inserted_subtree(&new_id);
                self.selected = Some(new_id.to_string());
                self.viewport_dirty = true;
                self.log(format!("Duplicated {sel} -> {new_id}"));
            }
            Err(e) => self.log(format!("Duplicate failed: {e:#}")),
        }
    }

    pub(super) fn open_add_node_modal(&mut self, parent: Option<NodeId>) {
        let hierarchy = node_types::build_node_hierarchy_from(self.session.schemas());
        self.add_node_modal = Some(AddNodeModal {
            parent,
            selected_type: "Node2D".to_string(),
            name: "Node2D".to_string(),
            search: String::new(),
            expanded: node_types::default_expanded_node_types(&hierarchy),
        });
    }

    pub(super) fn open_rename_node_modal(&mut self, id: NodeId) {
        let current_name = self
            .session
            .host()
            .with_tree(|t| t.get(&id).map(|n| n.name.clone()))
            .unwrap_or_else(|| id.to_string());
        self.rename_node_modal = Some(RenameNodeModal {
            id,
            name: current_name,
        });
    }

    pub(super) fn open_instance_modal(&mut self, parent: Option<NodeId>) {
        self.instance_modal = Some(InstanceSceneModal { parent });
    }

    pub(super) fn drop_node(&mut self, dragged: &str, target: &NodeId, zone: DropZone) {
        let dragged_id = NodeId::from(dragged);
        if dragged_id == *target || zone == DropZone::None {
            return;
        }
        let target_pos = self.session.host().with_tree(|t| match zone {
            DropZone::Under => Ok((target.clone(), t.children_of(target).len())),
            DropZone::Before | DropZone::After => {
                let parent = t
                    .get(target)
                    .and_then(|n| n.parent.clone())
                    .ok_or_else(|| anyhow::anyhow!("cannot reorder at the top level"))?;
                let sibs = t.children_of(&parent);
                let pos = sibs
                    .iter()
                    .position(|s| s == target)
                    .ok_or_else(|| anyhow::anyhow!("target `{target}` not found"))?;
                let index = if zone == DropZone::Before {
                    pos
                } else {
                    pos + 1
                };
                Ok((parent, index))
            }
            DropZone::None => unreachable!(),
        });
        let result = target_pos
            .and_then(|(parent, index)| self.place_node_recorded(&dragged_id, &parent, index));
        match result {
            Ok(()) => self.log(format!("moved {dragged_id}.")),
            Err(e) => self.log(format!("move failed: {e:#}")),
        }
    }
}
