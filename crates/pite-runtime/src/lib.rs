// SPDX-License-Identifier: MIT OR Apache-2.0
//! Orchestrates the game runtime loop, windowing, physics ticks, and hot reload.

mod anim;
mod app;
pub mod headless;
mod input;
pub mod pack;
mod particles;
mod scenes;
mod session;

pub use app::{run_scene, run_with_options, RunOptions, DEFAULT_ICON_PNG};
pub use headless::run_headless_ipc;
pub use scenes::{resolve_default_scene, resolve_scene_arg};
pub use session::{GameSession, SessionOptions};
