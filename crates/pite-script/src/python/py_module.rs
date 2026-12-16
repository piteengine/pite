// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines top-level `pite.*` Python module functions and class registrations.

use std::path::{Path, PathBuf};

use pyo3::prelude::*;

use super::input_signals::{
    mouse, signal, tween, InputQueryKind, PyInputAction, PyInputQuery, PySignalDecl,
};
use super::nodes::{
    PyAnimatedSprite2D, PyAnimationPlayer, PyArea2D, PyButton, PyCPUParticles2D, PyCamera2D,
    PyCanvasLayer, PyCenterContainer, PyCharacterBody2D, PyCollisionShape2D, PyDirectionalLight2D,
    PyGridContainer, PyHBoxContainer, PyHFlowContainer, PyLabel, PyLightOccluder2D,
    PyMarginContainer, PyNode, PyNode2D, PyParallax2D, PyPointLight2D, PyRigidBody2D,
    PyScrollContainer, PySprite2D, PySpriteStack2D, PyStaticBody2D, PyTileMap2D, PyTimer,
    PyVBoxContainer, PyVFlowContainer, PyWorldEnvironment2D,
};
#[pyfunction]
#[pyo3(signature = (from, to, mask = 0xFFFFFFFF))]
fn raycast(
    py: Python<'_>,
    from: (f64, f64),
    to: (f64, f64),
    mask: u32,
) -> PyResult<Option<Py<PyAny>>> {
    let hit = crate::with_physics(|w| {
        w.raycast(
            (from.0 as f32, from.1 as f32),
            (to.0 as f32, to.1 as f32),
            mask,
        )
    })
    .flatten();

    if let Some(h) = hit {
        let dict = pyo3::types::PyDict::new(py);
        dict.set_item("point", (h.point.0 as f64, h.point.1 as f64))?;
        dict.set_item("normal", (h.normal.0 as f64, h.normal.1 as f64))?;
        dict.set_item("distance", h.distance as f64)?;
        dict.set_item("collider", h.collider_node.as_str())?;
        dict.set_item(
            "body",
            h.body_node.as_ref().map(|b| b.as_str()).unwrap_or(""),
        )?;
        Ok(Some(dict.into_any().unbind()))
    } else {
        Ok(None)
    }
}

/// Frame names in a sprite-sheet atlas (`res://…ptatlas`).
#[pyfunction]
fn frames(atlas_ref: &str) -> PyResult<Vec<String>> {
    let root = crate::project_dir().ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err(
            "no project root known; pite.frames() needs res:// inside a project",
        )
    })?;
    let atlas = pite_assets::load_sidecar(&root, atlas_ref)
        .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(format!("{e:#}")))?;
    Ok(atlas.names().into_iter().map(str::to_string).collect())
}

fn active_user_dir() -> PyResult<PathBuf> {
    crate::user_dir().ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err(
            "no user data directory configured; open a project with a valid name",
        )
    })
}

fn resolve_save_target(name: &str) -> PyResult<PathBuf> {
    let stripped = name.strip_prefix("user://").unwrap_or(name);
    if stripped.is_empty() {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "save name must not be empty",
        ));
    }
    let root = active_user_dir()?;
    let mut path = pite_core::resolve_user_path(&root, name)
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{e}")))?;
    if path.extension().is_none() {
        path.set_extension("json");
    }
    Ok(path)
}

/// Resolve a `user://` URI or relative path inside the game's persistent user data directory.
#[pyfunction]
#[pyo3(signature = (rel = ""))]
fn user_path(rel: &str) -> PyResult<String> {
    let root = active_user_dir()?;
    let resolved = pite_core::resolve_user_path(&root, rel)
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{e}")))?;
    let parent = if rel.is_empty() || rel == "user://" {
        Some(resolved.as_path())
    } else {
        resolved.parent()
    };
    if let Some(dir) = parent {
        std::fs::create_dir_all(dir).map_err(|e| {
            pyo3::exceptions::PyRuntimeError::new_err(format!(
                "cannot create user dir {}: {e}",
                dir.display()
            ))
        })?;
    }
    Ok(resolved.to_string_lossy().into_owned())
}

/// Serialize `data` as JSON and write it atomically under `user://` (auto-appends `.json` if no extension).
#[pyfunction]
fn save(py: Python<'_>, name: &str, data: Bound<'_, PyAny>) -> PyResult<String> {
    let path = resolve_save_target(name)?;
    let json = py.import("json")?;
    let kwargs = pyo3::types::PyDict::new(py);
    kwargs.set_item("indent", 2)?;
    let serialized: String = json
        .call_method("dumps", (data,), Some(&kwargs))?
        .extract()?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            pyo3::exceptions::PyRuntimeError::new_err(format!(
                "cannot create save dir {}: {e}",
                parent.display()
            ))
        })?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serialized.as_bytes()).map_err(|e| {
        pyo3::exceptions::PyRuntimeError::new_err(format!(
            "cannot write save temp {}: {e}",
            tmp.display()
        ))
    })?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        pyo3::exceptions::PyRuntimeError::new_err(format!(
            "cannot commit save {}: {e}",
            path.display()
        ))
    })?;
    Ok(path.to_string_lossy().into_owned())
}

/// Load JSON data from `user://` (returns `default` when missing; raises on corrupt JSON).
#[pyfunction]
#[pyo3(signature = (name, default = None))]
fn load(py: Python<'_>, name: &str, default: Option<Py<PyAny>>) -> PyResult<Py<PyAny>> {
    let path = resolve_save_target(name)?;
    if !path.exists() {
        return Ok(default.unwrap_or_else(|| py.None()));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| {
        pyo3::exceptions::PyRuntimeError::new_err(format!(
            "cannot read save {}: {e}",
            path.display()
        ))
    })?;
    let json = py.import("json")?;
    let val = json.call_method1("loads", (text,)).map_err(|e| {
        pyo3::exceptions::PyRuntimeError::new_err(format!("corrupt save {}: {e}", path.display()))
    })?;
    Ok(val.unbind())
}

/// Queue a deferred scene transition to `path` (`res://...` or scene-relative), applied at end of frame.
#[pyfunction]
fn change_scene(path: &str) -> PyResult<()> {
    if path.trim().is_empty() {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "scene path must not be empty",
        ));
    }
    if let Some(root) = crate::project_dir() {
        let resolved = pite_core::resolve_project_ref(Some(&root), &root, path)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{e}")))?;
        if !pite_core::vfs::is_file(&resolved) {
            return Err(pyo3::exceptions::PyFileNotFoundError::new_err(format!(
                "scene not found: {path}"
            )));
        }
    } else if path.starts_with("res://") {
        return Err(pyo3::exceptions::PyValueError::new_err(format!(
            "cannot resolve `{path}` without a project root"
        )));
    }
    crate::request_scene_change(path.to_string());
    Ok(())
}

/// Queue a deferred reload of the current scene, applied at end of frame.
#[pyfunction]
fn reload_scene() {
    crate::request_scene_reload();
}

#[pyfunction]
fn _vfs_read_module(name: &str, extra_prefixes: Vec<String>) -> Option<(String, String, bool)> {
    let rel_mod = name.replace('.', "/");
    let pack_root = pite_core::vfs::pack_root();
    let mut prefixes = vec![String::new(), "plugins".to_string()];
    for p in extra_prefixes {
        if !prefixes.contains(&p) {
            prefixes.push(p);
        }
    }
    for prefix in prefixes {
        let base = if prefix.is_empty() {
            pack_root.clone()
        } else {
            pack_root.join(&prefix)
        };
        let pkg = base.join(&rel_mod).join("__init__.py");
        if pite_core::vfs::is_file(&pkg) {
            if let Ok(src) = pite_core::vfs::read_to_string(&pkg) {
                return Some((src, pkg.to_string_lossy().into_owned(), true));
            }
        }
        let file = base.join(format!("{rel_mod}.py"));
        if pite_core::vfs::is_file(&file) {
            if let Ok(src) = pite_core::vfs::read_to_string(&file) {
                return Some((src, file.to_string_lossy().into_owned(), false));
            }
        }
    }
    None
}

pub(super) fn ensure_vfs_importer(py: Python<'_>, script_dir: &Path) -> PyResult<()> {
    if !pite_core::vfs::is_active() {
        return Ok(());
    }
    let rel_dir = pite_core::vfs::strip_pack_rel(script_dir).unwrap_or_default();
    let sys = py.import("sys")?;
    let meta_path = sys.getattr("meta_path")?;
    let check_code = c"
import sys, importlib.abc, importlib.machinery, pite as _pite

class _PiteVfsLoader(importlib.abc.Loader):
    def __init__(self, src, origin):
        self.src = src
        self.origin = origin
    def create_module(self, spec):
        return None
    def exec_module(self, module):
        code = compile(self.src, self.origin, 'exec')
        exec(code, module.__dict__)

class _PiteVfsFinder(importlib.abc.MetaPathFinder):
    def __init__(self):
        self.prefixes = []
    def add_prefix(self, p):
        if p and p not in self.prefixes:
            self.prefixes.append(p)
    def find_spec(self, fullname, path, target=None):
        res = _pite._vfs_read_module(fullname, self.prefixes)
        if res is None:
            return None
        src, origin, is_pkg = res
        loader = _PiteVfsLoader(src, origin)
        return importlib.machinery.ModuleSpec(fullname, loader, origin=origin, is_package=is_pkg)

_finder = next((f for f in sys.meta_path if type(f).__name__ == '_PiteVfsFinder'), None)
if _finder is None:
    _finder = _PiteVfsFinder()
    sys.meta_path.insert(0, _finder)
";
    let globals = pyo3::types::PyDict::new(py);
    py.run(check_code, Some(&globals), None)?;
    if !rel_dir.is_empty() {
        if let Ok(Some(finder)) = globals.get_item("_finder") {
            finder.call_method1("add_prefix", (rel_dir,))?;
        }
    }
    let _ = meta_path;
    Ok(())
}

/// Hold the Python GIL once across a batch of script calls on the current thread.
pub fn with_gil<R>(f: impl FnOnce() -> R) -> R {
    Python::attach(|_| f())
}

/// Hold the Python GIL once and box `delta` into a single `PyFloat` reused across the batch.
pub fn with_gil_delta<R>(
    delta: f64,
    f: impl FnOnce(Python<'_>, &Bound<'_, pyo3::types::PyFloat>) -> R,
) -> R {
    Python::attach(|py| {
        let py_delta = pyo3::types::PyFloat::new(py, delta);
        f(py, &py_delta)
    })
}

#[pymodule]
pub(super) fn pite(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyNode>()?;
    m.add_class::<PyNode2D>()?;
    m.add_class::<PySprite2D>()?;
    m.add_class::<PySpriteStack2D>()?;
    m.add_class::<PyAnimatedSprite2D>()?;
    m.add_class::<PyAnimationPlayer>()?;
    m.add_class::<PyCamera2D>()?;
    m.add_class::<PyCanvasLayer>()?;
    m.add_class::<PyParallax2D>()?;
    m.add_class::<PyCPUParticles2D>()?;
    m.add_class::<PyTimer>()?;
    m.add_class::<PyWorldEnvironment2D>()?;
    m.add_class::<PyPointLight2D>()?;
    m.add_class::<PyDirectionalLight2D>()?;
    m.add_class::<PyLightOccluder2D>()?;
    m.add_class::<PyLabel>()?;
    m.add_class::<PyButton>()?;
    m.add_class::<PyHBoxContainer>()?;
    m.add_class::<PyVBoxContainer>()?;
    m.add_class::<PyCenterContainer>()?;
    m.add_class::<PyHFlowContainer>()?;
    m.add_class::<PyVFlowContainer>()?;
    m.add_class::<PyGridContainer>()?;
    m.add_class::<PyMarginContainer>()?;
    m.add_class::<PyScrollContainer>()?;
    m.add_class::<PyStaticBody2D>()?;
    m.add_class::<PyCharacterBody2D>()?;
    m.add_class::<PyRigidBody2D>()?;
    m.add_class::<PyArea2D>()?;
    m.add_class::<PyCollisionShape2D>()?;
    m.add_class::<PyTileMap2D>()?;
    m.add_class::<crate::vec2::Vec2>()?;
    m.add_class::<PyInputQuery>()?;
    m.add_class::<PyInputAction>()?;
    m.add_class::<crate::tween::PyTween>()?;
    m.add_class::<crate::tween::PyPropertyTweener>()?;
    m.add_function(wrap_pyfunction!(tween, m)?)?;
    m.add_function(wrap_pyfunction!(user_path, m)?)?;
    m.add_function(wrap_pyfunction!(save, m)?)?;
    m.add_function(wrap_pyfunction!(load, m)?)?;
    m.add_function(wrap_pyfunction!(change_scene, m)?)?;
    m.add_function(wrap_pyfunction!(reload_scene, m)?)?;
    m.add_function(wrap_pyfunction!(_vfs_read_module, m)?)?;
    m.add("action", PyInputAction)?;
    m.add_class::<crate::descriptor::PyChildDescriptor>()?;
    m.add_class::<crate::descriptor::PyNodeDescriptor>()?;
    m.add(
        "held",
        PyInputQuery {
            kind: InputQueryKind::Held,
        },
    )?;
    m.add(
        "pressed",
        PyInputQuery {
            kind: InputQueryKind::Pressed,
        },
    )?;
    m.add(
        "released",
        PyInputQuery {
            kind: InputQueryKind::Released,
        },
    )?;
    m.add_function(wrap_pyfunction!(raycast, m)?)?;
    m.add_function(wrap_pyfunction!(mouse, m)?)?;
    m.add_function(wrap_pyfunction!(signal, m)?)?;
    m.add_class::<PySignalDecl>()?;
    m.add_function(wrap_pyfunction!(frames, m)?)?;
    m.add_function(wrap_pyfunction!(crate::descriptor::child, m)?)?;
    m.add_function(wrap_pyfunction!(crate::descriptor::node, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::play, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::stop, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::set_volume, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::is_playing, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::set_bus_volume, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::bus_volume, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::set_bus_muted, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::is_bus_muted, m)?)?;
    m.add_function(wrap_pyfunction!(crate::audio::stop_bus, m)?)?;
    m.add_class::<crate::PyCanvas2D>()?;
    m.add_function(wrap_pyfunction!(plugin, m)?)?;
    m.add_function(wrap_pyfunction!(autoload, m)?)?;
    Ok(())
}

#[pyfunction]
fn plugin(py: Python<'_>, id: &str) -> PyResult<Py<PyAny>> {
    let host = crate::host::current_host().ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err("pite.plugin() requires an active script host")
    })?;
    let plugin_host = host.plugin_host().ok_or_else(|| {
        pyo3::exceptions::PyKeyError::new_err(format!("no plugin host active for {id:?}"))
    })?;
    plugin_host
        .get_plugin(py, id)
        .ok_or_else(|| pyo3::exceptions::PyKeyError::new_err(format!("plugin {id:?} not found")))
}

#[pyfunction]
fn autoload(py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
    let host = crate::host::current_host().ok_or_else(|| {
        pyo3::exceptions::PyRuntimeError::new_err("pite.autoload() requires an active script host")
    })?;
    let plugin_host = host.plugin_host().ok_or_else(|| {
        pyo3::exceptions::PyKeyError::new_err(format!("no plugin host active for {name:?}"))
    })?;
    plugin_host.get_autoload(py, name).ok_or_else(|| {
        pyo3::exceptions::PyKeyError::new_err(format!("autoload {name:?} not found"))
    })
}
