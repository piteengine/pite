// SPDX-License-Identifier: MIT OR Apache-2.0
//! Initializes the embedded CPython interpreter and registers the `pite` module.

use std::sync::Once;

use pyo3::prelude::*;

mod backend;
mod errors;
mod input_signals;
mod nodes;
mod py_module;

#[cfg(test)]
mod tests;

pub(crate) mod props;

pub use backend::Pyo3Backend;
pub use errors::ScriptError;
pub use input_signals::{InputQueryKind, PyInputQuery};
#[cfg(test)]
pub(crate) use nodes::PyNode;
use py_module::pite;
pub use py_module::{with_gil, with_gil_delta};

static INIT: Once = Once::new();
pub(crate) fn ensure_init() {
    INIT.call_once(|| {
        let already_running = unsafe { pyo3::ffi::Py_IsInitialized() != 0 };
        if !already_running {
            pyo3::append_to_inittab!(pite);
            Python::initialize();
        }
    });
}

/// Sorted wheel files inside `vendor_dir`. Missing dir reads as empty so
/// projects without vendored packages pay nothing.
pub(crate) fn vendor_wheels(vendor_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(vendor_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "whl") {
                out.push(path);
            }
        }
    }
    out.sort_unstable();
    out
}

/// True when `name` is a top-level stdlib module of the running interpreter
/// (`sys.stdlib_module_names`). Asked live so the answer tracks the pinned
/// CPython instead of a hand list; `pite check` uses it to tell stdlib
/// (ships in the export zip) from third-party (dropped) imports.
pub fn is_stdlib_module(name: &str) -> bool {
    ensure_init();
    Python::attach(|py| {
        py.import("sys")
            .and_then(|sys| sys.getattr("stdlib_module_names"))
            .and_then(|names| names.contains(name))
            .unwrap_or(false)
    })
}

/// Fetch the current `ScriptHost` and this node's path from a `Bound<PyAny>`.
/// Works at any inheritance depth — the `node_path` attribute is on `PyNode`
/// (the base), so `getattr` reaches it regardless of the intermediate classes.
/// Used by `pite_props!` (which is scoped to `pite-script`) and by custom
/// node methods that need the same pair.
pub(crate) fn host_and_path(
    slf: &Bound<'_, PyAny>,
) -> PyResult<(std::sync::Arc<crate::ScriptHost>, String)> {
    let node_path: String = slf.getattr("node_path")?.extract()?;
    let host = crate::host::current_host()
        .ok_or_else(|| pyo3::exceptions::PyRuntimeError::new_err("no script host"))?;
    Ok((host, node_path))
}

/// Extracts a [`pite_core::Color`] from a Python `#hex` string or `(r, g, b[, a])` tuple.
pub(crate) fn extract_color_from_py(val: &Bound<'_, PyAny>) -> PyResult<pite_core::Color> {
    if let Ok(s) = val.extract::<String>() {
        pite_core::Color::from_hex(&s).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!("invalid hex color: {s}"))
        })
    } else if let Ok((r, g, b, a)) = val.extract::<(u8, u8, u8, u8)>() {
        Ok(pite_core::Color::new(r, g, b, a))
    } else if let Ok((r, g, b)) = val.extract::<(u8, u8, u8)>() {
        Ok(pite_core::Color::rgb(r, g, b))
    } else {
        Err(pyo3::exceptions::PyTypeError::new_err(
            "color must be a hex string (e.g. '#EF4444') or (r, g, b[, a]) tuple",
        ))
    }
}

/// Extracts `(x, y)` from a Python [`crate::vec2::Vec2`] or `(x, y)` tuple.
pub(crate) fn extract_vec2_from_py(val: &Bound<'_, PyAny>) -> PyResult<(f64, f64)> {
    if let Ok(v) = val.extract::<crate::vec2::Vec2>() {
        Ok((v.x(), v.y()))
    } else if let Ok(t) = val.extract::<(f64, f64)>() {
        Ok(t)
    } else {
        Err(pyo3::exceptions::PyTypeError::new_err(
            "expected Vec2 or (x, y) tuple",
        ))
    }
}
