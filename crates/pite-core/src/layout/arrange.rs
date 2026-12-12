// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;

use crate::{NodeId, NodeTree, PropValue, SchemaRegistry};

use super::{
    control_children, fit_axis, flow_rows, is_container, prop_bool, prop_int, prop_num, prop_str,
    prop_vec2, set_rect, Alignment, SizeFlag,
};
pub(super) fn layout_node(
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
