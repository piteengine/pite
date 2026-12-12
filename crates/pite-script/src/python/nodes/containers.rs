// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `Control` and UI layout container Python bindings.
use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use super::node::PyNode;
use super::node2d::PyNode2D;

macro_rules! def_container_pyclass {
    ($struct_name:ident, $py_name:literal, { $($prop:ident : $kind:ident),* $(,)? }) => {
        #[pyclass(extends = PyNode2D, subclass, name = $py_name)]
        pub(crate) struct $struct_name {
            pub(crate) size: Py<crate::vec2::Vec2>,
            pub(crate) custom_minimum_size: Py<crate::vec2::Vec2>,
        }

        #[pymethods]
        impl $struct_name {
            #[new]
            pub(crate) fn new(py: Python<'_>) -> PyResult<PyClassInitializer<Self>> {
                let pos = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
                let size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
                let custom_minimum_size = Py::new(py, crate::vec2::Vec2::new(0.0, 0.0))?;
                Ok(PyClassInitializer::from(PyNode::new())
                    .add_subclass(PyNode2D { position: pos })
                    .add_subclass($struct_name {
                        size,
                        custom_minimum_size,
                    }))
            }
        }

        crate::pite_props! {
            $struct_name {
                size: Vec2,
                custom_minimum_size: Vec2,
                size_flags_horizontal: Str,
                size_flags_vertical: Str,
                color: Color,
                font_size: Num,
                font: Str,
                $($prop : $kind,)*
            }
        }
    };
}

def_container_pyclass!(PyHBoxContainer, "HBoxContainer", {
    spacing: Num,
    alignment: Str,
});

def_container_pyclass!(PyVBoxContainer, "VBoxContainer", {
    spacing: Num,
    alignment: Str,
});

def_container_pyclass!(PyCenterContainer, "CenterContainer", {
    use_top_left: Bool,
});

def_container_pyclass!(PyHFlowContainer, "HFlowContainer", {
    h_separation: Num,
    v_separation: Num,
    alignment: Str,
});

def_container_pyclass!(PyVFlowContainer, "VFlowContainer", {
    h_separation: Num,
    v_separation: Num,
    alignment: Str,
});

def_container_pyclass!(PyGridContainer, "GridContainer", {
    columns: Int,
    h_separation: Num,
    v_separation: Num,
});

def_container_pyclass!(PyMarginContainer, "MarginContainer", {
    margin_left: Num,
    margin_top: Num,
    margin_right: Num,
    margin_bottom: Num,
});

def_container_pyclass!(PyScrollContainer, "ScrollContainer", {
    scroll_horizontal: Num,
    scroll_vertical: Num,
    horizontal_scroll_mode: Str,
    vertical_scroll_mode: Str,
});
