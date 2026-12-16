// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `SpriteStack2D` Python bindings for pseudo-3D stacked sprites.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "SpriteStack2D")]
pub(crate) struct PySpriteStack2D;

#[pymethods]
impl PySpriteStack2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PySpriteStack2D))
    }
}

crate::pite_props! {
    PySpriteStack2D {
        atlas: Str,
        stack: Str,
        layer_spacing: Num,
        ao_strength: Num,
        alpha_cutoff: Num,
        modulate: Color,
        blend_mode: Str,
        use_texture_normal: Bool,
    }
}
