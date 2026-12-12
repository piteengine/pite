// SPDX-License-Identifier: MIT OR Apache-2.0
//! Orchestrates the game runtime loop, windowing, physics ticks, and hot reload.

mod anim;
mod app;
mod input;
pub mod pack;
mod scenes;
mod session;

pub use app::{run_scene, run_with_options, RunOptions, DEFAULT_ICON_PNG};
pub use scenes::{resolve_default_scene, resolve_scene_arg};
pub use session::{GameSession, SessionOptions};
