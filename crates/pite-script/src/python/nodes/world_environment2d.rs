// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `WorldEnvironment2D` Python bindings for runtime post-processing and dithering overrides.

use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;

#[pyclass(extends = PyNode, subclass, name = "WorldEnvironment2D")]
pub(crate) struct PyWorldEnvironment2D;

#[pymethods]
impl PyWorldEnvironment2D {
    #[new]
    pub(crate) fn new() -> PyClassInitializer<Self> {
        PyClassInitializer::from(PyNode::new()).add_subclass(PyWorldEnvironment2D)
    }
}

crate::pite_props! {
    PyWorldEnvironment2D {
        enabled: Bool,
        ambient_color: Color,
        dither_mode: Str,
        dither_strength: Num,
        dither_levels: Int,
        dither_ui: Bool,
        bloom_intensity: Num,
        vignette: Num,
        crt: Num,
    }
}
