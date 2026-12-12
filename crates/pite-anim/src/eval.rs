// SPDX-License-Identifier: MIT OR Apache-2.0
//! Evaluates animation curves and property tracks at a playback time.

use pite_core::PropValue;

use crate::{BezierKeyframe, Interpolation, PropertyKeyframe, UpdateMode};

pub fn eval_bezier_track(keyframes: &[BezierKeyframe], time: f64) -> Option<f64> {
    if time.is_nan() {
        return None;
    }
    let first = keyframes.first()?;
    let last = keyframes.last()?;
    if keyframes.len() == 1 || time <= first.time {
        return Some(first.value);
    }
    if time >= last.time {
        return Some(last.value);
    }

    let idx = keyframes.partition_point(|k| k.time <= time);
    let k0_idx = idx.checked_sub(1)?;
    let k0 = &keyframes[k0_idx];
    let k1 = keyframes.get(idx)?;

    if time == k0.time {
        return Some(k0.value);
    }

    let abs_handle =
        |base_t: f64, base_v: f64, offset: [f64; 2]| [base_t + offset[0], base_v + offset[1]];
    let p0 = [k0.time, k0.value];
    let c0 = abs_handle(k0.time, k0.value, k0.out_handle);
    let c1 = abs_handle(k1.time, k1.value, k1.in_handle);
    let p1 = [k1.time, k1.value];
    Some(solve_bezier_y_at_t(p0, c0, c1, p1, time))
}

/// Returns `None` only for a `Discrete` track that has not crossed a keyframe.
pub fn eval_property_track(
    keyframes: &[PropertyKeyframe],
    interpolation: Interpolation,
    update_mode: UpdateMode,
    time: f64,
    prev_time: Option<f64>,
) -> Option<PropValue> {
    if keyframes.is_empty() || time.is_nan() {
        return None;
    }

    if update_mode == UpdateMode::Discrete {
        return eval_discrete_property(keyframes, time, prev_time);
    }

    let first = &keyframes[0];
    let last = &keyframes[keyframes.len() - 1];
    if keyframes.len() == 1 || time <= first.time {
        return Some(first.value.clone());
    }
    if time >= last.time {
        return Some(last.value.clone());
    }

    let idx = keyframes.partition_point(|k| k.time <= time);
    let k1_idx = idx.checked_sub(1)?;
    let k1 = &keyframes[k1_idx];
    let k2 = keyframes.get(idx)?;
    let dt = k2.time - k1.time;

    if dt <= 0.0 {
        return Some(k1.value.clone());
    }

    let t = (time - k1.time) / dt;
    match interpolation {
        Interpolation::Nearest => Some(k1.value.clone()),
        Interpolation::Linear => Some(blend_animated_values(&k1.value, &k2.value, t)),
        Interpolation::Cubic => {
            let k0 = idx.checked_sub(2).map_or(k1, |i| &keyframes[i]);
            let k3 = keyframes.get(idx + 1).unwrap_or(k2);
            Some(catmull_rom_anim_values(
                &k0.value, &k1.value, &k2.value, &k3.value, t,
            ))
        }
    }
}

/// Color channels are rounded/clamped to `0..=255`; mismatched variants step at `alpha = 0.5`.
pub fn blend_animated_values(from: &PropValue, to: &PropValue, alpha: f64) -> PropValue {
    let lerp = |x: f64, y: f64| x + (y - x) * alpha;

    let color_channel =
        |c0: u8, c1: u8| -> u8 { lerp(c0 as f64, c1 as f64).round().clamp(0.0, 255.0) as u8 };

    match (from, to) {
        (PropValue::Num(x), PropValue::Num(y)) => PropValue::Num(lerp(*x, *y)),

        (PropValue::Vec2(x0, y0), PropValue::Vec2(x1, y1)) => {
            PropValue::Vec2(lerp(*x0, *x1), lerp(*y0, *y1))
        }

        (PropValue::Color(r0, g0, b0, a0), PropValue::Color(r1, g1, b1, a1)) => PropValue::Color(
            color_channel(*r0, *r1),
            color_channel(*g0, *g1),
            color_channel(*b0, *b1),
            color_channel(*a0, *a1),
        ),

        (PropValue::Int(x), PropValue::Int(y)) => {
            PropValue::Int(lerp(*x as f64, *y as f64).round() as i64)
        }

        _ => {
            if alpha < 0.5 {
                from.clone()
            } else {
                to.clone()
            }
        }
    }
}

fn solve_bezier_y_at_t(
    start: [f64; 2],
    out_ctrl: [f64; 2],
    in_ctrl: [f64; 2],
    end: [f64; 2],
    target_time: f64,
) -> f64 {
    const X_TOLERANCE: f64 = 1e-6;

    let dt = end[0] - start[0];
    if dt <= 1e-12 {
        return start[1];
    }

    let (ctrl0_x, ctrl1_x) = clamp_handles_monotonic(start[0], end[0], out_ctrl[0], in_ctrl[0]);

    let initial_u = ((target_time - start[0]) / dt).clamp(0.0, 1.0);
    let u = newton_bezier_u(
        start[0],
        ctrl0_x,
        ctrl1_x,
        end[0],
        target_time,
        initial_u,
        X_TOLERANCE,
    )
    .unwrap_or_else(|| {
        bisect_bezier_u(start[0], ctrl0_x, ctrl1_x, end[0], target_time, X_TOLERANCE)
    });

    eval_cubic(start[1], out_ctrl[1], in_ctrl[1], end[1], u)
}

fn clamp_handles_monotonic(
    start_x: f64,
    end_x: f64,
    out_ctrl_x: f64,
    in_ctrl_x: f64,
) -> (f64, f64) {
    (
        out_ctrl_x.clamp(start_x, end_x),
        in_ctrl_x.clamp(start_x, end_x),
    )
}

fn newton_bezier_u(
    start_x: f64,
    ctrl0_x: f64,
    ctrl1_x: f64,
    end_x: f64,
    target_time: f64,
    mut u: f64,
    tolerance: f64,
) -> Option<f64> {
    for _ in 0..4 {
        let err = eval_cubic(start_x, ctrl0_x, ctrl1_x, end_x, u) - target_time;
        if err.abs() <= tolerance {
            return Some(u);
        }
        let dx_du = eval_cubic_deriv(start_x, ctrl0_x, ctrl1_x, end_x, u);
        if dx_du.abs() <= 1e-9 {
            return None;
        }
        u = (u - err / dx_du).clamp(0.0, 1.0);
    }
    ((eval_cubic(start_x, ctrl0_x, ctrl1_x, end_x, u) - target_time).abs() <= tolerance)
        .then_some(u)
}

fn bisect_bezier_u(
    start_x: f64,
    ctrl0_x: f64,
    ctrl1_x: f64,
    end_x: f64,
    target_time: f64,
    tolerance: f64,
) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = 0.5;
    for _ in 0..48 {
        u = 0.5 * (lo + hi);
        let x_mid = eval_cubic(start_x, ctrl0_x, ctrl1_x, end_x, u);
        if (x_mid - target_time).abs() <= tolerance || (hi - lo) < 1e-9 {
            break;
        }
        if x_mid < target_time {
            lo = u;
        } else {
            hi = u;
        }
    }
    u
}

fn eval_discrete_property(
    keyframes: &[PropertyKeyframe],
    time: f64,
    prev_time: Option<f64>,
) -> Option<PropValue> {
    match prev_time {
        None => {
            let idx = keyframes.partition_point(|k| k.time <= time);
            idx.checked_sub(1).map(|i| keyframes[i].value.clone())
        }

        Some(pt) if time > pt => {
            let idx = keyframes.partition_point(|k| k.time <= time);
            let i = idx.checked_sub(1)?;
            (keyframes[i].time > pt).then(|| keyframes[i].value.clone())
        }

        Some(pt) if time < pt => {
            let idx = keyframes.partition_point(|k| k.time < time);
            keyframes
                .get(idx)
                .filter(|k| k.time < pt)
                .map(|k| k.value.clone())
        }

        Some(_) => None,
    }
}

fn catmull_rom_anim_values(
    prev: &PropValue,
    from: &PropValue,
    to: &PropValue,
    next: &PropValue,
    t: f64,
) -> PropValue {
    let interp = |a: f64, b: f64, c: f64, d: f64| catmull_rom_scalar(a, b, c, d, t);

    let color_channel = |c0: u8, c1: u8, c2: u8, c3: u8| -> u8 {
        interp(c0 as f64, c1 as f64, c2 as f64, c3 as f64)
            .round()
            .clamp(0.0, 255.0) as u8
    };

    let int_value = |a: i64, b: i64, c: i64, d: i64| -> i64 {
        interp(a as f64, b as f64, c as f64, d as f64).round() as i64
    };

    match (prev, from, to, next) {
        (PropValue::Num(a), PropValue::Num(b), PropValue::Num(c), PropValue::Num(d)) => {
            PropValue::Num(interp(*a, *b, *c, *d))
        }

        (
            PropValue::Vec2(x0, y0),
            PropValue::Vec2(x1, y1),
            PropValue::Vec2(x2, y2),
            PropValue::Vec2(x3, y3),
        ) => PropValue::Vec2(interp(*x0, *x1, *x2, *x3), interp(*y0, *y1, *y2, *y3)),

        (
            PropValue::Color(r0, g0, b0, a0),
            PropValue::Color(r1, g1, b1, a1),
            PropValue::Color(r2, g2, b2, a2),
            PropValue::Color(r3, g3, b3, a3),
        ) => PropValue::Color(
            color_channel(*r0, *r1, *r2, *r3),
            color_channel(*g0, *g1, *g2, *g3),
            color_channel(*b0, *b1, *b2, *b3),
            color_channel(*a0, *a1, *a2, *a3),
        ),

        (PropValue::Int(a), PropValue::Int(b), PropValue::Int(c), PropValue::Int(d)) => {
            PropValue::Int(int_value(*a, *b, *c, *d))
        }

        _ => from.clone(),
    }
}

#[inline]
fn eval_cubic(start: f64, ctrl0: f64, ctrl1: f64, end: f64, u: f64) -> f64 {
    let inv_u = 1.0 - u;

    let b0 = inv_u * inv_u * inv_u;
    let b1 = 3.0 * inv_u * inv_u * u;
    let b2 = 3.0 * inv_u * u * u;
    let b3 = u * u * u;

    b0 * start + b1 * ctrl0 + b2 * ctrl1 + b3 * end
}

#[inline]
fn eval_cubic_deriv(start: f64, ctrl0: f64, ctrl1: f64, end: f64, u: f64) -> f64 {
    let inv_u = 1.0 - u;

    let t0 = inv_u * inv_u * (ctrl0 - start);
    let t1 = 2.0 * inv_u * u * (ctrl1 - ctrl0);
    let t2 = u * u * (end - ctrl1);

    3.0 * (t0 + t1 + t2)
}

#[inline]
fn catmull_rom_scalar(prev: f64, from: f64, to: f64, next: f64, t: f64) -> f64 {
    let c0 = 2.0 * from;
    let c1 = -prev + to;
    let c2 = 2.0 * prev - 5.0 * from + 4.0 * to - next;
    let c3 = -prev + 3.0 * from - 3.0 * to + next;

    let t2 = t * t;
    let t3 = t2 * t;

    0.5 * (c0 + c1 * t + c2 * t2 + c3 * t3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BezierHandleMode;

    #[test]
    fn bezier_linear_handles_match_midpoint() {
        let keyframes = vec![
            BezierKeyframe {
                time: 0.0,
                value: 0.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.333_333, 0.333_333],
                mode: BezierHandleMode::Free,
            },
            BezierKeyframe {
                time: 1.0,
                value: 1.0,
                in_handle: [-0.333_333, -0.333_333],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
        ];

        let val = eval_bezier_track(&keyframes, 0.5).expect("value at midpoint");
        assert!((val - 0.5).abs() < 1e-4, "expected ~0.5, got {val}");
    }

    #[test]
    fn bezier_vertical_tangent_does_not_nan() {
        let keyframes = vec![
            BezierKeyframe {
                time: 0.0,
                value: 0.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 1.0],
                mode: BezierHandleMode::Free,
            },
            BezierKeyframe {
                time: 1.0,
                value: 1.0,
                in_handle: [0.0, -1.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
        ];

        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let val = eval_bezier_track(&keyframes, t).expect("value at t");
            assert!(val.is_finite(), "expected finite value at t={t}, got {val}");
        }

        let same_time = vec![
            BezierKeyframe {
                time: 0.5,
                value: 2.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
            BezierKeyframe {
                time: 0.5,
                value: 4.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
        ];
        let val = eval_bezier_track(&same_time, 0.5).expect("value at duplicate time");
        assert!(val.is_finite(), "expected finite value, got {val}");
    }

    #[test]
    fn property_nearest_linear_cubic_and_discrete_modes() {
        let vec_keys = vec![
            PropertyKeyframe {
                time: 0.0,
                value: PropValue::Vec2(0.0, 0.0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: PropValue::Vec2(10.0, 20.0),
            },
            PropertyKeyframe {
                time: 2.0,
                value: PropValue::Vec2(20.0, 0.0),
            },
        ];

        assert_eq!(
            eval_property_track(
                &vec_keys,
                Interpolation::Nearest,
                UpdateMode::Continuous,
                0.75,
                None,
            ),
            Some(PropValue::Vec2(0.0, 0.0))
        );

        assert_eq!(
            eval_property_track(
                &vec_keys,
                Interpolation::Linear,
                UpdateMode::Continuous,
                0.5,
                None,
            ),
            Some(PropValue::Vec2(5.0, 10.0))
        );

        let cubic_val = eval_property_track(
            &vec_keys,
            Interpolation::Cubic,
            UpdateMode::Continuous,
            0.5,
            None,
        )
        .expect("cubic value");
        match cubic_val {
            PropValue::Vec2(x, y) => {
                assert!((x - 4.375).abs() < 1e-9, "expected x=4.375, got {x}");
                assert!((y - 11.25).abs() < 1e-9, "expected y=11.25, got {y}");
            }
            other => panic!("expected Vec2, got {other:?}"),
        }

        let color_keys = vec![
            PropertyKeyframe {
                time: 0.0,
                value: PropValue::Color(0, 100, 200, 0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: PropValue::Color(100, 200, 100, 255),
            },
        ];
        assert_eq!(
            eval_property_track(
                &color_keys,
                Interpolation::Linear,
                UpdateMode::Continuous,
                0.5,
                None,
            ),
            Some(PropValue::Color(50, 150, 150, 128))
        );

        let discrete_keys = vec![
            PropertyKeyframe {
                time: 0.5,
                value: PropValue::Str("idle".to_string()),
            },
            PropertyKeyframe {
                time: 1.5,
                value: PropValue::Str("run".to_string()),
            },
        ];

        assert_eq!(
            eval_property_track(
                &discrete_keys,
                Interpolation::Nearest,
                UpdateMode::Discrete,
                0.6,
                None,
            ),
            Some(PropValue::Str("idle".to_string()))
        );
        assert_eq!(
            eval_property_track(
                &discrete_keys,
                Interpolation::Nearest,
                UpdateMode::Discrete,
                0.8,
                Some(0.6),
            ),
            None
        );
        assert_eq!(
            eval_property_track(
                &discrete_keys,
                Interpolation::Nearest,
                UpdateMode::Discrete,
                1.6,
                Some(0.8),
            ),
            Some(PropValue::Str("run".to_string()))
        );
    }

    #[test]
    fn nan_time_returns_none_without_panicking() {
        let bezier = vec![
            BezierKeyframe {
                time: 0.0,
                value: 0.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
            BezierKeyframe {
                time: 1.0,
                value: 10.0,
                in_handle: [0.0, 0.0],
                out_handle: [0.0, 0.0],
                mode: BezierHandleMode::Free,
            },
        ];
        assert_eq!(eval_bezier_track(&bezier, f64::NAN), None);

        let prop = vec![
            PropertyKeyframe {
                time: 0.0,
                value: PropValue::Num(0.0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: PropValue::Num(10.0),
            },
        ];
        assert_eq!(
            eval_property_track(
                &prop,
                Interpolation::Linear,
                UpdateMode::Continuous,
                f64::NAN,
                None
            ),
            None
        );
    }
}
