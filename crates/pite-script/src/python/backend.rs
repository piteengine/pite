// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pyo3::prelude::*;

use crate::ScriptBackend;

use super::errors::{extract_script_error, is_noop_python_method, ScriptError};
use super::input_signals::PySignalDecl;
use super::py_module::ensure_vfs_importer;
use super::{ensure_init, vendor_wheels};
pub struct Pyo3Backend {
    node_path: String,
    file: PathBuf,
    class: String,
    instance: Option<Py<PyAny>>,
    last_error: Option<String>,
    last_script_error: Option<ScriptError>,
    host: Option<std::sync::Arc<crate::ScriptHost>>,
    pending_signals: Vec<(String, Vec<String>)>,

    // Lifecycle flags, probed once at load/load_base and re-probed after
    // reload. `false` means the pyclass does not define (or inherit) the
    // corresponding method, so the runtime skips the call entirely — a
    // scriptless Sprite2D costs zero Python calls per frame.
    has_ready: bool,
    has_process: bool,
    has_physics_process: bool,
    has_draw: bool,
    process_fn: Option<Py<PyAny>>,
    physics_process_fn: Option<Py<PyAny>>,
}

impl Pyo3Backend {
    pub fn new(node_path: impl Into<String>) -> Self {
        ensure_init();
        Self {
            node_path: node_path.into(),
            file: PathBuf::new(),
            class: String::new(),
            instance: None,
            last_error: None,
            last_script_error: None,
            host: None,
            pending_signals: Vec::new(),
            has_ready: false,
            has_process: false,
            has_physics_process: false,
            has_draw: false,
            process_fn: None,
            physics_process_fn: None,
        }
    }

    pub fn set_host(&mut self, host: std::sync::Arc<crate::ScriptHost>) {
        if !self.pending_signals.is_empty() {
            if let Err(e) = host.declare_signals(&self.node_path, self.pending_signals.clone()) {
                self.last_error = Some(e.to_string());
            } else {
                self.pending_signals.clear();
            }
        }
        if let Some(inst) = &self.instance {
            Python::attach(|py| {
                if let Ok(pos_attr) = inst.bind(py).getattr("position") {
                    if let Ok(mut vec2_bound) =
                        pos_attr.extract::<pyo3::PyRefMut<crate::vec2::Vec2>>()
                    {
                        vec2_bound.set_target(
                            host.clone(),
                            self.node_path.clone(),
                            "position".to_string(),
                        );
                    }
                }
            });
        }
        self.host = Some(host);
    }

    fn read_signal_defs(
        py: Python<'_>,
        cls: &Bound<'_, PyAny>,
    ) -> Result<Vec<(String, Vec<String>)>> {
        let mut defs: Vec<(String, Vec<String>)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut consider = |name: String, value: Bound<'_, PyAny>| {
            if !seen.insert(name.clone()) {
                return;
            }
            if !value.is_instance_of::<PySignalDecl>() {
                return;
            }
            let Ok(payload) = value.getattr("payload") else {
                return;
            };
            let Ok(types) = payload.extract::<Vec<String>>() else {
                return;
            };
            defs.push((name, types));
        };
        for name in cls
            .dir()
            .map(|list| {
                list.iter()
                    .filter_map(|item| item.extract::<String>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        {
            if let Ok(value) = cls.getattr(name.as_str()) {
                consider(name.to_string(), value);
            }
        }
        if let Ok(ann) = cls.getattr("__annotations__") {
            if !ann.is_none() {
                if let Ok(map) = ann.extract::<HashMap<String, Bound<'_, PyAny>>>() {
                    for (name, value) in map {
                        if value.is_instance_of::<PySignalDecl>() {
                            let _ = value.setattr("attr", name.as_str());
                            let _ = cls.setattr(name.as_str(), &value);
                        }
                        consider(name, value);
                    }
                }
            }
        }
        let _ = py;
        Ok(defs)
    }

    fn exec(&mut self) -> Result<()> {
        let src = pite_core::vfs::read_to_string(&self.file)
            .with_context(|| format!("cannot read script {}", self.file.display()))?;
        let dir = self
            .file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = self
            .file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "script".to_string());
        Python::attach(|py| {
            ensure_vfs_importer(py, &dir)?;
            let sys = py.import("sys")?;
            let path = sys.getattr("path")?;
            // Vendored third-party packages resolve in dev and export alike:
            // the export stages vendor/ whole, so the same entries work.
            // Unpacked trees import from the directory itself; each zipped
            // wheel needs its own entry (a dir of wheels imports nothing).
            if let Some(root) = crate::project_dir() {
                let plugins = root.join("plugins");
                if plugins.is_dir() {
                    let plugins_str = plugins.to_string_lossy().to_string();
                    let already = path
                        .call_method1("__contains__", (plugins_str.as_str(),))
                        .and_then(|v| v.extract::<bool>())
                        .unwrap_or(false);
                    if !already {
                        path.call_method1("insert", (0, plugins_str.as_str()))?;
                    }
                }
                let vendor = root.join("vendor");
                for (i, wheel) in vendor_wheels(&vendor).iter().enumerate() {
                    path.call_method1("insert", (i, wheel.to_string_lossy().as_ref()))?;
                }
            }
            path.call_method1("insert", (0, dir.to_string_lossy().as_ref()))?;
            let modules = sys.getattr("modules")?;
            let _ = modules.call_method1("pop", (stem.as_str(), py.None()));
            let code = std::ffi::CString::new(src.clone())?;
            let filename = std::ffi::CString::new(format!("{stem}.py"))?;
            let modname = std::ffi::CString::new(stem.clone())?;
            let module = PyModule::from_code(py, &code, &filename, &modname)
                .with_context(|| format!("cannot exec script {}", self.file.display()))?;
            let cls = module.getattr(self.class.as_str()).with_context(|| {
                format!(
                    "script {} has no class {:?}",
                    self.file.display(),
                    self.class
                )
            })?;
            let defs = Self::read_signal_defs(py, &cls).with_context(|| {
                format!(
                    "script {} class {} has bad signals declaration",
                    self.file.display(),
                    self.class
                )
            })?;
            if let Some(host) = &self.host {
                host.declare_signals(&self.node_path, defs.clone())?;
            }
            self.pending_signals = defs;
            let instance = cls.call0().with_context(|| {
                format!(
                    "cannot instantiate {} in {}",
                    self.class,
                    self.file.display()
                )
            })?;
            let owned: Py<PyAny> = instance.into();
            owned.bind(py).setattr("node_path", &self.node_path)?;
            if let Some(host) = &self.host {
                if let Ok(pos_attr) = owned.bind(py).getattr("position") {
                    if let Ok(mut vec2_bound) =
                        pos_attr.extract::<pyo3::PyRefMut<crate::vec2::Vec2>>()
                    {
                        vec2_bound.set_target(
                            host.clone(),
                            self.node_path.clone(),
                            "position".to_string(),
                        );
                    }
                }
                host.register(self.node_path.clone(), owned.clone_ref(py));
            }
            self.instance = Some(owned);
            Ok(())
        })
    }

    /// Query the instance once for `_ready` / `_process` / `_physics_process`
    /// presence. Inherited methods count (getattr resolves through MRO), so
    /// a `Player(prite.Sprite2D)` that only overrides `_process` reports
    /// `has_ready = false, has_process = true`. Pure `pass` Python methods
    /// are detected via bytecode inspection and skipped.
    fn probe_lifecycle(&mut self) {
        let (ready, process_fn, physics_fn, draw) = Python::attach(|py| {
            let Some(inst) = &self.instance else {
                return (false, None, None, false);
            };
            let b = inst.bind(py);
            let check_bool = |name: &str| -> bool {
                b.getattr(name)
                    .ok()
                    .map(|attr| !attr.is_none() && attr.is_callable())
                    .unwrap_or(false)
            };
            let probe_cached = |name: &str| -> Option<Py<PyAny>> {
                let attr = b.getattr(name).ok()?;
                if attr.is_none() || !attr.is_callable() || is_noop_python_method(py, &attr) {
                    return None;
                }
                Some(attr.unbind())
            };
            (
                check_bool("_ready"),
                probe_cached("_process"),
                probe_cached("_physics_process"),
                check_bool("_draw"),
            )
        });
        self.has_ready = ready;
        self.has_process = process_fn.is_some();
        self.has_physics_process = physics_fn.is_some();
        self.has_draw = draw;
        self.process_fn = process_fn;
        self.physics_process_fn = physics_fn;
    }

    fn call_cached_py(
        &mut self,
        py: Python<'_>,
        cached: Option<&Py<PyAny>>,
        method: &str,
        py_delta: &Bound<'_, pyo3::types::PyFloat>,
    ) -> Result<()> {
        let Some(func) = cached else {
            return Ok(());
        };
        if let Err(err) = func.bind(py).call1((py_delta,)) {
            let ctx = format!(
                "{} ({}:{}.{})",
                self.node_path,
                self.file.display(),
                self.class,
                method
            );
            let script_err = extract_script_error(py, &err, &ctx);
            let msg = script_err.message.clone();
            self.last_script_error = Some(script_err);
            self.last_error = Some(msg.clone());
            anyhow::bail!("{msg}");
        }
        Ok(())
    }

    fn call_opt(&mut self, method: &str, arg: Option<f64>) -> Result<()> {
        Python::attach(|py| {
            let Some(inst) = &self.instance else {
                return Ok(());
            };
            let bound = inst.bind(py);
            let result = match method {
                "_process" => {
                    let name = pyo3::intern!(py, "_process");
                    match arg {
                        Some(delta) => bound.call_method1(name, (delta,)),
                        None => bound.call_method0(name),
                    }
                }
                "_physics_process" => {
                    let name = pyo3::intern!(py, "_physics_process");
                    match arg {
                        Some(delta) => bound.call_method1(name, (delta,)),
                        None => bound.call_method0(name),
                    }
                }
                "_ready" => {
                    let name = pyo3::intern!(py, "_ready");
                    match arg {
                        Some(delta) => bound.call_method1(name, (delta,)),
                        None => bound.call_method0(name),
                    }
                }
                other => match arg {
                    Some(delta) => bound.call_method1(other, (delta,)),
                    None => bound.call_method0(other),
                },
            };
            if let Err(err) = result {
                if err.is_instance_of::<pyo3::exceptions::PyAttributeError>(py)
                    && !bound.hasattr(method).unwrap_or(false)
                {
                    return Ok(());
                }
                let ctx = format!(
                    "{} ({}:{}.{})",
                    self.node_path,
                    self.file.display(),
                    self.class,
                    method
                );
                let script_err = extract_script_error(py, &err, &ctx);
                let msg = script_err.message.clone();
                self.last_script_error = Some(script_err);
                self.last_error = Some(msg.clone());
                anyhow::bail!("{msg}");
            }
            Ok(())
        })
    }
}

impl ScriptBackend for Pyo3Backend {
    fn load(&mut self, path: &str, class: &str) -> Result<()> {
        self.file = PathBuf::from(path);
        self.class = class.to_string();
        self.last_error = None;
        self.last_script_error = None;
        self.exec()?;
        self.probe_lifecycle();
        Ok(())
    }

    fn load_base(&mut self, type_name: &str) -> Result<()> {
        // Reset script identity; the base pyclass lives in the engine's
        // `pite` module, not on disk.
        self.file = PathBuf::new();
        self.class = type_name.to_string();
        self.last_error = None;
        self.last_script_error = None;
        Python::attach(|py| -> Result<()> {
            let pite = py.import("pite")?;
            let cls = pite.getattr(type_name).with_context(|| {
                format!("no base pyclass named {type_name:?} in the pite module")
            })?;
            let instance = cls.call0()?;
            let owned: Py<PyAny> = instance.into();
            owned.bind(py).setattr("node_path", &self.node_path)?;
            if let Some(host) = &self.host {
                if let Ok(pos_attr) = owned.bind(py).getattr("position") {
                    if let Ok(mut vec2_bound) =
                        pos_attr.extract::<pyo3::PyRefMut<crate::vec2::Vec2>>()
                    {
                        vec2_bound.set_target(
                            host.clone(),
                            self.node_path.clone(),
                            "position".to_string(),
                        );
                    }
                }
                host.register(self.node_path.clone(), owned.clone_ref(py));
            }
            self.instance = Some(owned);
            Ok(())
        })?;
        self.probe_lifecycle();
        Ok(())
    }

    fn load_plugin_class(&mut self, spec: &str) -> Result<()> {
        self.file = PathBuf::new();
        self.class = spec.to_string();
        self.last_error = None;
        self.last_script_error = None;
        Python::attach(|py| -> Result<()> {
            if let Some(root) = crate::project_dir() {
                let plugins = root.join("plugins");
                if plugins.is_dir() {
                    let sys = py.import("sys")?;
                    let path = sys.getattr("path")?;
                    let plugins_str = plugins.to_string_lossy().to_string();
                    let already = path
                        .call_method1("__contains__", (plugins_str.as_str(),))
                        .and_then(|v| v.extract::<bool>())
                        .unwrap_or(false);
                    if !already {
                        path.call_method1("insert", (0, plugins_str.as_str()))?;
                    }
                }
            }
            let instance = crate::instantiate_entrypoint(py, spec)
                .with_context(|| format!("failed to instantiate plugin node class {spec:?}"))?;
            let owned: Py<PyAny> = instance.into();
            owned.bind(py).setattr("node_path", &self.node_path)?;
            if let Some(host) = &self.host {
                if let Ok(pos_attr) = owned.bind(py).getattr("position") {
                    if let Ok(mut vec2_bound) =
                        pos_attr.extract::<pyo3::PyRefMut<crate::vec2::Vec2>>()
                    {
                        vec2_bound.set_target(
                            host.clone(),
                            self.node_path.clone(),
                            "position".to_string(),
                        );
                    }
                }
                host.register(self.node_path.clone(), owned.clone_ref(py));
            }
            self.instance = Some(owned);
            Ok(())
        })?;
        self.probe_lifecycle();
        Ok(())
    }

    fn attach_plugin_props(&self, props: &[pite_core::PropDef]) -> Result<()> {
        if props.is_empty() {
            return Ok(());
        }
        Python::attach(|py| -> Result<()> {
            let Some(inst) = &self.instance else {
                return Ok(());
            };
            let cls = inst.bind(py).get_type();
            crate::attach_plugin_prop_descriptors(py, &cls.into_any(), props)?;
            Ok(())
        })
    }

    fn has_ready(&self) -> bool {
        self.has_ready
    }

    fn has_process(&self) -> bool {
        self.has_process
    }

    fn has_physics_process(&self) -> bool {
        self.has_physics_process
    }

    fn has_draw(&self) -> bool {
        self.has_draw
    }

    fn call_ready(&mut self) -> Result<()> {
        self.call_opt("_ready", None)
    }

    fn call_process(&mut self, delta: f64) -> Result<()> {
        self.call_opt("_process", Some(delta))
    }

    fn call_physics_process(&mut self, delta: f64) -> Result<()> {
        self.call_opt("_physics_process", Some(delta))
    }

    fn call_process_py(
        &mut self,
        py: Python<'_>,
        py_delta: &Bound<'_, pyo3::types::PyFloat>,
    ) -> Result<()> {
        let cached = self.process_fn.as_ref().map(|f| f.clone_ref(py));
        self.call_cached_py(py, cached.as_ref(), "_process", py_delta)
    }

    fn call_physics_process_py(
        &mut self,
        py: Python<'_>,
        py_delta: &Bound<'_, pyo3::types::PyFloat>,
    ) -> Result<()> {
        let cached = self.physics_process_fn.as_ref().map(|f| f.clone_ref(py));
        self.call_cached_py(py, cached.as_ref(), "_physics_process", py_delta)
    }

    fn call_draw(&mut self, origin: (f64, f64), z_index: i32) -> Result<Vec<crate::DrawCommand>> {
        if !self.has_draw {
            return Ok(Vec::new());
        }
        let ctx = format!("{} ({}._draw)", self.node_path, self.class);
        Python::attach(|py| {
            let Some(inst) = &self.instance else {
                return Ok(Vec::new());
            };
            let (canvas, active, commands) = crate::PyCanvas2D::new(origin, z_index);
            let canvas_py = Bound::new(py, canvas)?;
            let res = inst.bind(py).call_method1("_draw", (&canvas_py,));
            active.store(false, std::sync::atomic::Ordering::Relaxed);
            if let Err(err) = res {
                let script_err = extract_script_error(py, &err, &ctx);
                let msg = script_err.message.clone();
                self.last_script_error = Some(script_err);
                self.last_error = Some(msg.clone());
                anyhow::bail!("{msg}");
            }
            let out = commands.lock().map(|g| g.clone()).unwrap_or_default();
            Ok(out)
        })
    }

    fn reload(&mut self) -> Result<()> {
        // Every tree-backed prop (position, velocity, text, size, wait_time,
        // ...) lives in `tree.props`, which reload never touches: the tree
        // is what the new Python instance reads through. Only custom user
        // attributes (self.foo, self._hit) need the `__dict__` swap.
        let old_dict: Option<std::collections::HashMap<String, Py<PyAny>>> = Python::attach(|py| {
            let inst = self.instance.as_ref()?.bind(py);
            let dict = inst.getattr("__dict__").ok()?;
            let py_dict = dict.cast::<pyo3::types::PyDict>().ok()?;
            let mut attrs = std::collections::HashMap::new();
            for (k, v) in py_dict {
                if let Ok(key) = k.extract::<String>() {
                    if key != "node_path" && key != "_descriptor_cache" {
                        attrs.insert(key, v.into());
                    }
                }
            }
            Some(attrs)
        });
        self.last_error = None;
        self.exec()?;
        self.probe_lifecycle();
        if let Some(attrs) = old_dict {
            Python::attach(|py| {
                if let Some(inst) = &self.instance {
                    if let Ok(dict) = inst.bind(py).getattr("__dict__") {
                        if let Ok(py_dict) = dict.cast::<pyo3::types::PyDict>() {
                            for (k, v) in attrs {
                                let _ = py_dict.set_item(k, v);
                            }
                        }
                    }
                }
            });
        }
        Ok(())
    }

    fn last_error(&self) -> Option<String> {
        self.last_error.clone()
    }

    fn last_script_error(&self) -> Option<ScriptError> {
        self.last_script_error.clone()
    }
}
