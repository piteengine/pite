// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-pass UI layout solver for `Control` and `Container` nodes.
//!
//! 1. **Bottom-up pass**: computes each `Control` node's effective minimum size
//!    (`max(custom_minimum_size, content_or_container_min_size)`).
//! 2. **Top-down pass**: assigns local `position` (top-left origin) and `size`
//!    to `Control` children of every `Container` in the tree.

use std::collections::HashMap;

use crate::{NodeId, NodeTree, PropValue, SchemaRegistry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeFlag {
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
enum Alignment {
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

fn prop_num(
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

fn prop_int(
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

fn prop_bool(tree: &NodeTree, schemas: &SchemaRegistry, id: &NodeId, key: &str) -> bool {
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

fn prop_str(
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

fn prop_vec2(tree: &NodeTree, schemas: &SchemaRegistry, id: &NodeId, key: &str) -> (f64, f64) {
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

fn is_control(schemas: &SchemaRegistry, type_name: &str) -> bool {
    schemas.inheritance_chain(type_name).contains(&"Control")
}

fn is_container(schemas: &SchemaRegistry, type_name: &str) -> bool {
    schemas.inheritance_chain(type_name).contains(&"Container")
}

fn control_children(tree: &NodeTree, schemas: &SchemaRegistry, parent: &NodeId) -> Vec<NodeId> {
    tree.children_of(parent)
        .iter()
        .filter(|cid| {
            tree.get(cid)
                .is_some_and(|n| is_control(schemas, &n.type_name))
        })
        .cloned()
        .collect()
}

fn compute_min_sizes(
    tree: &NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    out: &mut HashMap<NodeId, (f64, f64)>,
) -> (f64, f64) {
    if let Some(&cached) = out.get(id) {
        return cached;
    }
    let Some(node) = tree.get(id) else {
        return (0.0, 0.0);
    };
    let custom = prop_vec2(tree, schemas, id, "custom_minimum_size");
    let custom = (custom.0.max(0.0), custom.1.max(0.0));

    let children = control_children(tree, schemas, id);
    let mut child_mins = Vec::with_capacity(children.len());
    for cid in &children {
        child_mins.push(compute_min_sizes(tree, schemas, cid, out));
    }

    let content_min = if !is_container(schemas, &node.type_name) {
        // Leaf controls (Button, Label, custom Control) fall back to their `size` when
        // `custom_minimum_size` is 0 on an axis.
        let sz = prop_vec2(tree, schemas, id, "size");
        (
            if custom.0 > 0.0 {
                custom.0
            } else {
                sz.0.max(0.0)
            },
            if custom.1 > 0.0 {
                custom.1
            } else {
                sz.1.max(0.0)
            },
        )
    } else {
        match node.type_name.as_str() {
            "HBoxContainer" => {
                let spacing = prop_num(tree, schemas, id, "spacing", 4.0).max(0.0);
                let mut w = 0.0;
                let mut h: f64 = 0.0;
                for (i, (cw, ch)) in child_mins.iter().enumerate() {
                    if i > 0 {
                        w += spacing;
                    }
                    w += cw;
                    h = h.max(*ch);
                }
                (w, h)
            }
            "VBoxContainer" => {
                let spacing = prop_num(tree, schemas, id, "spacing", 4.0).max(0.0);
                let mut w: f64 = 0.0;
                let mut h = 0.0;
                for (i, (cw, ch)) in child_mins.iter().enumerate() {
                    if i > 0 {
                        h += spacing;
                    }
                    w = w.max(*cw);
                    h += ch;
                }
                (w, h)
            }
            "CenterContainer" => {
                let mut w: f64 = 0.0;
                let mut h: f64 = 0.0;
                for (cw, ch) in &child_mins {
                    w = w.max(*cw);
                    h = h.max(*ch);
                }
                (w, h)
            }
            "MarginContainer" => {
                let ml = prop_num(tree, schemas, id, "margin_left", 0.0).max(0.0);
                let mt = prop_num(tree, schemas, id, "margin_top", 0.0).max(0.0);
                let mr = prop_num(tree, schemas, id, "margin_right", 0.0).max(0.0);
                let mb = prop_num(tree, schemas, id, "margin_bottom", 0.0).max(0.0);
                let mut w: f64 = 0.0;
                let mut h: f64 = 0.0;
                for (cw, ch) in &child_mins {
                    w = w.max(*cw);
                    h = h.max(*ch);
                }
                (w + ml + mr, h + mt + mb)
            }
            "GridContainer" => {
                let cols = prop_int(tree, schemas, id, "columns", 1).max(1) as usize;
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let rows = child_mins.len().div_ceil(cols);
                let mut col_w = vec![0.0f64; cols];
                let mut row_h = vec![0.0f64; rows];
                for (idx, (cw, ch)) in child_mins.iter().enumerate() {
                    let c = idx % cols;
                    let r = idx / cols;
                    col_w[c] = col_w[c].max(*cw);
                    row_h[r] = row_h[r].max(*ch);
                }
                let total_w = col_w.iter().sum::<f64>()
                    + if cols > 1 {
                        h_sep * (cols - 1) as f64
                    } else {
                        0.0
                    };
                let total_h = row_h.iter().sum::<f64>()
                    + if rows > 1 {
                        v_sep * (rows - 1) as f64
                    } else {
                        0.0
                    };
                (total_w, total_h)
            }
            "HFlowContainer" => {
                let container_w = prop_vec2(tree, schemas, id, "size").0.max(custom.0);
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let (rows, max_row_w) = flow_rows(&child_mins, container_w, h_sep);
                let total_h = rows.iter().map(|r| r.cross_max).sum::<f64>()
                    + if rows.len() > 1 {
                        v_sep * (rows.len() - 1) as f64
                    } else {
                        0.0
                    };
                (max_row_w, total_h)
            }
            "VFlowContainer" => {
                let container_h = prop_vec2(tree, schemas, id, "size").1.max(custom.1);
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let swapped: Vec<(f64, f64)> = child_mins.iter().map(|(w, h)| (*h, *w)).collect();
                let (cols, max_col_h) = flow_rows(&swapped, container_h, v_sep);
                let total_w = cols.iter().map(|c| c.cross_max).sum::<f64>()
                    + if cols.len() > 1 {
                        h_sep * (cols.len() - 1) as f64
                    } else {
                        0.0
                    };
                (total_w, max_col_h)
            }
            "ScrollContainer" => {
                let sz = prop_vec2(tree, schemas, id, "size");
                (sz.0.max(custom.0), sz.1.max(custom.1))
            }
            _ => (0.0, 0.0),
        }
    };

    let final_min = (content_min.0.max(custom.0), content_min.1.max(custom.1));
    out.insert(id.clone(), final_min);
    final_min
}

struct FlowLine {
    indices: Vec<usize>,
    main_sum: f64,
    cross_max: f64,
}

fn flow_rows(items: &[(f64, f64)], max_main: f64, sep: f64) -> (Vec<FlowLine>, f64) {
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

fn fit_axis(slot_pos: f64, slot_size: f64, min_size: f64, flag: SizeFlag) -> (f64, f64) {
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

fn set_rect(tree: &mut NodeTree, id: &NodeId, pos: (f64, f64), size: (f64, f64)) {
    if let Some(node) = tree.get_mut(id) {
        node.props
            .insert("position".to_string(), PropValue::Vec2(pos.0, pos.1));
        node.props
            .insert("size".to_string(), PropValue::Vec2(size.0, size.1));
    }
}

fn layout_node(
    tree: &mut NodeTree,
    schemas: &SchemaRegistry,
    id: &NodeId,
    min_sizes: &HashMap<NodeId, (f64, f64)>,
) {
    let Some(type_name) = tree.get(id).map(|n| n.type_name.clone()) else {
        return;
    };
    let children = control_children(tree, schemas, id);
    if !is_container(schemas, &type_name) {
        for cid in children {
            layout_node(tree, schemas, &cid, min_sizes);
        }
        return;
    }

    let container_size = prop_vec2(tree, schemas, id, "size");
    let min_self = min_sizes.get(id).copied().unwrap_or((0.0, 0.0));
    let cw = container_size.0.max(min_self.0);
    let ch = container_size.1.max(min_self.1);
    if let Some(node) = tree.get_mut(id) {
        node.props
            .insert("size".to_string(), PropValue::Vec2(cw, ch));
    }

    if !children.is_empty() {
        let child_info: Vec<(NodeId, (f64, f64), SizeFlag, SizeFlag)> = children
            .iter()
            .map(|cid| {
                let min = min_sizes.get(cid).copied().unwrap_or((0.0, 0.0));
                let fh = SizeFlag::parse(&prop_str(
                    tree,
                    schemas,
                    cid,
                    "size_flags_horizontal",
                    "fill",
                ));
                let fv =
                    SizeFlag::parse(&prop_str(tree, schemas, cid, "size_flags_vertical", "fill"));
                (cid.clone(), min, fh, fv)
            })
            .collect();

        match type_name.as_str() {
            "HBoxContainer" => {
                let spacing = prop_num(tree, schemas, id, "spacing", 4.0).max(0.0);
                let align = Alignment::parse(&prop_str(tree, schemas, id, "alignment", "begin"));
                let total_sep = if child_info.len() > 1 {
                    spacing * (child_info.len() - 1) as f64
                } else {
                    0.0
                };
                let min_sum: f64 = child_info.iter().map(|c| c.1 .0).sum();
                let expand_count = child_info.iter().filter(|c| c.2.is_expand()).count();
                let extra = (cw - min_sum - total_sep).max(0.0);
                let per_expand = if expand_count > 0 {
                    extra / expand_count as f64
                } else {
                    0.0
                };
                let mut cursor = if expand_count == 0 {
                    match align {
                        Alignment::Begin => 0.0,
                        Alignment::Center => extra * 0.5,
                        Alignment::End => extra,
                    }
                } else {
                    0.0
                };
                for (cid, min, fh, fv) in &child_info {
                    let slot_w = min.0 + if fh.is_expand() { per_expand } else { 0.0 };
                    let (x, w) = fit_axis(cursor, slot_w, min.0, *fh);
                    let (y, h) = fit_axis(0.0, ch, min.1, *fv);
                    set_rect(tree, cid, (x, y), (w, h));
                    cursor += slot_w + spacing;
                }
            }
            "VBoxContainer" => {
                let spacing = prop_num(tree, schemas, id, "spacing", 4.0).max(0.0);
                let align = Alignment::parse(&prop_str(tree, schemas, id, "alignment", "begin"));
                let total_sep = if child_info.len() > 1 {
                    spacing * (child_info.len() - 1) as f64
                } else {
                    0.0
                };
                let min_sum: f64 = child_info.iter().map(|c| c.1 .1).sum();
                let expand_count = child_info.iter().filter(|c| c.3.is_expand()).count();
                let extra = (ch - min_sum - total_sep).max(0.0);
                let per_expand = if expand_count > 0 {
                    extra / expand_count as f64
                } else {
                    0.0
                };
                let mut cursor = if expand_count == 0 {
                    match align {
                        Alignment::Begin => 0.0,
                        Alignment::Center => extra * 0.5,
                        Alignment::End => extra,
                    }
                } else {
                    0.0
                };
                for (cid, min, fh, fv) in &child_info {
                    let slot_h = min.1 + if fv.is_expand() { per_expand } else { 0.0 };
                    let (x, w) = fit_axis(0.0, cw, min.0, *fh);
                    let (y, h) = fit_axis(cursor, slot_h, min.1, *fv);
                    set_rect(tree, cid, (x, y), (w, h));
                    cursor += slot_h + spacing;
                }
            }
            "CenterContainer" => {
                let use_top_left = prop_bool(tree, schemas, id, "use_top_left");
                for (cid, min, _, _) in &child_info {
                    let pos = if use_top_left {
                        (0.0, 0.0)
                    } else {
                        ((cw - min.0) * 0.5, (ch - min.1) * 0.5)
                    };
                    set_rect(tree, cid, pos, *min);
                }
            }
            "MarginContainer" => {
                let ml = prop_num(tree, schemas, id, "margin_left", 0.0).max(0.0);
                let mt = prop_num(tree, schemas, id, "margin_top", 0.0).max(0.0);
                let mr = prop_num(tree, schemas, id, "margin_right", 0.0).max(0.0);
                let mb = prop_num(tree, schemas, id, "margin_bottom", 0.0).max(0.0);
                let avail_w = (cw - ml - mr).max(0.0);
                let avail_h = (ch - mt - mb).max(0.0);
                for (cid, min, fh, fv) in &child_info {
                    let (x, w) = fit_axis(ml, avail_w, min.0, *fh);
                    let (y, h) = fit_axis(mt, avail_h, min.1, *fv);
                    set_rect(tree, cid, (x, y), (w, h));
                }
            }
            "GridContainer" => {
                let cols = prop_int(tree, schemas, id, "columns", 1).max(1) as usize;
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let rows = child_info.len().div_ceil(cols);
                let mut col_w = vec![0.0f64; cols];
                let mut col_exp = vec![false; cols];
                let mut row_h = vec![0.0f64; rows];
                let mut row_exp = vec![false; rows];
                for (idx, (_, min, fh, fv)) in child_info.iter().enumerate() {
                    let c = idx % cols;
                    let r = idx / cols;
                    col_w[c] = col_w[c].max(min.0);
                    row_h[r] = row_h[r].max(min.1);
                    if fh.is_expand() {
                        col_exp[c] = true;
                    }
                    if fv.is_expand() {
                        row_exp[r] = true;
                    }
                }
                let total_h_sep = if cols > 1 {
                    h_sep * (cols - 1) as f64
                } else {
                    0.0
                };
                let total_v_sep = if rows > 1 {
                    v_sep * (rows - 1) as f64
                } else {
                    0.0
                };
                let exp_cols = col_exp.iter().filter(|b| **b).count();
                let exp_rows = row_exp.iter().filter(|b| **b).count();
                let extra_w = (cw - col_w.iter().sum::<f64>() - total_h_sep).max(0.0);
                let extra_h = (ch - row_h.iter().sum::<f64>() - total_v_sep).max(0.0);
                if exp_cols > 0 {
                    let add = extra_w / exp_cols as f64;
                    for (w, exp) in col_w.iter_mut().zip(col_exp.iter()) {
                        if *exp {
                            *w += add;
                        }
                    }
                }
                if exp_rows > 0 {
                    let add = extra_h / exp_rows as f64;
                    for (h, exp) in row_h.iter_mut().zip(row_exp.iter()) {
                        if *exp {
                            *h += add;
                        }
                    }
                }
                let mut col_x = vec![0.0f64; cols];
                let mut row_y = vec![0.0f64; rows];
                for c in 1..cols {
                    col_x[c] = col_x[c - 1] + col_w[c - 1] + h_sep;
                }
                for r in 1..rows {
                    row_y[r] = row_y[r - 1] + row_h[r - 1] + v_sep;
                }
                for (idx, (cid, min, fh, fv)) in child_info.iter().enumerate() {
                    let c = idx % cols;
                    let r = idx / cols;
                    let (x, w) = fit_axis(col_x[c], col_w[c], min.0, *fh);
                    let (y, h) = fit_axis(row_y[r], row_h[r], min.1, *fv);
                    set_rect(tree, cid, (x, y), (w, h));
                }
            }
            "HFlowContainer" => {
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let align = Alignment::parse(&prop_str(tree, schemas, id, "alignment", "begin"));
                let mins: Vec<(f64, f64)> = child_info.iter().map(|c| c.1).collect();
                let (lines, _) = flow_rows(&mins, cw, h_sep);
                let mut y = 0.0;
                for line in lines {
                    let extra = (cw - line.main_sum).max(0.0);
                    let mut x = match align {
                        Alignment::Begin => 0.0,
                        Alignment::Center => extra * 0.5,
                        Alignment::End => extra,
                    };
                    for idx in line.indices {
                        let (cid, min, fh, fv) = &child_info[idx];
                        let (cx, w) = fit_axis(x, min.0, min.0, *fh);
                        let (cy, h) = fit_axis(y, line.cross_max, min.1, *fv);
                        set_rect(tree, cid, (cx, cy), (w, h));
                        x += min.0 + h_sep;
                    }
                    y += line.cross_max + v_sep;
                }
            }
            "VFlowContainer" => {
                let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
                let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
                let align = Alignment::parse(&prop_str(tree, schemas, id, "alignment", "begin"));
                let swapped: Vec<(f64, f64)> =
                    child_info.iter().map(|c| (c.1 .1, c.1 .0)).collect();
                let (lines, _) = flow_rows(&swapped, ch, v_sep);
                let mut x = 0.0;
                for line in lines {
                    let extra = (ch - line.main_sum).max(0.0);
                    let mut y = match align {
                        Alignment::Begin => 0.0,
                        Alignment::Center => extra * 0.5,
                        Alignment::End => extra,
                    };
                    for idx in line.indices {
                        let (cid, min, fh, fv) = &child_info[idx];
                        let (cx, w) = fit_axis(x, line.cross_max, min.0, *fh);
                        let (cy, h) = fit_axis(y, min.1, min.1, *fv);
                        set_rect(tree, cid, (cx, cy), (w, h));
                        y += min.1 + v_sep;
                    }
                    x += line.cross_max + h_sep;
                }
            }
            "ScrollContainer" => {
                let h_mode = prop_str(tree, schemas, id, "horizontal_scroll_mode", "auto");
                let v_mode = prop_str(tree, schemas, id, "vertical_scroll_mode", "auto");
                let sx = prop_num(tree, schemas, id, "scroll_horizontal", 0.0);
                let sy = prop_num(tree, schemas, id, "scroll_vertical", 0.0);

                let mut max_w = cw;
                let mut max_h = ch;
                for (cid, min, _, _) in &child_info {
                    let child_w = if h_mode == "disabled" {
                        cw
                    } else {
                        min.0.max(cw)
                    };
                    let child_h = if v_mode == "disabled" {
                        ch
                    } else {
                        min.1.max(ch)
                    };
                    max_w = max_w.max(child_w);
                    max_h = max_h.max(child_h);
                    let clamped_x = sx.clamp(0.0, (child_w - cw).max(0.0));
                    let clamped_y = sy.clamp(0.0, (child_h - ch).max(0.0));
                    set_rect(tree, cid, (-clamped_x, -clamped_y), (child_w, child_h));
                }
                let clamped_x = sx.clamp(0.0, (max_w - cw).max(0.0));
                let clamped_y = sy.clamp(0.0, (max_h - ch).max(0.0));
                if let Some(node) = tree.get_mut(id) {
                    node.props
                        .insert("scroll_horizontal".to_string(), PropValue::Num(clamped_x));
                    node.props
                        .insert("scroll_vertical".to_string(), PropValue::Num(clamped_y));
                }
            }
            _ => {}
        }
    }

    for cid in children {
        layout_node(tree, schemas, &cid, min_sizes);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeDesc, Props};

    fn add_node(
        tree: &mut NodeTree,
        id: &str,
        type_name: &str,
        parent: Option<&str>,
        props: Props,
    ) {
        tree.insert(NodeDesc {
            id: NodeId::from(id),
            name: id.to_string(),
            type_name: type_name.to_string(),
            parent: parent.map(NodeId::from),
            props,
            script: None,
        })
        .unwrap();
    }

    fn pos_size(tree: &NodeTree, id: &str) -> ((f64, f64), (f64, f64)) {
        let n = tree.get(&NodeId::from(id)).unwrap();
        let pos = match n.props.get("position") {
            Some(PropValue::Vec2(x, y)) => (*x, *y),
            _ => (0.0, 0.0),
        };
        let sz = match n.props.get("size") {
            Some(PropValue::Vec2(w, h)) => (*w, *h),
            _ => (0.0, 0.0),
        };
        (pos, sz)
    }

    #[test]
    fn hbox_and_vbox_expand_and_align_children() {
        let schemas = SchemaRegistry::new();
        let mut tree = NodeTree::new();
        let mut hbox_p = Props::default();
        hbox_p.insert("size", PropValue::Vec2(300.0, 50.0));
        hbox_p.insert("spacing", PropValue::Num(10.0));
        add_node(&mut tree, "hbox", "HBoxContainer", None, hbox_p);

        let mut b1 = Props::default();
        b1.insert("size", PropValue::Vec2(50.0, 30.0));
        add_node(&mut tree, "b1", "Button", Some("hbox"), b1);

        let mut b2 = Props::default();
        b2.insert("size", PropValue::Vec2(50.0, 30.0));
        b2.insert(
            "size_flags_horizontal",
            PropValue::Str("expand_fill".into()),
        );
        add_node(&mut tree, "b2", "Button", Some("hbox"), b2);

        layout_containers(&mut tree, &schemas);

        assert_eq!(pos_size(&tree, "b1"), ((0.0, 0.0), (50.0, 50.0)));
        assert_eq!(pos_size(&tree, "b2"), ((60.0, 0.0), (240.0, 50.0)));
    }

    #[test]
    fn margin_center_and_grid_containers_layout_children() {
        let schemas = SchemaRegistry::new();
        let mut tree = NodeTree::new();
        let mut margin_p = Props::default();
        margin_p.insert("size", PropValue::Vec2(220.0, 140.0));
        margin_p.insert("margin_left", PropValue::Num(10.0));
        margin_p.insert("margin_right", PropValue::Num(10.0));
        margin_p.insert("margin_top", PropValue::Num(20.0));
        margin_p.insert("margin_bottom", PropValue::Num(20.0));
        add_node(&mut tree, "margin", "MarginContainer", None, margin_p);

        let mut grid_p = Props::default();
        grid_p.insert("columns", PropValue::Int(2));
        grid_p.insert("h_separation", PropValue::Num(10.0));
        grid_p.insert("v_separation", PropValue::Num(10.0));
        add_node(&mut tree, "grid", "GridContainer", Some("margin"), grid_p);

        for i in 0..3 {
            let mut p = Props::default();
            p.insert("custom_minimum_size", PropValue::Vec2(40.0, 20.0));
            add_node(&mut tree, &format!("c{i}"), "Button", Some("grid"), p);
        }

        layout_containers(&mut tree, &schemas);
        assert_eq!(pos_size(&tree, "grid"), ((10.0, 20.0), (200.0, 100.0)));
        assert_eq!(pos_size(&tree, "c0"), ((0.0, 0.0), (40.0, 20.0)));
        assert_eq!(pos_size(&tree, "c1"), ((50.0, 0.0), (40.0, 20.0)));
        assert_eq!(pos_size(&tree, "c2"), ((0.0, 30.0), (40.0, 20.0)));
    }

    #[test]
    fn flow_and_scroll_and_center_containers_work() {
        let schemas = SchemaRegistry::new();
        let mut tree = NodeTree::new();
        let mut flow_p = Props::default();
        flow_p.insert("size", PropValue::Vec2(100.0, 80.0));
        flow_p.insert("h_separation", PropValue::Num(10.0));
        flow_p.insert("v_separation", PropValue::Num(5.0));
        add_node(&mut tree, "hflow", "HFlowContainer", None, flow_p);

        for i in 0..3 {
            let mut p = Props::default();
            p.insert("custom_minimum_size", PropValue::Vec2(45.0, 20.0));
            add_node(&mut tree, &format!("f{i}"), "Button", Some("hflow"), p);
        }

        layout_containers(&mut tree, &schemas);
        // f0 (45) + 10 + f1 (45) = 100 -> fits row 0; f2 wraps to row 1 at y = 25
        assert_eq!(pos_size(&tree, "f0"), ((0.0, 0.0), (45.0, 20.0)));
        assert_eq!(pos_size(&tree, "f1"), ((55.0, 0.0), (45.0, 20.0)));
        assert_eq!(pos_size(&tree, "f2"), ((0.0, 25.0), (45.0, 20.0)));

        // ScrollContainer clamps scroll offset and shifts child negatively
        let mut scroll_tree = NodeTree::new();
        let mut sp = Props::default();
        sp.insert("size", PropValue::Vec2(100.0, 100.0));
        sp.insert("scroll_vertical", PropValue::Num(999.0));
        add_node(&mut scroll_tree, "scroll", "ScrollContainer", None, sp);
        let mut child_p = Props::default();
        child_p.insert("custom_minimum_size", PropValue::Vec2(100.0, 250.0));
        add_node(&mut scroll_tree, "inner", "Button", Some("scroll"), child_p);
        layout_containers(&mut scroll_tree, &schemas);
        assert_eq!(
            pos_size(&scroll_tree, "inner"),
            ((0.0, -150.0), (100.0, 250.0))
        );
    }
}
