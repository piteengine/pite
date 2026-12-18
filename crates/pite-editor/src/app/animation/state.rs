// SPDX-License-Identifier: MIT OR Apache-2.0
//! Editor state shared across the animation timeline UI.

use std::collections::HashMap;

use pite_anim::AnimationLibrary;
use pite_core::PropValue;

use super::super::animation_curve::BezierCurveView;

/// State backing the AnimationPlayer timeline editor.
#[derive(Clone, Debug)]
pub(crate) struct AnimEditorState {
    pub(crate) player_node: Option<String>,
    pub(crate) library_res_path: Option<String>,
    pub(crate) library: Option<AnimationLibrary>,
    pub(crate) dirty: bool,
    pub(crate) selected_clip: String,
    pub(crate) playhead: f64,
    pub(crate) preview_playing: bool,
    pub(crate) preview_snapshot: HashMap<(String, String), PropValue>,
    pub(crate) track_col_w: f32,
    pub(crate) zoom_px_per_sec: f32,
    pub(crate) pan_time: f64,
    pub(crate) snap_fps: bool,
    pub(crate) selected_track: Option<usize>,
    pub(crate) selected_keyframe: Option<usize>,
    pub(crate) rename_clip_buf: Option<String>,
    pub(crate) add_track_open: bool,
    pub(crate) add_track_kind: AddTrackKind,
    pub(crate) add_track_node: String,
    pub(crate) add_track_prop: String,
    pub(crate) curve_view: BezierCurveView,
    pub(crate) dragging_keyframe: Option<(usize, usize, AnimationLibrary)>,
    pub(crate) copied_keyframe: Option<CopiedKeyframe>,
    pub(crate) new_arg_str: String,
}

/// A keyframe copied to the internal clipboard.
#[derive(Clone, Debug)]
pub(crate) enum CopiedKeyframe {
    Property(pite_anim::PropertyKeyframe),
    Bezier(pite_anim::BezierKeyframe),
    Method(pite_anim::MethodKeyframe),
}

/// Kinds of tracks that can be inserted through the "Add track" row.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum AddTrackKind {
    #[default]
    Property,
    Bezier,
    Method,
}

impl Default for AnimEditorState {
    fn default() -> Self {
        Self {
            player_node: None,
            library_res_path: None,
            library: None,
            dirty: false,
            selected_clip: String::new(),
            playhead: 0.0,
            preview_playing: false,
            preview_snapshot: HashMap::new(),
            track_col_w: 210.0,
            zoom_px_per_sec: 160.0,
            pan_time: 0.0,
            snap_fps: true,
            selected_track: None,
            selected_keyframe: None,
            rename_clip_buf: None,
            add_track_open: false,
            add_track_kind: AddTrackKind::Property,
            add_track_node: String::new(),
            add_track_prop: String::new(),
            curve_view: BezierCurveView::default(),
            dragging_keyframe: None,
            copied_keyframe: None,
            new_arg_str: String::new(),
        }
    }
}

impl AnimEditorState {
    pub fn change_library(&mut self, lib: AnimationLibrary, path: String) {
        self.selected_clip = lib.first_clip_name();
        self.library = Some(lib);
        self.library_res_path = Some(path);
        self.dirty = false;
        self.playhead = 0.0;
        self.preview_playing = false;
        self.selected_track = None;
        self.selected_keyframe = None;
    }
}
