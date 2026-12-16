// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `DirectionalLight2D` Python bindings for global directional 2D lighting.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "DirectionalLight2D")]
pub(crate) struct PyDirectionalLight2D {
    pub(crate) direction: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyDirectionalLight2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let direction = Py::new(py, crate::vec2::Vec2::new(0.5, 0.866))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyDirectionalLight2D { direction }))
    }
}

crate::pite_props! {
    PyDirectionalLight2D {
        color: Color,
        energy: Num,
        direction: Vec2,
        enabled: Bool,
        light_mask: Int,
    }
}
