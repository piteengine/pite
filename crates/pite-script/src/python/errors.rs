// SPDX-License-Identifier: MIT OR Apache-2.0
//! Formats Python tracebacks and records script execution errors.

use pyo3::prelude::*;
#[derive(Debug, Clone)]
pub struct ScriptError {
    pub message: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub traceback: String,
}

pub(super) fn is_noop_python_method(py: Python<'_>, attr: &Bound<'_, PyAny>) -> bool {
    let Ok(func) = attr.getattr("__func__") else {
        // Built-in / Rust #[pyclass] methods (Timer._process, Button._process) have no __func__.
        return false;
    };
    let Ok(code) = func.getattr("__code__") else {
        return false;
    };
    let Ok(dis) = py.import("dis") else {
        return false;
    };
    let Ok(instrs) = dis.call_method1("get_instructions", (&code,)) else {
        return false;
    };
    let Ok(iter) = instrs.try_iter() else {
        return false;
    };
    for item in iter {
        let Ok(inst) = item else {
            return false;
        };
        let Ok(op) = inst.getattr("opname").and_then(|v| v.extract::<String>()) else {
            return false;
        };
        match op.as_str() {
            "RESUME" | "NOP" | "RETURN_VALUE" => {}
            "LOAD_CONST" | "RETURN_CONST" => {
                let Ok(val) = inst.getattr("argval") else {
                    return false;
                };
                if !val.is_none() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

pub fn extract_script_error(py: Python<'_>, err: &PyErr, ctx: &str) -> ScriptError {
    let mut file = None;
    let mut line = None;
    if let Some(tb) = err.traceback(py) {
        let mut curr = Some(tb);
        while let Some(t) = curr {
            let frame = t.getattr("tb_frame").ok();
            if let Some(f) = frame {
                let code = f.getattr("f_code").ok();
                if let Some(c) = code {
                    if let Ok(filename) =
                        c.getattr("co_filename").and_then(|x| x.extract::<String>())
                    {
                        let lineno = t
                            .getattr("tb_lineno")
                            .and_then(|x| x.extract::<usize>())
                            .unwrap_or(0);
                        file = Some(filename);
                        line = Some(lineno);
                    }
                }
            }
            curr = t.getattr("tb_next").ok().and_then(|n| n.extract().ok());
        }
    }
    let tb_str = err
        .traceback(py)
        .and_then(|t| t.format().ok())
        .unwrap_or_default();
    let message = format!("{ctx}: {err}");
    ScriptError {
        message,
        file,
        line,
        traceback: tb_str,
    }
}
