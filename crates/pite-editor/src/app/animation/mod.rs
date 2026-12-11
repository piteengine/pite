// SPDX-License-Identifier: MIT OR Apache-2.0
//! AnimationPlayer timeline editor.
//!
//! The editor is split into focused submodules:
//!
//! - [`state`]      — shared editor state (`AnimEditorState`, clipboard, …)
//! - [`selection`]  — sync the editor with the current scene selection
//! - [`library_io`] — loading, saving, and resolving `.ptanim` library files
//! - [`preview`]    — non-destructive preview application and restore
//! - [`commands`]   — undo-friendly library commits and keyframe insertion
//! - [`panel`]      — the animation dock panel (toolbar + dispatch)
//! - [`timeline`]   — track tree, Dope Sheet, and keyframe inspector

mod commands;
mod library_io;
mod panel;
mod preview;
mod selection;
mod state;
mod timeline;

#[cfg(test)]
mod tests;

pub(crate) use state::AnimEditorState;
