// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Tween` and `PropertyTweener` handles to embedded Python scripts.

use pyo3::prelude::*;

use super::curve::{EaseType, TransType, TweenValue};
use super::{extract_node_id, lock_tweens, TweenEntry, TweenStep};
#[derive(Clone)]
/// Fluent runtime tween handle returned by `pite.tween()`.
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
        let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) else {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "tween is no longer active",
            ));
        };
        let (group_idx, step_idx) = entry.push_step(TweenStep::Property {
            node_id,
            prop: prop.to_string(),
            from: None,
            resolved_from: None,
            to,
            duration: duration.max(0.0),
            ease: EaseType::default(),
            trans: TransType::default(),
            delay: 0.0,
            elapsed: 0.0,
            done: false,
        });
        Ok(PyPropertyTweener {
            tween_id: self.id,
            group_idx,
            step_idx,
        })
    }

    /// Invoke `func()` when this step is reached (after optional `delay` seconds).
    #[pyo3(signature = (func, delay = 0.0))]
    pub fn callback(&self, func: Py<PyAny>, delay: f64) -> PyResult<Self> {
        let mut reg = lock_tweens();
        let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) else {
            return Ok(self.clone());
        };
        entry.push_step(TweenStep::Callback {
            func: std::sync::Arc::new(func),
            delay: delay.max(0.0),
            elapsed: 0.0,
            done: false,
        });
        Ok(self.clone())
    }

    /// Wait `duration` seconds before advancing to the next step.
    pub fn interval(&self, duration: f64) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.push_step(TweenStep::Interval {
                duration: duration.max(0.0),
                elapsed: 0.0,
                done: false,
            });
        }
        self.clone()
    }

    /// Run the next appended step in parallel with the previous step.
    pub fn parallel(&self) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.next_parallel = true;
        }
        self.clone()
    }

    /// Set total loop count (`0` means infinite).
    pub fn loops(&self, count: u32) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.loops_remaining = if count == 0 { None } else { Some(count) };
        }
        self.clone()
    }

    /// Register a callback invoked when all loops finish.
    pub fn on_finished(&self, func: Py<PyAny>) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.on_finished = Some(func);
        }
        self.clone()
    }

    pub fn pause(&self) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.paused = true;
        }
        self.clone()
    }

    pub fn play(&self) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.paused = false;
        }
        self.clone()
    }

    pub fn stop(&self) -> Self {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.paused = true;
            entry.current_group = 0;
            for g in &mut entry.groups {
                for s in g {
                    s.reset();
                }
            }
        }
        self.clone()
    }

    pub fn kill(&self) {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.id) {
            entry.killed = true;
        }
    }

    pub fn is_running(&self) -> bool {
        let reg = lock_tweens();
        reg.tweens
            .iter()
            .any(|t| t.id == self.id && !t.paused && !t.killed)
    }
}

/// Configuration handle for a single property tween step.
#[pyclass(name = "PropertyTweener")]
#[derive(Clone)]
pub struct PyPropertyTweener {
    tween_id: u64,
    group_idx: usize,
    step_idx: usize,
}

impl PyPropertyTweener {
    fn with_step(&self, f: impl FnOnce(&mut TweenStep) -> PyResult<()>) -> PyResult<Self> {
        let mut reg = lock_tweens();
        if let Some(entry) = reg.tweens.iter_mut().find(|t| t.id == self.tween_id) {
            if let Some(step) = entry
                .groups
                .get_mut(self.group_idx)
                .and_then(|g| g.get_mut(self.step_idx))
            {
                f(step)?;
            }
        }
        Ok(self.clone())
    }
}

#[pymethods]
impl PyPropertyTweener {
    pub fn ease(&self, name: &str) -> PyResult<Self> {
        let parsed = EaseType::parse(name)?;
        self.with_step(|s| {
            if let TweenStep::Property { ease, .. } = s {
                *ease = parsed;
            }
            Ok(())
        })
    }

    pub fn trans(&self, name: &str) -> PyResult<Self> {
        let parsed = TransType::parse(name)?;
        self.with_step(|s| {
            if let TweenStep::Property { trans, .. } = s {
                *trans = parsed;
            }
            Ok(())
        })
    }

    pub fn from_(&self, val: &Bound<'_, PyAny>) -> PyResult<Self> {
        let parsed = TweenValue::from_py(val)?;
        self.with_step(|s| {
            if let TweenStep::Property { from, .. } = s {
                *from = Some(parsed);
            }
            Ok(())
        })
    }

    pub fn delay(&self, seconds: f64) -> PyResult<Self> {
        self.with_step(|s| {
            if let TweenStep::Property { delay, .. } = s {
                *delay = seconds.max(0.0);
            }
            Ok(())
        })
    }

    /// Chain another property tween sequentially (or in parallel after `.parallel()`).
    pub fn property(
        &self,
        target: &Bound<'_, PyAny>,
        prop: &str,
        final_val: &Bound<'_, PyAny>,
        duration: f64,
    ) -> PyResult<Self> {
        PyTween { id: self.tween_id }.property(target, prop, final_val, duration)
    }

    #[pyo3(signature = (func, delay = 0.0))]
    pub fn callback(&self, func: Py<PyAny>, delay: f64) -> PyResult<PyTween> {
        PyTween { id: self.tween_id }.callback(func, delay)
    }

    pub fn interval(&self, duration: f64) -> PyTween {
        PyTween { id: self.tween_id }.interval(duration)
    }

    pub fn parallel(&self) -> PyTween {
        PyTween { id: self.tween_id }.parallel()
    }

    pub fn loops(&self, count: u32) -> PyTween {
        PyTween { id: self.tween_id }.loops(count)
    }

    pub fn on_finished(&self, func: Py<PyAny>) -> PyTween {
        PyTween { id: self.tween_id }.on_finished(func)
    }

    pub fn kill(&self) {
        PyTween { id: self.tween_id }.kill();
    }
}
