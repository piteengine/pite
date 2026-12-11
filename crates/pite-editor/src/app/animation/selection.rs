// SPDX-License-Identifier: MIT OR Apache-2.0
//! Synchronise the animation editor with the currently selected node.

use pite_core::{NodeId, PropValue};

use super::super::dock::{DockSlot, DockTab};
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

        // Auto-switch bottom dock to the Animation tab when an AnimationPlayer is selected.
        let bottom_idx = DockSlot::Bottom.index();
        if let Some(tab_pos) = self.dock_layout.slots[bottom_idx]
            .iter()
            .position(|t| *t == DockTab::Animation)
        {
            self.dock_layout.active[bottom_idx] = tab_pos;
            self.dock_layout.bottom_collapsed = false;
        }

        if let Some(res) = lib_path {
            if let Some(fs_path) = self.resolve_res_path(&res) {
                match std::fs::read_to_string(&fs_path) {
                    Ok(text) => match pite_anim::load_library(&text) {
                        Ok(lib) => {
                            let clip = if !current_animation.is_empty()
                                && lib.clips.contains_key(&current_animation)
                            {
                                current_animation
                            } else {
                                lib.clips.keys().next().cloned().unwrap_or_default()
                            };
                            self.anim_editor.selected_clip = clip;
                            self.anim_editor.library = Some(lib);
                        }
                        Err(e) => {
                            self.log(format!("failed to parse {res}: {e}"));
                            self.anim_editor.library = None;
                        }
                    },
                    Err(e) => {
                        self.log(format!("failed to read {res}: {e}"));
                        self.anim_editor.library = None;
                    }
                }
            }
        } else {
            self.anim_editor.library = None;
            self.anim_editor.selected_clip.clear();
        }
    }

    fn extract_current_animation(
        &mut self,
        selected_node: &String,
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
