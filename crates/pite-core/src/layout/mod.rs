// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-pass UI layout solver for Control and Container nodes.
//!
//! 1. **Bottom-up pass**: computes each Control node's effective minimum size
//!    (max(custom_minimum_size, content_or_container_min_size)).
//! 2. **Top-down pass**: assigns local position (top-left origin) and size
//!    to Control children of every Container in the tree.

mod arrange;
mod measure;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use crate::{NodeId, NodeTree, PropValue, SchemaRegistry};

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
    fn parse(s: &str) -> Self {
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
    fn parse(s: &str) -> Self {
        match s {
            "center" => Self::Center,
            "end" => Self::End,
            _ => Self::Begin,
        }
    }
}

pub(super) fn prop_num(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: f64,
) -> f64 {
    let Some(node) = tree.get(id) else {
        return fallback;
    };
    if let Some(PropValue::Num(n)) = node.props.get(key) {
        return *n;
    }
    if let Some(PropValue::Int(n)) = node.props.get(key) {
        return *n as f64;
    }
    schemas
        .all_props(&node.type_name)
        .into_iter()
        .find(|p| p.key == key)
        .and_then(|p| match p.default_value {
            PropValue::Num(n) => Some(n),
            PropValue::Int(n) => Some(n as f64),
            _ => None,
        })
        .unwrap_or(fallback)
}

pub(super) fn prop_int(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: i64,
) -> i64 {
    let Some(node) = tree.get(id) else {
        return fallback;
    };
    if let Some(PropValue::Int(n)) = node.props.get(key) {
        return *n;
    }
    if let Some(PropValue::Num(n)) = node.props.get(key) {
        return *n as i64;
    }
    schemas
        .all_props(&node.type_name)
        .into_iter()
        .find(|p| p.key == key)
        .and_then(|p| match p.default_value {
            PropValue::Int(n) => Some(n),
            _ => None,
        })
        .unwrap_or(fallback)
}

pub(super) fn prop_bool(tree: &NodeTree, schemas: &SchemaRegistry, id: &NodeId, key: &str) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    if let Some(PropValue::Bool(b)) = node.props.get(key) {
        return *b;
    }
    schemas
        .all_props(&node.type_name)
        .into_iter()
        .find(|p| p.key == key)
        .map(|p| matches!(p.default_value, PropValue::Bool(true)))
        .unwrap_or(false)
}

pub(super) fn prop_str(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    key: &str,
    fallback: &str,
) -> String {
    let Some(node) = tree.get(id) else {
        return fallback.to_string();
    };
    if let Some(PropValue::Str(s)) = node.props.get(key) {
        return s.clone();
    }
    let _ = schemas;
    fallback.to_string()
}

pub(super) fn prop_vec2(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    key: &str,
) -> (f64, f64) {
    let Some(node) = tree.get(id) else {
        return (0.0, 0.0);
    };
    if let Some(PropValue::Vec2(x, y)) = node.props.get(key) {
        return (*x, *y);
    }
    schemas
        .all_props(&node.type_name)
        .into_iter()
        .find(|p| p.key == key)
        .and_then(|p| match p.default_value {
            PropValue::Vec2(x, y) => Some((x, y)),
            _ => None,
        })
        .unwrap_or((0.0, 0.0))
}

pub(super) fn is_control(schemas: &SchemaRegistry, type_name: &str) -> bool {
    schemas.inheritance_chain(type_name).contains(&"Control")
}

pub(super) fn is_container(schemas: &SchemaRegistry, type_name: &str) -> bool {
    schemas.inheritance_chain(type_name).contains(&"Container")
}

pub(super) fn control_children(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    parent: &NodeId,
) -> Vec<NodeId> {
    tree.children_of(parent)
        .iter()
        .filter(|cid| {
            tree.get(cid)
                .is_some_and(|n| is_control(schemas, &n.type_name))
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

/// Runs a two-pass layout pass over every `Control` / `Container` hierarchy in `tree`.
pub fn layout_containers(tree: &mut NodeTree, schemas: &SchemaRegistry) {
    let Some(root) = tree.root().cloned() else {
        return;
    };
    let mut min_sizes = HashMap::new();
    compute_min_sizes(tree, schemas, &root, &mut min_sizes);
    layout_node(tree, schemas, &root, &min_sizes);
}
