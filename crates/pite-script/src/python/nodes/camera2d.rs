// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Camera2D` Python bindings for 2D viewport framing and smoothing.
use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "Camera2D")]
pub(crate) struct PyCamera2D;

#[pymethods]
impl PyCamera2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyCamera2D))
    }
}

crate::pite_props! {
    PyCamera2D {
        zoom: Num,
        smoothing: Bool,
        smoothing_speed: Num,
        limit_left: Int,
        limit_top: Int,
        limit_right: Int,
        limit_bottom: Int,
    }
}
