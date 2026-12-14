// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-pass UI layout solver for Control and Container nodes.

mod arrange;
mod measure;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::{NodeId, NodeSchemaRegistry, NodeTree, PropValue};

use arrange::layout_node;
use measure::compute_min_sizes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SizeFlag {
    Fill,
    Expand,
    ExpandFill,
    ShrinkBegin,
    ShrinkCenter,
    ShrinkEnd,
}

impl SizeFlag {
    fn from_str(s: &str) -> Self {
        match s {
            "expand" => Self::Expand,
            "expand_fill" => Self::ExpandFill,
            "shrink_begin" => Self::ShrinkBegin,
            "shrink_center" => Self::ShrinkCenter,
            "shrink_end" => Self::ShrinkEnd,
            _ => Self::Fill,
        }
    }

    fn is_expand(self) -> bool {
        matches!(self, Self::Expand | Self::ExpandFill)
    }

    fn is_fill(self) -> bool {
        matches!(self, Self::Fill | Self::ExpandFill)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Alignment {
    Begin,
    Center,
    End,
}

impl Alignment {
    fn from_str(s: &str) -> Self {
        match s {
            "center" => Self::Center,
            "end" => Self::End,
            _ => Self::Begin,
        }
    }
}

pub(super) fn prop_num(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: f64,
) -> f64 {
    let Some(node) = tree.get(id) else {
        return fallback;
    };
    node.props.get_f64(key).unwrap_or_else(|| {
        schemas
            .find_prop(&node.type_name, key)
            .and_then(|p| p.default_value.as_f64())
            .unwrap_or(fallback)
    })
}

pub(super) fn prop_int(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: i64,
) -> i64 {
    let Some(node) = tree.get(id) else {
        return fallback;
    };
    node.props.get_i64(key).unwrap_or_else(|| {
        schemas
            .find_prop(&node.type_name, key)
            .and_then(|p| p.default_value.as_i64())
            .unwrap_or(fallback)
    })
}

pub(super) fn prop_bool(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    key: &str,
) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    node.props.get_bool(key).unwrap_or_else(|| {
        schemas
            .find_prop(&node.type_name, key)
            .and_then(|p| p.default_value.as_bool())
            .unwrap_or(false)
    })
}

pub(super) fn prop_str(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: &str,
) -> String {
    let Some(node) = tree.get(id) else {
        return fallback.to_string();
    };
    node.props
        .get_str(key)
        .unwrap_or_else(|| {
            schemas
                .find_prop(&node.type_name, key)
                .and_then(|p| p.default_value.as_str())
                .unwrap_or(fallback)
        })
        .to_string()
}

pub(super) fn prop_vec2(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    key: &str,
) -> (f64, f64) {
    let Some(node) = tree.get(id) else {
        return (0.0, 0.0);
    };
    node.props.get_vec2(key).unwrap_or_else(|| {
        schemas
            .find_prop(&node.type_name, key)
            .and_then(|p| p.default_value.as_vec2())
            .unwrap_or((0.0, 0.0))
    })
}

pub(super) fn control_children(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    parent: &NodeId,
) -> Vec<NodeId> {
    tree.children_of(parent)
        .iter()
        .filter(|cid| {
            tree.get(cid)
                .is_some_and(|n| schemas.is_control(&n.type_name))
        })
        .cloned()
        .collect()
}

pub(super) struct FlowLine {
    indices: Vec<usize>,
    main_sum: f64,
    cross_max: f64,
}

pub(super) fn flow_rows(items: &[(f64, f64)], max_main: f64, sep: f64) -> (Vec<FlowLine>, f64) {
    let mut lines: Vec<FlowLine> = Vec::new();
    let mut cur = FlowLine {
        indices: Vec::new(),
        main_sum: 0.0,
        cross_max: 0.0,
    };
    let mut widest = 0.0f64;

    for (i, &(main, cross)) in items.iter().enumerate() {
        let next_main = if cur.indices.is_empty() {
            main
        } else {
            cur.main_sum + sep + main
        };
        if !cur.indices.is_empty() && max_main > 0.0 && next_main > max_main {
            widest = widest.max(cur.main_sum);
            lines.push(cur);
            cur = FlowLine {
                indices: vec![i],
                main_sum: main,
                cross_max: cross,
            };
        } else {
            cur.indices.push(i);
            cur.main_sum = next_main;
            cur.cross_max = cur.cross_max.max(cross);
        }
    }
    if !cur.indices.is_empty() {
        widest = widest.max(cur.main_sum);
        lines.push(cur);
    }
    (lines, widest)
}

pub(super) fn fit_axis(slot_pos: f64, slot_size: f64, min_size: f64, flag: SizeFlag) -> (f64, f64) {
    if flag.is_fill() {
        (slot_pos, slot_size.max(min_size))
    } else {
        let w = min_size.min(slot_size.max(min_size));
        let offset = match flag {
            SizeFlag::ShrinkCenter => (slot_size - w) * 0.5,
            SizeFlag::ShrinkEnd => slot_size - w,
            _ => 0.0,
        };
        (slot_pos + offset.max(0.0), w)
    }
}

pub(super) fn set_rect(tree: &mut NodeTree, id: &NodeId, pos: (f64, f64), size: (f64, f64)) {
    if let Some(node) = tree.get_mut(id) {
        node.props
            .insert("position".to_string(), PropValue::Vec2(pos.0, pos.1));
        node.props
            .insert("size".to_string(), PropValue::Vec2(size.0, size.1));
    }
}

pub fn layout_containers(tree: &mut NodeTree, schemas: &NodeSchemaRegistry) {
    let Some(root) = tree.root().cloned() else {
        return;
    };
    let mut min_sizes = HashMap::new();
    compute_min_sizes(tree, schemas, &root, &mut min_sizes);
    layout_node(tree, schemas, &root, &min_sizes);
}
