// SPDX-License-Identifier: MIT OR Apache-2.0
//! Undo-friendly library commits and keyframe insertion from the inspector.

use pite_anim::AnimatedValue;
use pite_core::PropValue;

use super::super::undo::UndoCommand;
use super::super::EditorApp;

impl EditorApp {
    pub(super) fn commit_anim_library_edit(
        &mut self,
        before: pite_anim::AnimationLibrary,
        after: pite_anim::AnimationLibrary,
    ) {
        let Some(res_path) = self.anim_editor.library_res_path.clone() else {
            self.anim_editor.library = Some(after);
            self.anim_editor.dirty = true;
            return;
        };
        self.anim_editor.library = Some(after.clone());
        self.anim_editor.dirty = true;
        self.undo_history.push(UndoCommand::AnimLibrary {
            res_path,
            before,
            after,
        });
    }

    pub(crate) fn insert_keyframe_from_inspector(
        &mut self,
        node_id: &str,
        prop_key: &str,
        value: PropValue,
    ) {
        let Some(lib) = self.anim_editor.library.clone() else {
            return;
        };
        if self.anim_editor.selected_clip.is_empty() {
            return;
        }
        let mut after = lib.clone();
        let Some(clip) = after.clips.get_mut(&self.anim_editor.selected_clip) else {
            return;
        };
        let t = self.anim_editor.playhead;
        let anim_val = AnimatedValue::from_prop(&value);
        if let Some(track) = clip.tracks.iter_mut().find(|tr| match tr {
            pite_anim::Track::Property { target, .. } => {
                target.node == node_id && target.property == prop_key && target.channel.is_none()
            }
            _ => false,
        }) {
            if let pite_anim::Track::Property { keyframes, .. } = track {
                if let Some(existing) = keyframes.iter_mut().find(|k| (k.time - t).abs() < 1e-4) {
                    existing.value = anim_val;
                } else {
                    keyframes.push(pite_anim::PropertyKeyframe {
                        time: t,
                        value: anim_val,
                    });
                    keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                }
            }
        } else {
            clip.tracks.push(pite_anim::Track::Property {
                target: pite_anim::TrackTarget::parse(node_id, prop_key),
                interpolation: pite_anim::Interpolation::Linear,
                update_mode: pite_anim::UpdateMode::Continuous,
                keyframes: vec![pite_anim::PropertyKeyframe {
                    time: t,
                    value: anim_val,
                }],
            });
        }
        self.commit_anim_library_edit(lib, after);
    }
}
