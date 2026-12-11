// SPDX-License-Identifier: MIT OR Apache-2.0
//! Loading, saving, and resolving `.ptanim` library files.

use std::path::PathBuf;

use pite_anim::{AnimationClip, AnimationLibrary, LoopMode};
use pite_core::{NodeId, PropValue};

use super::super::dock::{DockSlot, DockTab};
use super::super::EditorApp;

impl EditorApp {
    pub(crate) fn open_anim_library_file(&mut self, fs_path: PathBuf, res_path: String) {
        self.restore_anim_preview();
        let Some(lib) = self.load_library_from_disk(&fs_path, &res_path) else {
            return;
        };
        self.anim_editor.selected_clip = lib.clips.keys().next().cloned().unwrap_or_default();
        self.anim_editor.library = Some(lib);
        self.anim_editor.library_res_path = Some(res_path);
        self.anim_editor.dirty = false;
        self.anim_editor.playhead = 0.0;
        self.anim_editor.preview_playing = false;
        self.anim_editor.selected_track = None;
        self.anim_editor.selected_keyframe = None;
        self.focus_animation_tab();
    }

    pub(super) fn load_library_from_disk(
        &mut self,
        fs_path: &std::path::Path,
        res_path: &str,
    ) -> Option<AnimationLibrary> {
        let text = match std::fs::read_to_string(fs_path) {
            Ok(t) => t,
            Err(e) => {
                self.log(format!("failed to read {res_path}: {e}"));
                return None;
            }
        };
        match pite_anim::load_library(&text) {
            Ok(lib) => Some(lib),
            Err(e) => {
                self.log(format!("failed to parse {res_path}: {e}"));
                None
            }
        }
    }

    pub(super) fn focus_animation_tab(&mut self) {
        let bottom_idx = DockSlot::Bottom.index();
        if let Some(tab_pos) = self.dock_layout.slots[bottom_idx]
            .iter()
            .position(|t| *t == DockTab::Animation)
        {
            self.dock_layout.active[bottom_idx] = tab_pos;
            self.dock_layout.bottom_collapsed = false;
        }
    }

    pub(super) fn resolve_res_path(&self, res: &str) -> Option<PathBuf> {
        let rel = res.strip_prefix("res://").unwrap_or(res);
        self.project_dir.as_ref().map(|dir| dir.join(rel))
    }

    pub(crate) fn save_anim_library(&mut self) {
        let (Some(res_path), Some(lib)) = (
            self.anim_editor.library_res_path.as_deref(),
            self.anim_editor.library.as_ref(),
        ) else {
            return;
        };
        let Some(fs_path) = self.resolve_res_path(res_path) else {
            return;
        };
        match pite_anim::save_library(lib) {
            Ok(toml_str) => {
                if let Some(parent) = fs_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = std::fs::write(&fs_path, toml_str) {
                    self.log(format!("failed to save {res_path}: {e}"));
                } else {
                    self.anim_editor.dirty = false;
                    self.log(format!("saved animation library {res_path}"));
                }
            }
            Err(e) => self.log(format!("failed to serialize {res_path}: {e}")),
        }
    }

    pub(super) fn new_anim_library_dialog(&mut self) {
        let Some(dir) = self.project_dir.clone() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_directory(&dir)
            .add_filter("Pite Animation Library", &["ptanim"])
            .set_file_name("animations.ptanim")
            .save_file()
        else {
            return;
        };
        let mut lib = AnimationLibrary::default();
        lib.clips.insert(
            "idle".to_string(),
            AnimationClip {
                duration: 1.0,
                loop_mode: LoopMode::None,
                fps: 30.0,
                tracks: Vec::new(),
            },
        );
        if let Ok(text) = pite_anim::save_library(&lib) {
            if std::fs::write(&path, text).is_ok() {
                if let Ok(rel) = path.strip_prefix(&dir) {
                    let res = format!("res://{}", rel.to_string_lossy().replace('\\', "/"));
                    self.assign_library_to_selected_player(&res);
                    self.anim_editor.library_res_path = Some(res);
                }
                self.anim_editor.library = Some(lib);
                self.anim_editor.selected_clip = "idle".to_string();
                self.anim_editor.dirty = false;
            }
        }
    }

    pub(super) fn load_anim_library_dialog(&mut self) {
        let Some(dir) = self.project_dir.clone() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_directory(&dir)
            .add_filter("Pite Animation Library", &["ptanim"])
            .pick_file()
        else {
            return;
        };
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(lib) = pite_anim::load_library(&text) {
                if let Ok(rel) = path.strip_prefix(&dir) {
                    let res = format!("res://{}", rel.to_string_lossy().replace('\\', "/"));
                    self.assign_library_to_selected_player(&res);
                    self.anim_editor.library_res_path = Some(res);
                }
                self.anim_editor.selected_clip =
                    lib.clips.keys().next().cloned().unwrap_or_default();
                self.anim_editor.library = Some(lib);
                self.anim_editor.dirty = false;
            }
        }
    }

    fn assign_library_to_selected_player(&mut self, res: &str) {
        let Some(sel) = self.selected.clone() else {
            return;
        };
        self.session.host().with_tree_mut(|tree| {
            if let Some(node) = tree.get_mut(&NodeId::new(&sel)) {
                if node.type_name == "AnimationPlayer" {
                    node.props
                        .insert("library".to_string(), PropValue::Str(res.to_string()));
                }
            }
        });
    }
}
