// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Tween` and `PropertyTweener` handles to embedded Python scripts.

use std::sync::Arc;

use pyo3::prelude::*;

use super::curve::{EaseType, TransType, TweenValue};
use super::step::{PropertyStep, TweenEntry, TweenStep, TweenStepKind};
use super::{extract_node_id, lock_tweens};

/// Fluent runtime tween handle returned by `pite.tween()`.
#[derive(Clone)]
#[pyclass(name = "Tween")]
pub struct PyTween {
    pub(super) id: u64,
}

pub(crate) fn create_tween() -> PyTween {
    let mut reg = lock_tweens();
    reg.next_id += 1;
    let id = reg.next_id;
    reg.tweens.push(TweenEntry::new(id));
    PyTween { id }
}

impl PyTween {
    fn with_entry(&self, f: impl FnOnce(&mut TweenEntry)) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.entry_mut(self.id) {
            f(entry);
        }
        self.clone()
    }
}

#[pymethods]
impl PyTween {
    /// Animate `prop` on `target` to `final_val` over `duration` seconds.
    pub fn property(
        &self,
        target: &Bound<'_, PyAny>,
        prop: &str,
        final_val: &Bound<'_, PyAny>,
        duration: f64,
    ) -> PyResult<PyPropertyTweener> {
        let node_id = extract_node_id(target)?;
        let to = TweenValue::from_py(final_val)?;
        let mut reg = lock_tweens();
        let Some(entry) = reg.entry_mut(self.id) else {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "tween is no longer active",
            ));
        };
        let (group_idx, step_idx) =
            entry.push_step(TweenStep::property(node_id, prop.to_string(), to, duration));
        Ok(PyPropertyTweener {
            tween_id: self.id,
            group_idx,
            step_idx,
        })
    }

    /// Invoke `func()` when this step is reached (after optional `delay` seconds).
    #[pyo3(signature = (func, delay = 0.0))]
    pub fn callback(&self, func: Py<PyAny>, delay: f64) -> PyResult<Self> {
        Ok(self.with_entry(|e| {
            e.push_step(TweenStep::callback(Arc::new(func), delay));
        }))
    }

    /// Wait `duration` seconds before advancing to the next step.
    pub fn interval(&self, duration: f64) -> Self {
        self.with_entry(|e| {
            e.push_step(TweenStep::interval(duration));
        })
    }

    /// Run the next appended step in parallel with the previous step.
    pub fn parallel(&self) -> Self {
        self.with_entry(|e| e.next_parallel = true)
    }

    /// Set total loop count (`0` means infinite).
    pub fn loops(&self, count: u32) -> Self {
        self.with_entry(|e| e.loops_remaining = (count != 0).then_some(count))
    }

    /// Register a callback invoked when all loops finish.
    pub fn on_finished(&self, func: Py<PyAny>) -> Self {
        self.with_entry(|e| e.on_finished = Some(func))
    }

    pub fn pause(&self) -> Self {
        self.with_entry(|e| e.paused = true)
    }

    pub fn play(&self) -> Self {
        self.with_entry(|e| e.paused = false)
    }

    pub fn stop(&self) -> Self {
        self.with_entry(|e| {
            e.paused = true;
            e.reset();
        })
    }

    pub fn kill(&self) {
        self.with_entry(|e| e.killed = true);
    }

    pub fn is_running(&self) -> bool {
        lock_tweens()
            .tweens
            .iter()
            .any(|t| t.id == self.id && !t.paused && !t.killed)
    }
}

/// Configuration handle for a single property tween step.
#[derive(Clone)]
#[pyclass(name = "PropertyTweener")]
pub struct PyPropertyTweener {
    tween_id: u64,
    group_idx: usize,
    step_idx: usize,
}

impl PyPropertyTweener {
    fn as_tween(&self) -> PyTween {
        PyTween { id: self.tween_id }
    }

    fn with_property(&self, f: impl FnOnce(&mut PropertyStep)) -> Self {
        let mut reg = lock_tweens();
        if let Some(TweenStep {
            kind: TweenStepKind::Property(prop),
            ..
        }) = reg
            .entry_mut(self.tween_id)
            .and_then(|e| e.groups.get_mut(self.group_idx))
            .and_then(|g| g.get_mut(self.step_idx))
        {
            f(prop);
        }
        self.clone()
    }
}

#[pymethods]
impl PyPropertyTweener {
    pub fn ease(&self, name: &str) -> PyResult<Self> {
        let parsed = EaseType::parse(name)?;
        Ok(self.with_property(|p| p.ease = parsed))
    }

    pub fn trans(&self, name: &str) -> PyResult<Self> {
        let parsed = TransType::parse(name)?;
        Ok(self.with_property(|p| p.trans = parsed))
    }

    pub fn from_(&self, val: &Bound<'_, PyAny>) -> PyResult<Self> {
        let parsed = TweenValue::from_py(val)?;
        Ok(self.with_property(|p| p.from = Some(parsed)))
    }

    pub fn delay(&self, seconds: f64) -> PyResult<Self> {
        Ok(self.with_property(|p| p.delay = seconds.max(0.0)))
    }

    /// Chain another property tween sequentially (or in parallel after `.parallel()`).
    pub fn property(
        &self,
        target: &Bound<'_, PyAny>,
        prop: &str,
        final_val: &Bound<'_, PyAny>,
        duration: f64,
    ) -> PyResult<Self> {
        self.as_tween().property(target, prop, final_val, duration)
    }

    #[pyo3(signature = (func, delay = 0.0))]
    pub fn callback(&self, func: Py<PyAny>, delay: f64) -> PyResult<PyTween> {
        self.as_tween().callback(func, delay)
    }

    pub fn interval(&self, duration: f64) -> PyTween {
        self.as_tween().interval(duration)
    }

    pub fn parallel(&self) -> PyTween {
        self.as_tween().parallel()
    }

    pub fn loops(&self, count: u32) -> PyTween {
        self.as_tween().loops(count)
    }

    pub fn on_finished(&self, func: Py<PyAny>) -> PyTween {
        self.as_tween().on_finished(func)
    }

    pub fn kill(&self) {
        self.as_tween().kill();
    }
}
