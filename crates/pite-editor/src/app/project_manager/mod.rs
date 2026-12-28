// SPDX-License-Identifier: MIT OR Apache-2.0
//! Standalone Project Manager view for creating, importing, pinning, running, and opening projects.

mod new_modal;

use std::path::{Path, PathBuf};

use anyhow::Result;
use eframe::egui;
use egui_phosphor::regular;

use crate::theme;

use super::assets_fs::open_directory_in_file_manager;
use new_modal::{
    default_projects_parent, resolve_main_scene, show_new_project_modal, NewProjectDraft,
};

pub type AgentScaffoldHook = fn(&Path) -> Result<()>;

const ICON_SIZE: f32 = 40.0;
const MAX_ICON_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SCAN_DEPTH: usize = 4;

pub(super) enum ManagerAction {
    OpenScene(PathBuf),
}

enum EntryStatus {
    Ok {
        name: String,
        pite_version: String,
        icon_path: Option<PathBuf>,
    },
    Missing,
    InvalidManifest(String),
}

struct ProjectEntryView {
    path: PathBuf,
    last_opened: u64,
    pinned: bool,
    status: EntryStatus,
    icon_tex: Option<egui::TextureHandle>,
    icon_loaded: bool,
}

impl ProjectEntryView {
    fn display_name(&self) -> &str {
        match &self.status {
            EntryStatus::Ok { name, .. } => name.as_str(),
            EntryStatus::Missing | EntryStatus::InvalidManifest(_) => self
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Unknown"),
        }
    }

    fn matches_query(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let q = query.to_lowercase();
        self.display_name().to_lowercase().contains(&q)
            || self.path.to_string_lossy().to_lowercase().contains(&q)
    }

    fn is_openable(&self) -> bool {
        matches!(self.status, EntryStatus::Ok { .. })
    }
}

pub(super) struct ProjectManager {
    entries: Vec<ProjectEntryView>,
    search: String,
    selected: Option<PathBuf>,
    status_message: Option<(String, bool)>,
    notice_popup: Option<(String, String)>,
    new_project_modal: Option<NewProjectDraft>,
    agent_scaffold: Option<AgentScaffoldHook>,
}

impl ProjectManager {
    pub(super) fn new(agent_scaffold: Option<AgentScaffoldHook>) -> Self {
        let mut manager = Self {
            entries: Vec::new(),
            search: String::new(),
            selected: None,
            status_message: None,
            notice_popup: None,
            new_project_modal: None,
            agent_scaffold,
        };
        manager.refresh();
        manager
    }

    pub(super) fn set_error(&mut self, msg: String) {
        self.status_message = Some((msg, true));
    }

    pub(super) fn refresh(&mut self) {
        let store = match pite_project::load_recent_projects() {
            Ok(store) => store,
            Err(err) => {
                self.entries.clear();
                self.status_message = Some((format!("Cannot load projects list: {err:#}"), true));
                return;
            }
        };
        self.entries = store
            .sorted()
            .into_iter()
            .map(inspect_project_entry)
            .collect();
        if self
            .selected
            .as_ref()
            .is_some_and(|sel| !self.entries.iter().any(|e| &e.path == sel))
        {
            self.selected = None;
        }
        if self.selected.is_none() {
            self.selected = self.entries.first().map(|e| e.path.clone());
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> Option<ManagerAction> {
        let ctx = ui.ctx().clone();
        let mut action: Option<ManagerAction> = None;

        if let Some(created_dir) =
            show_new_project_modal(&ctx, &mut self.new_project_modal, self.agent_scaffold)
        {
            self.refresh();
            action = self.open_project(&created_dir);
        }
        self.show_notice_popup(&ctx);

        let mut open_target: Option<PathBuf> = None;
        let mut run_target: Option<PathBuf> = None;
        let mut toggle_pin_target: Option<PathBuf> = None;
        let mut remove_target: Option<PathBuf> = None;
        let mut reveal_target: Option<PathBuf> = None;

        egui::Panel::top("pm_header")
            .frame(
                egui::Frame::NONE
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, theme::PANEL_STROKE))
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| {
                self.draw_header(ui);
            });

        let mut dismiss_status = false;
        if let Some((msg, is_err)) = &self.status_message {
            let color = if *is_err {
                egui::Color32::from_rgb(240, 100, 100)
            } else {
                theme::FAINT
            };
            egui::Panel::bottom("pm_status")
                .frame(
                    egui::Frame::NONE
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(1.0, theme::PANEL_STROKE))
                        .inner_margin(egui::Margin::symmetric(20, 8)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(msg).small().color(color));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new("×").frame(false))
                                .on_hover_text("Dismiss")
                                .clicked()
                            {
                                dismiss_status = true;
                            }
                        });
                    });
                });
        }
        if dismiss_status {
            self.status_message = None;
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                if self.new_project_modal.is_none()
                    && !ctx.text_edit_focused()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    if let Some(sel) = self.selected.clone() {
                        open_target = Some(sel);
                    }
                }

                let now_secs = pite_project::now_unix_secs();
                let query = self.search.trim().to_string();
                let visible_indices: Vec<usize> = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.matches_query(&query))
                    .map(|(idx, _)| idx)
                    .collect();

                if self.entries.is_empty() {
                    self.draw_empty_state(ui);
                    return;
                }
                if visible_indices.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(48.0);
                        ui.label(
                            egui::RichText::new("No projects match your filter.")
                                .color(theme::FAINT),
                        );
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .id_salt("pm_project_list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for idx in visible_indices {
                            let is_selected = self
                                .selected
                                .as_ref()
                                .is_some_and(|sel| sel == &self.entries[idx].path);
                            let entry = &mut self.entries[idx];
                            ensure_entry_icon(&ctx, entry);
                            let row_action = draw_project_row(ui, entry, is_selected, now_secs);
                            match row_action {
                                RowAction::None => {}
                                RowAction::Select => self.selected = Some(entry.path.clone()),
                                RowAction::Open => {
                                    self.selected = Some(entry.path.clone());
                                    open_target = Some(entry.path.clone());
                                }
                                RowAction::Run => run_target = Some(entry.path.clone()),
                                RowAction::TogglePin => {
                                    toggle_pin_target = Some(entry.path.clone())
                                }
                                RowAction::Reveal => reveal_target = Some(entry.path.clone()),
                                RowAction::Remove => remove_target = Some(entry.path.clone()),
                            }
                            ui.add_space(6.0);
                        }
                    });
            });

        if let Some(dir) = toggle_pin_target {
            if let Err(err) = pite_project::toggle_project_pin(&dir) {
                self.status_message = Some((format!("Cannot update pin: {err:#}"), true));
            } else {
                self.refresh();
            }
        }
        if let Some(dir) = remove_target {
            if let Err(err) = pite_project::remove_project(&dir) {
                self.status_message = Some((format!("Cannot remove project: {err:#}"), true));
            } else {
                self.refresh();
            }
        }
        if let Some(dir) = reveal_target {
            open_directory_in_file_manager(&dir);
        }
        if let Some(dir) = run_target {
            self.run_project(&dir);
        }
        if let Some(dir) = open_target {
            if let Some(act) = self.open_project(&dir) {
                action = Some(act);
            }
        }

        action
    }

    fn draw_header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{}  Pite Projects", regular::CUBE))
                    .heading()
                    .color(theme::TEXT),
            );
            ui.add_space(16.0);

            let right_controls_w = 390.0;
            let search_w = (ui.available_width() - right_controls_w).clamp(160.0, 320.0);
            egui::Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(egui::Stroke::new(1.0, theme::PANEL_STROKE))
                .corner_radius(theme::CORNER_RADIUS)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(regular::MAGNIFYING_GLASS).color(theme::FAINT),
                        );
                        let input_w = (search_w - 42.0).max(80.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Search projects…")
                                .frame(egui::Frame::NONE)
                                .desired_width(input_w),
                        );
                        if !self.search.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(egui::RichText::new("×").color(theme::FAINT))
                                        .frame(false),
                                )
                                .on_hover_text("Clear search")
                                .clicked()
                        {
                            self.search.clear();
                        }
                    });
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let new_btn = egui::Button::new(
                    egui::RichText::new(format!("{} New Project", regular::PLUS))
                        .color(theme::TEXT),
                )
                .fill(theme::ACCENT);
                if ui.add(new_btn).clicked() {
                    self.new_project_modal = Some(NewProjectDraft::new(
                        default_projects_parent(),
                        self.agent_scaffold.is_some(),
                    ));
                }
                if ui
                    .button(format!("{} Import…", regular::FOLDER_OPEN))
                    .on_hover_text("Add an existing folder containing pite.toml")
                    .clicked()
                {
                    self.import_project_via_dialog();
                }
                if ui
                    .button(format!("{} Scan…", regular::MAGNIFYING_GLASS))
                    .on_hover_text("Recursively scan a folder for Pite projects")
                    .clicked()
                {
                    self.scan_projects_via_dialog();
                }
                if ui
                    .button(regular::ARROWS_CLOCKWISE)
                    .on_hover_text("Refresh project list")
                    .clicked()
                {
                    self.refresh();
                }
            });
        });
    }

    fn draw_empty_state(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(80.0);
            ui.label(
                egui::RichText::new(regular::FOLDER_OPEN)
                    .size(36.0)
                    .color(theme::FAINT),
            );
            ui.add_space(12.0);
            ui.label(egui::RichText::new("No projects yet").heading());
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Create a new project or import an existing folder.")
                    .color(theme::FAINT),
            );
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let new_btn = egui::Button::new(
                    egui::RichText::new(format!("{} New Project", regular::PLUS))
                        .color(theme::TEXT),
                )
                .fill(theme::ACCENT);
                if ui.add(new_btn).clicked() {
                    self.new_project_modal = Some(NewProjectDraft::new(
                        default_projects_parent(),
                        self.agent_scaffold.is_some(),
                    ));
                }
                if ui
                    .button(format!("{} Import Existing…", regular::FOLDER_OPEN))
                    .clicked()
                {
                    self.import_project_via_dialog();
                }
            });
        });
    }

    fn import_project_via_dialog(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        if !dir.join(pite_project::MANIFEST_FILE).is_file() {
            self.notice_popup = Some((
                "Not a Pite Project".to_string(),
                format!(
                    "Selected folder does not contain {}:\n{}",
                    pite_project::MANIFEST_FILE,
                    pite_project::strip_verbatim_prefix(&dir.to_string_lossy())
                ),
            ));
            return;
        }
        if let Err(err) = pite_project::record_project_open(&dir) {
            self.notice_popup = Some(("Cannot Add Project".to_string(), format!("{err:#}")));
            return;
        }
        self.selected = Some(dir);
        self.status_message = None;
        self.refresh();
    }

    fn scan_projects_via_dialog(&mut self) {
        let Some(root) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let found = pite_project::scan_projects_in(&root, MAX_SCAN_DEPTH);
        if found.is_empty() {
            self.notice_popup = Some((
                "No Projects Found".to_string(),
                format!(
                    "No folders containing {} were found under:\n{}",
                    pite_project::MANIFEST_FILE,
                    pite_project::strip_verbatim_prefix(&root.to_string_lossy())
                ),
            ));
            return;
        }
        match pite_project::register_projects(&found) {
            Ok(added) => {
                self.refresh();
                self.notice_popup = Some((
                    "Scan Complete".to_string(),
                    format!("Scanned {} project(s); added {added} new.", found.len()),
                ));
            }
            Err(err) => {
                self.notice_popup = Some(("Scan Failed".to_string(), format!("{err:#}")));
            }
        }
    }

    fn show_notice_popup(&mut self, ctx: &egui::Context) {
        let Some((title, message)) = self.notice_popup.clone() else {
            return;
        };
        let mut open = true;
        let mut close_clicked = false;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(message);
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("OK").color(theme::TEXT))
                                .fill(theme::ACCENT),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        if !open || close_clicked {
            self.notice_popup = None;
        }
    }

    fn open_project(&mut self, dir: &Path) -> Option<ManagerAction> {
        let scene_path = match resolve_main_scene(dir) {
            Ok(path) => path,
            Err(msg) => {
                self.status_message = Some((msg, true));
                return None;
            }
        };
        let _ = pite_project::record_project_open(dir);
        self.status_message = None;
        Some(ManagerAction::OpenScene(scene_path))
    }

    fn run_project(&mut self, dir: &Path) {
        let scene_path = match resolve_main_scene(dir) {
            Ok(path) => path,
            Err(msg) => {
                self.status_message = Some((msg, true));
                return;
            }
        };
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(err) => {
                self.status_message = Some((format!("Cannot locate pite binary: {err}"), true));
                return;
            }
        };
        match std::process::Command::new(exe)
            .arg("run")
            .arg(&scene_path)
            .current_dir(dir)
            .spawn()
        {
            Ok(_) => {
                let _ = pite_project::record_project_open(dir);
                self.status_message = Some((format!("Launched {}", dir.display()), false));
            }
            Err(err) => {
                self.status_message = Some((format!("Cannot launch project: {err}"), true));
            }
        }
    }
}

enum RowAction {
    None,
    Select,
    Open,
    Run,
    TogglePin,
    Reveal,
    Remove,
}

fn draw_project_row(
    ui: &mut egui::Ui,
    entry: &ProjectEntryView,
    is_selected: bool,
    now_secs: u64,
) -> RowAction {
    let mut action = RowAction::None;
    let mut info_click_right = 0.0_f32;
    let fill = if is_selected {
        theme::SELECTED_ROW
    } else {
        theme::PANEL
    };
    let stroke = if is_selected {
        egui::Stroke::new(1.0, theme::ACCENT)
    } else {
        egui::Stroke::new(1.0, theme::PANEL_STROKE)
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                draw_project_icon(ui, entry);
                ui.add_space(10.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(entry.display_name())
                                .strong()
                                .color(theme::TEXT),
                        );
                        match &entry.status {
                            EntryStatus::Ok { pite_version, .. } => {
                                ui.label(
                                    egui::RichText::new(format!("v{pite_version}"))
                                        .small()
                                        .color(theme::FAINT),
                                );
                            }
                            EntryStatus::Missing => {
                                ui.label(
                                    egui::RichText::new("Missing folder")
                                        .small()
                                        .color(egui::Color32::from_rgb(240, 100, 100)),
                                );
                            }
                            EntryStatus::InvalidManifest(err) => {
                                ui.label(
                                    egui::RichText::new("Invalid manifest")
                                        .small()
                                        .color(egui::Color32::from_rgb(240, 100, 100)),
                                )
                                .on_hover_text(err);
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(pite_project::strip_verbatim_prefix(
                            &entry.path.to_string_lossy(),
                        ))
                        .small()
                        .color(theme::FAINT),
                    );
                });

                let right_resp =
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let menu_resp = ui
                            .menu_button(regular::DOTS_THREE_VERTICAL, |ui| {
                                super::apply_menu_text_style(ui);
                                let reveal_enabled = entry.path.is_dir();
                                if ui
                                    .add_enabled(
                                        reveal_enabled,
                                        egui::Button::new("Reveal in File Manager"),
                                    )
                                    .clicked()
                                {
                                    action = RowAction::Reveal;
                                    ui.close();
                                }
                                if ui.button("Remove from List").clicked() {
                                    action = RowAction::Remove;
                                    ui.close();
                                }
                            })
                            .response;

                        let open_btn = if is_selected && entry.is_openable() {
                            egui::Button::new(egui::RichText::new("Open").color(theme::TEXT))
                                .fill(theme::ACCENT)
                        } else {
                            egui::Button::new("Open")
                        };
                        let open_resp = ui.add_enabled(entry.is_openable(), open_btn);
                        if open_resp.clicked() {
                            action = RowAction::Open;
                        }
                        let run_resp = ui
                            .add_enabled(
                                entry.is_openable(),
                                egui::Button::new(format!("{} Run", regular::PLAY)),
                            )
                            .on_hover_text("Launch game without opening the editor");
                        if run_resp.clicked() {
                            action = RowAction::Run;
                        }

                        let pin_color = if entry.pinned {
                            theme::ACCENT
                        } else {
                            theme::FAINT
                        };
                        let pin_resp = ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(regular::PUSH_PIN).color(pin_color),
                                )
                                .frame(false),
                            )
                            .on_hover_text(if entry.pinned { "Unpin" } else { "Pin to top" });
                        if pin_resp.clicked() {
                            action = RowAction::TogglePin;
                        }

                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format_relative_time(entry.last_opened, now_secs))
                                .small()
                                .color(theme::FAINT),
                        );

                        menu_resp
                            .rect
                            .left()
                            .min(open_resp.rect.left())
                            .min(run_resp.rect.left())
                            .min(pin_resp.rect.left())
                    });
                info_click_right = right_resp.inner - 8.0;
            });
        });

    let row_rect = frame_resp.response.rect;
    let info_rect = egui::Rect::from_min_max(
        row_rect.min,
        egui::pos2(info_click_right.max(row_rect.left()), row_rect.bottom()),
    );
    if matches!(action, RowAction::None) && info_rect.width() > 0.0 {
        let interact = ui.interact(
            info_rect,
            ui.scope_id().with(("pm_row", &entry.path)),
            egui::Sense::click(),
        );
        if interact.double_clicked() && entry.is_openable() {
            action = RowAction::Open;
        } else if interact.clicked() {
            action = RowAction::Select;
        }
    }
    action
}

fn draw_project_icon(ui: &mut egui::Ui, entry: &ProjectEntryView) {
    let size = egui::vec2(ICON_SIZE, ICON_SIZE);
    if let Some(tex) = &entry.icon_tex {
        ui.add(
            egui::Image::new(tex)
                .fit_to_exact_size(size)
                .corner_radius(theme::CORNER_RADIUS),
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, theme::CORNER_RADIUS, theme::BG);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            regular::CUBE,
            egui::FontId::proportional(20.0),
            theme::FAINT,
        );
    }
}

fn inspect_project_entry(entry: &pite_project::RecentProject) -> ProjectEntryView {
    let path = PathBuf::from(&entry.path);
    let status = if !path.is_dir() {
        EntryStatus::Missing
    } else {
        match pite_project::load_manifest(&path) {
            Ok(manifest) => {
                let icon_path = if manifest.project.icon.trim().is_empty() {
                    None
                } else {
                    pite_project::resolve_res(&path, &manifest.project.icon).filter(|p| p.is_file())
                };
                EntryStatus::Ok {
                    name: manifest.project.name,
                    pite_version: manifest.project.pite_version,
                    icon_path,
                }
            }
            Err(err) => EntryStatus::InvalidManifest(format!("{err:#}")),
        }
    };
    ProjectEntryView {
        path,
        last_opened: entry.last_opened,
        pinned: entry.pinned,
        status,
        icon_tex: None,
        icon_loaded: false,
    }
}

fn ensure_entry_icon(ctx: &egui::Context, entry: &mut ProjectEntryView) {
    if entry.icon_loaded {
        return;
    }
    entry.icon_loaded = true;
    let EntryStatus::Ok {
        icon_path: Some(path),
        ..
    } = &entry.status
    else {
        return;
    };
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() > MAX_ICON_BYTES {
        return;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let Ok(img) = image::load_from_memory(&bytes) else {
        return;
    };
    let rgba = img.to_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    let name = format!("pm_icon_{}", entry.path.display());
    entry.icon_tex = Some(ctx.load_texture(name, color, egui::TextureOptions::LINEAR));
}

fn format_relative_time(timestamp: u64, now_secs: u64) -> String {
    if timestamp == 0 {
        return "Never".to_string();
    }
    let elapsed = now_secs.saturating_sub(timestamp);
    if elapsed < 60 {
        "Just now".to_string()
    } else if elapsed < 3_600 {
        format!("{}m ago", elapsed / 60)
    } else if elapsed < 86_400 {
        format!("{}h ago", elapsed / 3_600)
    } else {
        format!("{}d ago", elapsed / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_time_formats_sensibly() {
        assert_eq!(format_relative_time(0, 1_000), "Never");
        assert_eq!(format_relative_time(980, 1_000), "Just now");
        assert_eq!(format_relative_time(880, 1_000), "2m ago");
        assert_eq!(format_relative_time(1_000, 8_200), "2h ago");
        assert_eq!(format_relative_time(1_000, 260_200), "3d ago");
    }

    #[test]
    fn search_filter_matches_name_and_path() {
        let entry = ProjectEntryView {
            path: PathBuf::from("/games/lantern-stack"),
            last_opened: 100,
            pinned: false,
            status: EntryStatus::Ok {
                name: "Lantern Demo".to_string(),
                pite_version: "0.7.0".to_string(),
                icon_path: None,
            },
            icon_tex: None,
            icon_loaded: true,
        };
        assert!(entry.matches_query(""));
        assert!(entry.matches_query("lantern"));
        assert!(entry.matches_query("DEMO"));
        assert!(entry.matches_query("/games/"));
        assert!(!entry.matches_query("pong"));
    }

    #[test]
    fn new_project_draft_validation() {
        let tmp = std::env::temp_dir().join(format!("pite-pm-draft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("taken")).unwrap();

        let mut draft = NewProjectDraft::new(tmp.clone(), true);
        assert!(draft.validate().is_err());

        draft.name = "a/b".to_string();
        assert!(draft.validate().is_err());

        draft.name = "taken".to_string();
        assert!(draft.validate().is_err());

        draft.name = "fresh".to_string();
        assert!(draft.validate().is_ok());

        std::fs::remove_dir_all(&tmp).ok();
    }
}
