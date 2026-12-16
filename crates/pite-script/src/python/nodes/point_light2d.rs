// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `PointLight2D` Python bindings for dynamic 2D point lighting.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "PointLight2D")]
pub(crate) struct PyPointLight2D;

#[pymethods]
impl PyPointLight2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyPointLight2D))
    }
}

crate::pite_props! {
    PyPointLight2D {
        color: Color,
        energy: Num,
        radius: Num,
        shadow_enabled: Bool,
        shadow_softness: Num,
        enabled: Bool,
        light_mask: Int,
    }
}
