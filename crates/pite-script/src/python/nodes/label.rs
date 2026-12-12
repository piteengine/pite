// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Label` Python bindings for rendered UI text.
use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "Label")]
pub(crate) struct PyLabel {
    pub(crate) size: Py<crate::vec2::Vec2>,
    pub(crate) custom_minimum_size: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyLabel {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let custom_minimum_size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyLabel {
                size,
                custom_minimum_size,
            }))
    }
}

crate::pite_props! {
    PyLabel {
        text: Str,
        font_size: Num,
        font: Str,
        color: Color,
        size: Vec2,
        custom_minimum_size: Vec2,
        size_flags_horizontal: Str,
        size_flags_vertical: Str,
    }
}
