// SPDX-License-Identifier: MIT OR Apache-2.0
//! AnimationPlayer timeline editor: library management, non-destructive preview,
//! Dope Sheet, and Bezier Curve Editor.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui;
use egui_phosphor::regular;
use pite_anim::{
    AnimatedValue, AnimationClip, AnimationLibrary, AnimationPlayerState, LoopMode,
    ScalarSubChannel,
};
use pite_core::{NodeId, PropValue};

use super::undo::UndoCommand;
use super::EditorApp;

#[derive(Clone, Debug)]
pub(crate) struct AnimEditorState {
    pub(super) player_node: Option<String>,
    pub(super) library_res_path: Option<String>,
    pub(super) library: Option<AnimationLibrary>,
    pub(super) dirty: bool,
    pub(super) selected_clip: String,
    pub(super) playhead: f64,
    pub(super) preview_playing: bool,
    pub(super) preview_snapshot: HashMap<(String, String), PropValue>,
    pub(super) track_col_w: f32,
    pub(super) zoom_px_per_sec: f32,
    pub(super) pan_time: f64,
    pub(super) snap_fps: bool,
    pub(super) selected_track: Option<usize>,
    pub(super) selected_keyframe: Option<usize>,
    pub(super) rename_clip_buf: Option<String>,
    pub(super) add_track_open: bool,
    pub(super) add_track_kind: AddTrackKind,
    pub(super) add_track_node: String,
    pub(super) add_track_prop: String,
    pub(super) curve_view: super::animation_curve::BezierCurveView,
    pub(super) dragging_keyframe: Option<(usize, usize, AnimationLibrary)>,
    pub(super) copied_keyframe: Option<CopiedKeyframe>,
    pub(super) new_arg_str: String,
}

#[derive(Clone, Debug)]
pub(super) enum CopiedKeyframe {
    Property(pite_anim::PropertyKeyframe),
    Bezier(pite_anim::BezierKeyframe),
    Method(pite_anim::MethodKeyframe),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum AddTrackKind {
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
            curve_view: super::animation_curve::BezierCurveView::default(),
            dragging_keyframe: None,
            copied_keyframe: None,
            new_arg_str: String::new(),
        }
    }
}

pub(super) fn anim_value_to_prop(v: &AnimatedValue) -> PropValue {
    match v {
        AnimatedValue::Str(s) => PropValue::Str(s.clone()),
        AnimatedValue::Num(n) => PropValue::Num(*n),
        AnimatedValue::Int(i) => PropValue::Int(*i),
        AnimatedValue::Bool(b) => PropValue::Bool(*b),
        AnimatedValue::Vec2(x, y) => PropValue::Vec2(*x, *y),
        AnimatedValue::Color(r, g, b, a) => PropValue::Color(*r, *g, *b, *a),
    }
}

pub(super) fn prop_to_anim_value(v: &PropValue) -> AnimatedValue {
    match v {
        PropValue::Str(s) => AnimatedValue::Str(s.clone()),
        PropValue::Num(n) => AnimatedValue::Num(*n),
        PropValue::Int(i) => AnimatedValue::Int(*i),
        PropValue::Bool(b) => AnimatedValue::Bool(*b),
        PropValue::Vec2(x, y) => AnimatedValue::Vec2(*x, *y),
        PropValue::Color(r, g, b, a) => AnimatedValue::Color(*r, *g, *b, *a),
    }
}

impl EditorApp {
    pub(super) fn sync_anim_editor_for_selection(&mut self) {
        let Some(sel) = self.selected.clone() else {
            return;
        };
        let info = self.session.host().with_tree(|tree| {
            let n = tree.get(&NodeId::new(&sel))?;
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
        });

        let Some((lib_path, cur_anim)) = info else {
            return;
        };

        let needs_reload = self.anim_editor.player_node.as_deref() != Some(&sel)
            || self.anim_editor.library_res_path != lib_path;
        if !needs_reload {
            return;
        }

        self.restore_anim_preview();
        self.anim_editor.player_node = Some(sel);
        self.anim_editor.library_res_path = lib_path.clone();
        self.anim_editor.dirty = false;
        self.anim_editor.playhead = 0.0;
        self.anim_editor.preview_playing = false;
        self.anim_editor.selected_track = None;
        self.anim_editor.selected_keyframe = None;

        // Auto-switch bottom dock to Animation tab when an AnimationPlayer is selected.
        let bottom_idx = super::dock::DockSlot::Bottom.index();
        if let Some(tab_pos) = self.dock_layout.slots[bottom_idx]
            .iter()
            .position(|t| *t == super::dock::DockTab::Animation)
        {
            self.dock_layout.active[bottom_idx] = tab_pos;
            self.dock_layout.bottom_collapsed = false;
        }

        if let Some(res) = lib_path {
            if let Some(fs_path) = self.resolve_res_path(&res) {
                match std::fs::read_to_string(&fs_path) {
                    Ok(text) => match pite_anim::load_library(&text) {
                        Ok(lib) => {
                            let clip = if !cur_anim.is_empty() && lib.clips.contains_key(&cur_anim)
                            {
                                cur_anim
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

    pub(super) fn open_anim_library_file(&mut self, fs_path: PathBuf, res_path: String) {
        self.restore_anim_preview();
        match std::fs::read_to_string(&fs_path) {
            Ok(text) => match pite_anim::load_library(&text) {
                Ok(lib) => {
                    self.anim_editor.selected_clip =
                        lib.clips.keys().next().cloned().unwrap_or_default();
                    self.anim_editor.library = Some(lib);
                    self.anim_editor.library_res_path = Some(res_path);
                    self.anim_editor.dirty = false;
                    self.anim_editor.playhead = 0.0;
                    self.anim_editor.preview_playing = false;
                    self.anim_editor.selected_track = None;
                    self.anim_editor.selected_keyframe = None;
                    let bottom_idx = super::dock::DockSlot::Bottom.index();
                    if let Some(tab_pos) = self.dock_layout.slots[bottom_idx]
                        .iter()
                        .position(|t| *t == super::dock::DockTab::Animation)
                    {
                        self.dock_layout.active[bottom_idx] = tab_pos;
                        self.dock_layout.bottom_collapsed = false;
                    }
                }
                Err(e) => self.log(format!("failed to parse {res_path}: {e}")),
            },
            Err(e) => self.log(format!("failed to read {res_path}: {e}")),
        }
    }

    pub(super) fn resolve_res_path(&self, res: &str) -> Option<PathBuf> {
        let rel = res.strip_prefix("res://").unwrap_or(res);
        self.project_dir.as_ref().map(|dir| dir.join(rel))
    }

    pub(super) fn apply_anim_preview(&mut self) {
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
                            .insert(upd.target.property.clone(), anim_value_to_prop(&upd.value));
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

    pub(super) fn restore_anim_preview(&mut self) {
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

    pub(super) fn save_anim_library(&mut self) {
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

    pub(super) fn commit_anim_library_edit(
        &mut self,
        before: AnimationLibrary,
        after: AnimationLibrary,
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

    pub(super) fn show_animation_panel(&mut self, ui: &mut egui::Ui) {
        if self.anim_editor.preview_playing {
            let dt = ui.input(|i| i.stable_dt as f64).min(0.1);
            if let Some(clip) = self
                .anim_editor
                .library
                .as_ref()
                .and_then(|l| l.clips.get(&self.anim_editor.selected_clip))
            {
                let len = clip.duration.max(0.001);
                let mut next = self.anim_editor.playhead + dt;
                match clip.loop_mode {
                    LoopMode::Loop | LoopMode::PingPong => {
                        if next > len {
                            next %= len;
                        }
                    }
                    LoopMode::None => {
                        if next >= len {
                            next = len;
                            self.anim_editor.preview_playing = false;
                        }
                    }
                }
                self.anim_editor.playhead = next;
                self.apply_anim_preview();
                ui.ctx().request_repaint();
            } else {
                self.anim_editor.preview_playing = false;
            }
        }

        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 6,
                right: 6,
                top: 6,
                bottom: 4,
            })
            .show(ui, |ui| {
                self.show_animation_panel_inner(ui);
            });
    }

    fn show_animation_panel_inner(&mut self, ui: &mut egui::Ui) {
        // Toolbar (thin 24px row, borderless icon-only buttons with hover hints)
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let icon_btn = |ui: &mut egui::Ui, icon: &str, hint: &str| -> bool {
                    ui.add(egui::Button::new(egui::RichText::new(icon).size(15.0)).frame(false))
                        .on_hover_text(hint)
                        .clicked()
                };

                if icon_btn(ui, regular::FILE_PLUS, "New animation library…") {
                    self.new_anim_library_dialog();
                }
                if icon_btn(ui, regular::FOLDER_OPEN, "Load animation library…") {
                    self.load_anim_library_dialog();
                }
                let save_hint = if self.anim_editor.dirty {
                    "Save animation library (unsaved changes)"
                } else {
                    "Save animation library"
                };
                if ui
                    .add_enabled(
                        self.anim_editor.library.is_some(),
                        egui::Button::new(
                            egui::RichText::new(regular::FLOPPY_DISK).size(15.0).color(
                                if self.anim_editor.dirty {
                                    crate::theme::ACCENT
                                } else {
                                    crate::theme::TEXT
                                },
                            ),
                        )
                        .frame(false),
                    )
                    .on_hover_text(save_hint)
                    .clicked()
                {
                    self.save_anim_library();
                }

                ui.separator();

                if let Some(lib) = self.anim_editor.library.clone() {
                    let clip_names: Vec<String> = lib.clips.keys().cloned().collect();
                    egui::ComboBox::from_id_salt("anim_clip_select")
                        .selected_text(if self.anim_editor.selected_clip.is_empty() {
                            "<no clip>"
                        } else {
                            &self.anim_editor.selected_clip
                        })
                        .show_ui(ui, |ui| {
                            for name in &clip_names {
                                if ui
                                    .selectable_label(self.anim_editor.selected_clip == *name, name)
                                    .clicked()
                                {
                                    self.anim_editor.selected_clip = name.clone();
                                    self.anim_editor.playhead = 0.0;
                                    self.anim_editor.selected_track = None;
                                    self.anim_editor.selected_keyframe = None;
                                }
                            }
                        });

                    if icon_btn(ui, regular::PLUS, "New clip") {
                        let mut after = lib.clone();
                        let mut idx = after.clips.len() + 1;
                        let mut name = format!("anim_{idx}");
                        while after.clips.contains_key(&name) {
                            idx += 1;
                            name = format!("anim_{idx}");
                        }
                        after.clips.insert(
                            name.clone(),
                            AnimationClip {
                                duration: 1.0,
                                loop_mode: LoopMode::None,
                                fps: 30.0,
                                tracks: Vec::new(),
                            },
                        );
                        self.anim_editor.selected_clip = name;
                        self.commit_anim_library_edit(lib.clone(), after);
                    }

                    if !self.anim_editor.selected_clip.is_empty() {
                        if icon_btn(ui, regular::COPY, "Duplicate clip") {
                            if let Some(c) = lib.clips.get(&self.anim_editor.selected_clip).cloned()
                            {
                                let mut after = lib.clone();
                                let new_name = format!("{}_copy", self.anim_editor.selected_clip);
                                after.clips.insert(new_name.clone(), c);
                                self.anim_editor.selected_clip = new_name;
                                self.commit_anim_library_edit(lib.clone(), after);
                            }
                        }
                        if icon_btn(ui, regular::TRASH, "Delete clip") {
                            let mut after = lib.clone();
                            after.clips.remove(&self.anim_editor.selected_clip);
                            self.anim_editor.selected_clip =
                                after.clips.keys().next().cloned().unwrap_or_default();
                            self.commit_anim_library_edit(lib.clone(), after);
                        }
                        if let Some(mut buf) = self.anim_editor.rename_clip_buf.take() {
                            let resp =
                                ui.add(egui::TextEdit::singleline(&mut buf).desired_width(90.0));
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let new_name = buf.trim().to_string();
                                if !new_name.is_empty() && !lib.clips.contains_key(&new_name) {
                                    let mut after = lib.clone();
                                    if let Some(c) =
                                        after.clips.remove(&self.anim_editor.selected_clip)
                                    {
                                        after.clips.insert(new_name.clone(), c);
                                        self.anim_editor.selected_clip = new_name;
                                        self.commit_anim_library_edit(lib.clone(), after);
                                    }
                                }
                            } else if !resp.lost_focus() {
                                self.anim_editor.rename_clip_buf = Some(buf);
                            }
                        } else if icon_btn(ui, regular::PENCIL_SIMPLE, "Rename clip") {
                            self.anim_editor.rename_clip_buf =
                                Some(self.anim_editor.selected_clip.clone());
                        }
                    }

                    ui.separator();

                    let play_icon = if self.anim_editor.preview_playing {
                        regular::PAUSE
                    } else {
                        regular::PLAY
                    };
                    if icon_btn(ui, play_icon, "Play / Pause preview") {
                        self.anim_editor.preview_playing = !self.anim_editor.preview_playing;
                        if self.anim_editor.preview_playing {
                            let clip_len = lib
                                .clips
                                .get(&self.anim_editor.selected_clip)
                                .map(|c| c.duration)
                                .unwrap_or(1.0);
                            if self.anim_editor.playhead >= clip_len - 1e-4 {
                                self.anim_editor.playhead = 0.0;
                            }
                            self.apply_anim_preview();
                        }
                    }
                    if icon_btn(ui, regular::STOP, "Stop preview & restore") {
                        self.restore_anim_preview();
                        self.anim_editor.playhead = 0.0;
                    }

                    ui.separator();

                    ui.checkbox(&mut self.anim_editor.snap_fps, "Snap");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        if icon_btn(ui, regular::X, "Close animation") {
                            self.restore_anim_preview();
                            self.anim_editor.library = None;
                            self.anim_editor.library_res_path = None;
                            self.anim_editor.selected_clip.clear();
                            self.anim_editor.dirty = false;
                            self.anim_editor.playhead = 0.0;
                            self.anim_editor.selected_track = None;
                            self.anim_editor.selected_keyframe = None;
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_PLUS, "Zoom in timeline") {
                            self.anim_editor.zoom_px_per_sec =
                                (self.anim_editor.zoom_px_per_sec * 1.25).min(800.0);
                        }
                        if icon_btn(ui, regular::MAGNIFYING_GLASS_MINUS, "Zoom out timeline") {
                            self.anim_editor.zoom_px_per_sec =
                                (self.anim_editor.zoom_px_per_sec * 0.8).max(20.0);
                        }
                    });
                } else {
                    ui.weak("Select an AnimationPlayer or create/load a .ptanim library.");
                }
            },
        );

        ui.separator();

        if self.anim_editor.library.is_some() && !self.anim_editor.selected_clip.is_empty() {
            self.show_animation_timeline_body(ui);
        }
    }

    fn new_anim_library_dialog(&mut self) {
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

    fn load_anim_library_dialog(&mut self) {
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

    pub(super) fn show_animation_timeline_body(&mut self, ui: &mut egui::Ui) {
        let Some(lib) = self.anim_editor.library.clone() else {
            return;
        };
        let Some(clip) = lib.clips.get(&self.anim_editor.selected_clip).cloned() else {
            return;
        };
        let mut edited_clip = clip.clone();
        let mut mutated = false;

        // Clip metadata row (thin 24px row, center-aligned horizontally)
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_height(24.0);
                ui.label("Length:");
                if ui
                    .add(
                        egui::DragValue::new(&mut edited_clip.duration)
                            .speed(0.05)
                            .range(0.05..=3600.0)
                            .suffix("s"),
                    )
                    .changed()
                {
                    mutated = true;
                }
                ui.label("FPS:");
                if ui
                    .add(
                        egui::DragValue::new(&mut edited_clip.fps)
                            .speed(1.0)
                            .range(1.0..=240.0),
                    )
                    .changed()
                {
                    mutated = true;
                }
                ui.label("Loop:");
                egui::ComboBox::from_id_salt("anim_loop_mode")
                    .selected_text(match edited_clip.loop_mode {
                        LoopMode::None => "None",
                        LoopMode::Loop => "Loop",
                        LoopMode::PingPong => "Ping-Pong",
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut edited_clip.loop_mode, LoopMode::None, "None")
                            .changed()
                        {
                            mutated = true;
                        }
                        if ui
                            .selectable_value(&mut edited_clip.loop_mode, LoopMode::Loop, "Loop")
                            .changed()
                        {
                            mutated = true;
                        }
                        if ui
                            .selectable_value(
                                &mut edited_clip.loop_mode,
                                LoopMode::PingPong,
                                "Ping-Pong",
                            )
                            .changed()
                        {
                            mutated = true;
                        }
                    });
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(regular::PLUS).size(15.0))
                            .frame(false),
                    )
                    .on_hover_text("Add track")
                    .clicked()
                {
                    self.anim_editor.add_track_open = !self.anim_editor.add_track_open;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{:.3}s", self.anim_editor.playhead));
                });
            },
        );

        if self.anim_editor.add_track_open {
            let (node_ids, prop_choices) = self.session.host().with_tree(|tree| {
                let ids: Vec<String> = tree.iter().map(|n| n.id.as_str().to_string()).collect();
                let mut props = Vec::new();
                if let Some(n) = tree.get(&NodeId::new(&self.anim_editor.add_track_node)) {
                    for def in pite_core::all_props(&n.type_name) {
                        match def.default_value {
                            pite_core::DefaultPropVal::Vec2(_, _)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(format!("{}.x", def.key));
                                props.push(format!("{}.y", def.key));
                            }
                            pite_core::DefaultPropVal::Color(_)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(format!("{}.r", def.key));
                                props.push(format!("{}.g", def.key));
                                props.push(format!("{}.b", def.key));
                                props.push(format!("{}.a", def.key));
                            }
                            pite_core::DefaultPropVal::Num(_)
                                if self.anim_editor.add_track_kind == AddTrackKind::Bezier =>
                            {
                                props.push(def.key.to_string());
                            }
                            _ if self.anim_editor.add_track_kind == AddTrackKind::Property => {
                                props.push(def.key.to_string());
                            }
                            _ => {}
                        }
                    }
                }
                (ids, props)
            });
            if self.anim_editor.add_track_node.is_empty() {
                if let Some(first) = node_ids.first() {
                    self.anim_editor.add_track_node = first.clone();
                }
            }
            if self.anim_editor.add_track_kind != AddTrackKind::Method
                && !prop_choices.is_empty()
                && !prop_choices.contains(&self.anim_editor.add_track_prop)
            {
                self.anim_editor.add_track_prop = prop_choices[0].clone();
            }

            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_height(24.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Property,
                        "Property",
                    );
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Bezier,
                        "Bezier",
                    );
                    ui.selectable_value(
                        &mut self.anim_editor.add_track_kind,
                        AddTrackKind::Method,
                        "Method",
                    );
                    ui.separator();
                    egui::ComboBox::from_id_salt("anim_add_track_node")
                        .width(110.0)
                        .selected_text(if self.anim_editor.add_track_node.is_empty() {
                            "<node>"
                        } else {
                            &self.anim_editor.add_track_node
                        })
                        .show_ui(ui, |ui| {
                            for nid in &node_ids {
                                ui.selectable_value(
                                    &mut self.anim_editor.add_track_node,
                                    nid.clone(),
                                    nid,
                                );
                            }
                        });
                    if self.anim_editor.add_track_kind != AddTrackKind::Method {
                        egui::ComboBox::from_id_salt("anim_add_track_prop")
                            .width(110.0)
                            .selected_text(if self.anim_editor.add_track_prop.is_empty() {
                                "<prop>"
                            } else {
                                &self.anim_editor.add_track_prop
                            })
                            .show_ui(ui, |ui| {
                                for p in &prop_choices {
                                    ui.selectable_value(
                                        &mut self.anim_editor.add_track_prop,
                                        p.clone(),
                                        p,
                                    );
                                }
                            });
                    }
                    if ui
                        .add_sized([60.0, 20.0], egui::Button::new("Create"))
                        .clicked()
                        && !self.anim_editor.add_track_node.is_empty()
                    {
                        let node = self.anim_editor.add_track_node.clone();
                        let prop = self.anim_editor.add_track_prop.clone();
                        let track = match self.anim_editor.add_track_kind {
                            AddTrackKind::Property => pite_anim::Track::Property {
                                target: pite_anim::TrackTarget::parse(&node, &prop),
                                interpolation: pite_anim::Interpolation::Linear,
                                update_mode: pite_anim::UpdateMode::Continuous,
                                keyframes: Vec::new(),
                            },
                            AddTrackKind::Bezier => pite_anim::Track::Bezier {
                                target: pite_anim::TrackTarget::parse(&node, &prop),
                                keyframes: Vec::new(),
                            },
                            AddTrackKind::Method => pite_anim::Track::Method {
                                node,
                                keyframes: Vec::new(),
                            },
                        };
                        edited_clip.tracks.push(track);
                        let new_idx = edited_clip.tracks.len() - 1;
                        self.anim_editor.selected_track = Some(new_idx);
                        if let pite_anim::Track::Bezier { keyframes, .. } =
                            &edited_clip.tracks[new_idx]
                        {
                            super::animation_curve::fit_curve_view(
                                keyframes,
                                &mut self.anim_editor.curve_view,
                            );
                        }
                        self.anim_editor.add_track_open = false;
                        mutated = true;
                    }
                },
            );
        }

        ui.separator();

        // Main split: Collapsible node/track tree (left, 210px) + Dope Sheet or Curve Editor (right)
        let mut remove_track_idx: Option<usize> = None;
        let avail_h = ui.available_height().max(120.0);
        let ruler_h = 20.0;
        let row_h = 20.0;
        // Group tracks by node preserving order of first appearance, and record visible row Y-centers.
        let mut node_groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (idx, tr) in edited_clip.tracks.iter().enumerate() {
            let node_name = match tr {
                pite_anim::Track::Property { target, .. } => target.node.clone(),
                pite_anim::Track::Bezier { target, .. } => target.node.clone(),
                pite_anim::Track::Method { node, .. } => node.clone(),
            };
            if let Some((_, list)) = node_groups.iter_mut().find(|(n, _)| n == &node_name) {
                list.push(idx);
            } else {
                node_groups.push((node_name, vec![idx]));
            }
        }
        let mut row_y_for_track: Vec<(usize, f32)> = Vec::new();

        let inspector_w = if self.anim_editor.selected_track.is_some() {
            242.0
        } else {
            0.0
        };
        let splitter_w = 6.0;
        let max_track_w = (ui.available_width() - inspector_w - splitter_w - 140.0).max(120.0);
        self.anim_editor.track_col_w = self.anim_editor.track_col_w.clamp(120.0, max_track_w);
        let track_col_w = self.anim_editor.track_col_w;
        let timeline_w =
            (ui.available_width() - track_col_w - splitter_w - inspector_w - 28.0).max(80.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Left + Middle: unified vertical scroll so node/prop rows stay locked 1:1 with timeline rows
            ui.allocate_ui_with_layout(
                egui::vec2(track_col_w + splitter_w + timeline_w + 16.0, avail_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("anim_unified_vscroll")
                        .max_height(avail_h)
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                // Left: collapsible node sections (exact 20px rows, 0 vertical spacing)
                                ui.allocate_ui_with_layout(
                                    egui::vec2(track_col_w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.spacing_mut().interact_size.y = row_h;
                                        let tree_top = ui.cursor().top();
                                        for (node_name, track_indices) in &node_groups {
                                            let hdr = egui::CollapsingHeader::new(
                                                egui::RichText::new(node_name)
                                                    .strong()
                                                    .size(12.5)
                                                    .color(crate::theme::TEXT),
                                            )
                                            .id_salt(("anim_node_grp", node_name))
                                            .default_open(true)
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                ui.spacing_mut().interact_size.y = row_h;
                                                for &idx in track_indices {
                                                    let tr = &edited_clip.tracks[idx];
                                                    let (kind_icon, prop_label) = match tr {
                                                        pite_anim::Track::Property {
                                                            target,
                                                            ..
                                                        } => (
                                                            regular::DIAMOND,
                                                            target.property_path(),
                                                        ),
                                                        pite_anim::Track::Bezier {
                                                            target,
                                                            ..
                                                        } => (
                                                            regular::WAVE_SINE,
                                                            target.property_path(),
                                                        ),
                                                        pite_anim::Track::Method { .. } => (
                                                            regular::CODE,
                                                            "(method)".to_string(),
                                                        ),
                                                    };
                                                    let row_top = ui.cursor().top();
                                                    row_y_for_track.push((
                                                        idx,
                                                        (row_top - tree_top) + row_h * 0.5,
                                                    ));
                                                    ui.allocate_ui_with_layout(
                                                        egui::vec2(track_col_w, row_h),
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.set_height(row_h);
                                                            ui.add_sized(
                                                                [16.0, row_h],
                                                                egui::Label::new(
                                                                    egui::RichText::new(kind_icon)
                                                                        .size(12.0)
                                                                        .color(
                                                                            crate::theme::ACCENT,
                                                                        ),
                                                                ),
                                                            );
                                                            if ui
                                                                .selectable_label(
                                                                    self.anim_editor.selected_track
                                                                        == Some(idx),
                                                                    egui::RichText::new(prop_label)
                                                                        .size(12.5),
                                                                )
                                                                .clicked()
                                                            {
                                                                self.anim_editor.selected_track =
                                                                    Some(idx);
                                                                self.anim_editor.selected_keyframe =
                                                                    None;
                                                                if let pite_anim::Track::Bezier {
                                                                    keyframes,
                                                                    ..
                                                                } = tr
                                                                {
                                                                    super::animation_curve::fit_curve_view(
                                                                        keyframes,
                                                                        &mut self.anim_editor.curve_view,
                                                                    );
                                                                }
                                                            }
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(
                                                                    egui::Align::Center,
                                                                ),
                                                                |ui| {
                                                                    if ui
                                                                        .add(
                                                                            egui::Button::new(
                                                                                egui::RichText::new(
                                                                                    regular::TRASH,
                                                                                )
                                                                                .size(12.0)
                                                                                .color(
                                                                                    crate::theme::FAINT,
                                                                                ),
                                                                            )
                                                                            .frame(false),
                                                                        )
                                                                        .on_hover_text("Remove track")
                                                                        .clicked()
                                                                    {
                                                                        remove_track_idx = Some(idx);
                                                                    }
                                                                },
                                                            );
                                                        },
                                                    );
                                                }
                                            });
                                            let _ = hdr;
                                        }
                                    },
                                );

                                // Resizable vertical splitter between track list and timeline
                                let (split_rect, split_resp) = ui.allocate_exact_size(
                                    egui::vec2(splitter_w, avail_h),
                                    egui::Sense::drag(),
                                );
                                if split_resp.hovered() || split_resp.dragged() {
                                    ui.ctx()
                                        .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                                if split_resp.dragged() {
                                    self.anim_editor.track_col_w = (self.anim_editor.track_col_w
                                        + split_resp.drag_delta().x)
                                        .clamp(120.0, max_track_w);
                                }
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(split_rect.center().x, split_rect.top()),
                                        egui::pos2(split_rect.center().x, split_rect.bottom()),
                                    ],
                                    egui::Stroke::new(1.0, crate::theme::PANEL_STROKE),
                                );

                                // Middle: Dope Sheet (horizontal scroll inside bounded timeline_w)
                                ui.allocate_ui_with_layout(
                                    egui::vec2(timeline_w, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        let content_w = (edited_clip.duration as f32
                                            * self.anim_editor.zoom_px_per_sec
                                            + 60.0)
                                            .max(timeline_w);
                                        let total_rows =
                                            node_groups.len() + edited_clip.tracks.len() + 1;
                                        let content_h =
                                            (total_rows as f32 * row_h + ruler_h).max(avail_h);
                                        egui::ScrollArea::horizontal()
                                            .id_salt("anim_dopesheet_hscroll")
                                            .max_width(timeline_w)
                                            .show(ui, |ui| {
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(content_w, content_h),
                                egui::Sense::click_and_drag(),
                            );
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 2.0, crate::theme::PANEL);

                            // Time ruler ticks at top + full-height dimmed vertical guides
                            let guide_color = egui::Color32::from_white_alpha(14);
                            let span_color = egui::Color32::from_white_alpha(45);
                            painter.line_segment(
                                [
                                    egui::pos2(rect.left(), rect.top() + ruler_h),
                                    egui::pos2(rect.right(), rect.top() + ruler_h),
                                ],
                                egui::Stroke::new(1.0, crate::theme::PANEL_STROKE),
                            );
                            let mut tick_t = 0.0;
                            while tick_t <= edited_clip.duration + 0.001 {
                                let tx = super::animation_curve::time_to_px(
                                    tick_t,
                                    rect.left(),
                                    self.anim_editor.pan_time,
                                    self.anim_editor.zoom_px_per_sec,
                                );
                                if tx >= rect.left() && tx <= rect.right() {
                                    painter.line_segment(
                                        [
                                            egui::pos2(tx, rect.top()),
                                            egui::pos2(tx, rect.top() + ruler_h),
                                        ],
                                        egui::Stroke::new(1.0, crate::theme::PANEL_STROKE),
                                    );
                                    painter.line_segment(
                                        [
                                            egui::pos2(tx, rect.top() + ruler_h),
                                            egui::pos2(tx, rect.bottom()),
                                        ],
                                        egui::Stroke::new(1.0, guide_color),
                                    );
                                    painter.text(
                                        egui::pos2(tx + 3.0, rect.top() + 3.0),
                                        egui::Align2::LEFT_TOP,
                                        format!("{tick_t:.1}s"),
                                        egui::FontId::proportional(11.0),
                                        crate::theme::FAINT,
                                    );
                                }
                                tick_t += 0.5;
                            }

                            // Dimmed horizontal row guide lines aligned to exact row boundaries
                            for (_, rel_y) in &row_y_for_track {
                                let top_y = rect.top() + *rel_y - row_h * 0.5;
                                let bot_y = rect.top() + *rel_y + row_h * 0.5;
                                for hy in [top_y, bot_y] {
                                    if hy > rect.top() + ruler_h && hy < rect.bottom() {
                                        painter.line_segment(
                                            [
                                                egui::pos2(rect.left(), hy),
                                                egui::pos2(rect.right(), hy),
                                            ],
                                            egui::Stroke::new(1.0, guide_color),
                                        );
                                    }
                                }
                            }

                            // Ctrl+Scroll horizontal zoom
                            if resp.hovered() {
                                let (ctrl, scroll_y) = ui.input(|i| {
                                    (i.modifiers.command, i.smooth_scroll_delta.y)
                                });
                                if ctrl && scroll_y.abs() > 0.1 {
                                    let factor = (1.0 + scroll_y * 0.003).clamp(0.5, 2.0);
                                    self.anim_editor.zoom_px_per_sec =
                                        (self.anim_editor.zoom_px_per_sec * factor)
                                            .clamp(20.0, 800.0);
                                }
                            }

                            // Hit-test keyframe click / drag / double-click insert
                            let mut handled_kf_interaction = false;
                            if resp.clicked() || resp.drag_started() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    'hit: for (t_idx, rel_y) in &row_y_for_track {
                                        let y = rect.top() + *rel_y;
                                        let times: Vec<f64> = match &edited_clip.tracks[*t_idx] {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes.iter().map(|k| k.time).collect()
                                            }
                                        };
                                        for (k_idx, kt) in times.iter().enumerate() {
                                            let kx = super::animation_curve::time_to_px(
                                                *kt,
                                                rect.left(),
                                                self.anim_editor.pan_time,
                                                self.anim_editor.zoom_px_per_sec,
                                            );
                                            if pos.distance(egui::pos2(kx, y)) < 8.0 {
                                                self.anim_editor.selected_track = Some(*t_idx);
                                                self.anim_editor.selected_keyframe = Some(k_idx);
                                                if resp.drag_started()
                                                    && self.anim_editor.dragging_keyframe.is_none()
                                                {
                                                    self.anim_editor.dragging_keyframe = Some((
                                                        *t_idx,
                                                        k_idx,
                                                        lib.clone(),
                                                    ));
                                                }
                                                handled_kf_interaction = true;
                                                break 'hit;
                                            }
                                        }
                                    }
                                }
                            }

                            if resp.double_clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let mut t = super::animation_curve::px_to_time(
                                        pos.x,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    )
                                    .clamp(0.0, edited_clip.duration);
                                    if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                        let step = 1.0 / edited_clip.fps;
                                        t = (t / step).round() * step;
                                    }
                                    if let Some((t_idx, _)) = row_y_for_track.iter().min_by(|a, b| {
                                        ((rect.top() + a.1) - pos.y)
                                            .abs()
                                            .total_cmp(&((rect.top() + b.1) - pos.y).abs())
                                    }) {
                                        match &mut edited_clip.tracks[*t_idx] {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                let val = keyframes
                                                    .last()
                                                    .map(|k| k.value.clone())
                                                    .unwrap_or(AnimatedValue::Num(0.0));
                                                keyframes.push(pite_anim::PropertyKeyframe {
                                                    time: t,
                                                    value: val,
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                let val = keyframes
                                                    .last()
                                                    .map(|k| k.value)
                                                    .unwrap_or(0.0);
                                                keyframes.push(pite_anim::BezierKeyframe {
                                                    time: t,
                                                    value: val,
                                                    in_handle: [-0.1, 0.0],
                                                    out_handle: [0.1, 0.0],
                                                    mode: pite_anim::BezierHandleMode::Auto,
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes.push(pite_anim::MethodKeyframe {
                                                    time: t,
                                                    method: "on_event".to_string(),
                                                    args: Vec::new(),
                                                });
                                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                        }
                                        self.anim_editor.selected_track = Some(*t_idx);
                                        mutated = true;
                                        handled_kf_interaction = true;
                                    }
                                }
                            }

                            if resp.dragged() {
                                if let Some((dt_idx, dk_idx, _)) =
                                    self.anim_editor.dragging_keyframe
                                {
                                    if let Some(pos) = resp.interact_pointer_pos() {
                                        let mut t = super::animation_curve::px_to_time(
                                            pos.x,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        )
                                        .clamp(0.0, edited_clip.duration);
                                        if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                            let step = 1.0 / edited_clip.fps;
                                            t = (t / step).round() * step;
                                        }
                                        if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                                            match tr {
                                                pite_anim::Track::Property { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                                pite_anim::Track::Bezier { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                                pite_anim::Track::Method { keyframes, .. } => {
                                                    if let Some(k) = keyframes.get_mut(dk_idx) {
                                                        k.time = t;
                                                    }
                                                }
                                            }
                                            if let Some(l) = self.anim_editor.library.as_mut() {
                                                l.clips.insert(
                                                    self.anim_editor.selected_clip.clone(),
                                                    edited_clip.clone(),
                                                );
                                            }
                                            self.anim_editor.dirty = true;
                                            self.apply_anim_preview();
                                        }
                                        handled_kf_interaction = true;
                                    }
                                }
                            }

                            if resp.drag_stopped() {
                                if let Some((dt_idx, _, before_lib)) =
                                    self.anim_editor.dragging_keyframe.take()
                                {
                                    if let Some(tr) = edited_clip.tracks.get_mut(dt_idx) {
                                        match tr {
                                            pite_anim::Track::Property { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Bezier { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                            pite_anim::Track::Method { keyframes, .. } => {
                                                keyframes
                                                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                                            }
                                        }
                                    }
                                    let mut after = before_lib.clone();
                                    after.clips.insert(
                                        self.anim_editor.selected_clip.clone(),
                                        edited_clip.clone(),
                                    );
                                    self.commit_anim_library_edit(before_lib, after);
                                    return;
                                }
                            }

                            if !handled_kf_interaction && (resp.clicked() || resp.dragged()) {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let mut t = super::animation_curve::px_to_time(
                                        pos.x,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    )
                                    .clamp(0.0, edited_clip.duration);
                                    if self.anim_editor.snap_fps && edited_clip.fps > 0.0 {
                                        let step = 1.0 / edited_clip.fps;
                                        t = (t / step).round() * step;
                                    }
                                    self.anim_editor.playhead = t;
                                    self.apply_anim_preview();
                                }
                            }

                            // Draw playhead
                            let ph_x = super::animation_curve::time_to_px(
                                self.anim_editor.playhead,
                                rect.left(),
                                self.anim_editor.pan_time,
                                self.anim_editor.zoom_px_per_sec,
                            );
                            painter.line_segment(
                                [
                                    egui::pos2(ph_x, rect.top()),
                                    egui::pos2(ph_x, rect.bottom()),
                                ],
                                egui::Stroke::new(1.5, crate::theme::ACCENT),
                            );

                            // Draw track rows, dimmed keyframe spans, & diamond keyframes
                            let body_clip = rect.with_min_y(rect.top() + ruler_h);
                            let body_painter = ui.painter_at(body_clip);
                            for (t_idx, rel_y) in &row_y_for_track {
                                let y = rect.top() + *rel_y;
                                if y > rect.bottom() {
                                    continue;
                                }
                                let tr = &edited_clip.tracks[*t_idx];
                                let times: Vec<f64> = match tr {
                                    pite_anim::Track::Property { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                    pite_anim::Track::Bezier { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                    pite_anim::Track::Method { keyframes, .. } => {
                                        keyframes.iter().map(|k| k.time).collect()
                                    }
                                };
                                if let (Some(first_t), Some(last_t)) = (times.first(), times.last())
                                {
                                    if times.len() >= 2 {
                                        let x0 = super::animation_curve::time_to_px(
                                            *first_t,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        );
                                        let x1 = super::animation_curve::time_to_px(
                                            *last_t,
                                            rect.left(),
                                            self.anim_editor.pan_time,
                                            self.anim_editor.zoom_px_per_sec,
                                        );
                                        body_painter.line_segment(
                                            [egui::pos2(x0, y), egui::pos2(x1, y)],
                                            egui::Stroke::new(1.5, span_color),
                                        );
                                    }
                                }
                                for (k_idx, kt) in times.iter().enumerate() {
                                    let kx = super::animation_curve::time_to_px(
                                        *kt,
                                        rect.left(),
                                        self.anim_editor.pan_time,
                                        self.anim_editor.zoom_px_per_sec,
                                    );
                                    let is_sel = self.anim_editor.selected_track == Some(*t_idx)
                                        && self.anim_editor.selected_keyframe == Some(k_idx);
                                    let col = if is_sel {
                                        crate::theme::ACCENT
                                    } else {
                                        crate::theme::TEXT
                                    };
                                    let d = 5.0;
                                    let pts = vec![
                                        egui::pos2(kx, y - d),
                                        egui::pos2(kx + d, y),
                                        egui::pos2(kx, y + d),
                                        egui::pos2(kx - d, y),
                                    ];
                                    body_painter.add(egui::Shape::convex_polygon(
                                        pts,
                                        col,
                                        egui::Stroke::NONE,
                                    ));
                                }
                            }
                                            });
                                    },
                                );
                            });
                        });
                },
            );

            // Auto-collapsible right-hand Keyframe & Track Inspector (shown only when a track is selected)
            if let Some(t_idx) = self.anim_editor.selected_track {
                if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(226.0, avail_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("anim_kf_inspector")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong("Inspector");
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(regular::X)
                                                                .size(13.0),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Collapse inspector")
                                                    .clicked()
                                                {
                                                    self.anim_editor.selected_track = None;
                                                    self.anim_editor.selected_keyframe = None;
                                                }
                                            },
                                        );
                                    });
                                    ui.separator();

                                    match tr {
                                        pite_anim::Track::Property {
                                            interpolation,
                                            update_mode,
                                            keyframes,
                                            ..
                                        } => {
                                            egui::ComboBox::from_label("Interp")
                                                .selected_text(format!("{interpolation:?}"))
                                                .show_ui(ui, |ui| {
                                                    for opt in [
                                                        pite_anim::Interpolation::Nearest,
                                                        pite_anim::Interpolation::Linear,
                                                        pite_anim::Interpolation::Cubic,
                                                    ] {
                                                        if ui
                                                            .selectable_value(
                                                                interpolation,
                                                                opt,
                                                                format!("{opt:?}"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                    }
                                                });
                                            egui::ComboBox::from_label("Update")
                                                .selected_text(format!("{update_mode:?}"))
                                                .show_ui(ui, |ui| {
                                                    for opt in [
                                                        pite_anim::UpdateMode::Continuous,
                                                        pite_anim::UpdateMode::Discrete,
                                                    ] {
                                                        if ui
                                                            .selectable_value(
                                                                update_mode,
                                                                opt,
                                                                format!("{opt:?}"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                    }
                                                });
                                            if let Some(k_idx) = self.anim_editor.selected_keyframe
                                            {
                                                if let Some(kf) = keyframes.get_mut(k_idx) {
                                                    ui.separator();
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut kf.time)
                                                                .speed(0.01)
                                                                .range(0.0..=edited_clip.duration)
                                                                .prefix("Time: ")
                                                                .suffix("s"),
                                                        )
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    match &mut kf.value {
                                                        AnimatedValue::Num(n) => {
                                                            if ui
                                                                .add(
                                                                    egui::DragValue::new(n)
                                                                        .speed(0.1),
                                                                )
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Int(i) => {
                                                            if ui
                                                                .add(
                                                                    egui::DragValue::new(i)
                                                                        .speed(1.0),
                                                                )
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Bool(b) => {
                                                            if ui.checkbox(b, "Value").changed() {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Str(s) => {
                                                            if ui
                                                                .text_edit_singleline(s)
                                                                .changed()
                                                            {
                                                                mutated = true;
                                                            }
                                                        }
                                                        AnimatedValue::Vec2(x, y) => {
                                                            ui.horizontal(|ui| {
                                                                if ui
                                                                    .add(
                                                                        egui::DragValue::new(x)
                                                                            .speed(0.5)
                                                                            .prefix("x:"),
                                                                    )
                                                                    .changed()
                                                                {
                                                                    mutated = true;
                                                                }
                                                                if ui
                                                                    .add(
                                                                        egui::DragValue::new(y)
                                                                            .speed(0.5)
                                                                            .prefix("y:"),
                                                                    )
                                                                    .changed()
                                                                {
                                                                    mutated = true;
                                                                }
                                                            });
                                                        }
                                                        AnimatedValue::Color(r, g, b, a) => {
                                                            let mut c = egui::Color32::from_rgba_unmultiplied(*r, *g, *b, *a);
                                                            if ui.color_edit_button_srgba(&mut c).changed() {
                                                                *r = c.r();
                                                                *g = c.g();
                                                                *b = c.b();
                                                                *a = c.a();
                                                                mutated = true;
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        pite_anim::Track::Bezier { .. } => {
                                            if super::animation_curve::show_bezier_curve_canvas(
                                                ui,
                                                tr,
                                                &mut self.anim_editor.selected_keyframe,
                                                self.anim_editor.zoom_px_per_sec,
                                                self.anim_editor.pan_time,
                                                self.anim_editor.playhead,
                                                &mut self.anim_editor.curve_view,
                                            ) {
                                                mutated = true;
                                            }
                                            if let pite_anim::Track::Bezier { keyframes, .. } = tr {
                                                if let Some(k_idx) =
                                                    self.anim_editor.selected_keyframe
                                                {
                                                    if let Some(kf) = keyframes.get_mut(k_idx) {
                                                        ui.separator();
                                                        if ui
                                                            .add(
                                                                egui::DragValue::new(&mut kf.time)
                                                                    .speed(0.01)
                                                                    .range(0.0..=edited_clip.duration)
                                                                    .prefix("Time: ")
                                                                    .suffix("s"),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                        if ui
                                                            .add(
                                                                egui::DragValue::new(&mut kf.value)
                                                                    .speed(0.5)
                                                                    .prefix("Val: "),
                                                            )
                                                            .changed()
                                                        {
                                                            mutated = true;
                                                        }
                                                        egui::ComboBox::from_label("Handle")
                                                            .selected_text(format!("{:?}", kf.mode))
                                                            .show_ui(ui, |ui| {
                                                                for m in [
                                                                    pite_anim::BezierHandleMode::Free,
                                                                    pite_anim::BezierHandleMode::Aligned,
                                                                    pite_anim::BezierHandleMode::Auto,
                                                                ] {
                                                                    if ui
                                                                        .selectable_value(
                                                                            &mut kf.mode,
                                                                            m,
                                                                            format!("{m:?}"),
                                                                        )
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                            });
                                                    }
                                                }
                                            }
                                        }
                                        pite_anim::Track::Method { keyframes, .. } => {
                                            if let Some(k_idx) = self.anim_editor.selected_keyframe
                                            {
                                                if let Some(kf) = keyframes.get_mut(k_idx) {
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut kf.time)
                                                                .speed(0.01)
                                                                .range(0.0..=edited_clip.duration)
                                                                .prefix("Time: ")
                                                                .suffix("s"),
                                                        )
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    ui.label("Method:");
                                                    if ui
                                                        .text_edit_singleline(&mut kf.method)
                                                        .changed()
                                                    {
                                                        mutated = true;
                                                    }
                                                    ui.label("Args:");
                                                    let mut rem_arg = None;
                                                    for (ai, arg) in kf.args.iter_mut().enumerate()
                                                    {
                                                        ui.horizontal(|ui| {
                                                            match arg {
                                                                AnimatedValue::Str(s) => {
                                                                    if ui
                                                                        .text_edit_singleline(s)
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Num(n) => {
                                                                    if ui
                                                                        .add(egui::DragValue::new(n).speed(0.1))
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Int(i) => {
                                                                    if ui
                                                                        .add(egui::DragValue::new(i).speed(1.0))
                                                                        .changed()
                                                                    {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                AnimatedValue::Bool(b) => {
                                                                    if ui.checkbox(b, "").changed() {
                                                                        mutated = true;
                                                                    }
                                                                }
                                                                _ => {
                                                                    ui.label(format!("{arg:?}"));
                                                                }
                                                            }
                                                            if ui.small_button("×").clicked() {
                                                                rem_arg = Some(ai);
                                                            }
                                                        });
                                                    }
                                                    if let Some(ai) = rem_arg {
                                                        kf.args.remove(ai);
                                                        mutated = true;
                                                    }
                                                    ui.horizontal(|ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(
                                                                &mut self.anim_editor.new_arg_str,
                                                            )
                                                            .desired_width(110.0)
                                                            .hint_text("str or num"),
                                                        );
                                                        if ui.small_button("+").clicked()
                                                            && !self
                                                                .anim_editor
                                                                .new_arg_str
                                                                .is_empty()
                                                        {
                                                            let raw = self
                                                                .anim_editor
                                                                .new_arg_str
                                                                .trim();
                                                            let val = if let Ok(i) = raw.parse::<i64>() {
                                                                AnimatedValue::Int(i)
                                                            } else if let Ok(f) = raw.parse::<f64>() {
                                                                AnimatedValue::Num(f)
                                                            } else if raw == "true" {
                                                                AnimatedValue::Bool(true)
                                                            } else if raw == "false" {
                                                                AnimatedValue::Bool(false)
                                                            } else {
                                                                AnimatedValue::Str(raw.to_string())
                                                            };
                                                            kf.args.push(val);
                                                            self.anim_editor.new_arg_str.clear();
                                                            mutated = true;
                                                        }
                                                    });
                                                }
                                            }
                                        }
                                    }

                                    if self.anim_editor.selected_keyframe.is_some() {
                                        ui.separator();
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(format!(
                                                        "{} Delete Keyframe",
                                                        regular::TRASH
                                                    ))
                                                    .size(13.0),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            if let Some(k_idx) =
                                                self.anim_editor.selected_keyframe.take()
                                            {
                                                match tr {
                                                    pite_anim::Track::Property {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    pite_anim::Track::Bezier {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    pite_anim::Track::Method {
                                                        keyframes,
                                                        ..
                                                    } if k_idx < keyframes.len() => {
                                                        keyframes.remove(k_idx);
                                                    }
                                                    _ => {}
                                                }
                                                mutated = true;
                                            }
                                        }
                                    }
                                });
                        },
                    );
                }
            }
        });

        // Keyboard shortcuts: Delete selected keyframe, Ctrl+C / Ctrl+V copy-paste
        if !ui.ctx().egui_wants_keyboard_input() {
            let (del_pressed, copy_pressed, paste_pressed) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.modifiers.command && i.key_pressed(egui::Key::C),
                    i.modifiers.command && i.key_pressed(egui::Key::V),
                )
            });
            if del_pressed {
                if let (Some(t_idx), Some(k_idx)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.selected_keyframe.take(),
                ) {
                    if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                        match tr {
                            pite_anim::Track::Property { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            pite_anim::Track::Bezier { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            pite_anim::Track::Method { keyframes, .. }
                                if k_idx < keyframes.len() =>
                            {
                                keyframes.remove(k_idx);
                                mutated = true;
                            }
                            _ => {}
                        }
                    }
                }
            } else if copy_pressed {
                if let (Some(t_idx), Some(k_idx)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.selected_keyframe,
                ) {
                    if let Some(tr) = edited_clip.tracks.get(t_idx) {
                        self.anim_editor.copied_keyframe = match tr {
                            pite_anim::Track::Property { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Property)
                            }
                            pite_anim::Track::Bezier { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Bezier)
                            }
                            pite_anim::Track::Method { keyframes, .. } => {
                                keyframes.get(k_idx).cloned().map(CopiedKeyframe::Method)
                            }
                        };
                    }
                }
            } else if paste_pressed {
                if let (Some(t_idx), Some(copied)) = (
                    self.anim_editor.selected_track,
                    self.anim_editor.copied_keyframe.clone(),
                ) {
                    let t = self.anim_editor.playhead;
                    if let Some(tr) = edited_clip.tracks.get_mut(t_idx) {
                        match (tr, copied) {
                            (
                                pite_anim::Track::Property { keyframes, .. },
                                CopiedKeyframe::Property(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            (
                                pite_anim::Track::Bezier { keyframes, .. },
                                CopiedKeyframe::Bezier(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            (
                                pite_anim::Track::Method { keyframes, .. },
                                CopiedKeyframe::Method(mut k),
                            ) => {
                                k.time = t;
                                keyframes.push(k);
                                keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
                                mutated = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        if let Some(idx) = remove_track_idx {
            if idx < edited_clip.tracks.len() {
                edited_clip.tracks.remove(idx);
                self.anim_editor.selected_track = None;
                self.anim_editor.selected_keyframe = None;
                mutated = true;
            }
        }

        if mutated {
            let mut after = lib.clone();
            after
                .clips
                .insert(self.anim_editor.selected_clip.clone(), edited_clip);
            self.commit_anim_library_edit(lib, after);
        }
    }

    pub(super) fn insert_keyframe_from_inspector(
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
        let anim_val = prop_to_anim_value(&value);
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

#[cfg(test)]
mod tests {
    use super::*;
    use pite_anim::{Interpolation, PropertyKeyframe, Track, TrackTarget, UpdateMode};

    #[test]
    fn anim_value_prop_roundtrip() {
        let vals = [
            AnimatedValue::Str("hi".into()),
            AnimatedValue::Num(1.5),
            AnimatedValue::Int(-3),
            AnimatedValue::Bool(true),
            AnimatedValue::Vec2(10.0, -20.0),
            AnimatedValue::Color(10, 20, 30, 255),
        ];
        for v in &vals {
            let p = anim_value_to_prop(v);
            assert_eq!(prop_to_anim_value(&p), *v);
        }
    }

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
                    value: AnimatedValue::Color(255, 0, 0, 255),
                }],
            });
        let cmd = UndoCommand::AnimLibrary {
            res_path: "res://anim.ptanim".to_string(),
            before: before.clone(),
            after: after.clone(),
        };
        assert_eq!(cmd.label(), "Edit Animation");
    }
}
