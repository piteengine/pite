// SPDX-License-Identifier: MIT OR Apache-2.0
//! Computes 2D transforms and global node positions across the scene tree.

use std::collections::{HashMap, HashSet};

use crate::{NodeId, NodeTree, PropValue};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

/// Returns the inherited global `(position, rotation)` of `id` in world space.
pub fn global_transform(tree: &NodeTree, id: &NodeId) -> ((f64, f64), f64) {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = tree.get(id);
    while let Some(node) = cursor {
        if !visited.insert(node.id.clone()) {
            break;
        }
        chain.push(node);
        cursor = node.parent.as_ref().and_then(|p| tree.get(p));
    }

    let (mut gx, mut gy) = (0.0_f64, 0.0_f64);
    let mut grot = 0.0_f64;
    for node in chain.into_iter().rev() {
        let (lx, ly) = match node.props.get("position") {
            Some(PropValue::Vec2(px, py)) => (*px, *py),
            _ => (0.0, 0.0),
        };
        let lrot = match node.props.get("rotation") {
            Some(PropValue::Num(r)) => *r,
            _ => 0.0,
        };
        let (s, c) = grot.sin_cos();
        gx += lx * c - ly * s;
        gy += lx * s + ly * c;
        grot += lrot;
    }
    ((gx, gy), grot)
}

pub fn global_position(tree: &NodeTree, id: &NodeId) -> (f64, f64) {
    global_transform(tree, id).0
}

pub fn global_rotation(tree: &NodeTree, id: &NodeId) -> f64 {
    global_transform(tree, id).1
}

/// Computes inherited global `(position, rotation)` for every node in `tree`.
pub fn global_transforms(tree: &NodeTree) -> HashMap<NodeId, ((f64, f64), f64)> {
    fn resolve(
        tree: &NodeTree,
        id: &NodeId,
        cache: &mut HashMap<NodeId, ((f64, f64), f64)>,
        visiting: &mut HashSet<NodeId>,
    ) -> ((f64, f64), f64) {
        if let Some(&xf) = cache.get(id) {
            return xf;
        }
        if !visiting.insert(id.clone()) {
            return ((0.0, 0.0), 0.0);
        }
        let xf = match tree.get(id) {
            Some(node) => {
                let (lx, ly) = match node.props.get("position") {
                    Some(PropValue::Vec2(px, py)) => (*px, *py),
                    _ => (0.0, 0.0),
                };
                let lrot = match node.props.get("rotation") {
                    Some(PropValue::Num(r)) => *r,
                    _ => 0.0,
                };
                let ((px, py), prot) = match node.parent.as_ref() {
                    Some(parent) => resolve(tree, parent, cache, visiting),
                    None => ((0.0, 0.0), 0.0),
                };
                let (s, c) = prot.sin_cos();
                ((px + lx * c - ly * s, py + lx * s + ly * c), prot + lrot)
            }
            None => ((0.0, 0.0), 0.0),
        };
        visiting.remove(id);
        cache.insert(id.clone(), xf);
        xf
    }

    let mut cache = HashMap::with_capacity(tree.len());
    let mut visiting = HashSet::new();
    for node in tree.iter() {
        resolve(tree, &node.id, &mut cache, &mut visiting);
    }
    cache
}

pub fn global_positions(tree: &NodeTree) -> HashMap<NodeId, (f64, f64)> {
    global_transforms(tree)
        .into_iter()
        .map(|(id, (pos, _))| (id, pos))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeDesc, NodeId, NodeTree, PropValue, Props};

    fn placed(id: &str, parent: Option<&str>, pos: Option<(f64, f64)>) -> NodeDesc {
        let mut d = NodeDesc::new(NodeId::from(id.to_string()), "Node2D");
        d.name = id.to_string();
        d.parent = parent.map(|p| NodeId::from(p.to_string()));
        let mut props = Props::default();
        if let Some((x, y)) = pos {
            props.insert("position", PropValue::Vec2(x, y));
        }
        d.props = props;
        d
    }

    #[test]
    fn child_follows_moving_parent() {
        let mut tree = NodeTree::new();
        tree.insert(placed("root", None, Some((10.0, 0.0))))
            .unwrap();
        tree.insert(placed("child", Some("root"), Some((5.0, 0.0))))
            .unwrap();
        tree.insert(placed("grand", Some("child"), None)).unwrap();
        assert_eq!(
            global_position(&tree, &NodeId::from("grand".to_string())),
            (15.0, 0.0)
        );
        let root_id = NodeId::from("root".to_string());
        tree.get_mut(&root_id)
            .unwrap()
            .props
            .insert("position", PropValue::Vec2(100.0, 0.0));
        assert_eq!(
            global_position(&tree, &NodeId::from("grand".to_string())),
            (105.0, 0.0)
        );
    }

    #[test]
    fn child_inherits_parent_rotation_and_orbits() {
        let mut tree = NodeTree::new();
        let mut root = placed("root", None, Some((10.0, 0.0)));
        root.props.insert("rotation", PropValue::Num(15.0));
        tree.insert(root).unwrap();

        let mut child = placed("child", Some("root"), Some((5.0, 0.0)));
        child.props.insert("rotation", PropValue::Num(15.0));
        tree.insert(child).unwrap();

        let cid = NodeId::from("child".to_string());
        assert!((global_rotation(&tree, &cid) - 30.0).abs() < 1e-9);

        // Also verify 90-degree parent rotation orbits child offset cleanly.
        let root_id = NodeId::from("root".to_string());
        tree.get_mut(&root_id)
            .unwrap()
            .props
            .insert("rotation", PropValue::Num(std::f64::consts::FRAC_PI_2));
        let (gx, gy) = global_position(&tree, &cid);
        assert!((gx - 10.0).abs() < 1e-9);
        assert!((gy - 5.0).abs() < 1e-9);
        let xfs = global_transforms(&tree);
        let ((tx, ty), trot) = xfs[&cid];
        assert!((tx - 10.0).abs() < 1e-9);
        assert!((ty - 5.0).abs() < 1e-9);
        assert!((trot - (std::f64::consts::FRAC_PI_2 + 15.0)).abs() < 1e-9);
    }
}
