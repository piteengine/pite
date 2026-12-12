// SPDX-License-Identifier: MIT OR Apache-2.0
//! Computes minimum sizes bottom-up during the UI layout measurement pass.

use std::collections::HashMap;

use crate::{NodeId, NodeTree, SchemaRegistry};

use super::{control_children, flow_rows, is_container, prop_int, prop_num, prop_vec2};
pub(super) fn compute_min_sizes(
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
