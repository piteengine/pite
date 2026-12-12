// SPDX-License-Identifier: MIT OR Apache-2.0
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

/// Converts a [`pite_core::PropValue`] into a Python object for method dispatch.
pub(crate) fn prop_value_to_py(
    py: Python<'_>,
    value: &pite_core::PropValue,
) -> anyhow::Result<Py<PyAny>> {
    use pyo3::IntoPyObject as _;
    let obj = match value {
        pite_core::PropValue::Str(s) => s
            .as_str()
            .into_pyobject(py)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_any()
            .unbind(),
        pite_core::PropValue::Num(n) => n
            .into_pyobject(py)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_any()
            .unbind(),
        pite_core::PropValue::Int(i) => i
            .into_pyobject(py)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_any()
            .unbind(),
        pite_core::PropValue::Bool(b) => (*b)
            .into_pyobject(py)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .to_owned()
            .into_any()
            .unbind(),
        pite_core::PropValue::Vec2(x, y) => Py::new(py, crate::vec2::Vec2::new(*x, *y))
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_any(),
        pite_core::PropValue::Color(r, g, b, a) => (*r, *g, *b, *a)
            .into_pyobject(py)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_any()
            .unbind(),
    };
    Ok(obj)
}
