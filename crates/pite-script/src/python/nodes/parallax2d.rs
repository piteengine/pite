// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Parallax2D` Python bindings.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "Parallax2D")]
pub(crate) struct PyParallax2D {
    pub(crate) scroll_scale: Py<crate::vec2::Vec2>,
    pub(crate) autoscroll: Py<crate::vec2::Vec2>,
    pub(crate) repeat_size: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyParallax2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let scroll_scale = Py::new(py, crate::vec2::Vec2::new(0.5, 0.5))?;
        let autoscroll = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let repeat_size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyParallax2D {
                scroll_scale,
                autoscroll,
                repeat_size,
            }))
    }
}

crate::pite_props! {
    PyParallax2D {
        scroll_scale: Vec2,
        autoscroll: Vec2,
        repeat_size: Vec2,
    }
}
