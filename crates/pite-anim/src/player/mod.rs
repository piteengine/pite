// SPDX-License-Identifier: MIT OR Apache-2.0
mod advance;
#[cfg(test)]
mod tests;

use advance::{collect_method_calls, eval_clip_props};
use pite_core::PropValue;

use std::collections::VecDeque;

use crate::{AnimationLibrary, TrackTarget};

/// A property value update produced by evaluating an animation track.
#[derive(Clone, Debug, PartialEq)]
pub struct PropUpdate {
    pub target: TrackTarget,
    pub value: PropValue,
}

/// A method invocation triggered by a method track keyframe.
#[derive(Clone, Debug, PartialEq)]
pub struct MethodCall {
    pub node: String,
    pub method: String,
    pub args: Vec<PropValue>,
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
pub(super) struct BlendState {
    prev_clip: String,
    prev_time: f64,
    elapsed: f64,
    duration: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TimeSegment {
    from: f64,
    to: f64,
    include_from: bool,
}

impl TimeSegment {
    pub(super) fn marker(time: f64) -> Self {
        Self {
            from: time,
            to: time,
            include_from: true,
        }
    }

    pub(super) fn contains(self, time: f64) -> bool {
        if self.from <= self.to {
            let after_start = if self.include_from {
                time >= self.from
            } else {
                time > self.from
            };
            after_start && time <= self.to
        } else {
            let before_start = if self.include_from {
                time <= self.from
            } else {
                time < self.from
            };
            before_start && time >= self.to
        }
    }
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

        self.setup_blend(lib, custom_blend);

        let mut events = Vec::new();
        if !self.current_animation.is_empty() && self.current_animation != target_name {
            events.push(PlayerEvent::Changed {
                old: self.current_animation.clone(),
                new: target_name.clone(),
            });
        }
        events.push(PlayerEvent::Started(target_name.clone()));

        // Resuming an already-played animation keeps the current position;
        // otherwise we start fresh from `0` (or from the end, for `from_end`).
        let len = clip.duration.max(0.0);
        let is_resume = name.is_none() && !self.playing && self.time > 0.0 && self.time < len;
        if is_resume {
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
        let len = clip.duration.max(0.0);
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
        let Some(clip) = lib.clips.get(&self.current_animation) else {
            return StepOutput::default();
        };

        let include_from = self.just_started;
        self.just_started = false;

        let len = clip.duration.max(0.0);
        let (segments, finished_none) =
            self.advance_inner(clip.loop_mode, len, delta, include_from);

        let mut output = StepOutput::default();
        for seg in &segments {
            collect_method_calls(clip, *seg, &mut output.method_calls);
        }

        // Discrete tracks only update on frame boundaries that were actually crossed.
        let discrete_prev = segments.last().and_then(|seg| {
            if seg.include_from {
                None
            } else {
                Some(seg.from)
            }
        });
        output.prop_updates = eval_clip_props(clip, self.time, discrete_prev);

        self.apply_blend(lib, delta, &mut output);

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
        let clamped = time.clamp(0.0, clip.duration.max(0.0));
        eval_clip_props(clip, clamped, None)
    }
}
