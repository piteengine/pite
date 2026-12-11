// SPDX-License-Identifier: MIT OR Apache-2.0
//! Synchronise the animation editor with the currently selected node.

use pite_core::{NodeId, PropValue};

use super::super::EditorApp;

impl EditorApp {
    pub(crate) fn sync_anim_editor_for_selection(&mut self) {
        let Some(selected_node) = self.selected.clone() else {
            return;
        };

        let Some((lib_path, current_animation)) = self.extract_current_animation(&selected_node)
        else {
            return;
        };

        let needs_reload = self.anim_editor.player_node.as_deref() != Some(&selected_node)
            || self.anim_editor.library_res_path != lib_path;
        if !needs_reload {
            return;
        }

        self.restore_anim_preview();
        self.anim_editor.player_node = Some(selected_node);
        self.anim_editor.library_res_path = lib_path.clone();
        self.anim_editor.dirty = false;
        self.anim_editor.playhead = 0.0;
        self.anim_editor.preview_playing = false;
        self.anim_editor.selected_track = None;
        self.anim_editor.selected_keyframe = None;
        self.focus_animation_tab();

        let loaded = lib_path
            .as_deref()
            .and_then(|res| self.resolve_res_path(res).map(|p| (res, p)))
            .and_then(|(res, fs_path)| self.load_library_from_disk(&fs_path, res));

        if let Some(lib) = loaded {
            self.anim_editor.selected_clip =
                if !current_animation.is_empty() && lib.clips.contains_key(&current_animation) {
                    current_animation
                } else {
                    lib.clips.keys().next().cloned().unwrap_or_default()
                };
            self.anim_editor.library = Some(lib);
        } else {
            self.anim_editor.library = None;
            if lib_path.is_none() {
                self.anim_editor.selected_clip.clear();
            }
        }
    }

    fn extract_current_animation(
        &mut self,
        selected_node: &str,
    ) -> Option<(Option<String>, String)> {
        self.session.host().with_tree(|tree| {
            let n = tree.get(&NodeId::new(selected_node))?;
            if n.type_name != "AnimationPlayer" {
                return None;
            }
            let lib_path = match n.props.get("library") {
                Some(PropValue::Str(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            };
            let cur_anim = match n.props.get("current_animation") {
                Some(PropValue::Str(s)) => s.clone(),
                _ => String::new(),
            };
            Some((lib_path, cur_anim))
        })
    }
}
