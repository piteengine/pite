// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `LightOccluder2D` Python bindings for 2D shadow occlusion.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "LightOccluder2D")]
pub(crate) struct PyLightOccluder2D {
    pub(crate) size: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyLightOccluder2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let size = Py::new(py, crate::vec2::Vec2::new(32.0, 32.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyLightOccluder2D { size }))
    }
}

crate::pite_props! {
    PyLightOccluder2D {
        shape: Str,
        size: Vec2,
        radius: Num,
        height: Num,
        points: Str,
        occluder_self_lit: Bool,
        enabled: Bool,
        light_mask: Int,
    }
}
