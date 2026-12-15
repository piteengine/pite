// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `CPUParticles2D` Python bindings.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

#[pyclass(extends = PyNode2D, subclass, name = "CPUParticles2D")]
pub(crate) struct PyCPUParticles2D {
    pub(crate) emission_extents: Py<crate::vec2::Vec2>,
    pub(crate) direction: Py<crate::vec2::Vec2>,
    pub(crate) gravity: Py<crate::vec2::Vec2>,
}

#[pymethods]
impl PyCPUParticles2D {
    #[new]
    pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
        let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
        let emission_extents = Py::new(py, crate::vec2::Vec2::new(16.0, 16.0))?;
        let direction = Py::new(py, crate::vec2::Vec2::new(0.0, -1.0))?;
        let gravity = Py::new(py, crate::vec2::Vec2::new(0.0, 200.0))?;
        Ok(PyClassInitializer::from(PyNode::new())
            .add_subclass(PyNode2D { position: pos })
            .add_subclass(PyCPUParticles2D {
                emission_extents,
                direction,
                gravity,
            }))
    }
}

crate::pite_props! {
    PyCPUParticles2D {
        emitting: Bool,
        amount: Int,
        lifetime: Num,
        one_shot: Bool,
        explosiveness: Num,
        emission_shape: Str,
        emission_radius: Num,
        emission_extents: Vec2,
        direction: Vec2,
        spread_deg: Num,
        initial_velocity: Num,
        gravity: Vec2,
        scale_start: Num,
        scale_end: Num,
        color_start: Color,
        color_end: Color,
        blend_mode: Str,
        texture: Str,
    }
}
