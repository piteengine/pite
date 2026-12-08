// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{AnimatedValue, BezierKeyframe, Interpolation, PropertyKeyframe, UpdateMode};

/// Evaluates a scalar Bezier curve track at `time`.
///
/// Clamps to the first/last keyframe outside the track's time range. Between
/// keyframes, solves the cubic Bezier defined by the surrounding handles and
/// returns its `y` value at the given `time` (see [`solve_bezier_y_at_t`]).
pub fn eval_bezier_track(keyframes: &[BezierKeyframe], time: f64) -> Option<f64> {
    let first = keyframes.first()?;
    let last = keyframes.last()?;
    if keyframes.len() == 1 || time <= first.time {
        return Some(first.value);
    }
    if time >= last.time {
        return Some(last.value);
    }

    // `idx - 1` is the last keyframe at or before `time`; `idx` is the next one.
    let idx = keyframes.partition_point(|k| k.time <= time);
    let k0 = &keyframes[idx - 1];
    let k1 = &keyframes[idx];

    // Exact hit on a keyframe: return the stored value without going through the solver.
    if time == k0.time {
        return Some(k0.value);
    }

    // Segment from k0 to k1; handles are offsets relative to their keyframes.
    let p0 = [k0.time, k0.value];
    let c0 = [k0.time + k0.out_handle[0], k0.value + k0.out_handle[1]];
    let c1 = [k1.time + k1.in_handle[0], k1.value + k1.in_handle[1]];
    let p1 = [k1.time, k1.value];
    Some(solve_bezier_y_at_t(p0, c0, c1, p1, time))
}

/// Evaluates a property track at `time`.
///
/// Returns `Some` with the held or interpolated value, or `None` only for a
/// `Discrete` track that has not crossed a keyframe (see [`eval_discrete_property`]).
pub fn eval_property_track(
    keyframes: &[PropertyKeyframe],
    interpolation: Interpolation,
    update_mode: UpdateMode,
    time: f64,
    prev_time: Option<f64>,
) -> Option<AnimatedValue> {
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

    // `k1`/`k2` bracket `time`; `k1` is the last keyframe at or before it.
    let idx = keyframes.partition_point(|k| k.time <= time);
    let k1 = &keyframes[idx - 1];
    let k2 = &keyframes[idx];
    let dt = k2.time - k1.time;

    // Degenerate span: hold the earlier value rather than dividing by zero.
    if dt <= 0.0 {
        return Some(k1.value.clone());
    }

    let t = (time - k1.time) / dt;
    match interpolation {
        Interpolation::Nearest => Some(k1.value.clone()),
        Interpolation::Linear => Some(blend_animated_values(&k1.value, &k2.value, t)),
        Interpolation::Cubic => {
            // Clamp the outer control points to the track edges.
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

/// Linearly blends two [`AnimatedValue`]s by `alpha` (`0.0` to `1.0`).
///
/// Color channels are rounded and clamped to `0..=255`; `Int` values are
/// rounded. Mismatched variants fall back to a step at `alpha = 0.5`.
pub fn blend_animated_values(a: &AnimatedValue, b: &AnimatedValue, alpha: f64) -> AnimatedValue {
    let lerp = |x: f64, y: f64| x + (y - x) * alpha;

    // Interpolates a single color channel and clamps it to the valid 0..=255 range.
    let color_channel =
        |c0: u8, c1: u8| -> u8 { lerp(c0 as f64, c1 as f64).round().clamp(0.0, 255.0) as u8 };

    match (a, b) {
        (AnimatedValue::Num(x), AnimatedValue::Num(y)) => AnimatedValue::Num(lerp(*x, *y)),

        (AnimatedValue::Vec2(x0, y0), AnimatedValue::Vec2(x1, y1)) => {
            AnimatedValue::Vec2(lerp(*x0, *x1), lerp(*y0, *y1))
        }

        (AnimatedValue::Color(r0, g0, b0, a0), AnimatedValue::Color(r1, g1, b1, a1)) => {
            AnimatedValue::Color(
                color_channel(*r0, *r1),
                color_channel(*g0, *g1),
                color_channel(*b0, *b1),
                color_channel(*a0, *a1),
            )
        }

        (AnimatedValue::Int(x), AnimatedValue::Int(y)) => {
            AnimatedValue::Int(lerp(*x as f64, *y as f64).round() as i64)
        }

        // Mixed variants: no meaningful blend, step at the midpoint.
        _ => {
            if alpha < 0.5 {
                a.clone()
            } else {
                b.clone()
            }
        }
    }
}

/// Solves `x(u) = target_t` on a 2D cubic Bezier segment and returns `y(u)`.
///
/// Assumes the segment runs left-to-right (`p0[0] < p1[0]`); handle X
/// coordinates are clamped into that range so `x(u)` stays monotonic, which
/// makes the solve well-defined. Uses a handful of Newton–Raphson iterations
/// seeded by a linear guess, falling back to bisection when Newton stalls.
fn solve_bezier_y_at_t(
    p0: [f64; 2],
    c0: [f64; 2],
    c1: [f64; 2],
    p1: [f64; 2],
    target_t: f64,
) -> f64 {
    const X_TOL: f64 = 1e-6; // acceptable |x(u) - target_t|

    let dt = p1[0] - p0[0];
    if dt <= 1e-12 {
        return p0[1];
    }

    // Clamp handle X coordinates inside [p0[0], p1[0]] for monotonicity.
    let c0_x = c0[0].clamp(p0[0], p1[0]);
    let c1_x = c1[0].clamp(p0[0], p1[0]);

    let x_at = |u: f64| eval_cubic(p0[0], c0_x, c1_x, p1[0], u);
    let y_at = |u: f64| eval_cubic(p0[1], c0[1], c1[1], p1[1], u);

    // Initial guess: linear parameterization from p0 to p1.
    let mut u = ((target_t - p0[0]) / dt).clamp(0.0, 1.0);

    // Newton-Raphson refinement.
    for _ in 0..4 {
        let err = x_at(u) - target_t;
        if err.abs() <= X_TOL {
            return y_at(u);
        }
        let dx_du = eval_cubic_deriv(p0[0], c0_x, c1_x, p1[0], u);
        if dx_du.abs() <= 1e-9 {
            break;
        }
        u = (u - err / dx_du).clamp(0.0, 1.0);
    }

    // Fall back to bisection if Newton did not converge.
    if (x_at(u) - target_t).abs() > X_TOL {
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        for _ in 0..48 {
            let mid = 0.5 * (lo + hi);
            let x_mid = x_at(mid);
            if (x_mid - target_t).abs() <= X_TOL || (hi - lo) < 1e-9 {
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

    y_at(u)
}

/// Evaluates a discrete (stepped) property at `time`.
///
/// Returns `Some` only when the held value actually changes: on the initial
/// call (`prev_time = None`), or when `time` crosses a keyframe boundary
/// relative to `prev_time` in either direction. Returns `None` when the held
/// value is unchanged.
fn eval_discrete_property(
    keyframes: &[PropertyKeyframe],
    time: f64,
    prev_time: Option<f64>,
) -> Option<AnimatedValue> {
    match prev_time {
        // Initial evaluation: hold the last keyframe at or before `time`.
        None => {
            let idx = keyframes.partition_point(|k| k.time <= time);
            idx.checked_sub(1).map(|i| keyframes[i].value.clone())
        }

        // Forward playback: a keyframe was crossed iff the last keyframe
        // at or before `time` lies strictly after `prev_time`.
        Some(pt) if time > pt => {
            let idx = keyframes.partition_point(|k| k.time <= time);
            let i = idx.checked_sub(1)?;
            (keyframes[i].time > pt).then(|| keyframes[i].value.clone())
        }

        // Backward playback: the crossed keyframe is the first one at or
        // after `time`, provided it lies strictly before `prev_time`.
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

/// Interpolates four [`AnimatedValue`]s at parameter `t` using Catmull-Rom
/// spline interpolation, applied component-wise.
///
/// All four inputs must share the same variant; otherwise `v1` is returned
/// unchanged. `t` is expected to be in `[0, 1]` (behavior outside this range
/// is determined by `catmull_rom_scalar`).
fn catmull_rom_anim_values(
    v0: &AnimatedValue,
    v1: &AnimatedValue,
    v2: &AnimatedValue,
    v3: &AnimatedValue,
    t: f64,
) -> AnimatedValue {
    let interp = |a: f64, b: f64, c: f64, d: f64| catmull_rom_scalar(a, b, c, d, t);

    let color_channel = |c0: u8, c1: u8, c2: u8, c3: u8| -> u8 {
        interp(c0 as f64, c1 as f64, c2 as f64, c3 as f64)
            .round()
            .clamp(0.0, 255.0) as u8
    };

    let int_value = |a: i64, b: i64, c: i64, d: i64| -> i64 {
        interp(a as f64, b as f64, c as f64, d as f64).round() as i64
    };

    match (v0, v1, v2, v3) {
        (
            AnimatedValue::Num(a),
            AnimatedValue::Num(b),
            AnimatedValue::Num(c),
            AnimatedValue::Num(d),
        ) => AnimatedValue::Num(interp(*a, *b, *c, *d)),

        (
            AnimatedValue::Vec2(x0, y0),
            AnimatedValue::Vec2(x1, y1),
            AnimatedValue::Vec2(x2, y2),
            AnimatedValue::Vec2(x3, y3),
        ) => AnimatedValue::Vec2(interp(*x0, *x1, *x2, *x3), interp(*y0, *y1, *y2, *y3)),

        (
            AnimatedValue::Color(r0, g0, b0, a0),
            AnimatedValue::Color(r1, g1, b1, a1),
            AnimatedValue::Color(r2, g2, b2, a2),
            AnimatedValue::Color(r3, g3, b3, a3),
        ) => AnimatedValue::Color(
            color_channel(*r0, *r1, *r2, *r3),
            color_channel(*g0, *g1, *g2, *g3),
            color_channel(*b0, *b1, *b2, *b3),
            color_channel(*a0, *a1, *a2, *a3),
        ),

        (
            AnimatedValue::Int(a),
            AnimatedValue::Int(b),
            AnimatedValue::Int(c),
            AnimatedValue::Int(d),
        ) => AnimatedValue::Int(int_value(*a, *b, *c, *d)),

        // Mismatched variants (or unsupported types): fall back to the second input.
        _ => v1.clone(),
    }
}

/// Evaluates one Cartesian coordinate of a cubic Bézier curve at parameter `u ∈ [0, 1]`.
///
/// The return value is `B₀(u)·a + B₁(u)·b + B₂(u)·c + B₃(u)·d`, where the `Bᵢ` are the
/// Bernstein polynomials of degree 3.
#[inline]
fn eval_cubic(a: f64, b: f64, c: f64, d: f64, u: f64) -> f64 {
    let inv_u = 1.0 - u;

    let b0 = inv_u * inv_u * inv_u; // (1-u)³
    let b1 = 3.0 * inv_u * inv_u * u; // 3(1-u)²u
    let b2 = 3.0 * inv_u * u * u; // 3(1-u)u²
    let b3 = u * u * u; // u³

    b0 * a + b1 * b + b2 * c + b3 * d
}

/// Evaluates the derivative (with respect to `u`) of a cubic Bézier coordinate.
///
/// Uses the standard form `3·[(1-u)²(b−a) + 2(1-u)u(c−b) + u²(d−c)]`.
#[inline]
fn eval_cubic_deriv(a: f64, b: f64, c: f64, d: f64, u: f64) -> f64 {
    let inv_u = 1.0 - u;

    let t0 = inv_u * inv_u * (b - a); // (1-u)²(b-a)
    let t1 = 2.0 * inv_u * u * (c - b); // 2(1-u)u(c-b)
    let t2 = u * u * (d - c); // u²(d-c)

    3.0 * (t0 + t1 + t2)
}

/// Evaluates one Cartesian coordinate of a Catmull–Rom spline at parameter `t ∈ [0, 1]`.
///
/// Uses the uniform (centripetal-free) form `0.5·(c₀ + c₁·t + c₂·t² + c₃·t³)` with the
/// four neighbor points `p0, p1, p2, p3`; the segment of interest lies between `p1` and
/// `p2`.
#[inline]
fn catmull_rom_scalar(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    // Polynomial coefficients (the outer 0.5 factor is applied at the end).
    let c0 = 2.0 * p1;
    let c1 = -p0 + p2;
    let c2 = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
    let c3 = -p0 + 3.0 * p1 - 3.0 * p2 + p3;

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
                value: AnimatedValue::Vec2(0.0, 0.0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: AnimatedValue::Vec2(10.0, 20.0),
            },
            PropertyKeyframe {
                time: 2.0,
                value: AnimatedValue::Vec2(20.0, 0.0),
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
            Some(AnimatedValue::Vec2(0.0, 0.0))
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
            Some(AnimatedValue::Vec2(5.0, 10.0))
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
            AnimatedValue::Vec2(x, y) => {
                assert!((x - 4.375).abs() < 1e-9, "expected x=4.375, got {x}");
                assert!((y - 11.25).abs() < 1e-9, "expected y=11.25, got {y}");
            }
            other => panic!("expected Vec2, got {other:?}"),
        }

        // Color RGBA lerp.
        let color_keys = vec![
            PropertyKeyframe {
                time: 0.0,
                value: AnimatedValue::Color(0, 100, 200, 0),
            },
            PropertyKeyframe {
                time: 1.0,
                value: AnimatedValue::Color(100, 200, 100, 255),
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
            Some(AnimatedValue::Color(50, 150, 150, 128))
        );

        // Discrete mode: emits when prev_time is None, or when prev_time -> time crosses a keyframe.
        let discrete_keys = vec![
            PropertyKeyframe {
                time: 0.5,
                value: AnimatedValue::Str("idle".to_string()),
            },
            PropertyKeyframe {
                time: 1.5,
                value: AnimatedValue::Str("run".to_string()),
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
            Some(AnimatedValue::Str("idle".to_string()))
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
            Some(AnimatedValue::Str("run".to_string()))
        );
    }
}
