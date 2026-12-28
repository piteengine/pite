// SPDX-License-Identifier: MIT OR Apache-2.0
//! New Project creation modal for the Project Manager.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_phosphor::regular;

use super::AgentScaffoldHook;

pub(super) struct NewProjectDraft {
    pub(super) name: String,
    pub(super) parent_dir: PathBuf,
    pub(super) template: Option<String>,
    pub(super) include_agent_files: bool,
    pub(super) error: String,
}

impl NewProjectDraft {
    pub(super) fn new(default_parent: PathBuf, has_agent_hook: bool) -> Self {
        Self {
            name: String::new(),
            parent_dir: default_parent,
            template: None,
            include_agent_files: has_agent_hook,
            error: String::new(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Project name cannot be empty.".to_string());
        }
        if name.contains('/') || name.contains('\\') || name == "." || name == ".." {
            return Err("Project name must be a single folder name.".to_string());
        }
        if self.parent_dir.as_os_str().is_empty() {
            return Err("Choose a destination folder.".to_string());
        }
        let target = self.parent_dir.join(name);
        if target.exists() {
            return Err(format!("Folder already exists: {}", target.display()));
        }
        Ok(())
    }

    fn target_dir(&self) -> PathBuf {
        let name = self.name.trim();
        if name.is_empty() {
            self.parent_dir.clone()
        } else {
            self.parent_dir.join(name)
        }
    }
}

pub(super) fn show_new_project_modal(
    ctx: &egui::Context,
    draft_slot: &mut Option<NewProjectDraft>,
    agent_scaffold: Option<AgentScaffoldHook>,
) -> Option<PathBuf> {
    let mut open = draft_slot.is_some();
    let mut created_dir = None;
    let mut should_create = false;
    let mut should_cancel = false;

    egui::Window::new("New Project")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            let Some(draft) = draft_slot.as_mut() else {
                return;
            };
            let label_w = 88.0;
            let field_w = 340.0;
            let grid_w = label_w + 10.0 + field_w;
            ui.set_width(grid_w);
            ui.add_space(4.0);
            egui::Grid::new("pm_new_project_grid")
                .num_columns(2)
                .spacing([10.0, 10.0])
                .min_col_width(label_w)
                .show(ui, |ui| {
                    ui.label("Name");
                    let name_resp = ui.add(
                        egui::TextEdit::singleline(&mut draft.name)
                            .hint_text("my-game")
                            .desired_width(field_w),
                    );
                    if name_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        should_create = true;
                    }
                    ui.end_row();

                    ui.label("Location");
                    ui.horizontal(|ui| {
                        let mut dir_text = pite_project::strip_verbatim_prefix(
                            &draft.parent_dir.to_string_lossy(),
                        );
                        let browse_w = 34.0;
                        let input_w = (field_w - browse_w - 8.0).max(120.0);
                        if ui
                            .add(egui::TextEdit::singleline(&mut dir_text).desired_width(input_w))
                            .changed()
                        {
                            draft.parent_dir = PathBuf::from(dir_text);
                        }
                        if ui
                            .add_sized([browse_w, 24.0], egui::Button::new(regular::FOLDER_OPEN))
                            .on_hover_text("Browse destination folder")
                            .clicked()
                        {
                            if let Some(picked) = rfd::FileDialog::new()
                                .set_directory(&draft.parent_dir)
                                .pick_folder()
                            {
                                draft.parent_dir = picked;
                                draft.error.clear();
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Template");
                    let selected_label = draft
                        .template
                        .as_deref()
                        .and_then(|id| {
                            pite_project::TEMPLATES
                                .iter()
                                .find(|(tid, _)| *tid == id)
                                .map(|(_, label)| *label)
                        })
                        .unwrap_or("Blank Project");
                    egui::ComboBox::from_id_salt("pm_new_project_template")
                        .width(field_w)
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.template, None, "Blank Project");
                            for (id, label) in pite_project::TEMPLATES {
                                ui.selectable_value(
                                    &mut draft.template,
                                    Some((*id).to_string()),
                                    *label,
                                );
                            }
                        });
                    ui.end_row();
                });

            if agent_scaffold.is_some() {
                ui.add_space(6.0);
                crate::theme::check_box(
                    ui,
                    &mut draft.include_agent_files,
                    "Include AI agent files (.mcp.json & skill)",
                );
            }

            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "Will create: {}",
                    pite_project::strip_verbatim_prefix(&draft.target_dir().to_string_lossy())
                ))
                .small()
                .color(crate::theme::FAINT),
            );

            if !draft.error.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(&draft.error)
                        .small()
                        .color(egui::Color32::from_rgb(240, 100, 100)),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let create_btn = egui::Button::new(
                        egui::RichText::new("Create & Open").color(crate::theme::TEXT),
                    )
                    .fill(crate::theme::ACCENT);
                    if ui.add(create_btn).clicked() {
                        should_create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        should_cancel = true;
                    }
                });
            });
        });

    if should_create {
        if let Some(draft) = draft_slot.as_mut() {
            match draft.validate() {
                Ok(()) => match create_project_on_disk(draft, agent_scaffold) {
                    Ok(dir) => created_dir = Some(dir),
                    Err(msg) => draft.error = msg,
                },
                Err(msg) => draft.error = msg,
            }
        }
    }

    if !open || should_cancel || created_dir.is_some() {
        *draft_slot = None;
    }

    created_dir
}

fn create_project_on_disk(
    draft: &NewProjectDraft,
    agent_scaffold: Option<AgentScaffoldHook>,
) -> Result<PathBuf, String> {
    let dir = pite_project::create_project(
        &draft.parent_dir,
        draft.name.trim(),
        draft.template.as_deref(),
    )
    .map_err(|e| format!("{e:#}"))?;
    let _ = pite_assets::reimport_project(&dir);
    if draft.include_agent_files {
        if let Some(hook) = agent_scaffold {
            if let Err(err) = hook(&dir) {
                return Err(format!(
                    "Project created at {}, but agent files failed: {err:#}",
                    dir.display()
                ));
            }
        }
    }
    if let Err(err) = pite_project::trust_workspace(&dir) {
        return Err(format!(
            "Project created at {}, but trusting workspace failed: {err:#}",
            dir.display()
        ));
    }
    let _ = pite_project::record_project_open(&dir);
    Ok(dir)
}

pub(super) fn default_projects_parent() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub(super) fn resolve_main_scene(project_dir: &Path) -> Result<PathBuf, String> {
    let manifest = pite_project::load_manifest(project_dir).map_err(|e| format!("{e:#}"))?;
    let main_scene = &manifest.project.main_scene;
    let scene_path = pite_project::resolve_res(project_dir, main_scene)
        .ok_or_else(|| format!("Invalid main_scene path: {main_scene}"))?;
    if !scene_path.is_file() {
        return Err(format!("Main scene not found: {}", scene_path.display()));
    }
    Ok(scene_path)
}
