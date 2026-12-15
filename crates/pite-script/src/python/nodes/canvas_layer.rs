// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `CanvasLayer` Python bindings.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;

#[pyclass(extends = PyNode, subclass, name = "CanvasLayer")]
pub(crate) struct PyCanvasLayer {
    pub(crate) offset: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyCanvasLayer {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let offset = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new()).add_subclass(PyCanvasLayer { offset }))
    }
}

crate::pite_props! {
    PyCanvasLayer {
        layer: Int,
        follow_viewport: Bool,
        offset: Vec2,
    }
}
