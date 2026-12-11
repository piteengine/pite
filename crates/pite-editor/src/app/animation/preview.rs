// SPDX-License-Identifier: MIT OR Apache-2.0
//! Non-destructive preview of the animation timeline.

use pite_anim::{AnimatedValue, AnimationPlayerState, ScalarSubChannel};
use pite_core::{NodeId, PropValue};

use super::super::EditorApp;

impl EditorApp {
    pub(crate) fn apply_anim_preview(&mut self) {
        let Some(lib) = self.anim_editor.library.as_ref() else {
            return;
        };
        if self.anim_editor.selected_clip.is_empty() {
            return;
        }
        let updates = AnimationPlayerState::eval_at(
            lib,
            &self.anim_editor.selected_clip,
            self.anim_editor.playhead,
        );
        if updates.is_empty() {
            return;
        }
        let snapshot = &mut self.anim_editor.preview_snapshot;
        self.session.host().with_tree_mut(|tree| {
            for upd in &updates {
                let nid = NodeId::new(&upd.target.node);
                let Some(node) = tree.get_mut(&nid) else {
                    continue;
                };
                let key = (upd.target.node.clone(), upd.target.property.clone());
                if let std::collections::hash_map::Entry::Vacant(e) = snapshot.entry(key) {
                    if let Some(orig) = node.props.get(&upd.target.property) {
                        e.insert(orig.clone());
                    }
                }
                match upd.target.channel {
                    None => {
                        node.props
                            .insert(upd.target.property.clone(), upd.value.to_prop());
                    }
                    Some(ch) => {
                        let AnimatedValue::Num(v) = upd.value else {
                            continue;
                        };
                        if let Some(existing) = node.props.0.get_mut(&upd.target.property) {
                            match (existing, ch) {
                                (PropValue::Vec2(x, _), ScalarSubChannel::X) => *x = v,
                                (PropValue::Vec2(_, y), ScalarSubChannel::Y) => *y = v,
                                (PropValue::Color(r, _, _, _), ScalarSubChannel::R) => {
                                    *r = v.clamp(0.0, 255.0).round() as u8
                                }
                                (PropValue::Color(_, g, _, _), ScalarSubChannel::G) => {
                                    *g = v.clamp(0.0, 255.0).round() as u8
                                }
                                (PropValue::Color(_, _, b, _), ScalarSubChannel::B) => {
                                    *b = v.clamp(0.0, 255.0).round() as u8
                                }
                                (PropValue::Color(_, _, _, a), ScalarSubChannel::A) => {
                                    *a = v.clamp(0.0, 255.0).round() as u8
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        });
        self.viewport_dirty = true;
    }

    pub(crate) fn restore_anim_preview(&mut self) {
        if self.anim_editor.preview_snapshot.is_empty() {
            return;
        }
        let snap = std::mem::take(&mut self.anim_editor.preview_snapshot);
        self.session.host().with_tree_mut(|tree| {
            for ((node_id, prop), val) in snap {
                if let Some(node) = tree.get_mut(&NodeId::new(&node_id)) {
                    node.props.insert(prop, val);
                }
            }
        });
        self.anim_editor.preview_playing = false;
        self.viewport_dirty = true;
    }
}
