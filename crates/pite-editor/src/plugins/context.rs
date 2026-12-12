// SPDX-License-Identifier: MIT OR Apache-2.0
//! Implements the runtime host context passed to editor plugins.
use std::sync::{Arc, Mutex};

use pite_core::PropValue;
use pite_script::pyo3::{self, prelude::*, types::PyAnyMethods};
/// Deferred editor mutations requested by Python editor plugins through [`PyEditorContext`].
#[derive(Debug, Clone, PartialEq)]
pub enum EditorAction {
    Log(String),
    SetProp {
        node_id: String,
        key: String,
        value: PropValue,
    },
    AddNode {
        type_name: String,
        name: String,
        parent_id: Option<String>,
    },
    OpenScene(String),
    SaveScene,
}

/// Snapshot of editor state passed into [`PyEditorContext`] for a single hook invocation.
#[derive(Debug, Clone)]
pub struct EditorSnapshot {
    pub selected_node: Option<String>,
    pub scene_path: String,
    pub node_ids: Vec<String>,
}

/// Context object passed to Python editor plugins (`on_enable`, `on_bottom_panel`,
/// `on_inspector`, `on_menu_action`, `on_viewport_overlay`, `on_viewport_pointer`).
#[pyclass(crate = "pite_script::pyo3", name = "EditorContext")]
#[derive(Clone)]
pub struct PyEditorContext {
    snapshot: EditorSnapshot,
    actions: Arc<Mutex<Vec<EditorAction>>>,
}

impl PyEditorContext {
    pub fn new(snapshot: EditorSnapshot) -> (Self, Arc<Mutex<Vec<EditorAction>>>) {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let ctx = Self {
            snapshot,
            actions: Arc::clone(&actions),
        };
        (ctx, actions)
    }

    fn push(&self, action: EditorAction) -> PyResult<()> {
        let mut guard = self.actions.lock().map_err(|_| {
            pyo3::exceptions::PyRuntimeError::new_err("EditorContext action queue poisoned")
        })?;
        guard.push(action);
        Ok(())
    }
}

fn py_to_prop_value(val: &Bound<'_, PyAny>) -> PyResult<PropValue> {
    if let Ok(b) = val.extract::<bool>() {
        return Ok(PropValue::Bool(b));
    }
    if let Ok(i) = val.extract::<i64>() {
        return Ok(PropValue::Int(i));
    }
    if let Ok(f) = val.extract::<f64>() {
        return Ok(PropValue::Num(f));
    }
    if let Ok(s) = val.extract::<String>() {
        return Ok(PropValue::Str(s));
    }
    if let Ok((x, y)) = val.extract::<(f64, f64)>() {
        return Ok(PropValue::Vec2(x, y));
    }
    if let Ok((r, g, b, a)) = val.extract::<(u8, u8, u8, u8)>() {
        return Ok(PropValue::Color(r, g, b, a));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "unsupported property value type",
    ))
}

#[pymethods(crate = "pite_script::pyo3")]
impl PyEditorContext {
    fn selected_node(&self) -> Option<&str> {
        self.snapshot.selected_node.as_deref()
    }

    fn scene_path(&self) -> &str {
        &self.snapshot.scene_path
    }

    fn nodes(&self) -> Vec<String> {
        self.snapshot.node_ids.clone()
    }

    fn log(&self, message: String) -> PyResult<()> {
        self.push(EditorAction::Log(message))
    }

    fn set_prop(&self, node_id: String, key: String, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let pv = py_to_prop_value(value)?;
        self.push(EditorAction::SetProp {
            node_id,
            key,
            value: pv,
        })
    }

    #[pyo3(signature = (type_name, name, parent_id = None))]
    fn add_node(&self, type_name: String, name: String, parent_id: Option<String>) -> PyResult<()> {
        self.push(EditorAction::AddNode {
            type_name,
            name,
            parent_id,
        })
    }

    fn open_scene(&self, path: String) -> PyResult<()> {
        self.push(EditorAction::OpenScene(path))
    }

    fn save_scene(&self) -> PyResult<()> {
        self.push(EditorAction::SaveScene)
    }
}
