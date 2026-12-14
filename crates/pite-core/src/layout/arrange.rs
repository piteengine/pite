// SPDX-License-Identifier: MIT OR Apache-2.0
//! Positions and sizes container children during the UI layout arrangement pass.

use std::collections::HashMap;

use crate::{NodeId, NodeSchemaRegistry, NodeTree, PropValue};

use super::{
    control_children, fit_axis, flow_rows, is_container, prop_bool, prop_int, prop_num, prop_str,
    prop_vec2, set_rect, Alignment, SizeFlag,
};

struct ChildInfo {
    id: NodeId,
    min: (f64, f64),
    fh: SizeFlag,
    fv: SizeFlag,
}

impl ChildInfo {
    fn main_min(&self, horizontal: bool) -> f64 {
        if horizontal {
            self.min.0
        } else {
            self.min.1
        }
    }

    fn cross_min(&self, horizontal: bool) -> f64 {
        if horizontal {
            self.min.1
        } else {
            self.min.0
        }
    }

    fn main_flag(&self, horizontal: bool) -> SizeFlag {
        if horizontal {
            self.fh
        } else {
            self.fv
        }
    }

    fn cross_flag(&self, horizontal: bool) -> SizeFlag {
        if horizontal {
            self.fv
        } else {
            self.fh
        }
    }
}

pub(super) fn layout_node(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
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

    let container_size = resolve_container_size(tree, schemas, id, min_sizes);
    if !children.is_empty() {
        let child_info = collect_child_info(tree, schemas, &children, min_sizes);
        match type_name.as_str() {
            "HBoxContainer" => arrange_box(tree, schemas, id, &child_info, container_size, true),
            "VBoxContainer" => arrange_box(tree, schemas, id, &child_info, container_size, false),
            "CenterContainer" => arrange_center(tree, schemas, id, &child_info, container_size),
            "MarginContainer" => arrange_margin(tree, schemas, id, &child_info, container_size),
            "GridContainer" => arrange_grid(tree, schemas, id, &child_info, container_size),
            "HFlowContainer" => arrange_flow(tree, schemas, id, &child_info, container_size, true),
            "VFlowContainer" => arrange_flow(tree, schemas, id, &child_info, container_size, false),
            "ScrollContainer" => arrange_scroll(tree, schemas, id, &child_info, container_size),
            _ => {}
        }
    }

    for cid in children {
        layout_node(tree, schemas, &cid, min_sizes);
    }
}

fn resolve_container_size(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    min_sizes: &HashMap<NodeId, (f64, f64)>,
) -> (f64, f64) {
    let raw = prop_vec2(tree, schemas, id, "size");
    let min_self = min_sizes.get(id).copied().unwrap_or((0.0, 0.0));
    let size = (raw.0.max(min_self.0), raw.1.max(min_self.1));
    if let Some(node) = tree.get_mut(id) {
        node.props
            .insert("size".to_string(), PropValue::Vec2(size.0, size.1));
    }
    size
}

fn collect_child_info(
    tree: &NodeTree,
    schemas: &NodeSchemaRegistry,
    children: &[NodeId],
    min_sizes: &HashMap<NodeId, (f64, f64)>,
) -> Vec<ChildInfo> {
    children
        .iter()
        .map(|cid| ChildInfo {
            id: cid.clone(),
            min: min_sizes.get(cid).copied().unwrap_or((0.0, 0.0)),
            fh: SizeFlag::from_str(&prop_str(
                tree,
                schemas,
                cid,
                "size_flags_horizontal",
                "fill",
            )),
            fv: SizeFlag::from_str(&prop_str(tree, schemas, cid, "size_flags_vertical", "fill")),
        })
        .collect()
}

fn total_separation(count: usize, sep: f64) -> f64 {
    if count > 1 {
        sep * (count - 1) as f64
    } else {
        0.0
    }
}

fn align_offset(align: Alignment, extra: f64) -> f64 {
    match align {
        Alignment::Begin => 0.0,
        Alignment::Center => extra * 0.5,
        Alignment::End => extra,
    }
}

fn orient_pair(horizontal: bool, main: f64, cross: f64) -> (f64, f64) {
    if horizontal {
        (main, cross)
    } else {
        (cross, main)
    }
}

fn arrange_box(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    container_size: (f64, f64),
    horizontal: bool,
) {
    let spacing = prop_num(tree, schemas, id, "spacing", 4.0).max(0.0);
    let align = Alignment::from_str(&prop_str(tree, schemas, id, "alignment", "begin"));
    let total_sep = total_separation(child_info.len(), spacing);
    let (main_size, cross_size) = orient_pair(horizontal, container_size.0, container_size.1);

    let min_sum: f64 = child_info.iter().map(|c| c.main_min(horizontal)).sum();
    let expand_count = child_info
        .iter()
        .filter(|c| c.main_flag(horizontal).is_expand())
        .count();
    let extra = (main_size - min_sum - total_sep).max(0.0);
    let per_expand = if expand_count > 0 {
        extra / expand_count as f64
    } else {
        0.0
    };
    let mut cursor = if expand_count == 0 {
        align_offset(align, extra)
    } else {
        0.0
    };

    for child in child_info {
        let mf = child.main_flag(horizontal);
        let cf = child.cross_flag(horizontal);
        let main_min = child.main_min(horizontal);
        let slot = main_min + if mf.is_expand() { per_expand } else { 0.0 };
        let (mp, ms) = fit_axis(cursor, slot, main_min, mf);
        let (cp, cs) = fit_axis(0.0, cross_size, child.cross_min(horizontal), cf);
        set_rect(
            tree,
            &child.id,
            orient_pair(horizontal, mp, cp),
            orient_pair(horizontal, ms, cs),
        );
        cursor += slot + spacing;
    }
}

fn arrange_center(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    (cw, ch): (f64, f64),
) {
    let use_top_left = prop_bool(tree, schemas, id, "use_top_left");
    for child in child_info {
        let pos = if use_top_left {
            (0.0, 0.0)
        } else {
            ((cw - child.min.0) * 0.5, (ch - child.min.1) * 0.5)
        };
        set_rect(tree, &child.id, pos, child.min);
    }
}

fn arrange_margin(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    (cw, ch): (f64, f64),
) {
    let ml = prop_num(tree, schemas, id, "margin_left", 0.0).max(0.0);
    let mt = prop_num(tree, schemas, id, "margin_top", 0.0).max(0.0);
    let mr = prop_num(tree, schemas, id, "margin_right", 0.0).max(0.0);
    let mb = prop_num(tree, schemas, id, "margin_bottom", 0.0).max(0.0);
    let avail_w = (cw - ml - mr).max(0.0);
    let avail_h = (ch - mt - mb).max(0.0);
    for child in child_info {
        let (x, w) = fit_axis(ml, avail_w, child.min.0, child.fh);
        let (y, h) = fit_axis(mt, avail_h, child.min.1, child.fv);
        set_rect(tree, &child.id, (x, y), (w, h));
    }
}

fn arrange_grid(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    (cw, ch): (f64, f64),
) {
    let cols = prop_int(tree, schemas, id, "columns", 1).max(1) as usize;
    let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
    let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
    let rows = child_info.len().div_ceil(cols);

    let mut col_w = vec![0.0f64; cols];
    let mut col_exp = vec![false; cols];
    let mut row_h = vec![0.0f64; rows];
    let mut row_exp = vec![false; rows];
    for (idx, child) in child_info.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        col_w[c] = col_w[c].max(child.min.0);
        row_h[r] = row_h[r].max(child.min.1);
        col_exp[c] |= child.fh.is_expand();
        row_exp[r] |= child.fv.is_expand();
    }

    let col_x = distribute_grid_tracks(&mut col_w, &col_exp, cw, h_sep);
    let row_y = distribute_grid_tracks(&mut row_h, &row_exp, ch, v_sep);

    for (idx, child) in child_info.iter().enumerate() {
        let c = idx % cols;
        let r = idx / cols;
        let (x, w) = fit_axis(col_x[c], col_w[c], child.min.0, child.fh);
        let (y, h) = fit_axis(row_y[r], row_h[r], child.min.1, child.fv);
        set_rect(tree, &child.id, (x, y), (w, h));
    }
}

fn distribute_grid_tracks(
    sizes: &mut [f64],
    expand: &[bool],
    available: f64,
    sep: f64,
) -> Vec<f64> {
    let exp_count = expand.iter().filter(|b| **b).count();
    if exp_count > 0 {
        let total_sep = total_separation(sizes.len(), sep);
        let extra = (available - sizes.iter().sum::<f64>() - total_sep).max(0.0);
        let add = extra / exp_count as f64;
        for (size, exp) in sizes.iter_mut().zip(expand.iter()) {
            if *exp {
                *size += add;
            }
        }
    }
    let mut offsets = vec![0.0f64; sizes.len()];
    for i in 1..sizes.len() {
        offsets[i] = offsets[i - 1] + sizes[i - 1] + sep;
    }
    offsets
}

fn arrange_flow(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    container_size: (f64, f64),
    horizontal: bool,
) {
    let h_sep = prop_num(tree, schemas, id, "h_separation", 4.0).max(0.0);
    let v_sep = prop_num(tree, schemas, id, "v_separation", 4.0).max(0.0);
    let align = Alignment::from_str(&prop_str(tree, schemas, id, "alignment", "begin"));
    let (main_sep, cross_sep) = orient_pair(horizontal, h_sep, v_sep);
    let (main_limit, _) = orient_pair(horizontal, container_size.0, container_size.1);

    let flow_mins: Vec<(f64, f64)> = child_info
        .iter()
        .map(|c| orient_pair(horizontal, c.min.0, c.min.1))
        .collect();
    let (lines, _) = flow_rows(&flow_mins, main_limit, main_sep);

    let mut cross_cursor = 0.0;
    for line in lines {
        let extra = (main_limit - line.main_sum).max(0.0);
        let mut main_cursor = align_offset(align, extra);
        for idx in line.indices {
            let child = &child_info[idx];
            let main_min = child.main_min(horizontal);
            let (mp, ms) = fit_axis(main_cursor, main_min, main_min, child.main_flag(horizontal));
            let (cp, cs) = fit_axis(
                cross_cursor,
                line.cross_max,
                child.cross_min(horizontal),
                child.cross_flag(horizontal),
            );
            set_rect(
                tree,
                &child.id,
                orient_pair(horizontal, mp, cp),
                orient_pair(horizontal, ms, cs),
            );
            main_cursor += main_min + main_sep;
        }
        cross_cursor += line.cross_max + cross_sep;
    }
}

fn arrange_scroll(
    tree: &mut NodeTree,
    schemas: &NodeSchemaRegistry,
    id: &NodeId,
    child_info: &[ChildInfo],
    (cw, ch): (f64, f64),
) {
    let h_mode = prop_str(tree, schemas, id, "horizontal_scroll_mode", "auto");
    let v_mode = prop_str(tree, schemas, id, "vertical_scroll_mode", "auto");
    let sx = prop_num(tree, schemas, id, "scroll_horizontal", 0.0);
    let sy = prop_num(tree, schemas, id, "scroll_vertical", 0.0);

    let mut max_w = cw;
    let mut max_h = ch;
    for child in child_info {
        let child_w = if h_mode == "disabled" {
            cw
        } else {
            child.min.0.max(cw)
        };
        let child_h = if v_mode == "disabled" {
            ch
        } else {
            child.min.1.max(ch)
        };
        max_w = max_w.max(child_w);
        max_h = max_h.max(child_h);
        let clamped_x = sx.clamp(0.0, (child_w - cw).max(0.0));
        let clamped_y = sy.clamp(0.0, (child_h - ch).max(0.0));
        set_rect(
            tree,
            &child.id,
            (-clamped_x, -clamped_y),
            (child_w, child_h),
        );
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
