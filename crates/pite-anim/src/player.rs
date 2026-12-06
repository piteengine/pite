// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, VecDeque};

use crate::{
    blend_anim_values, eval_bezier_track, eval_property_track, AnimValue, AnimationClip,
    AnimationLibrary, LoopMode, Track, TrackTarget, UpdateMode,
};

/// A property value update produced by evaluating an animation track.
#[derive(Clone, Debug, PartialEq)]
pub struct PropUpdate {
    pub target: TrackTarget,
    pub value: AnimValue,
}

/// A method invocation triggered by a method track keyframe.
#[derive(Clone, Debug, PartialEq)]
pub struct MethodCall {
    pub node: String,
    pub method: String,
    pub args: Vec<AnimValue>,
}

/// Lifecycle events emitted by [`AnimationPlayerState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerEvent {
    Started(String),
    Finished(String),
    Changed { old: String, new: String },
}

/// Result of advancing or seeking an [`AnimationPlayerState`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepOutput {
    pub prop_updates: Vec<PropUpdate>,
    pub method_calls: Vec<MethodCall>,
    pub events: Vec<PlayerEvent>,
}

#[derive(Clone, Debug)]
struct BlendState {
    prev_clip: String,
    prev_time: f64,
    elapsed: f64,
    duration: f64,
}

#[derive(Clone, Copy, Debug)]
struct TimeSegment {
    from: f64,
    to: f64,
    include_from: bool,
}

/// Pure-Rust playback state machine for an [`AnimationLibrary`].
#[derive(Clone, Debug)]
pub struct AnimationPlayerState {
    current_animation: String,
    time: f64,
    playing: bool,
    just_started: bool,
    speed_scale: f64,
    custom_speed: f64,
    ping_pong_dir: f64,
    default_blend_time: f64,
    queue: VecDeque<String>,
    blend: Option<BlendState>,
}

impl Default for AnimationPlayerState {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimationPlayerState {
    /// Creates a new idle [`AnimationPlayerState`].
    pub fn new() -> Self {
        Self {
            current_animation: String::new(),
            time: 0.0,
            playing: false,
            just_started: false,
            speed_scale: 1.0,
            custom_speed: 1.0,
            ping_pong_dir: 1.0,
            default_blend_time: 0.0,
            queue: VecDeque::new(),
            blend: None,
        }
    }

    /// Starts or resumes playback of `name` (or `current_animation` when `name` is `None`).
    ///
    /// A negative `custom_blend` uses `default_blend_time`.
    pub fn play(
        &mut self,
        lib: &AnimationLibrary,
        name: Option<&str>,
        custom_blend: f64,
        custom_speed: f64,
        from_end: bool,
    ) -> Vec<PlayerEvent> {
        let target_name = match name {
            Some(n) => n.to_string(),
            None => {
                if self.current_animation.is_empty() {
                    return Vec::new();
                }
                self.current_animation.clone()
            }
        };

        let Some(clip) = lib.clips.get(&target_name) else {
            return Vec::new();
        };

        let blend_time = if custom_blend < 0.0 {
            self.default_blend_time
        } else {
            custom_blend
        };

        if blend_time > 0.0
            && !self.current_animation.is_empty()
            && lib.clips.contains_key(&self.current_animation)
        {
            self.blend = Some(BlendState {
                prev_clip: self.current_animation.clone(),
                prev_time: self.time,
                elapsed: 0.0,
                duration: blend_time,
            });
        } else {
            self.blend = None;
        }

        let mut events = Vec::new();
        if !self.current_animation.is_empty() && self.current_animation != target_name {
            events.push(PlayerEvent::Changed {
                old: self.current_animation.clone(),
                new: target_name.clone(),
            });
        }
        events.push(PlayerEvent::Started(target_name.clone()));

        let len = clip.length.max(0.0);
        if name.is_none() && !self.playing && self.time > 0.0 && self.time < len {
            self.playing = true;
            self.custom_speed = custom_speed;
        } else {
            self.current_animation = target_name;
            self.time = if from_end { len } else { 0.0 };
            self.custom_speed = custom_speed;
            self.ping_pong_dir = 1.0;
            self.playing = true;
            self.just_started = true;
        }

        events
    }

    /// Plays `name` (or `current_animation`) backwards from the end.
    pub fn play_backwards(
        &mut self,
        lib: &AnimationLibrary,
        name: Option<&str>,
        custom_blend: f64,
    ) -> Vec<PlayerEvent> {
        self.play(lib, name, custom_blend, -1.0, true)
    }

    /// Pauses playback at the current position.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Stops playback, clearing the queue and any active crossfade blend.
    ///
    /// When `keep_state` is `false`, the playback position resets to `0.0`.
    pub fn stop(&mut self, keep_state: bool) {
        self.playing = false;
        self.queue.clear();
        self.blend = None;
        if !keep_state {
            self.time = 0.0;
            self.just_started = false;
            self.ping_pong_dir = 1.0;
        }
    }

    /// Seeks to `seconds` within the current animation, optionally evaluating tracks and firing methods.
    pub fn seek(
        &mut self,
        lib: &AnimationLibrary,
        seconds: f64,
        update: bool,
        fire_methods: bool,
    ) -> StepOutput {
        let Some(clip) = lib.clips.get(&self.current_animation) else {
            return StepOutput::default();
        };

        let old_time = self.time;
        let len = clip.length.max(0.0);
        self.time = seconds.clamp(0.0, len);
        self.just_started = false;

        if !update {
            return StepOutput::default();
        }

        let mut output = StepOutput {
            prop_updates: eval_clip_props(clip, self.time, None),
            ..Default::default()
        };
        if fire_methods {
            let seg = TimeSegment {
                from: old_time,
                to: self.time,
                include_from: old_time == self.time,
            };
            collect_method_calls(clip, seg, &mut output.method_calls);
        }
        output
    }

    /// Advances the current animation by `delta` seconds regardless of whether it is playing.
    pub fn advance(&mut self, lib: &AnimationLibrary, delta: f64) -> StepOutput {
        if !delta.is_finite() {
            return StepOutput::default();
        }
        let Some(clip) = lib.clips.get(&self.current_animation).cloned() else {
            return StepOutput::default();
        };

        let mut output = StepOutput::default();
        let len = clip.length.max(0.0);
        let mut include_from = self.just_started;
        self.just_started = false;

        let mut segments = Vec::new();
        let mut finished_none = false;

        if len == 0.0 {
            self.time = 0.0;
            if include_from {
                segments.push(TimeSegment {
                    from: 0.0,
                    to: 0.0,
                    include_from: true,
                });
            }
            if clip.loop_mode == LoopMode::None {
                self.playing = false;
                finished_none = true;
            }
        } else {
            let mut remaining = delta * self.speed_scale * self.custom_speed * self.ping_pong_dir;
            if remaining == 0.0 {
                if include_from {
                    segments.push(TimeSegment {
                        from: self.time,
                        to: self.time,
                        include_from: true,
                    });
                }
            } else {
                match clip.loop_mode {
                    LoopMode::None => {
                        let target = self.time + remaining;
                        if target >= len {
                            segments.push(TimeSegment {
                                from: self.time,
                                to: len,
                                include_from,
                            });
                            self.time = len;
                            self.playing = false;
                            finished_none = true;
                        } else if target <= 0.0 {
                            segments.push(TimeSegment {
                                from: self.time,
                                to: 0.0,
                                include_from,
                            });
                            self.time = 0.0;
                            self.playing = false;
                            finished_none = true;
                        } else {
                            segments.push(TimeSegment {
                                from: self.time,
                                to: target,
                                include_from,
                            });
                            self.time = target;
                        }
                    }
                    LoopMode::Loop => {
                        while remaining != 0.0 {
                            if remaining > 0.0 {
                                let dist_to_end = len - self.time;
                                if remaining < dist_to_end {
                                    let next = self.time + remaining;
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: next,
                                        include_from,
                                    });
                                    self.time = next;
                                    remaining = 0.0;
                                } else {
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: len,
                                        include_from,
                                    });
                                    remaining -= dist_to_end;
                                    self.time = 0.0;
                                    include_from = true;
                                    if remaining == 0.0 {
                                        segments.push(TimeSegment {
                                            from: 0.0,
                                            to: 0.0,
                                            include_from: true,
                                        });
                                    }
                                }
                            } else {
                                let dist_to_start = self.time;
                                if remaining.abs() < dist_to_start {
                                    let next = self.time + remaining;
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: next,
                                        include_from,
                                    });
                                    self.time = next;
                                    remaining = 0.0;
                                } else {
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: 0.0,
                                        include_from,
                                    });
                                    remaining += dist_to_start;
                                    self.time = len;
                                    include_from = true;
                                    if remaining == 0.0 {
                                        segments.push(TimeSegment {
                                            from: len,
                                            to: len,
                                            include_from: true,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    LoopMode::PingPong => {
                        while remaining != 0.0 {
                            if remaining > 0.0 {
                                let dist_to_end = len - self.time;
                                if remaining <= dist_to_end {
                                    let next = self.time + remaining;
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: next,
                                        include_from,
                                    });
                                    self.time = next;
                                    remaining = 0.0;
                                } else {
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: len,
                                        include_from,
                                    });
                                    remaining = -(remaining - dist_to_end);
                                    self.time = len;
                                    self.ping_pong_dir = -self.ping_pong_dir;
                                    include_from = false;
                                }
                            } else {
                                let dist_to_start = self.time;
                                if remaining.abs() <= dist_to_start {
                                    let next = self.time + remaining;
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: next,
                                        include_from,
                                    });
                                    self.time = next;
                                    remaining = 0.0;
                                } else {
                                    segments.push(TimeSegment {
                                        from: self.time,
                                        to: 0.0,
                                        include_from,
                                    });
                                    remaining = -(remaining + dist_to_start);
                                    self.time = 0.0;
                                    self.ping_pong_dir = -self.ping_pong_dir;
                                    include_from = false;
                                }
                            }
                        }
                    }
                }
            }
        }

        for seg in &segments {
            collect_method_calls(&clip, *seg, &mut output.method_calls);
        }

        let discrete_prev = segments.last().and_then(|seg| {
            if seg.include_from {
                None
            } else {
                Some(seg.from)
            }
        });
        output.prop_updates = eval_clip_props(&clip, self.time, discrete_prev);

        if let Some(blend) = &mut self.blend {
            blend.elapsed += delta.abs();
            let alpha = if blend.duration > 0.0 {
                (blend.elapsed / blend.duration).clamp(0.0, 1.0)
            } else {
                1.0
            };

            if alpha < 1.0 {
                if let Some(prev_clip) = lib.clips.get(&blend.prev_clip) {
                    let prev_map: HashMap<TrackTarget, AnimValue> =
                        eval_clip_props(prev_clip, blend.prev_time, None)
                            .into_iter()
                            .map(|u| (u.target, u.value))
                            .collect();
                    for update in &mut output.prop_updates {
                        if let Some(prev_val) = prev_map.get(&update.target) {
                            update.value = blend_anim_values(prev_val, &update.value, alpha);
                        }
                    }
                }
            }

            if blend.elapsed >= blend.duration {
                self.blend = None;
            }
        }

        if finished_none {
            let finished_name = self.current_animation.clone();
            output.events.push(PlayerEvent::Finished(finished_name));
            if let Some(next_name) = self.queue.pop_front() {
                let next_events = self.play(lib, Some(&next_name), -1.0, 1.0, false);
                output.events.extend(next_events);
            }
        }

        output
    }

    /// Advances playback by `delta` seconds if currently playing.
    pub fn step(&mut self, lib: &AnimationLibrary, delta: f64) -> StepOutput {
        if !self.playing {
            return StepOutput::default();
        }
        self.advance(lib, delta)
    }

    /// Appends `name` to the playback queue.
    pub fn queue(&mut self, name: impl Into<String>) {
        self.queue.push_back(name.into());
    }

    /// Clears all queued animations.
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// Returns `true` if playback is active.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Returns the name of the current animation (empty string if none).
    pub fn current_animation(&self) -> &str {
        &self.current_animation
    }

    /// Returns the current playback position in seconds.
    pub fn position(&self) -> f64 {
        self.time
    }

    /// Sets the global playback speed multiplier.
    pub fn set_speed_scale(&mut self, scale: f64) {
        self.speed_scale = scale;
    }

    /// Sets the default crossfade duration used when `custom_blend < 0.0`.
    pub fn set_default_blend_time(&mut self, blend: f64) {
        self.default_blend_time = blend.max(0.0);
    }

    /// Purely evaluates all property and bezier tracks of `clip_name` at `time` without firing methods.
    pub fn eval_at(lib: &AnimationLibrary, clip_name: &str, time: f64) -> Vec<PropUpdate> {
        let Some(clip) = lib.clips.get(clip_name) else {
            return Vec::new();
        };
        let clamped = time.clamp(0.0, clip.length.max(0.0));
        eval_clip_props(clip, clamped, None)
    }
}

fn eval_clip_props(clip: &AnimationClip, time: f64, discrete_prev: Option<f64>) -> Vec<PropUpdate> {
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
                        value: AnimValue::Num(v),
                    });
                }
            }
            Track::Method { .. } => {}
        }
    }
    updates
}

fn collect_method_calls(clip: &AnimationClip, seg: TimeSegment, out: &mut Vec<MethodCall>) {
    for track in &clip.tracks {
        let Track::Method { node, keyframes } = track else {
            continue;
        };
        if seg.from <= seg.to {
            for kf in keyframes {
                let after_start = if seg.include_from {
                    kf.time >= seg.from
                } else {
                    kf.time > seg.from
                };
                if after_start && kf.time <= seg.to {
                    out.push(MethodCall {
                        node: node.clone(),
                        method: kf.method.clone(),
                        args: kf.args.clone(),
                    });
                }
            }
        } else {
            for kf in keyframes.iter().rev() {
                let before_start = if seg.include_from {
                    kf.time <= seg.from
                } else {
                    kf.time < seg.from
                };
                if before_start && kf.time >= seg.to {
                    out.push(MethodCall {
                        node: node.clone(),
                        method: kf.method.clone(),
                        args: kf.args.clone(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Interpolation, MethodKeyframe, PropertyKeyframe, UpdateMode};

    fn num_clip(length: f64, loop_mode: LoopMode, start: f64, end: f64) -> AnimationClip {
        AnimationClip {
            length,
            loop_mode,
            fps: 60.0,
            tracks: vec![Track::Property {
                target: TrackTarget::parse("Sprite", "position.x"),
                interpolation: Interpolation::Linear,
                update_mode: UpdateMode::Continuous,
                keyframes: vec![
                    PropertyKeyframe {
                        time: 0.0,
                        value: AnimValue::Num(start),
                    },
                    PropertyKeyframe {
                        time: length,
                        value: AnimValue::Num(end),
                    },
                ],
            }],
        }
    }

    #[test]
    fn loop_mode_none_emits_finished_and_advances_queue() {
        let mut lib = AnimationLibrary::default();
        lib.clips.insert(
            "intro".to_string(),
            num_clip(1.0, LoopMode::None, 0.0, 10.0),
        );
        lib.clips.insert(
            "idle".to_string(),
            num_clip(2.0, LoopMode::Loop, 10.0, 20.0),
        );

        let mut player = AnimationPlayerState::new();
        let events = player.play(&lib, Some("intro"), -1.0, 1.0, false);
        assert_eq!(events, vec![PlayerEvent::Started("intro".to_string())]);
        player.queue("idle");

        let out1 = player.step(&lib, 0.5);
        assert!(out1.events.is_empty());
        assert!((player.position() - 0.5).abs() < 1e-9);

        let out2 = player.step(&lib, 0.6);
        assert_eq!(
            out2.events,
            vec![
                PlayerEvent::Finished("intro".to_string()),
                PlayerEvent::Changed {
                    old: "intro".to_string(),
                    new: "idle".to_string(),
                },
                PlayerEvent::Started("idle".to_string()),
            ]
        );
        assert_eq!(player.current_animation(), "idle");
        assert!(player.is_playing());
    }

    #[test]
    fn loop_mode_loop_wraps_and_fires_method_at_zero_once_per_cycle() {
        let mut lib = AnimationLibrary::default();
        lib.clips.insert(
            "run".to_string(),
            AnimationClip {
                length: 1.0,
                loop_mode: LoopMode::Loop,
                fps: 60.0,
                tracks: vec![Track::Method {
                    node: "Player".to_string(),
                    keyframes: vec![MethodKeyframe {
                        time: 0.0,
                        method: "footstep".to_string(),
                        args: vec![AnimValue::Int(1)],
                    }],
                }],
            },
        );

        let mut player = AnimationPlayerState::new();
        player.play(&lib, Some("run"), -1.0, 1.0, false);

        // First step from 0.0 -> 0.3 fires t=0.0 once.
        let out1 = player.step(&lib, 0.3);
        assert_eq!(out1.method_calls.len(), 1);
        assert_eq!(out1.method_calls[0].method, "footstep");

        // Mid-cycle step 0.3 -> 0.8 does not fire t=0.0.
        let out2 = player.step(&lib, 0.5);
        assert_eq!(out2.method_calls.len(), 0);

        // Wrapping step 0.8 -> 1.2 (wraps to 0.2) fires t=0.0 once.
        let out3 = player.step(&lib, 0.4);
        assert_eq!(out3.method_calls.len(), 1);
        assert!((player.position() - 0.2).abs() < 1e-9);

        // Next step 0.2 -> 0.5 does not fire t=0.0 again.
        let out4 = player.step(&lib, 0.3);
        assert_eq!(out4.method_calls.len(), 0);
    }

    #[test]
    fn loop_mode_ping_pong_reverses_direction_at_bounds() {
        let mut lib = AnimationLibrary::default();
        lib.clips.insert(
            "pulse".to_string(),
            num_clip(1.0, LoopMode::PingPong, 0.0, 10.0),
        );

        let mut player = AnimationPlayerState::new();
        player.play(&lib, Some("pulse"), -1.0, 1.0, false);

        // 0.0 -> 0.8
        let _ = player.step(&lib, 0.8);
        assert!((player.position() - 0.8).abs() < 1e-9);

        // 0.8 + 0.5 = 1.3 -> bounces at 1.0 back to 0.7
        let out = player.step(&lib, 0.5);
        assert!((player.position() - 0.7).abs() < 1e-9);
        match &out.prop_updates[0].value {
            AnimValue::Num(v) => assert!((v - 7.0).abs() < 1e-9, "expected ~7.0, got {v}"),
            other => panic!("unexpected value: {other:?}"),
        }

        // 0.7 - 0.9 = -0.2 -> bounces at 0.0 forward to 0.2
        let out2 = player.step(&lib, 0.9);
        assert!((player.position() - 0.2).abs() < 1e-9);
        match &out2.prop_updates[0].value {
            AnimValue::Num(v) => assert!((v - 2.0).abs() < 1e-9, "expected ~2.0, got {v}"),
            other => panic!("unexpected value: {other:?}"),
        }
    }

    #[test]
    fn seek_without_fire_methods_suppresses_method_calls() {
        let mut lib = AnimationLibrary::default();
        lib.clips.insert(
            "cutscene".to_string(),
            AnimationClip {
                length: 2.0,
                loop_mode: LoopMode::None,
                fps: 60.0,
                tracks: vec![
                    Track::Property {
                        target: TrackTarget::parse("Sprite", "position.x"),
                        interpolation: Interpolation::Linear,
                        update_mode: UpdateMode::Continuous,
                        keyframes: vec![
                            PropertyKeyframe {
                                time: 0.0,
                                value: AnimValue::Num(0.0),
                            },
                            PropertyKeyframe {
                                time: 2.0,
                                value: AnimValue::Num(20.0),
                            },
                        ],
                    },
                    Track::Method {
                        node: "Audio".to_string(),
                        keyframes: vec![MethodKeyframe {
                            time: 0.5,
                            method: "boom".to_string(),
                            args: vec![],
                        }],
                    },
                ],
            },
        );

        let mut player = AnimationPlayerState::new();
        player.play(&lib, Some("cutscene"), -1.0, 1.0, false);

        let out = player.seek(&lib, 1.0, true, false);
        assert!(out.method_calls.is_empty());
        assert_eq!(
            out.prop_updates,
            vec![PropUpdate {
                target: TrackTarget::parse("Sprite", "position.x"),
                value: AnimValue::Num(10.0),
            }]
        );
    }

    #[test]
    fn crossfade_blend_interpolates_between_previous_and_new_clip() {
        let mut lib = AnimationLibrary::default();
        lib.clips
            .insert("a".to_string(), num_clip(1.0, LoopMode::Loop, 0.0, 0.0));
        lib.clips
            .insert("b".to_string(), num_clip(1.0, LoopMode::Loop, 10.0, 10.0));

        let mut player = AnimationPlayerState::new();
        player.play(&lib, Some("a"), -1.0, 1.0, false);
        let _ = player.step(&lib, 0.1);

        // Crossfade from "a" (0.0) to "b" (10.0) over 0.4s.
        player.play(&lib, Some("b"), 0.4, 1.0, false);

        // At elapsed = 0.2s (alpha = 0.5), value should be 5.0.
        let out_mid = player.step(&lib, 0.2);
        assert_eq!(
            out_mid.prop_updates,
            vec![PropUpdate {
                target: TrackTarget::parse("Sprite", "position.x"),
                value: AnimValue::Num(5.0),
            }]
        );

        // At elapsed = 0.4s (alpha = 1.0), blend completes and value is 10.0.
        let out_end = player.step(&lib, 0.2);
        assert_eq!(
            out_end.prop_updates,
            vec![PropUpdate {
                target: TrackTarget::parse("Sprite", "position.x"),
                value: AnimValue::Num(10.0),
            }]
        );
    }
}
