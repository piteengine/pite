// SPDX-License-Identifier: MIT OR Apache-2.0
//! Loading, saving, and resolving `.ptanim` library files.

use std::path::PathBuf;

use pite_anim::{AnimationClip, AnimationLibrary, LoopMode};
use pite_core::PropValue;

use super::super::dock::DockTab;
use super::super::EditorApp;

impl EditorApp {
    pub(crate) fn open_anim_library_file(&mut self, fs_path: PathBuf, res_path: String) {
        self.restore_anim_preview();
        let Some(lib) = self.load_library_from_disk(&fs_path, &res_path) else {
            return;
        };
        self.anim_editor.change_library(lib, res_path);
        self.focus_animation_tab();
    }

    pub(super) fn load_library_from_disk(
        &mut self,
        fs_path: &std::path::Path,
        res_path: &str,
    ) -> Option<AnimationLibrary> {
        let text = std::fs::read_to_string(fs_path)
            .inspect_err(|e| self.log(format!("failed to read {res_path}: {e}")))
            .ok()?;
        pite_anim::load_library(&text)
            .inspect_err(|e| self.log(format!("failed to parse {res_path}: {e}")))
            .ok()
    }

    pub(super) fn focus_animation_tab(&mut self) {
        self.dock_layout.activate_tab(&DockTab::Animation);
    }

    pub(crate) fn save_anim_library(&mut self) {
        let (Some(res_path), Some(lib)) = (
            self.anim_editor.library_res_path.as_deref(),
            self.anim_editor.library.as_ref(),
        ) else {
            return;
        };
        let Some(fs_path) = self.resolve_res(res_path) else {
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
        let Some(res_path) = pite_core::path_to_res_uri(&dir, &path) else {
            self.log(format!(
                "{} is not inside project directory",
                path.display()
            ));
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
                self.anim_editor.change_library(lib, res_path);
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
        let Some(res_path) = pite_core::path_to_res_uri(&dir, &path) else {
            self.log(format!(
                "{} is not inside project directory",
                path.display()
            ));
            return;
        };
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(lib) = pite_anim::load_library(&text) {
                self.assign_library_to_selected_player(&res_path);
                self.anim_editor.change_library(lib, res_path);
            }
        }
    }

    fn assign_library_to_selected_player(&mut self, res: &str) {
        self.with_selected_node_mut(|node| {
            if node.type_name == "AnimationPlayer" {
                node.props
                    .insert("library".to_string(), PropValue::Str(res.to_string()));
            }
        });
    }
}
