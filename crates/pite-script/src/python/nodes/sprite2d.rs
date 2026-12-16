// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Sprite2D` Python bindings for 2D sprite rendering.
use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "Sprite2D")]
pub(crate) struct PySprite2D {
    pub(crate) size: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PySprite2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PySprite2D { size }))
    }
}

crate::pite_props! {
    PySprite2D {
        texture: Str,
        atlas: Str,
        frame: Str,
        modulate: Color,
        blend_mode: Str,
        shader: Str,
        size: Vec2,
        size_mode: Str,
        use_texture_normal: Bool,
    }
}
