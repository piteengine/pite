// SPDX-License-Identifier: MIT OR Apache-2.0
//! Manages script signal declarations, connections, and emissions on `ScriptHost`.

use anyhow::Context as _;
use pite_core::NodeId;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::{lock_or_recover, ScriptHost};

/// Permitted primitive types for signal argument payloads.
pub const SIGNAL_TYPES: &[&str] = &["int", "float", "str", "bool"];

/// Strongly-typed payload value passed during signal emissions.
#[derive(Debug, Clone, PartialEq)]
pub enum PayloadValue {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
}

impl ScriptHost {
    pub fn declare_signals(
        &self,
        node: &str,
        defs: Vec<(String, Vec<String>)>,
    ) -> anyhow::Result<()> {
        for (name, payload) in &defs {
            for ty in payload {
                if !SIGNAL_TYPES.contains(&ty.as_str()) {
                    anyhow::bail!(
                        "{node}: signal {name:?} has unknown payload type {ty:?} (want one of {SIGNAL_TYPES:?})"
                    );
                }
            }
        }
        let mut signals = lock_or_recover(&self.signals);
        let registry = signals.entry(node.to_string()).or_default();
        for (name, payload) in defs {
            registry.register(name, payload);
        }
        Ok(())
    }

    pub fn connect(
        &self,
        source: &str,
        signal: &str,
        target: &str,
        handler: &str,
    ) -> anyhow::Result<()> {
        let signals = lock_or_recover(&self.signals);
        if signals
            .get(source)
            .and_then(|reg| reg.get(signal))
            .is_none()
        {
            anyhow::bail!("{source}: connect to unknown signal {signal:?}");
        }
        drop(signals);
        self.with_tree(|tree| {
            if tree.get(&NodeId::from(target.to_string())).is_none() {
                anyhow::bail!("connect target node {target:?} does not exist");
            }
            Ok(())
        })?;
        lock_or_recover(&self.connections)
            .entry((source.to_string(), signal.to_string()))
            .or_default()
            .push((target.to_string(), handler.to_string()));
        Ok(())
    }

    pub fn connect_callable(
        &self,
        py: Python<'_>,
        source: &str,
        signal: &str,
        callable: Py<PyAny>,
    ) -> anyhow::Result<()> {
        let signals = lock_or_recover(&self.signals);
        if signals
            .get(source)
            .and_then(|reg| reg.get(signal))
            .is_none()
        {
            anyhow::bail!("{source}: connect to unknown signal {signal:?}");
        }
        drop(signals);
        let target_node = callable
            .bind(py)
            .getattr("__self__")
            .and_then(|owner| owner.getattr("node_path"))
            .and_then(|path| path.extract::<String>())
            .ok();
        lock_or_recover(&self.callable_connections)
            .entry((source.to_string(), signal.to_string()))
            .or_default()
            .push((target_node, callable));
        Ok(())
    }

    pub fn emit(
        &self,
        py: Python<'_>,
        source: &str,
        signal: &str,
        args: &Bound<'_, PyTuple>,
    ) -> anyhow::Result<()> {
        let expected = lock_or_recover(&self.signals)
            .get(source)
            .and_then(|reg| reg.get(signal).cloned())
            .ok_or_else(|| anyhow::anyhow!("{source}: emit of unknown signal {signal:?}"))?;
        if args.len() != expected.payload.len() {
            anyhow::bail!(
                "{source}: signal {signal:?} wants {} values, got {}",
                expected.payload.len(),
                args.len()
            );
        }
        let mut values = Vec::with_capacity(args.len());
        for (i, (want, arg)) in expected.payload.iter().zip(args.iter()).enumerate() {
            let value = coerce_payload(want, &arg)
                .with_context(|| format!("{source}: signal {signal:?} arg {i} wants {want}"))?;
            values.push(value);
        }
        let callables: Vec<Py<PyAny>> = lock_or_recover(&self.callable_connections)
            .get(&(source.to_string(), signal.to_string()))
            .map(|list| list.iter().map(|(_, c)| c.clone_ref(py)).collect())
            .unwrap_or_default();
        if !callables.is_empty() {
            let py_args: Vec<Py<PyAny>> = values.iter().map(|v| v.to_object(py)).collect();
            let tuple = PyTuple::new(py, py_args).map_err(|e| anyhow::anyhow!("{e}"))?;
            for c in callables {
                if let Err(e) = c.bind(py).call(tuple.clone(), None) {
                    tracing::error!(source = %source, signal = %signal, "signal handler error: {e:#}");
                    e.print_and_set_sys_last_vars(py);
                    anyhow::bail!("callable raised: {e}");
                }
            }
        }
        let targets: Vec<(String, String)> = lock_or_recover(&self.connections)
            .get(&(source.to_string(), signal.to_string()))
            .cloned()
            .unwrap_or_default();
        for (target, handler) in targets {
            let Some(inst) = self.lookup_instance(py, &target) else {
                continue;
            };
            let callable = inst.bind(py).getattr(handler.as_str()).map_err(|_| {
                anyhow::anyhow!("{target}: handler {handler:?} missing for signal {signal:?}")
            })?;
            let py_args: Vec<Py<PyAny>> = values.iter().map(|v| v.to_object(py)).collect();
            if let Err(e) = callable.call(
                PyTuple::new(py, py_args).map_err(|e| anyhow::anyhow!("{e}"))?,
                None,
            ) {
                tracing::error!(target = %target, handler = %handler, signal = %signal, "signal handler error: {e:#}");
                e.print_and_set_sys_last_vars(py);
                anyhow::bail!("{target}.{handler} raised: {e}");
            }
        }
        Ok(())
    }

    pub fn has_signal(&self, node: &str, signal: &str) -> bool {
        lock_or_recover(&self.signals)
            .get(node)
            .and_then(|reg| reg.get(signal))
            .is_some()
    }

    pub fn disconnect_node(&self, node: &str) {
        lock_or_recover(&self.signals).remove(node);
        lock_or_recover(&self.connections).retain(|(src, _), targets| {
            if src == node {
                return false;
            }
            targets.retain(|(t, _)| t != node);
            !targets.is_empty()
        });
        lock_or_recover(&self.callable_connections).retain(|(src, _), list| {
            if src == node {
                return false;
            }
            list.retain(|(target, _)| target.as_deref() != Some(node));
            !list.is_empty()
        });
        lock_or_recover(&self.proxy_cache).retain(|(src, _), _| src != node);
    }
}

fn coerce_payload(want: &str, arg: &Bound<'_, PyAny>) -> anyhow::Result<PayloadValue> {
    use pyo3::types::{PyBool, PyInt, PyString};
    match want {
        "bool" => {
            if arg.is_instance_of::<PyBool>() {
                Ok(PayloadValue::Bool(arg.extract()?))
            } else {
                anyhow::bail!("not a bool")
            }
        }
        "int" => {
            if arg.is_instance_of::<PyBool>() || !arg.is_instance_of::<PyInt>() {
                anyhow::bail!("not an int");
            }
            Ok(PayloadValue::Int(arg.extract()?))
        }
        "float" => {
            if arg.is_instance_of::<PyBool>() {
                anyhow::bail!("not a float");
            }
            if let Ok(f) = arg.extract::<f64>() {
                Ok(PayloadValue::Float(f))
            } else {
                anyhow::bail!("not a float");
            }
        }
        "str" => {
            if arg.is_instance_of::<PyString>() {
                Ok(PayloadValue::Str(arg.extract()?))
            } else {
                anyhow::bail!("not a str");
            }
        }
        other => anyhow::bail!("unknown payload type {other:?}"),
    }
}

impl PayloadValue {
    fn to_object(&self, py: Python<'_>) -> Py<PyAny> {
        match self {
            PayloadValue::Int(i) => i.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Float(f) => f.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Str(s) => s.into_pyobject(py).unwrap().into_any().unbind(),
            PayloadValue::Bool(b) => pyo3::types::PyBool::new(py, *b)
                .to_owned()
                .unbind()
                .into_any(),
        }
    }
}
