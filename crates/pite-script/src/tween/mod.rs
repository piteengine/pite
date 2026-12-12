// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runtime-managed property & callback tweens exposed as pite.tween().

mod curve;
mod py_api;
#[cfg(test)]
mod tests;

pub use curve::{eval_curve, EaseType, TransType, TweenValue};
pub(crate) use py_api::create_tween;
pub use py_api::{PyPropertyTweener, PyTween};

use std::sync::{LazyLock, Mutex};

use pyo3::prelude::*;

use crate::host::ScriptHost;
pub(super) enum TweenStep {
    Property {
        node_id: String,
        prop: String,
        from: Option<TweenValue>,
        resolved_from: Option<TweenValue>,
        to: TweenValue,
        duration: f64,
        ease: EaseType,
        trans: TransType,
        delay: f64,
        elapsed: f64,
        done: bool,
    },
    Callback {
        func: Py<PyAny>,
        delay: f64,
        elapsed: f64,
        done: bool,
    },
    Interval {
        duration: f64,
        elapsed: f64,
        done: bool,
    },
}

impl TweenStep {
    fn reset(&mut self) {
        match self {
            Self::Property {
                resolved_from,
                elapsed,
                done,
                ..
            } => {
                *resolved_from = None;
                *elapsed = 0.0;
                *done = false;
            }
            Self::Callback { elapsed, done, .. } | Self::Interval { elapsed, done, .. } => {
                *elapsed = 0.0;
                *done = false;
            }
        }
    }

    fn is_done(&self) -> bool {
        match self {
            Self::Property { done, .. }
            | Self::Callback { done, .. }
            | Self::Interval { done, .. } => *done,
        }
    }
}

pub(super) struct TweenEntry {
    id: u64,
    groups: Vec<Vec<TweenStep>>,
    current_group: usize,
    next_parallel: bool,
    /// `None` = infinite loops; `Some(n)` = remaining runs including the current one.
    loops_remaining: Option<u32>,
    paused: bool,
    killed: bool,
    on_finished: Option<Py<PyAny>>,
}

impl TweenEntry {
    fn new(id: u64) -> Self {
        Self {
            id,
            groups: Vec::new(),
            current_group: 0,
            next_parallel: false,
            loops_remaining: Some(1),
            paused: false,
            killed: false,
            on_finished: None,
        }
    }

    fn push_step(&mut self, step: TweenStep) -> (usize, usize) {
        if self.next_parallel && !self.groups.is_empty() {
            self.next_parallel = false;
            let g_idx = self.groups.len() - 1;
            let s_idx = self.groups[g_idx].len();
            self.groups[g_idx].push(step);
            (g_idx, s_idx)
        } else {
            self.next_parallel = false;
            let g_idx = self.groups.len();
            self.groups.push(vec![step]);
            (g_idx, 0)
        }
    }
}

#[derive(Default)]
pub(super) struct TweenRegistry {
    next_id: u64,
    tweens: Vec<TweenEntry>,
}

static TWEENS: LazyLock<Mutex<TweenRegistry>> =
    LazyLock::new(|| Mutex::new(TweenRegistry::default()));

pub(super) fn lock_tweens() -> std::sync::MutexGuard<'static, TweenRegistry> {
    TWEENS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Remove all active tweens (called on scene reload / stop).
pub fn tween_clear() {
    let mut reg = lock_tweens();
    reg.tweens.clear();
}

/// Advance all active tweens by `delta` seconds, updating `host`'s `NodeTree` in one write lock
/// and firing any completed callbacks under a single GIL acquisition. Returns error messages.
pub fn tween_tick(host: &ScriptHost, delta: f64) -> Vec<String> {
    let mut callbacks_to_run: Vec<Py<PyAny>> = Vec::new();
    let mut reg = lock_tweens();

    if reg.tweens.is_empty() {
        return Vec::new();
    }

    host.with_tree_mut(|tree| {
        for tween in &mut reg.tweens {
            if tween.paused || tween.killed {
                continue;
            }
            if tween.groups.is_empty() {
                tween.killed = true;
                continue;
            }
            while tween.current_group < tween.groups.len() {
                let group = &mut tween.groups[tween.current_group];
                for step in group.iter_mut() {
                    if step.is_done() {
                        continue;
                    }
                    match step {
                        TweenStep::Property {
                            node_id,
                            prop,
                            from,
                            resolved_from,
                            to,
                            duration,
                            ease,
                            trans,
                            delay,
                            elapsed,
                            done,
                        } => {
                            *elapsed += delta;
                            if *elapsed < *delay {
                                continue;
                            }
                            let active_t = *elapsed - *delay;
                            let nid = pite_core::NodeId::from(node_id.clone());
                            let Some(node) = tree.get_mut(&nid) else {
                                *done = true;
                                continue;
                            };
                            if resolved_from.is_none() {
                                let start = from.or_else(|| {
                                    node.props.get(prop).and_then(TweenValue::from_prop)
                                });
                                *resolved_from = Some(start.unwrap_or(*to));
                            }
                            let start = resolved_from.unwrap_or(*to);
                            let progress = if *duration <= 0.0 {
                                1.0
                            } else {
                                (active_t / *duration).clamp(0.0, 1.0)
                            };
                            let curved = eval_curve(*trans, *ease, progress);
                            let val = start.lerp(*to, curved);
                            node.props.insert(prop.clone(), val.into_prop());
                            if progress >= 1.0 {
                                *done = true;
                            }
                        }
                        TweenStep::Callback {
                            func,
                            delay,
                            elapsed,
                            done,
                        } => {
                            *elapsed += delta;
                            if *elapsed >= *delay {
                                *done = true;
                                Python::attach(|py| {
                                    callbacks_to_run.push(func.clone_ref(py));
                                });
                            }
                        }
                        TweenStep::Interval {
                            duration,
                            elapsed,
                            done,
                        } => {
                            *elapsed += delta;
                            if *elapsed >= *duration {
                                *done = true;
                            }
                        }
                    }
                }
                if group.iter().all(TweenStep::is_done) {
                    tween.current_group += 1;
                } else {
                    break;
                }
            }

            if tween.current_group >= tween.groups.len() {
                let repeat = match tween.loops_remaining {
                    None => true,
                    Some(n) if n > 1 => {
                        tween.loops_remaining = Some(n - 1);
                        true
                    }
                    Some(_) => false,
                };
                if repeat {
                    tween.current_group = 0;
                    for g in &mut tween.groups {
                        for s in g {
                            s.reset();
                        }
                    }
                } else {
                    tween.killed = true;
                    if let Some(cb) = tween.on_finished.take() {
                        callbacks_to_run.push(cb);
                    }
                }
            }
        }
    });

    reg.tweens.retain(|t| !t.killed);
    drop(reg);

    let mut errors = Vec::new();
    if !callbacks_to_run.is_empty() {
        Python::attach(|py| {
            for cb in callbacks_to_run {
                if let Err(err) = cb.bind(py).call0() {
                    errors.push(err.to_string());
                }
            }
        });
    }
    errors
}

pub(super) fn extract_node_id(target: &Bound<'_, PyAny>) -> PyResult<String> {
    if let Ok(s) = target.extract::<String>() {
        return Ok(s);
    }
    if let Ok(path) = target
        .getattr("node_path")
        .and_then(|v| v.extract::<String>())
    {
        return Ok(path);
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "tween target must be a Node, NodeProxy, or node id string",
    ))
}
