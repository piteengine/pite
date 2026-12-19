// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runtime-managed property & callback tweens exposed as `pite.tween()`.

mod curve;
mod py_api;
mod step;
#[cfg(test)]
mod tests;

pub(crate) use py_api::create_tween;
pub use py_api::{PyPropertyTweener, PyTween};

use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use pite_core::NodeId;
use pyo3::prelude::*;

use crate::host::ScriptHost;
use step::TweenEntry;

#[derive(Default)]
pub(super) struct TweenRegistry {
    next_id: u64,
    tweens: Vec<TweenEntry>,
}

impl TweenRegistry {
    fn entry_mut(&mut self, id: u64) -> Option<&mut TweenEntry> {
        self.tweens.iter_mut().find(|t| t.id == id)
    }
}

static TWEENS: LazyLock<Mutex<TweenRegistry>> =
    LazyLock::new(|| Mutex::new(TweenRegistry::default()));

pub(super) fn lock_tweens() -> MutexGuard<'static, TweenRegistry> {
    TWEENS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Remove all active tweens (called on scene reload / stop).
pub fn tween_clear() {
    lock_tweens().tweens.clear();
}

/// Advance all active tweens by `delta` seconds, updating `host`'s `NodeTree` in one write lock
/// and firing any completed callbacks under a single GIL acquisition. Returns error messages.
///
/// Lock ordering: never acquire the Python GIL while holding `TWEENS` or the tree write lock.
pub fn tween_tick(host: &ScriptHost, delta: f64) -> Vec<String> {
    if !delta.is_finite() || delta < 0.0 {
        return Vec::new();
    }

    let mut callbacks = Vec::new();
    {
        let mut reg = lock_tweens();
        if reg.tweens.is_empty() {
            return Vec::new();
        }
        host.with_tree_mut(|tree| {
            for tween in &mut reg.tweens {
                tween.advance(tree, delta, &mut callbacks);
            }
        });
        reg.tweens.retain(|t| !t.killed);
    }

    run_callbacks(callbacks)
}

fn run_callbacks(callbacks: Vec<Arc<Py<PyAny>>>) -> Vec<String> {
    if callbacks.is_empty() {
        return Vec::new();
    }
    let mut errors = Vec::new();
    Python::attach(|py| {
        for cb in callbacks {
            if let Err(err) = cb.bind(py).call0() {
                errors.push(err.to_string());
            }
        }
    });
    errors
}

pub(super) fn extract_node_id(target: &Bound<'_, PyAny>) -> PyResult<NodeId> {
    if let Ok(s) = target.extract::<String>() {
        return Ok(NodeId::from(s));
    }
    if let Ok(path) = target
        .getattr("node_path")
        .and_then(|v| v.extract::<String>())
    {
        return Ok(NodeId::from(path));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "tween target must be a Node, NodeProxy, or node id string",
    ))
}
