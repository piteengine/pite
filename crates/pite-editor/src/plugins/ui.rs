// SPDX-License-Identifier: MIT OR Apache-2.0
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use eframe::egui;
use pite_script::pyo3::{self, prelude::*};
struct ActiveUi {
    ptr: NonNull<egui::Ui>,
    token: u64,
}

thread_local! {
    static NEXT_TOKEN: Cell<u64> = const { Cell::new(1) };
    static ACTIVE_UI: RefCell<Option<ActiveUi>> = const { RefCell::new(None) };
    static UI_IN_USE: Cell<bool> = const { Cell::new(false) };
}

/// RAII scope binding an `&mut egui::Ui` to a unique `frame_token` for the duration of a single
/// Python editor UI callback. Dropping the scope invalidates all [`PyEditorUI`] handles from it.
pub struct EditorUiScope {
    prev: Option<ActiveUi>,
    token: u64,
}

impl EditorUiScope {
    /// Enters a new scoped UI frame, returning the RAII guard and its matching `EditorUI` handle.
    pub fn enter(ui: &mut egui::Ui) -> (Self, PyEditorUI) {
        let token = NEXT_TOKEN.with(|c| {
            let t = c.get();
            c.set(t.wrapping_add(1).max(1));
            t
        });
        let prev = ACTIVE_UI.with(|cell| {
            cell.replace(Some(ActiveUi {
                ptr: NonNull::from(ui),
                token,
            }))
        });
        (Self { prev, token }, PyEditorUI { token })
    }
}

impl Drop for EditorUiScope {
    fn drop(&mut self) {
        ACTIVE_UI.with(|cell| {
            let prev = self.prev.take();
            let cur = cell.replace(prev);
            debug_assert!(cur.as_ref().is_none_or(|a| a.token == self.token));
        });
    }
}

fn with_scoped_ui<R>(token: u64, f: impl FnOnce(&mut egui::Ui) -> PyResult<R>) -> PyResult<R> {
    if UI_IN_USE.with(|c| c.get()) {
        return Err(pyo3::exceptions::PyRuntimeError::new_err(
            "re-entrant EditorUI call is not permitted",
        ));
    }
    let ptr = ACTIVE_UI.with(|cell| {
        let borrow = cell.borrow();
        let active = borrow.as_ref().ok_or_else(|| {
            pyo3::exceptions::PyRuntimeError::new_err(
                "EditorUI used outside an active editor UI callback",
            )
        })?;
        if active.token != token {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "EditorUI handle is stale (from an earlier frame or outer scope)",
            ));
        }
        Ok(active.ptr)
    })?;

    struct InUseReset;
    impl Drop for InUseReset {
        fn drop(&mut self) {
            UI_IN_USE.with(|c| c.set(false));
        }
    }
    UI_IN_USE.with(|c| c.set(true));
    let _reset = InUseReset;

    // SAFETY: `ptr` was created from `&mut egui::Ui` in `EditorUiScope::enter` on this exact UI
    // thread. `EditorUiScope::drop` clears/restores `ACTIVE_UI` on scope exit or unwind, `token`
    // ensures stale handles from other scopes/frames are rejected, and `UI_IN_USE` guarantees
    // exclusive `&mut` access with no aliasing or re-entrancy.
    let ui = unsafe { &mut *ptr.as_ptr() };
    f(ui)
}

/// Scoped immediate-mode UI surface passed to Python editor plugin callbacks.
#[pyclass(crate = "pite_script::pyo3", name = "EditorUI", unsendable)]
#[derive(Clone, Copy)]
pub struct PyEditorUI {
    token: u64,
}

#[pymethods(crate = "pite_script::pyo3")]
impl PyEditorUI {
    fn label(&self, text: &str) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            ui.label(text);
            Ok(())
        })
    }

    fn heading(&self, text: &str) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            ui.heading(text);
            Ok(())
        })
    }

    fn button(&self, text: &str) -> PyResult<bool> {
        with_scoped_ui(self.token, |ui| Ok(ui.button(text).clicked()))
    }

    fn small_button(&self, text: &str) -> PyResult<bool> {
        with_scoped_ui(self.token, |ui| Ok(ui.small_button(text).clicked()))
    }

    fn checkbox(&self, label: &str, mut checked: bool) -> PyResult<bool> {
        with_scoped_ui(self.token, |ui| {
            ui.checkbox(&mut checked, label);
            Ok(checked)
        })
    }

    fn text_edit(&self, mut value: String) -> PyResult<String> {
        with_scoped_ui(self.token, |ui| {
            ui.text_edit_singleline(&mut value);
            Ok(value)
        })
    }

    fn slider_float(&self, label: &str, mut value: f64, min: f64, max: f64) -> PyResult<f64> {
        with_scoped_ui(self.token, |ui| {
            ui.add(egui::Slider::new(&mut value, min..=max).text(label));
            Ok(value)
        })
    }

    fn slider_int(&self, label: &str, mut value: i64, min: i64, max: i64) -> PyResult<i64> {
        with_scoped_ui(self.token, |ui| {
            ui.add(egui::Slider::new(&mut value, min..=max).text(label));
            Ok(value)
        })
    }

    #[pyo3(signature = (label, value, speed = 1.0))]
    fn drag_float(&self, label: &str, mut value: f64, speed: f64) -> PyResult<f64> {
        with_scoped_ui(self.token, |ui| {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.add(egui::DragValue::new(&mut value).speed(speed));
            });
            Ok(value)
        })
    }

    fn separator(&self) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            ui.separator();
            Ok(())
        })
    }

    fn collapsing(&self, py: Python<'_>, title: &str, callback: Py<PyAny>) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            let mut inner_err: Option<PyErr> = None;
            ui.collapsing(title, |inner| {
                UI_IN_USE.with(|c| c.set(false));
                let (_guard, inner_ui) = EditorUiScope::enter(inner);
                if let Err(e) = callback.call1(py, (inner_ui,)) {
                    inner_err = Some(e);
                }
                UI_IN_USE.with(|c| c.set(true));
            });
            if let Some(e) = inner_err {
                return Err(e);
            }
            Ok(())
        })
    }

    fn horizontal(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            let mut inner_err: Option<PyErr> = None;
            ui.horizontal(|inner| {
                UI_IN_USE.with(|c| c.set(false));
                let (_guard, inner_ui) = EditorUiScope::enter(inner);
                if let Err(e) = callback.call1(py, (inner_ui,)) {
                    inner_err = Some(e);
                }
                UI_IN_USE.with(|c| c.set(true));
            });
            if let Some(e) = inner_err {
                return Err(e);
            }
            Ok(())
        })
    }

    fn vertical(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<()> {
        with_scoped_ui(self.token, |ui| {
            let mut inner_err: Option<PyErr> = None;
            ui.vertical(|inner| {
                UI_IN_USE.with(|c| c.set(false));
                let (_guard, inner_ui) = EditorUiScope::enter(inner);
                if let Err(e) = callback.call1(py, (inner_ui,)) {
                    inner_err = Some(e);
                }
                UI_IN_USE.with(|c| c.set(true));
            });
            if let Some(e) = inner_err {
                return Err(e);
            }
            Ok(())
        })
    }
}
