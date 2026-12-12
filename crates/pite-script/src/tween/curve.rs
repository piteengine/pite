// SPDX-License-Identifier: MIT OR Apache-2.0
use pyo3::prelude::*;

/// Easing direction applied to a [`TransType`] curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EaseType {
    In,
    Out,
    #[default]
    InOut,
    OutIn,
}

impl EaseType {
    pub(super) fn parse(name: &str) -> PyResult<Self> {
        match name.to_ascii_lowercase().as_str() {
            "in" => Ok(Self::In),
            "out" => Ok(Self::Out),
            "in_out" | "inout" => Ok(Self::InOut),
            "out_in" | "outin" => Ok(Self::OutIn),
            _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
                "unknown ease {name:?} (expected 'in', 'out', 'in_out', or 'out_in')"
            ))),
        }
    }
}

/// Interpolation transition curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransType {
    #[default]
    Linear,
    Quad,
    Cubic,
    Sine,
    Back,
    Bounce,
    Elastic,
}

impl TransType {
    pub(super) fn parse(name: &str) -> PyResult<Self> {
        match name.to_ascii_lowercase().as_str() {
            "linear" => Ok(Self::Linear),
            "quad" => Ok(Self::Quad),
            "cubic" => Ok(Self::Cubic),
            "sine" => Ok(Self::Sine),
            "back" => Ok(Self::Back),
            "bounce" => Ok(Self::Bounce),
            "elastic" => Ok(Self::Elastic),
            _ => Err(pyo3::exceptions::PyValueError::new_err(format!(
                "unknown trans {name:?} (expected 'linear', 'quad', 'cubic', 'sine', 'back', 'bounce', or 'elastic')"
            ))),
        }
    }
}

fn eval_trans_in(trans: TransType, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match trans {
        TransType::Linear => t,
        TransType::Quad => t * t,
        TransType::Cubic => t * t * t,
        TransType::Sine => 1.0 - (t * std::f64::consts::FRAC_PI_2).cos(),
        TransType::Back => {
            const C1: f64 = 1.70158;
            const C3: f64 = C1 + 1.0;
            C3 * t * t * t - C1 * t * t
        }
        TransType::Bounce => 1.0 - eval_bounce_out(1.0 - t),
        TransType::Elastic => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                const C4: f64 = (2.0 * std::f64::consts::PI) / 3.0;
                -(2.0_f64.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * C4).sin()
            }
        }
    }
}

fn eval_bounce_out(mut t: f64) -> f64 {
    const N1: f64 = 7.5625;
    const D1: f64 = 2.75;
    if t < 1.0 / D1 {
        N1 * t * t
    } else if t < 2.0 / D1 {
        t -= 1.5 / D1;
        N1 * t * t + 0.75
    } else if t < 2.5 / D1 {
        t -= 2.25 / D1;
        N1 * t * t + 0.9375
    } else {
        t -= 2.625 / D1;
        N1 * t * t + 0.984375
    }
}

/// Evaluate `trans` + `ease` at normalized progress `t` in `[0.0, 1.0]`.
pub fn eval_curve(trans: TransType, ease: EaseType, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if matches!(trans, TransType::Linear) {
        return t;
    }
    match ease {
        EaseType::In => eval_trans_in(trans, t),
        EaseType::Out => 1.0 - eval_trans_in(trans, 1.0 - t),
        EaseType::InOut => {
            if t < 0.5 {
                0.5 * eval_trans_in(trans, t * 2.0)
            } else {
                1.0 - 0.5 * eval_trans_in(trans, (1.0 - t) * 2.0)
            }
        }
        EaseType::OutIn => {
            if t < 0.5 {
                0.5 * (1.0 - eval_trans_in(trans, 1.0 - t * 2.0))
            } else {
                0.5 + 0.5 * eval_trans_in(trans, (t - 0.5) * 2.0)
            }
        }
    }
}

/// Interpolatable property value for a [`PropertyTweener`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TweenValue {
    Num(f64),
    Vec2(f64, f64),
    Color(u8, u8, u8, u8),
}

impl TweenValue {
    pub(super) fn from_prop(v: &pite_core::PropValue) -> Option<Self> {
        match v {
            pite_core::PropValue::Num(n) => Some(Self::Num(*n)),
            pite_core::PropValue::Int(i) => Some(Self::Num(*i as f64)),
            pite_core::PropValue::Vec2(x, y) => Some(Self::Vec2(*x, *y)),
            pite_core::PropValue::Color(r, g, b, a) => Some(Self::Color(*r, *g, *b, *a)),
            _ => None,
        }
    }

    pub(super) fn from_py(obj: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(v) = obj.extract::<crate::vec2::Vec2>() {
            return Ok(Self::Vec2(v.x(), v.y()));
        }
        if let Ok((x, y)) = obj.extract::<(f64, f64)>() {
            return Ok(Self::Vec2(x, y));
        }
        if let Ok((r, g, b, a)) = obj.extract::<(u8, u8, u8, u8)>() {
            return Ok(Self::Color(r, g, b, a));
        }
        if let Ok(s) = obj.extract::<String>() {
            if let Some(c) = parse_hex_color(&s) {
                return Ok(Self::Color(c.0, c.1, c.2, c.3));
            }
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "invalid color string {s:?} for tween"
            )));
        }
        if let Ok(n) = obj.extract::<f64>() {
            return Ok(Self::Num(n));
        }
        Err(pyo3::exceptions::PyTypeError::new_err(
            "tween value must be a number, Vec2/(x, y), or Color/(r, g, b, a)/#hex",
        ))
    }

    pub(super) fn lerp(self, to: Self, t: f64) -> Self {
        match (self, to) {
            (Self::Num(a), Self::Num(b)) => Self::Num(a + (b - a) * t),
            (Self::Vec2(ax, ay), Self::Vec2(bx, by)) => {
                Self::Vec2(ax + (bx - ax) * t, ay + (by - ay) * t)
            }
            (Self::Color(ar, ag, ab, aa), Self::Color(br, bg, bb, ba)) => {
                let ch = |a: u8, b: u8| -> u8 {
                    (a as f64 + (b as f64 - a as f64) * t)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                Self::Color(ch(ar, br), ch(ag, bg), ch(ab, bb), ch(aa, ba))
            }
            (_, other) => other,
        }
    }

    pub(super) fn into_prop(self) -> pite_core::PropValue {
        match self {
            Self::Num(n) => pite_core::PropValue::Num(n),
            Self::Vec2(x, y) => pite_core::PropValue::Vec2(x, y),
            Self::Color(r, g, b, a) => pite_core::PropValue::Color(r, g, b, a),
        }
    }
}

fn parse_hex_color(s: &str) -> Option<(u8, u8, u8, u8)> {
    let hex = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        6 => Some((byte(0)?, byte(2)?, byte(4)?, 255)),
        8 => Some((byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
        _ => None,
    }
}
