// SPDX-License-Identifier: MIT OR Apache-2.0
//! 2D mathematical vector type exposed to embedded Python scripts.

use pyo3::prelude::*;
use std::sync::Arc;

/// 2D mathematical vector with support for arithmetic operations, in-place mutations,
/// and live synchronization with engine node properties.
#[pyclass(name = "Vec2", subclass)]
#[derive(Clone)]
pub struct Vec2 {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) target: Option<(Arc<crate::ScriptHost>, String, String)>,
}

impl std::fmt::Debug for Vec2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vec2")
            .field("x", &self.x())
            .field("y", &self.y())
            .finish()
    }
}

impl Vec2 {
    pub fn x(&self) -> f64 {
        if let Some((host, node, key)) = &self.target {
            host.get_vec2(node, key).x
        } else {
            self.x
        }
    }

    pub fn y(&self) -> f64 {
        if let Some((host, node, key)) = &self.target {
            host.get_vec2(node, key).y
        } else {
            self.y
        }
    }

    pub fn set_target(&mut self, host: Arc<crate::ScriptHost>, node: String, key: String) {
        let vec = host.get_vec2(&node, &key);
        self.x = vec.x;
        self.y = vec.y;
        self.target = Some((host, node, key));
    }
}

impl<'py> pyo3::FromPyObject<'_, 'py> for Vec2 {
    type Error = PyErr;
    fn extract(ob: pyo3::Borrowed<'_, 'py, pyo3::PyAny>) -> Result<Self, Self::Error> {
        let b: pyo3::PyRef<'py, Vec2> = ob.extract()?;
        Ok(b.clone())
    }
}

#[pymethods]
impl Vec2 {
    #[new]
    #[pyo3(signature = (x = 0.0, y = 0.0))]
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y, target: None }
    }

    #[getter]
    pub fn get_x(&self) -> f64 {
        self.x()
    }

    #[setter]
    pub fn set_x(&mut self, val: f64) {
        if let Some((host, node, key)) = &self.target {
            let (nx, ny) = host.set_vec2_axis(node, key, true, val);
            self.x = nx;
            self.y = ny;
        } else {
            self.x = val;
        }
    }

    #[getter]
    pub fn get_y(&self) -> f64 {
        self.y()
    }

    #[setter]
    pub fn set_y(&mut self, val: f64) {
        if let Some((host, node, key)) = &self.target {
            let (nx, ny) = host.set_vec2_axis(node, key, false, val);
            self.x = nx;
            self.y = ny;
        } else {
            self.y = val;
        }
    }

    pub fn set_xy(&mut self, x: f64, y: f64) {
        self.x = x;
        self.y = y;
        if let Some((host, node, key)) = &self.target {
            host.set_prop(node, key, pite_core::PropValue::Vec2(x, y));
        }
    }

    fn __repr__(&self) -> String {
        format!("Vec2({}, {})", self.x(), self.y())
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        let (ox, oy) = if let Ok(other_vec) = other.extract::<Vec2>() {
            (other_vec.x(), other_vec.y())
        } else if let Ok((x, y)) = other.extract::<(f64, f64)>() {
            (x, y)
        } else {
            return false;
        };
        (self.x() - ox).abs() < 1e-6 && (self.y() - oy).abs() < 1e-6
    }

    fn __add__(&self, other: &Bound<'_, PyAny>) -> PyResult<Vec2> {
        let (ox, oy) = if let Ok(other_vec) = other.extract::<Vec2>() {
            (other_vec.x(), other_vec.y())
        } else if let Ok(t) = other.extract::<(f64, f64)>() {
            t
        } else {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported operand type for +: 'Vec2' and non-vector",
            ));
        };
        Ok(Vec2 {
            x: self.x() + ox,
            y: self.y() + oy,
            target: None,
        })
    }

    fn __sub__(&self, other: &Bound<'_, PyAny>) -> PyResult<Vec2> {
        let (ox, oy) = if let Ok(other_vec) = other.extract::<Vec2>() {
            (other_vec.x(), other_vec.y())
        } else if let Ok(t) = other.extract::<(f64, f64)>() {
            t
        } else {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported operand type for -: 'Vec2' and non-vector",
            ));
        };
        Ok(Vec2 {
            x: self.x() - ox,
            y: self.y() - oy,
            target: None,
        })
    }

    fn __mul__(&self, scalar: f64) -> Vec2 {
        Vec2 {
            x: self.x() * scalar,
            y: self.y() * scalar,
            target: None,
        }
    }

    fn __rmul__(&self, scalar: f64) -> Vec2 {
        Vec2 {
            x: self.x() * scalar,
            y: self.y() * scalar,
            target: None,
        }
    }

    fn __truediv__(&self, scalar: f64) -> PyResult<Vec2> {
        if scalar == 0.0 {
            return Err(pyo3::exceptions::PyZeroDivisionError::new_err(
                "division by zero",
            ));
        }
        Ok(Vec2 {
            x: self.x() / scalar,
            y: self.y() / scalar,
            target: None,
        })
    }

    fn __iadd__(&mut self, other: &Bound<'_, PyAny>) -> PyResult<()> {
        let (ox, oy) = if let Ok(other_vec) = other.extract::<Vec2>() {
            (other_vec.x(), other_vec.y())
        } else if let Ok(t) = other.extract::<(f64, f64)>() {
            t
        } else {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported operand type for +=: 'Vec2' and non-vector",
            ));
        };
        let cur_x = self.x();
        let cur_y = self.y();
        self.set_x(cur_x + ox);
        self.set_y(cur_y + oy);
        Ok(())
    }

    fn __isub__(&mut self, other: &Bound<'_, PyAny>) -> PyResult<()> {
        let (ox, oy) = if let Ok(other_vec) = other.extract::<Vec2>() {
            (other_vec.x(), other_vec.y())
        } else if let Ok(t) = other.extract::<(f64, f64)>() {
            t
        } else {
            return Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported operand type for -=: 'Vec2' and non-vector",
            ));
        };
        let cur_x = self.x();
        let cur_y = self.y();
        self.set_x(cur_x - ox);
        self.set_y(cur_y - oy);
        Ok(())
    }

    fn __imul__(&mut self, scalar: f64) {
        let cur_x = self.x();
        let cur_y = self.y();
        self.set_x(cur_x * scalar);
        self.set_y(cur_y * scalar);
    }

    fn __itruediv__(&mut self, scalar: f64) -> PyResult<()> {
        if scalar == 0.0 {
            return Err(pyo3::exceptions::PyZeroDivisionError::new_err(
                "division by zero",
            ));
        }
        let cur_x = self.x();
        let cur_y = self.y();
        self.set_x(cur_x / scalar);
        self.set_y(cur_y / scalar);
        Ok(())
    }

    fn __len__(&self) -> usize {
        2
    }

    fn __getitem__(&self, idx: isize) -> PyResult<f64> {
        match idx {
            0 | -2 => Ok(self.x()),
            1 | -1 => Ok(self.y()),
            _ => Err(pyo3::exceptions::PyIndexError::new_err(
                "Vec2 index out of range",
            )),
        }
    }

    fn __setitem__(&mut self, idx: isize, val: f64) -> PyResult<()> {
        match idx {
            0 | -2 => {
                self.set_x(val);
                Ok(())
            }
            1 | -1 => {
                self.set_y(val);
                Ok(())
            }
            _ => Err(pyo3::exceptions::PyIndexError::new_err(
                "Vec2 index out of range",
            )),
        }
    }

    fn __iter__(slf: Bound<'_, Self>) -> PyResult<Bound<'_, pyo3::types::PyIterator>> {
        let x = slf.borrow().x();
        let y = slf.borrow().y();
        let tuple = pyo3::types::PyTuple::new(slf.py(), [x, y])?;
        tuple.try_iter()
    }

    fn length(&self) -> f64 {
        let x = self.x();
        let y = self.y();
        (x * x + y * y).sqrt()
    }

    fn normalized(&self) -> Vec2 {
        let len = self.length();
        if len > 1e-6 {
            let x = self.x();
            let y = self.y();
            Vec2 {
                x: x / len,
                y: y / len,
                target: None,
            }
        } else {
            Vec2 {
                x: 0.0,
                y: 0.0,
                target: None,
            }
        }
    }

    fn to_tuple(&self) -> (f64, f64) {
        (self.x(), self.y())
    }
}

impl From<(f64, f64)> for Vec2 {
    fn from(t: (f64, f64)) -> Self {
        Self {
            x: t.0,
            y: t.1,
            target: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyo3::ffi::c_str;

    #[test]
    fn vec2_python_ops_indexing_and_helpers() {
        crate::ensure_python_init();
        Python::attach(|py| {
            let ns = pyo3::types::PyDict::new(py);
            ns.set_item("Vec2", py.get_type::<Vec2>()).unwrap();
            py.run(
                c_str!(
                    r#"
a = Vec2(3.0, 4.0)
b = Vec2(1.0, 2.0)
assert a.length() == 5.0
n = a.normalized()
assert abs(n.x - 0.6) < 1e-9 and abs(n.y - 0.8) < 1e-9
assert Vec2(0.0, 0.0).normalized() == Vec2(0.0, 0.0)
assert a.to_tuple() == (3.0, 4.0)
assert len(a) == 2
assert a[0] == 3.0 and a[1] == 4.0 and a[-1] == 4.0 and a[-2] == 3.0
x, y = a
assert (x, y) == (3.0, 4.0)
assert (a + b) == Vec2(4.0, 6.0)
assert (a - b) == Vec2(2.0, 2.0)
assert (a * 2.0) == Vec2(6.0, 8.0)
assert (a / 2.0) == Vec2(1.5, 2.0)
assert "3" in repr(a)

c = Vec2(1.0, 2.0)
c += Vec2(2.0, 3.0)
assert c == Vec2(3.0, 5.0)
c -= Vec2(1.0, 1.0)
assert c == Vec2(2.0, 4.0)
c *= 2.0
assert c == Vec2(4.0, 8.0)
c /= 2.0
assert c == Vec2(2.0, 4.0)
c[0] = 7.0
c[-1] = 9.0
assert c == Vec2(7.0, 9.0)

try:
    _ = c[5]
    assert False
except IndexError:
    pass

try:
    c[5] = 1.0
    assert False
except IndexError:
    pass
"#
                ),
                None,
                Some(&ns),
            )
            .unwrap();
        });
    }
}
