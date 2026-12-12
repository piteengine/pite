// SPDX-License-Identifier: MIT OR Apache-2.0
//! Embedded Python 3.12 scripting bridge and gameplay API for the Pite game engine.
//!
//! Powered by PyO3, this crate implements the `ScriptBackend` trait to drive script
//! lifecycle hooks (`_ready`, `_process`, `_physics_process`), provide the public `pite`
//! Python module, and facilitate zero-overhead bidirectional communication between
//! Rust engine nodes and Python gameplay scripts.

mod audio;
pub mod canvas;
pub mod descriptor;
mod host;
mod input;
pub mod physics_bridge;
pub mod plugin_host;
mod python;
mod tween;
pub mod vec2;

use anyhow::Result;

pub use canvas::{DrawCommand, PyCanvas2D};
pub use descriptor::{
    attach_plugin_prop_descriptors, child, node, PyChildDescriptor, PyNodeDescriptor,
    PyPluginPropDescriptor,
};
pub use host::{
    fire_animation_changed, fire_animation_finished, fire_animation_looped, fire_animation_started,
    fire_area_entered, fire_area_exited, fire_body_entered, fire_body_exited, proxy_for,
    resolve_caller, resolve_caller_py, set_current_host, AnimCommand, AnimPlayerSnapshot,
    NodeProxy, ScriptHost,
};
pub use input::{
    action_axis, action_held, action_pressed, action_released, action_vector, input_begin_frame,
    input_clear, input_held, input_mouse, input_pressed, input_release_all, input_released,
    input_set_actions, input_set_key, input_set_mouse, screen_to_world, set_camera_view,
};
#[doc(hidden)]
pub use pastey;
pub use physics_bridge::{current_physics, set_current_physics, with_physics};
pub use plugin_host::{instantiate_entrypoint, PluginHost, RuntimePluginSpec};
pub use pyo3;
pub use python::{
    is_stdlib_module, with_gil, with_gil_delta, InputQueryKind, PyInputQuery, Pyo3Backend,
    ScriptError,
};
pub use tween::{tween_clear, tween_tick};
pub use vec2::Vec2;

pub const RESERVED_METHODS: &[&str] = &["emit", "connect"];

/// Initializes the embedded CPython interpreter with the native `pite` module registered.
pub fn ensure_python_init() {
    python::ensure_init();
}

/// Prepends `dir` to Python's `sys.path` if not already present.
pub fn prepend_sys_path(py: pyo3::Python<'_>, dir: &std::path::Path) -> pyo3::PyResult<()> {
    use pyo3::types::PyAnyMethods as _;
    let sys = py.import("sys")?;
    let path = sys.getattr("path")?;
    let dir_str = dir.to_string_lossy();
    let already = path
        .call_method1("__contains__", (dir_str.as_ref(),))
        .and_then(|v| v.extract::<bool>())
        .unwrap_or(false);
    if !already {
        path.call_method1("insert", (0, dir_str.as_ref()))?;
    }
    Ok(())
}

/// Project root used to resolve `res://` asset refs from Python.
static PROJECT_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

pub fn set_project_dir(dir: Option<std::path::PathBuf>) {
    *PROJECT_DIR.lock().expect("project dir lock") = dir;
}

pub fn project_dir() -> Option<std::path::PathBuf> {
    PROJECT_DIR.lock().expect("project dir lock").clone()
}

/// Per-game OS user data root used to resolve `user://` persistence paths.
static USER_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

pub fn set_user_dir(dir: Option<std::path::PathBuf>) {
    *USER_DIR.lock().expect("user dir lock") = dir;
}

pub fn user_dir() -> Option<std::path::PathBuf> {
    USER_DIR.lock().expect("user dir lock").clone()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingScene {
    Change(String),
    Reload,
}

static PENDING_SCENE: std::sync::Mutex<Option<PendingScene>> = std::sync::Mutex::new(None);

pub fn request_scene_change(path: String) {
    *PENDING_SCENE.lock().expect("pending scene lock") = Some(PendingScene::Change(path));
}

pub fn request_scene_reload() {
    *PENDING_SCENE.lock().expect("pending scene lock") = Some(PendingScene::Reload);
}

pub fn take_pending_scene() -> Option<PendingScene> {
    PENDING_SCENE.lock().expect("pending scene lock").take()
}

pub fn is_reserved(name: &str) -> bool {
    RESERVED_METHODS.contains(&name)
}

pub trait ScriptBackend {
    fn load(&mut self, path: &str, class: &str) -> Result<()>;
    fn load_base(&mut self, _type_name: &str) -> Result<()> {
        anyhow::bail!("this backend cannot instantiate base pyclasses")
    }
    fn load_plugin_class(&mut self, _spec: &str) -> Result<()> {
        anyhow::bail!("this backend cannot instantiate plugin node classes")
    }
    fn attach_plugin_props(&self, _props: &[pite_core::PropDef]) -> Result<()> {
        Ok(())
    }
    fn call_ready(&mut self) -> Result<()>;
    fn call_process(&mut self, delta: f64) -> Result<()>;
    fn call_physics_process(&mut self, _delta: f64) -> Result<()> {
        Ok(())
    }
    fn call_process_py(
        &mut self,
        _py: pyo3::Python<'_>,
        py_delta: &pyo3::Bound<'_, pyo3::types::PyFloat>,
    ) -> Result<()> {
        use pyo3::prelude::PyAnyMethods;
        let delta: f64 = py_delta.extract()?;
        self.call_process(delta)
    }
    fn call_physics_process_py(
        &mut self,
        _py: pyo3::Python<'_>,
        py_delta: &pyo3::Bound<'_, pyo3::types::PyFloat>,
    ) -> Result<()> {
        use pyo3::prelude::PyAnyMethods;
        let delta: f64 = py_delta.extract()?;
        self.call_physics_process(delta)
    }
    fn call_draw(&mut self, _origin: (f64, f64), _z_index: i32) -> Result<Vec<DrawCommand>> {
        Ok(Vec::new())
    }
    fn reload(&mut self) -> Result<()>;

    fn last_error(&self) -> Option<String> {
        None
    }
    fn last_script_error(&self) -> Option<ScriptError> {
        None
    }

    fn has_ready(&self) -> bool {
        true
    }
    fn has_process(&self) -> bool {
        true
    }
    fn has_physics_process(&self) -> bool {
        true
    }
    fn has_draw(&self) -> bool {
        false
    }
}

#[derive(Debug, Default)]
pub struct NoopBackend;

impl ScriptBackend for NoopBackend {
    fn load(&mut self, _path: &str, _class: &str) -> Result<()> {
        Ok(())
    }
    fn call_ready(&mut self) -> Result<()> {
        Ok(())
    }
    fn call_process(&mut self, _delta: f64) -> Result<()> {
        Ok(())
    }
    fn reload(&mut self) -> Result<()> {
        Ok(())
    }
}
