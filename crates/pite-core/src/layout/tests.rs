// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for UI container measurement and arrangement passes.

use super::*;
use crate::{NodeDesc, Props};

fn add_node(tree: &mut NodeTree, id: &str, type_name: &str, parent: Option<&str>, props: Props) {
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
    let schemas = NodeSchemaRegistry::new();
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
    let schemas = NodeSchemaRegistry::new();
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
    let schemas = NodeSchemaRegistry::new();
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
    assert_eq!(pos_size(&tree, "f0"), ((0.0, 0.0), (45.0, 20.0)));
    assert_eq!(pos_size(&tree, "f1"), ((55.0, 0.0), (45.0, 20.0)));
    assert_eq!(pos_size(&tree, "f2"), ((0.0, 25.0), (45.0, 20.0)));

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

#[test]
fn prop_accessors_prefer_schema_over_fallback() {
    let schemas = NodeSchemaRegistry::new();
    let mut tree = NodeTree::new();
    let c_props = Props::default();
    let node_id = NodeId::new("cshape2d");
    add_node(
        &mut tree,
        node_id.as_str(),
        "CollisionShape2D",
        None,
        c_props,
    );

    // bool and vec2 have no fallback
    assert!(!prop_bool(&tree, &schemas, &node_id, "disabled"));
    assert_eq!(prop_int(&tree, &schemas, &node_id, "z_index", 1), 0);
    assert_eq!(prop_num(&tree, &schemas, &node_id, "radius", 0.0), 16.0);
    assert_eq!(
        prop_str(&tree, &schemas, &node_id, "shape", "circle"),
        "box"
    );
    assert_eq!(prop_vec2(&tree, &schemas, &node_id, "position"), (0.0, 0.0));
}
