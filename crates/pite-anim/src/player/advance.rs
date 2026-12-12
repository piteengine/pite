// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;

use pite_core::PropValue;

use crate::{
    blend_animated_values, eval_bezier_track, eval_property_track, AnimationClip, AnimationLibrary,
    LoopMode, MethodKeyframe, Track, TrackTarget, UpdateMode,
};

use super::{AnimationPlayerState, BlendState, MethodCall, PropUpdate, StepOutput, TimeSegment};
impl AnimationPlayerState {
    /// no valid clip to fade from.
    /// Configures the crossfade blend for a new `play` call.
    ///
    /// A negative `custom_blend` uses `default_blend_time`. Blending is skipped
    /// (and any active blend cleared) when the duration is zero or there is
    pub(super) fn setup_blend(&mut self, lib: &AnimationLibrary, custom_blend: f64) {
        let blend_time = if custom_blend < 0.0 {
            self.default_blend_time
        } else {
            custom_blend
        };

        let should_blend = blend_time > 0.0
            && !self.current_animation.is_empty()
            && lib.clips.contains_key(&self.current_animation);

        self.blend = if should_blend {
            Some(BlendState {
                prev_clip: self.current_animation.clone(),
                prev_time: self.time,
                elapsed: 0.0,
                duration: blend_time,
            })
        } else {
            None
        };
    }

    /// Advances the playback cursor and returns the traversed segments plus
    /// whether a non-looping clip reached its end.
    pub(super) fn advance_inner(
        &mut self,
        clip: &AnimationClip,
        len: f64,
        delta: f64,
        include_from: bool,
    ) -> (Vec<TimeSegment>, bool) {
        // Zero-length clip: only a boundary marker can be emitted.
        if len == 0.0 {
            self.time = 0.0;
            let segments = if include_from {
                vec![TimeSegment {
                    from: 0.0,
                    to: 0.0,
                    include_from: true,
                }]
            } else {
                Vec::new()
            };
            let finished = clip.loop_mode == LoopMode::None;
            if finished {
                self.playing = false;
            }
            return (segments, finished);
        }

        let remaining = delta * self.speed_scale * self.custom_speed * self.ping_pong_dir;
        if remaining == 0.0 {
            let segments = if include_from {
                vec![TimeSegment {
                    from: self.time,
                    to: self.time,
                    include_from: true,
                }]
            } else {
                Vec::new()
            };
            return (segments, false);
        }

        match clip.loop_mode {
            LoopMode::None => self.advance_none(remaining, len, include_from),
            LoopMode::Loop => (self.advance_loop(remaining, len, include_from), false),
            LoopMode::PingPong => (self.advance_ping_pong(remaining, len, include_from), false),
        }
    }

    /// Non-looping advance: clamps at `0` and `len`, stopping playback.
    fn advance_none(
        &mut self,
        remaining: f64,
        len: f64,
        include_from: bool,
    ) -> (Vec<TimeSegment>, bool) {
        let target = self.time + remaining;
        let (to, at_boundary) = if target >= len {
            (len, true)
        } else if target <= 0.0 {
            (0.0, true)
        } else {
            (target, false)
        };

        let segments = vec![TimeSegment {
            from: self.time,
            to,
            include_from,
        }];
        self.time = to;
        if at_boundary {
            self.playing = false;
        }
        (segments, at_boundary)
    }

    /// Looping advance: wraps from `len` to `0` (or vice versa) any number of times.
    fn advance_loop(
        &mut self,
        mut remaining: f64,
        len: f64,
        mut include_from: bool,
    ) -> Vec<TimeSegment> {
        let mut segments = Vec::new();
        while remaining != 0.0 {
            let forward = remaining > 0.0;
            let edge = if forward { len } else { 0.0 };
            let dist_to_edge = if forward { len - self.time } else { self.time };

            if remaining.abs() < dist_to_edge {
                // Partial step: no wrap.
                let next = self.time + remaining;
                segments.push(TimeSegment {
                    from: self.time,
                    to: next,
                    include_from,
                });
                self.time = next;
                remaining = 0.0;
            } else {
                // Step to the edge and wrap.
                segments.push(TimeSegment {
                    from: self.time,
                    to: edge,
                    include_from,
                });
                remaining = if forward {
                    remaining - dist_to_edge
                } else {
                    remaining + dist_to_edge
                };
                self.time = if forward { 0.0 } else { len };
                include_from = true;

                // Landing exactly on the wrap point still emits a zero-length marker.
                if remaining == 0.0 {
                    segments.push(TimeSegment {
                        from: self.time,
                        to: self.time,
                        include_from: true,
                    });
                }
            }
        }
        segments
    }

    /// Ping-pong advance: reverses direction at each boundary.
    fn advance_ping_pong(
        &mut self,
        mut remaining: f64,
        len: f64,
        mut include_from: bool,
    ) -> Vec<TimeSegment> {
        let mut segments = Vec::new();
        while remaining != 0.0 {
            let forward = remaining > 0.0;
            let edge = if forward { len } else { 0.0 };
            let dist_to_edge = if forward { len - self.time } else { self.time };

            if remaining.abs() <= dist_to_edge {
                // Partial step: no bounce.
                let next = self.time + remaining;
                segments.push(TimeSegment {
                    from: self.time,
                    to: next,
                    include_from,
                });
                self.time = next;
                remaining = 0.0;
            } else {
                // Step to the edge and bounce.
                segments.push(TimeSegment {
                    from: self.time,
                    to: edge,
                    include_from,
                });
                remaining = if forward {
                    -(remaining - dist_to_edge)
                } else {
                    -(remaining + dist_to_edge)
                };
                self.time = edge;
                self.ping_pong_dir = -self.ping_pong_dir;
                include_from = false;
            }
        }
        segments
    }

    /// Applies the active crossfade (if any) on top of `output.prop_updates`,
    /// blending each property toward the previous clip's value.
    pub(super) fn apply_blend(
        &mut self,
        lib: &AnimationLibrary,
        delta: f64,
        output: &mut StepOutput,
    ) {
        let Some(blend) = self.blend.as_mut() else {
            return;
        };

        blend.elapsed += delta.abs();
        let alpha = if blend.duration > 0.0 {
            (blend.elapsed / blend.duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let blend_done = blend.elapsed >= blend.duration;

        if alpha < 1.0 {
            if let Some(prev_clip) = lib.clips.get(&blend.prev_clip) {
                let prev_map: HashMap<TrackTarget, PropValue> =
                    eval_clip_props(prev_clip, blend.prev_time, None)
                        .into_iter()
                        .map(|u| (u.target, u.value))
                        .collect();
                for update in &mut output.prop_updates {
                    if let Some(prev_val) = prev_map.get(&update.target) {
                        update.value = blend_animated_values(prev_val, &update.value, alpha);
                    }
                }
            }
        }

        if blend_done {
            self.blend = None;
        }
    }
}

/// Evaluates every property and bezier track in `clip` at `time`.
///
/// `discrete_prev` is the previous time fed into discrete tracks (or `None`
/// on a seek).
pub(super) fn eval_clip_props(
    clip: &AnimationClip,
    time: f64,
    discrete_prev: Option<f64>,
) -> Vec<PropUpdate> {
    let mut updates = Vec::new();
    for track in &clip.tracks {
        match track {
            Track::Property {
                target,
                interpolation,
                update_mode,
                keyframes,
            } => {
                let prev = match update_mode {
                    UpdateMode::Continuous => None,
                    UpdateMode::Discrete => discrete_prev,
                };
                if let Some(value) =
                    eval_property_track(keyframes, *interpolation, *update_mode, time, prev)
                {
                    updates.push(PropUpdate {
                        target: target.clone(),
                        value,
                    });
                }
            }
            Track::Bezier { target, keyframes } => {
                if let Some(v) = eval_bezier_track(keyframes, time) {
                    updates.push(PropUpdate {
                        target: target.clone(),
                        value: PropValue::Num(v),
                    });
                }
            }
            Track::Method { .. } => {}
        }
    }
    updates
}

/// Builds a [`MethodCall`] from the track's node and a keyframe.
fn method_call_from(node: &str, kf: &MethodKeyframe) -> MethodCall {
    MethodCall {
        node: node.to_string(),
        method: kf.method.clone(),
        args: kf.args.clone(),
    }
}

/// Collects all method keyframes crossed by `seg`, in traversal order.
///
/// For forward segments (`from <= to`) keyframes are emitted ascending; for
/// backward segments they are emitted descending, so calls fire in the order
/// they were actually passed over.
pub(super) fn collect_method_calls(
    clip: &AnimationClip,
    seg: TimeSegment,
    out: &mut Vec<MethodCall>,
) {
    let forward = seg.from <= seg.to;

    for track in &clip.tracks {
        let Track::Method { node, keyframes } = track else {
            continue;
        };

        // `include_from` controls whether the segment start is inclusive.
        let in_range = |kf: &MethodKeyframe| -> bool {
            if forward {
                let start_ok = if seg.include_from {
                    kf.time >= seg.from
                } else {
                    kf.time > seg.from
                };
                start_ok && kf.time <= seg.to
            } else {
                let start_ok = if seg.include_from {
                    kf.time <= seg.from
                } else {
                    kf.time < seg.from
                };
                start_ok && kf.time >= seg.to
            }
        };

        if forward {
            out.extend(
                keyframes
                    .iter()
                    .filter(|kf| in_range(kf))
                    .map(|kf| method_call_from(node, kf)),
            );
        } else {
            out.extend(
                keyframes
                    .iter()
                    .rev()
                    .filter(|kf| in_range(kf))
                    .map(|kf| method_call_from(node, kf)),
            );
        }
    }
}
