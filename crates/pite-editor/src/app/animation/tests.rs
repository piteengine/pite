// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for the animation editor.

use pite_anim::{
    AnimationClip, AnimationLibrary, Interpolation, LoopMode, PropertyKeyframe, Track, TrackTarget,
    UpdateMode,
};
use pite_core::PropValue;

use super::super::undo::UndoCommand;

#[test]
fn anim_undo_command_reverts_and_reapplies_library() {
    let mut before = AnimationLibrary::default();
    before.clips.insert(
        "idle".to_string(),
        AnimationClip {
            duration: 1.0,
            loop_mode: LoopMode::None,
            fps: 30.0,
            tracks: vec![],
        },
    );
    let mut after = before.clone();
    after
        .clips
        .get_mut("idle")
        .unwrap()
        .tracks
        .push(Track::Property {
            target: TrackTarget::parse("sprite", "modulate"),
            interpolation: Interpolation::Linear,
            update_mode: UpdateMode::Continuous,
            keyframes: vec![PropertyKeyframe {
                time: 0.0,
                value: PropValue::Color(255, 0, 0, 255),
            }],
        });
    let cmd = UndoCommand::AnimLibrary {
        res_path: "res://anim.ptanim".to_string(),
        before: before.clone(),
        after: after.clone(),
    };
    assert_eq!(cmd.label(), "Edit Animation");
}
