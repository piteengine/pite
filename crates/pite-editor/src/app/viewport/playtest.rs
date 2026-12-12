// SPDX-License-Identifier: MIT OR Apache-2.0
//! Playtest lifecycle and game-input forwarding for the editor viewport.

use std::time::Instant;

use eframe::egui;
use pite_runtime::{GameSession, SessionOptions};

use super::super::{EditorApp, Tab};
use super::viewport_cursor;

/// egui keys forwarded to the running scene, with the `pite.held` /
/// `pite.pressed` names scripts use. Level-read each frame while playing.
const GAME_KEYS: &[(egui::Key, &str)] = &[
    (egui::Key::Space, "Space"),
    (egui::Key::Enter, "Enter"),
    (egui::Key::Escape, "Escape"),
    (egui::Key::Tab, "Tab"),
    (egui::Key::Backspace, "Backspace"),
    (egui::Key::ArrowLeft, "ArrowLeft"),
    (egui::Key::ArrowRight, "ArrowRight"),
    (egui::Key::ArrowUp, "ArrowUp"),
    (egui::Key::ArrowDown, "ArrowDown"),
    (egui::Key::A, "A"),
    (egui::Key::B, "B"),
    (egui::Key::C, "C"),
    (egui::Key::D, "D"),
    (egui::Key::E, "E"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::I, "I"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::L, "L"),
    (egui::Key::M, "M"),
    (egui::Key::N, "N"),
    (egui::Key::O, "O"),
    (egui::Key::P, "P"),
    (egui::Key::Q, "Q"),
    (egui::Key::R, "R"),
    (egui::Key::S, "S"),
    (egui::Key::T, "T"),
    (egui::Key::U, "U"),
    (egui::Key::V, "V"),
    (egui::Key::W, "W"),
    (egui::Key::X, "X"),
    (egui::Key::Y, "Y"),
    (egui::Key::Z, "Z"),
    (egui::Key::Num0, "0"),
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
    (egui::Key::Num4, "4"),
    (egui::Key::Num5, "5"),
    (egui::Key::Num6, "6"),
    (egui::Key::Num7, "7"),
    (egui::Key::Num8, "8"),
    (egui::Key::Num9, "9"),
];

impl EditorApp {
    pub(in super::super) fn toggle_play(&mut self) {
        if !self.playing && !self.workspace_trusted {
            self.trust_modal_open = true;
            return;
        }
        // A fresh run starts from what is on disk: persist the open scene and
        // script first. Resuming from Pause must not save playtest mutations.
        if !self.playing && !self.play_session_active {
            self.save_all();
            self.play_session_active = true;
        }
        self.playing = !self.playing;
        if self.playing {
            self.switch_workspace_tab(Tab::Viewport);
        }
        self.last_frame = Instant::now();
        pite_script::input_clear();
    }

    /// Pause without starting or saving a session. The playtest state stays in
    /// memory so a warning modal can be answered without losing progress.
    pub(in super::super) fn pause_playtest(&mut self) {
        if !self.playing {
            return;
        }
        self.playing = false;
        self.last_frame = Instant::now();
        pite_script::input_clear();
    }

    /// Forward viewport input to the running scene's script input state.
    /// Reads level state (`key_down`) and lets `input_set_key` derive edges;
    /// runs before `session.frame()` so scripts consume this frame's state.
    pub(in super::super) fn pump_game_input(&mut self, ctx: &egui::Context) {
        let (view_w, view_h) = self.view_size;
        self.session.set_viewport(view_w, view_h);
        if !(self.playing && self.viewport_hovered) || self.playtest_save_modal_open {
            // Input is not being forwarded this frame (pointer left the viewport
            // or a modal took focus). Release held keys instead of leaving the
            // last forwarded state stuck in the running scene.
            pite_script::input_release_all();
            return;
        }
        let rect = self.viewport_rect;
        ctx.input(|i| {
            for (key, name) in GAME_KEYS {
                pite_script::input_set_key(name, i.key_down(*key));
            }
            pite_script::input_set_key("Shift", i.modifiers.shift);
            pite_script::input_set_key("Control", i.modifiers.ctrl);
            pite_script::input_set_key("Alt", i.modifiers.alt);
            if let (Some(rect), Some(pos)) = (rect, i.pointer.hover_pos()) {
                if let Some((x, y)) = viewport_cursor(rect, (view_w, view_h), pos) {
                    pite_script::input_set_mouse(x, y);
                }
            }
            pite_script::input_set_key(
                "MouseLeft",
                i.pointer.button_down(egui::PointerButton::Primary),
            );
            pite_script::input_set_key(
                "MouseRight",
                i.pointer.button_down(egui::PointerButton::Secondary),
            );
            pite_script::input_set_key(
                "MouseMiddle",
                i.pointer.button_down(egui::PointerButton::Middle),
            );
        });
    }

    pub(in super::super) fn stop(&mut self) {
        pite_script::input_clear();
        match GameSession::open_with_options(
            &self.scene_path,
            SessionOptions {
                no_reload: false,
                safe_mode: !self.workspace_trusted,
                allow_plugin_errors: true,
            },
        ) {
            Ok(mut session) => {
                session.set_pause_on_error(true);
                self.session = session;
                self.playing = false;
                self.play_session_active = false;
                self.playtest_save_modal_open = false;
                self.playtest_save_action = None;
                self.playtest_save_focus_default = false;
                self.viewport_dirty = true;
            }
            Err(e) => self.log(format!("stop failed: {e:#}")),
        }
    }
}
