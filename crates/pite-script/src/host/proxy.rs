// SPDX-License-Identifier: MIT OR Apache-2.0
//! Python proxy type for cross-node calls and property access.

use pite_core::NodeId;
use pyo3::prelude::*;

use super::{current_host, BoundSignal, ScriptHost};

#[pyclass(name = "NodeProxy")]
pub struct NodeProxy {
    host: std::sync::Arc<ScriptHost>,
    target: String,
}

impl NodeProxy {
    fn with_target<R>(&self, read: impl FnOnce(&pite_core::Node) -> R) -> PyResult<R> {
        self.host.with_tree(|tree| {
            let node = tree
                .get(&NodeId::from(self.target.clone()))
                .ok_or_else(|| {
                    pyo3::exceptions::PyKeyError::new_err(format!(
                        "node {:?} no longer exists",
                        self.target
                    ))
                })?;
            Ok(read(node))
        })
    }

    fn set_prop(&self, key: &str, value: pite_core::PropValue) {
        self.host.with_tree_mut(|tree| {
            if let Some(node) = tree.get_mut(&NodeId::from(self.target.clone())) {
                node.props.insert(key.to_string(), value);
            }
        });
    }

    fn vec2_prop(&self, key: &str) -> PyResult<crate::vec2::Vec2> {
        self.with_target(|node| match node.props.get(key) {
            Some(pite_core::PropValue::Vec2(x, y)) => crate::vec2::Vec2::new(*x, *y),
            _ => crate::vec2::Vec2::new(0.0, 0.0),
        })
    }
}

#[pymethods]
impl NodeProxy {
    #[getter]
    fn position(&self) -> PyResult<crate::vec2::Vec2> {
        self.vec2_prop("position")
    }

    #[setter]
    fn set_position(&self, val: &Bound<'_, PyAny>) -> PyResult<()> {
        let (x, y) = crate::python::extract_vec2_from_py(val)?;
        self.set_prop("position", pite_core::PropValue::Vec2(x, y));
        Ok(())
    }

    #[getter]
    fn text(&self) -> PyResult<String> {
        self.with_target(|node| match node.props.get("text") {
            Some(pite_core::PropValue::Str(s)) => s.clone(),
            _ => String::new(),
        })
    }

    #[setter]
    fn set_text(&self, text: String) {
        self.set_prop("text", pite_core::PropValue::Str(text));
    }

    #[getter]
    fn size(&self) -> PyResult<crate::vec2::Vec2> {
        self.vec2_prop("size")
    }

    #[setter]
    fn set_size(&self, val: &Bound<'_, PyAny>) -> PyResult<()> {
        let (w, h) = crate::python::extract_vec2_from_py(val)?;
        self.set_prop("size", pite_core::PropValue::Vec2(w, h));
        Ok(())
    }

    #[getter]
    fn color(&self) -> PyResult<(u8, u8, u8, u8)> {
        self.with_target(|node| match node.props.get("color") {
            Some(pite_core::PropValue::Color(r, g, b, a)) => (*r, *g, *b, *a),
            _ => (255, 255, 255, 255),
        })
    }

    #[setter]
    fn set_color(&self, val: &Bound<'_, PyAny>) -> PyResult<()> {
        let c = crate::python::extract_color_from_py(val)?;
        self.set_prop("color", pite_core::PropValue::Color(c.r, c.g, c.b, c.a));
        Ok(())
    }

    fn __setattr__(&self, py: Python<'_>, name: String, val: Bound<'_, PyAny>) -> PyResult<()> {
        if name == "position" {
            return self.set_position(&val);
        }
        if name == "text" {
            let s = val.extract::<String>()?;
            self.set_text(s);
            return Ok(());
        }
        if name == "size" {
            return self.set_size(&val);
        }
        if name == "color" {
            return self.set_color(&val);
        }

        // Try setting on attached Python script instance first (e.g. player.speed = 0.0)
        if let Some(inst) = self.host.lookup_instance(py, &self.target) {
            if inst.bind(py).hasattr(name.as_str())? {
                return inst.bind(py).setattr(name.as_str(), val);
            }
        }

        // Check if it's a schema property on the node
        let node_type = self.host.with_tree(|tree| {
            tree.get(&NodeId::from(self.target.clone()))
                .map(|n| n.type_name.clone())
        });
        if let Some(type_name) = node_type {
            let schemas = self.host.schema_registry();
            let schema_props = schemas.all_props(&type_name);
            if let Some(prop_schema) = schema_props.iter().find(|p| p.key == name) {
                let prop_val = prop_val_from_py(&prop_schema.hint, &val)?;
                self.set_prop(&name, prop_val);
                return Ok(());
            }
        }

        // If instance exists, set dynamic attribute on it
        if let Some(inst) = self.host.lookup_instance(py, &self.target) {
            return inst.bind(py).setattr(name.as_str(), val);
        }

        Err(pyo3::exceptions::PyAttributeError::new_err(format!(
            "node {:?} has no property or script attribute {:?}",
            self.target, name
        )))
    }

    fn __getattr__(&self, py: Python<'_>, name: String) -> PyResult<Py<PyAny>> {
        if name == "position" {
            return Ok(Bound::new(py, self.position()?)?.into_any().unbind());
        }
        if name == "text" {
            return Ok(self.text()?.into_pyobject(py)?.into_any().unbind());
        }
        if name == "size" {
            return Ok(Bound::new(py, self.size()?)?.into_any().unbind());
        }
        if name == "color" {
            return Ok(self.color()?.into_pyobject(py)?.into_any().unbind());
        }
        if self.host.has_signal(&self.target, &name) {
            let bound = BoundSignal::with_host(self.host.clone(), self.target.clone(), name);
            return Ok(Bound::new(py, bound)?.into_any().unbind());
        }

        if let Some(inst) = self.host.lookup_instance(py, &self.target) {
            if inst.bind(py).hasattr(name.as_str())? {
                return inst.bind(py).getattr(name.as_str()).map(|b| b.into());
            }
        }

        if let Some(prop) = self.host.prop_value_or_default(&self.target, &name) {
            return prop_val_to_py(py, &prop);
        }

        if let Some(inst) = self.host.lookup_instance(py, &self.target) {
            return inst.bind(py).getattr(name.as_str()).map(|b| b.into());
        }

        Err(pyo3::exceptions::PyAttributeError::new_err(format!(
            "node {:?} has no script or property with {name:?}",
            self.target
        )))
    }
}

pub fn proxy_for(host: std::sync::Arc<ScriptHost>, target: String) -> NodeProxy {
    NodeProxy { host, target }
}

pub fn resolve_caller(caller: &str, path: &str) -> anyhow::Result<NodeProxy> {
    let host = current_host().ok_or_else(|| anyhow::anyhow!("get_node has no script host"))?;
    let target = host
        .resolve(caller, path)
        .ok_or_else(|| anyhow::anyhow!("{caller}: get_node({path:?}) found nothing"))?;
    Ok(proxy_for(host, target))
}

pub fn resolve_caller_py(
    py: Python<'_>,
    caller: &str,
    path: &str,
) -> anyhow::Result<Py<NodeProxy>> {
    let host = current_host().ok_or_else(|| anyhow::anyhow!("get_node has no script host"))?;
    host.resolve_proxy(py, caller, path)
}

pub(crate) fn prop_val_from_py(
    hint: &pite_core::PropHintSpec,
    val: &Bound<'_, PyAny>,
) -> PyResult<pite_core::PropValue> {
    match hint {
        pite_core::PropHintSpec::Color => {
            let c = crate::python::extract_color_from_py(val)?;
            Ok(pite_core::PropValue::Color(c.r, c.g, c.b, c.a))
        }
        pite_core::PropHintSpec::Num { .. } | pite_core::PropHintSpec::AngleDeg => {
            Ok(pite_core::PropValue::Num(val.extract::<f64>()?))
        }
        pite_core::PropHintSpec::Int { .. } => Ok(pite_core::PropValue::Int(val.extract::<i64>()?)),
        pite_core::PropHintSpec::Bool => Ok(pite_core::PropValue::Bool(val.extract::<bool>()?)),
        pite_core::PropHintSpec::Vec2 { .. } => {
            let (x, y) = crate::python::extract_vec2_from_py(val)?;
            Ok(pite_core::PropValue::Vec2(x, y))
        }
        _ => Ok(pite_core::PropValue::Str(val.extract::<String>()?)),
    }
}

pub(crate) fn prop_val_to_py(py: Python<'_>, prop: &pite_core::PropValue) -> PyResult<Py<PyAny>> {
    use pite_core::PropValue;
    match prop {
        PropValue::Str(s) => Ok(s.into_pyobject(py)?.into_any().unbind()),
        PropValue::Num(n) => Ok(n.into_pyobject(py)?.into_any().unbind()),
        PropValue::Int(i) => Ok(i.into_pyobject(py)?.into_any().unbind()),
        PropValue::Bool(b) => Ok(pyo3::types::PyBool::new(py, *b)
            .to_owned()
            .unbind()
            .into_any()),
        PropValue::Vec2(x, y) => {
            let v = crate::vec2::Vec2::new(*x, *y);
            Ok(Bound::new(py, v)?.into_any().unbind())
        }
        PropValue::Color(r, g, b, a) => Ok((*r, *g, *b, *a).into_pyobject(py)?.into_any().unbind()),
    }
}
