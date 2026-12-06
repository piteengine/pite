// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{AnimValue, BezierKeyframe, Interpolation, PropertyKeyframe, UpdateMode};

/// Evaluates a cubic Bezier 1D coordinate at parameter `u` in `[0.0, 1.0]`.
#[inline]
fn eval_cubic(a: f64, b: f64, c: f64, d: f64, u: f64) -> f64 {
    let omt = 1.0 - u;
    let omt2 = omt * omt;
    let u2 = u * u;
    omt2 * omt * a + 3.0 * omt2 * u * b + 3.0 * omt * u2 * c + u2 * u * d
}

/// Evaluates the derivative of a cubic Bezier 1D coordinate with respect to `u`.
#[inline]
fn eval_cubic_deriv(a: f64, b: f64, c: f64, d: f64, u: f64) -> f64 {
    let omt = 1.0 - u;
    3.0 * omt * omt * (b - a) + 6.0 * omt * u * (c - b) + 3.0 * u * u * (d - c)
}

/// Solves `x(u) = target_t` on a 2D cubic Bezier segment and returns `y(u)`.
fn solve_bezier_y_at_t(
    p0: [f64; 2],
    c0: [f64; 2],
    c1: [f64; 2],
    p1: [f64; 2],
    target_t: f64,
) -> f64 {
    let dt = p1[0] - p0[0];
    if dt <= 1e-12 {
        return p0[1];
    }

    // Clamp handle X coordinates inside [p0[0], p1[0]] for monotonicity.
    let c0_x = c0[0].clamp(p0[0], p1[0]);
    let c1_x = c1[0].clamp(p0[0], p1[0]);

    let mut u = ((target_t - p0[0]) / dt).clamp(0.0, 1.0);

    for _ in 0..4 {
        let err = eval_cubic(p0[0], c0_x, c1_x, p1[0], u) - target_t;
        if err.abs() <= 1e-6 {
            return eval_cubic(p0[1], c0[1], c1[1], p1[1], u);
        }
        let dx_du = eval_cubic_deriv(p0[0], c0_x, c1_x, p1[0], u);
        if dx_du.abs() <= 1e-9 {
            break;
        }
        u = (u - err / dx_du).clamp(0.0, 1.0);
    }

    if (eval_cubic(p0[0], c0_x, c1_x, p1[0], u) - target_t).abs() > 1e-6 {
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        for _ in 0..48 {
            let mid = 0.5 * (lo + hi);
            let x_mid = eval_cubic(p0[0], c0_x, c1_x, p1[0], mid);
            if (x_mid - target_t).abs() <= 1e-6 || (hi - lo) < 1e-9 {
                u = mid;
                break;
            }
            if x_mid < target_t {
                lo = mid;
            } else {
                hi = mid;
            }
            u = 0.5 * (lo + hi);
        }
    }

    eval_cubic(p0[1], c0[1], c1[1], p1[1], u)
}

/// Evaluates a scalar bezier curve track at `time`.
pub fn eval_bezier_track(keyframes: &[BezierKeyframe], time: f64) -> Option<f64> {
    let first = keyframes.first()?;
    let last = keyframes.last()?;
    if keyframes.len() == 1 || time <= first.time {
        return Some(first.value);
    }
    if time >= last.time {
        return Some(last.value);
    }

    let idx = keyframes.partition_point(|k| k.time <= time);
    let k0 = &keyframes[idx - 1];
    let k1 = &keyframes[idx];
    if time == k0.time {
        return Some(k0.value);
    }

    let p0 = [k0.time, k0.value];
    let c0 = [k0.time + k0.out_handle[0], k0.value + k0.out_handle[1]];
    let c1 = [k1.time + k1.in_handle[0], k1.value + k1.in_handle[1]];
    let p1 = [k1.time, k1.value];
    Some(solve_bezier_y_at_t(p0, c0, c1, p1, time))
}

fn eval_discrete_property(
    keyframes: &[PropertyKeyframe],
    time: f64,
    prev_time: Option<f64>,
) -> Option<AnimValue> {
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

#[inline]
fn catmull_rom_scalar(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn catmull_rom_anim_values(
    v0: &AnimValue,
    v1: &AnimValue,
    v2: &AnimValue,
    v3: &AnimValue,
    t: f64,
) -> AnimValue {
    match (v0, v1, v2, v3) {
        (AnimValue::Num(a), AnimValue::Num(b), AnimValue::Num(c), AnimValue::Num(d)) => {
            AnimValue::Num(catmull_rom_scalar(*a, *b, *c, *d, t))
        }
        (
            AnimValue::Vec2(x0, y0),
            AnimValue::Vec2(x1, y1),
            AnimValue::Vec2(x2, y2),
            AnimValue::Vec2(x3, y3),
        ) => AnimValue::Vec2(
            catmull_rom_scalar(*x0, *x1, *x2, *x3, t),
            catmull_rom_scalar(*y0, *y1, *y2, *y3, t),
        ),
        (
            AnimValue::Color(r0, g0, b0, a0),
            AnimValue::Color(r1, g1, b1, a1),
            AnimValue::Color(r2, g2, b2, a2),
            AnimValue::Color(r3, g3, b3, a3),
        ) => AnimValue::Color(
            catmull_rom_scalar(*r0 as f64, *r1 as f64, *r2 as f64, *r3 as f64, t)
                .round()
                .clamp(0.0, 255.0) as u8,
            catmull_rom_scalar(*g0 as f64, *g1 as f64, *g2 as f64, *g3 as f64, t)
                .round()
                .clamp(0.0, 255.0) as u8,
            catmull_rom_scalar(*b0 as f64, *b1 as f64, *b2 as f64, *b3 as f64, t)
                .round()
                .clamp(0.0, 255.0) as u8,
            catmull_rom_scalar(*a0 as f64, *a1 as f64, *a2 as f64, *a3 as f64, t)
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        (AnimValue::Int(a), AnimValue::Int(b), AnimValue::Int(c), AnimValue::Int(d)) => {
            AnimValue::Int(
                catmull_rom_scalar(*a as f64, *b as f64, *c as f64, *d as f64, t).round() as i64,
            )
        }
        _ => v1.clone(),
    }
}

/// Evaluates a property track at `time`, returning `None` when a `Discrete` track has not crossed a keyframe.
pub fn eval_property_track(
    keyframes: &[PropertyKeyframe],
    interpolation: Interpolation,
    update_mode: UpdateMode,
    time: f64,
    prev_time: Option<f64>,
) -> Option<AnimValue> {
    if keyframes.is_empty() {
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
    let k1 = &keyframes[idx - 1];
    let k2 = &keyframes[idx];
    let dt = k2.time - k1.time;
    if dt <= 0.0 || interpolation == Interpolation::Nearest {
        return Some(k1.value.clone());
    }

    let t = (time - k1.time) / dt;
    match interpolation {
        Interpolation::Nearest => Some(k1.value.clone()),
        Interpolation::Linear => Some(blend_anim_values(&k1.value, &k2.value, t)),
        Interpolation::Cubic => {
            let k0 = if idx >= 2 { &keyframes[idx - 2] } else { k1 };
            let k3 = if idx + 1 < keyframes.len() {
                &keyframes[idx + 1]
            } else {
                k2
            };
            Some(catmull_rom_anim_values(
                &k0.value, &k1.value, &k2.value, &k3.value, t,
            ))
        }
    }
}

/// Linearly blends two [`AnimValue`]s by `alpha` in `[0.0, 1.0]`.
pub fn blend_anim_values(a: &AnimValue, b: &AnimValue, alpha: f64) -> AnimValue {
    match (a, b) {
        (AnimValue::Num(x), AnimValue::Num(y)) => AnimValue::Num(x + (y - x) * alpha),
        (AnimValue::Vec2(x0, y0), AnimValue::Vec2(x1, y1)) => {
            AnimValue::Vec2(x0 + (x1 - x0) * alpha, y0 + (y1 - y0) * alpha)
        }
        (AnimValue::Color(r0, g0, b0, a0), AnimValue::Color(r1, g1, b1, a1)) => AnimValue::Color(
            (*r0 as f64 + (*r1 as f64 - *r0 as f64) * alpha)
                .round()
                .clamp(0.0, 255.0) as u8,
            (*g0 as f64 + (*g1 as f64 - *g0 as f64) * alpha)
                .round()
                .clamp(0.0, 255.0) as u8,
            (*b0 as f64 + (*b1 as f64 - *b0 as f64) * alpha)
                .round()
                .clamp(0.0, 255.0) as u8,
            (*a0 as f64 + (*a1 as f64 - *a0 as f64) * alpha)
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        (AnimValue::Int(x), AnimValue::Int(y)) => {
            AnimValue::Int((*x as f64 + (*y - *x) as f64 * alpha).round() as i64)
        }
        _ => {
            if alpha < 0.5 {
                a.clone()
            } else {
                b.clone()
            }
        }
    }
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

        // Also test duplicate keyframe times (dt == 0.0 between keyframes).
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
                value: AnimValue::Vec2(0.0, 0.0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: AnimValue::Vec2(10.0, 20.0),
            },
            PropertyKeyframe {
                time: 2.0,
                value: AnimValue::Vec2(20.0, 0.0),
            },
        ];

        // Nearest holds previous keyframe.
        assert_eq!(
            eval_property_track(
                &vec_keys,
                Interpolation::Nearest,
                UpdateMode::Continuous,
                0.75,
                None,
            ),
            Some(AnimValue::Vec2(0.0, 0.0))
        );

        // Linear Vec2 lerp.
        assert_eq!(
            eval_property_track(
                &vec_keys,
                Interpolation::Linear,
                UpdateMode::Continuous,
                0.5,
                None,
            ),
            Some(AnimValue::Vec2(5.0, 10.0))
        );

        // Cubic Catmull-Rom at midpoint between k0=(0,0), k1=(10,20), k2=(20,0).
        // With boundary clamped k_prev=k0=(0,0) and k_next=k2=(20,0):
        // y(0.5) on segment [0, 1] = 0.5 * (2*0 + (-0 + 10)*0.5 + (0 - 0 + 40 - 20)*0.25 + (-0 + 0 - 30 + 20)*0.125)
        // = 0.5 * (5.0 + 5.0 - 1.25) = 4.375 for x, and for y: 0.5 * (10 + 20 - 7.5) = 11.25
        let cubic_val = eval_property_track(
            &vec_keys,
            Interpolation::Cubic,
            UpdateMode::Continuous,
            0.5,
            None,
        )
        .expect("cubic value");
        match cubic_val {
            AnimValue::Vec2(x, y) => {
                assert!((x - 4.375).abs() < 1e-9, "expected x=4.375, got {x}");
                assert!((y - 11.25).abs() < 1e-9, "expected y=11.25, got {y}");
            }
            other => panic!("expected Vec2, got {other:?}"),
        }

        // Color RGBA lerp.
        let color_keys = vec![
            PropertyKeyframe {
                time: 0.0,
                value: AnimValue::Color(0, 100, 200, 0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: AnimValue::Color(100, 200, 100, 255),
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
            Some(AnimValue::Color(50, 150, 150, 128))
        );

        // Discrete mode: emits when prev_time is None, or when prev_time -> time crosses a keyframe.
        let discrete_keys = vec![
            PropertyKeyframe {
                time: 0.5,
                value: AnimValue::Str("idle".to_string()),
            },
            PropertyKeyframe {
                time: 1.5,
                value: AnimValue::Str("run".to_string()),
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
            Some(AnimValue::Str("idle".to_string()))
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
            Some(AnimValue::Str("run".to_string()))
        );
    }
}
