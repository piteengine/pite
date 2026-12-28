// SPDX-License-Identifier: MIT OR Apache-2.0
//! Persists editor preferences and renders the settings modal.
use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui;
use egui_phosphor::regular;

use crate::app::KEYS_MAP;

use super::EditorApp;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    InputMap,
}

/// Unsaved Project Settings edits. `None` while the window is closed; `base`
/// carries the unknown keys so saving only swaps the known fields.
pub(crate) struct SettingsDraft {
    pub(crate) tab: SettingsTab,
    pub(crate) base: pite_project::PiteManifest,
    pub(crate) name: String,
    pub(crate) author: String,
    pub(crate) main_scene: String,
    pub(crate) python: String,
    pub(crate) icon: String,
    pub(crate) default_font: String,
    pub(crate) width: String,
    pub(crate) height: String,
    pub(crate) binary_name: String,
    pub(crate) include: String,
    pub(crate) input_map: pite_project::InputMapFile,
    pub(crate) input_dirty: bool,
    pub(crate) new_action_name: String,
    pub(crate) listening_action: Option<String>,
    pub(crate) collapsed_actions: HashSet<String>,
    pub(crate) error: String,
}

impl EditorApp {
    pub(super) fn open_settings(&mut self) {
        let dir = match self.project_dir.clone() {
            Some(dir) => dir,
            None => {
                self.log("project settings: no project open.");
                return;
            }
        };
        match pite_project::load_manifest(&dir) {
            Ok(base) => {
                let input_map = pite_project::load_input_map(&dir).unwrap_or_default();
                let binary_name = base.export.binary_name.clone().unwrap_or_default();
                let include = base.export.include.join("\n");
                let project = &base.project;
                self.settings = Some(SettingsDraft {
                    tab: SettingsTab::General,
                    name: project.name.clone(),
                    author: project.author.clone(),
                    main_scene: project.main_scene.clone(),
                    python: project.python.clone(),
                    icon: project.icon.clone(),
                    default_font: project.default_font.clone(),
                    width: project.window_width.to_string(),
                    height: project.window_height.to_string(),
                    binary_name,
                    include,
                    input_map,
                    input_dirty: false,
                    new_action_name: String::new(),
                    listening_action: None,
                    collapsed_actions: HashSet::new(),
                    error: String::new(),
                    base,
                });
            }
            Err(e) => self.log(format!("project settings: cannot load manifest: {e:#}")),
        }
    }

    pub(super) fn save_settings(&mut self) {
        let (manifest, input_map_to_save, dir) = {
            let draft = match self.settings.as_mut() {
                Some(draft) => draft,
                None => return,
            };
            let input_errs = pite_project::validate_input_map(&draft.input_map);
            if let Some(first) = input_errs.first() {
                draft.error = first.clone();
                return;
            }
            let width = match draft.width.trim().parse::<u32>() {
                Ok(width) => width,
                Err(_) => {
                    draft.error = format!("window width {:?} is not a number", draft.width);
                    return;
                }
            };
            let height = match draft.height.trim().parse::<u32>() {
                Ok(height) => height,
                Err(_) => {
                    draft.error = format!("window height {:?} is not a number", draft.height);
                    return;
                }
            };
            let mut manifest = draft.base.clone();
            let project = &mut manifest.project;
            project.name = draft.name.clone();
            project.author = draft.author.clone();
            project.main_scene = draft.main_scene.clone();
            project.python = draft.python.clone();
            project.icon = draft.icon.clone();
            project.default_font = draft.default_font.clone();
            project.window_width = width;
            project.window_height = height;
            let binary_name = draft.binary_name.trim().to_string();
            manifest.export.binary_name = if binary_name.is_empty() {
                None
            } else {
                Some(binary_name)
            };
            manifest.export.include = draft
                .include
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            let (errors, _) = pite_project::validate_manifest(&manifest);
            if !errors.is_empty() {
                draft.error = errors.join("\n");
                return;
            }
            let to_save_input = if draft.input_dirty || !draft.input_map.actions.is_empty() {
                Some(draft.input_map.clone())
            } else {
                None
            };
            (
                manifest,
                to_save_input,
                self.project_dir
                    .clone()
                    .unwrap_or_else(|| PathBuf::from(".")),
            )
        };
        match pite_project::save_manifest(&dir, &manifest) {
            Ok(()) => {
                if let Some(input_map) = input_map_to_save {
                    if let Err(e) = pite_project::save_input_map(&dir, &input_map) {
                        if let Some(draft) = self.settings.as_mut() {
                            draft.error = format!("{e:#}");
                        }
                        return;
                    }
                    self.session.reload_input_map();
                }
                self.view_size = (
                    manifest.project.window_width,
                    manifest.project.window_height,
                );
                self.custom_props = manifest.props.clone();
                self.viewport_dirty = true;
                self.settings = None;
                self.log("saved project settings.");
            }
            Err(e) => match self.settings.as_mut() {
                Some(draft) => draft.error = format!("{e:#}"),
                None => self.log(format!("save project settings failed: {e:#}")),
            },
        }
    }

    pub(super) fn show_settings(&mut self, ctx: &egui::Context) {
        let mut open = self.settings.is_some();
        let mut trigger_save = false;
        let mut trigger_version_upgrade = false;
        egui::Window::new("Project Settings")
            .open(&mut open)
            .default_size(egui::vec2(520.0, 540.0))
            .min_size(egui::vec2(380.0, 380.0))
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                let Some(draft) = self.settings.as_mut() else {
                    return;
                };
                egui::Panel::bottom("settings_footer")
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                        left: 0,
                        right: 0,
                        top: 6,
                        bottom: 0,
                    }))
                    .show(ui, |ui| {
                        if !draft.error.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("error: {}", draft.error))
                                    .color(egui::Color32::from_rgb(240, 100, 100)),
                            );
                        }
                        if ui.button("Save").clicked() {
                            trigger_save = true;
                        }
                    });
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        let current_ver = pite_core::VERSION;
                        if draft.base.project.pite_version != current_ver {
                            egui::Frame::new()
                                .fill(egui::Color32::from_rgb(46, 38, 22))
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    egui::Color32::from_rgb(196, 152, 64),
                                ))
                                .corner_radius(crate::theme::CORNER_RADIUS)
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} Project targets Pite v{} (running v{}).",
                                                regular::WARNING,
                                                draft.base.project.pite_version,
                                                current_ver
                                            ))
                                            .small()
                                            .color(crate::theme::TEXT),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(format!(
                                                                "Upgrade to v{current_ver}"
                                                            ))
                                                            .small()
                                                            .color(crate::theme::TEXT),
                                                        )
                                                        .fill(crate::theme::ACCENT),
                                                    )
                                                    .clicked()
                                                {
                                                    trigger_version_upgrade = true;
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                        ui.horizontal(|ui| {
                            if EditorApp::draw_underline_tab(
                                ui,
                                draft.tab == SettingsTab::General,
                                "General",
                            ) {
                                draft.tab = SettingsTab::General;
                            }
                            if EditorApp::draw_underline_tab(
                                ui,
                                draft.tab == SettingsTab::InputMap,
                                "Input Map",
                            ) {
                                draft.tab = SettingsTab::InputMap;
                            }
                        });
                        ui.separator();
                        match draft.tab {
                            SettingsTab::General => {
                                egui::ScrollArea::vertical()
                                    .id_salt("settings_general_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let label_w = 110.0;
                                        let grid_spacing = egui::vec2(8.0, 6.0);
                                        let col1_w =
                                            (ui.available_width() - label_w - grid_spacing.x - 4.0)
                                                .max(120.0);
                                        let field_row =
                                            |ui: &mut egui::Ui, label: &str, val: &mut String| {
                                                ui.label(label);
                                                ui.add(
                                                    egui::TextEdit::singleline(val)
                                                        .desired_width(col1_w),
                                                );
                                                ui.end_row();
                                            };
                                        egui::Grid::new("settings-grid")
                                            .num_columns(2)
                                            .min_col_width(label_w)
                                            .max_col_width(col1_w)
                                            .spacing(grid_spacing)
                                            .show(ui, |ui| {
                                                field_row(ui, "Name", &mut draft.name);
                                                field_row(ui, "Author", &mut draft.author);
                                                field_row(ui, "Main scene", &mut draft.main_scene);
                                                field_row(ui, "Python", &mut draft.python);
                                                field_row(ui, "Icon", &mut draft.icon);
                                                field_row(
                                                    ui,
                                                    "Default font",
                                                    &mut draft.default_font,
                                                );
                                                field_row(ui, "Window width", &mut draft.width);
                                                field_row(ui, "Window height", &mut draft.height);
                                            });
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.heading("Export");
                                        egui::Grid::new("settings-export-grid")
                                            .num_columns(2)
                                            .min_col_width(label_w)
                                            .max_col_width(col1_w)
                                            .spacing(grid_spacing)
                                            .show(ui, |ui| {
                                                field_row(
                                                    ui,
                                                    "Binary name",
                                                    &mut draft.binary_name,
                                                );
                                            });
                                        ui.add_space(4.0);
                                        ui.label("Extra staged files, one per line:");
                                        ui.add(
                                            egui::TextEdit::multiline(&mut draft.include)
                                                .desired_width(f32::INFINITY)
                                                .desired_rows(4),
                                        );
                                    });
                            }
                            SettingsTab::InputMap => {
                                show_input_map_tab(ui, draft);
                            }
                        }
                    });
            });
        if trigger_version_upgrade {
            self.upgrade_project_version();
        }
        if trigger_save {
            self.save_settings();
        }
        if !open {
            self.settings = None;
        }
    }

    fn upgrade_project_version(&mut self) {
        let Some(dir) = self.project_dir.clone() else {
            return;
        };
        let mut manifest = match pite_project::load_manifest(&dir) {
            Ok(m) => m,
            Err(err) => {
                if let Some(draft) = self.settings.as_mut() {
                    draft.error = format!("{err:#}");
                }
                return;
            }
        };
        manifest.project.pite_version = pite_core::VERSION.to_string();
        if let Err(err) = pite_project::save_manifest(&dir, &manifest) {
            if let Some(draft) = self.settings.as_mut() {
                draft.error = format!("{err:#}");
            }
            return;
        }
        if let Some(draft) = self.settings.as_mut() {
            draft.base.project.pite_version = pite_core::VERSION.to_string();
            draft.error.clear();
        }
        self.log(format!(
            "upgraded project version to v{}.",
            pite_core::VERSION
        ));
    }
}

fn show_input_map_tab(ui: &mut egui::Ui, draft: &mut SettingsDraft) {
    ui.horizontal(|ui| {
        let btn_w = 72.0;
        let input_w = (ui.available_width() - btn_w - 8.0).max(120.0);
        let resp = ui.add(
            egui::TextEdit::singleline(&mut draft.new_action_name)
                .hint_text("New action name (e.g. jump, move_left)…")
                .desired_width(input_w),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("+ Add").clicked() || enter {
            let name = draft.new_action_name.trim().to_string();
            if name.is_empty() {
                draft.error = "action name cannot be empty".to_string();
            } else {
                draft.input_map.actions.entry(name.clone()).or_default();
                draft.collapsed_actions.remove(&name);
                draft.new_action_name.clear();
                draft.input_dirty = true;
                draft.error.clear();
            }
        }
    });
    ui.add_space(4.0);
    ui.separator();

    let mut remove_action: Option<String> = None;
    let action_names: Vec<String> = draft.input_map.actions.keys().cloned().collect();

    egui::ScrollArea::vertical()
        .id_salt("settings_input_map_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if action_names.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("No input actions defined yet.")
                            .color(crate::theme::FAINT),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Add an action above, then click + Bind to capture a key or mouse button.",
                        )
                        .small()
                        .color(crate::theme::FAINT),
                    );
                });
                return;
            }

            for action in &action_names {
                let is_collapsed = draft.collapsed_actions.contains(action);
                let is_listening = draft.listening_action.as_deref() == Some(action.as_str());
                let binding_count = draft
                    .input_map
                    .actions
                    .get(action)
                    .map_or(0, Vec::len);

                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(24, 29, 35))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let caret = if is_collapsed {
                                regular::CARET_RIGHT
                            } else {
                                regular::CARET_DOWN
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(caret).color(crate::theme::FAINT),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                if is_collapsed {
                                    draft.collapsed_actions.remove(action);
                                } else {
                                    draft.collapsed_actions.insert(action.clone());
                                }
                            }
                            ui.strong(action);
                            ui.label(
                                egui::RichText::new(format!("({binding_count})"))
                                    .small()
                                    .color(crate::theme::FAINT),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(regular::TRASH)
                                        .on_hover_text("Remove action")
                                        .clicked()
                                    {
                                        remove_action = Some(action.clone());
                                    }
                                    if ui
                                        .small_button(format!("{} Bind", regular::PLUS))
                                        .on_hover_text("Listen for key or mouse button")
                                        .clicked()
                                    {
                                        draft.collapsed_actions.remove(action);
                                        draft.listening_action = Some(action.clone());
                                        draft.error.clear();
                                    }
                                },
                            );
                        });
                    });

                if !is_collapsed {
                    ui.indent(format!("action_bindings_{action}"), |ui| {
                        if let Some(bindings) = draft.input_map.actions.get_mut(action) {
                            let mut remove_idx: Option<usize> = None;
                            for (idx, b) in bindings.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let icon = if b.contains("Mouse") {
                                        regular::CURSOR
                                    } else {
                                        regular::KEYBOARD
                                    };
                                    ui.label(egui::RichText::new(icon).color(crate::theme::FAINT));
                                    ui.monospace(b);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("×")
                                                .on_hover_text("Remove binding")
                                                .clicked()
                                            {
                                                remove_idx = Some(idx);
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(idx) = remove_idx {
                                bindings.remove(idx);
                                draft.input_dirty = true;
                            }

                            if is_listening {
                                let mut cancel_hovered = false;
                                let mut esc_hovered = false;
                                let mut captured: Option<String> = None;
                                let mut cancelled = false;

                                egui::Frame::new()
                                    .fill(egui::Color32::from_rgb(18, 46, 44))
                                    .stroke(egui::Stroke::new(1.0, crate::theme::ACCENT))
                                    .corner_radius(4.0)
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(
                                                    "Press any key or mouse button…",
                                                )
                                                .color(crate::theme::TEXT),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let cancel_resp = ui.small_button("Cancel");
                                                    cancel_hovered = cancel_resp.hovered();
                                                    if cancel_resp.clicked() {
                                                        cancelled = true;
                                                    }
                                                    let esc_resp = ui
                                                        .small_button("Esc")
                                                        .on_hover_text("Bind Escape key");
                                                    esc_hovered = esc_resp.hovered();
                                                    if esc_resp.clicked() {
                                                        captured = Some("Escape".to_string());
                                                    }
                                                },
                                            );
                                        });
                                    });

                                if !cancelled && captured.is_none() {
                                    captured = capture_input_chord(
                                        ui,
                                        cancel_hovered || esc_hovered,
                                        &mut cancelled,
                                    );
                                }

                                if cancelled {
                                    draft.listening_action = None;
                                } else if let Some(chord) = captured {
                                    if !bindings.contains(&chord) {
                                        bindings.push(chord);
                                        draft.input_dirty = true;
                                    }
                                    draft.listening_action = None;
                                    draft.error.clear();
                                }
                            }
                        }
                    });
                }
                ui.add_space(4.0);
            }
        });

    if let Some(name) = remove_action {
        draft.input_map.actions.remove(&name);
        draft.collapsed_actions.remove(&name);
        if draft.listening_action.as_deref() == Some(name.as_str()) {
            draft.listening_action = None;
        }
        draft.input_dirty = true;
    }
}

fn capture_input_chord(ui: &egui::Ui, ignore_mouse: bool, cancelled: &mut bool) -> Option<String> {
    ui.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            *cancelled = true;
            return None;
        }
        let mut parts: Vec<&'static str> = Vec::new();
        if i.modifiers.ctrl {
            parts.push("Control");
        }
        if i.modifiers.shift {
            parts.push("Shift");
        }
        if i.modifiers.alt {
            parts.push("Alt");
        }

        if let Some(key_name) = pressed_canonical_key(i) {
            parts.push(key_name);
            return Some(parts.join("+"));
        }
        if !ignore_mouse {
            if i.pointer.primary_pressed() {
                parts.push("MouseLeft");
                return Some(parts.join("+"));
            }
            if i.pointer.secondary_pressed() {
                parts.push("MouseRight");
                return Some(parts.join("+"));
            }
            if i.pointer.button_pressed(egui::PointerButton::Middle) {
                parts.push("MouseMiddle");
                return Some(parts.join("+"));
            }
        }
        None
    })
}

fn pressed_canonical_key(input: &egui::InputState) -> Option<&'static str> {
    KEYS_MAP
        .iter()
        .find(|(k, _)| input.key_pressed(*k))
        .map(|(_, name)| *name)
}
