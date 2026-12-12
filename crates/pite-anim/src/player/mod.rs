// SPDX-License-Identifier: MIT OR Apache-2.0
//! Drives animation playback, queuing, and crossfade blending.
mod advance;
#[cfg(test)]
mod tests;

use advance::{collect_method_calls, eval_clip_props};
use pite_core::PropValue;

use std::collections::VecDeque;

use crate::{AnimationLibrary, TrackTarget};

#[derive(Clone, Debug, PartialEq)]
pub struct PropUpdate {
    pub target: TrackTarget,
    pub value: PropValue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MethodCall {
    pub node: String,
    pub method: String,
    pub args: Vec<PropValue>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerEvent {
    Started(String),
    Finished(String),
    Changed { old: String, new: String },
}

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

    /// A negative `custom_blend` uses `default_blend_time`.
    pub fn play(
        &mut self,
        library: &AnimationLibrary,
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

        let Some(clip) = library.clips.get(&target_name) else {
            return Vec::new();
        };

        self.setup_blend(library, custom_blend);

        let mut events = Vec::new();
        if !self.current_animation.is_empty() && self.current_animation != target_name {
            events.push(PlayerEvent::Changed {
                old: self.current_animation.clone(),
                new: target_name.clone(),
            });
        }
        events.push(PlayerEvent::Started(target_name.clone()));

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

    pub fn play_backwards(
        &mut self,
        library: &AnimationLibrary,
        name: Option<&str>,
        custom_blend: f64,
    ) -> Vec<PlayerEvent> {
        self.play(library, name, custom_blend, -1.0, true)
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// When `keep_state` is `false`, resets the playback position to `0.0`.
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

    pub fn seek(
        &mut self,
        library: &AnimationLibrary,
        position_secs: f64,
        evaluate: bool,
        fire_methods: bool,
    ) -> StepOutput {
        let Some(clip) = library.clips.get(&self.current_animation) else {
            return StepOutput::default();
        };

        let old_time = self.time;
        let len = clip.duration.max(0.0);
        self.time = position_secs.clamp(0.0, len);
        self.just_started = false;

        if !evaluate {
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

    pub fn advance(&mut self, library: &AnimationLibrary, delta_secs: f64) -> StepOutput {
        if !delta_secs.is_finite() {
            return StepOutput::default();
        }
        let Some(clip) = library.clips.get(&self.current_animation) else {
            return StepOutput::default();
        };

        let include_from = self.just_started;
        self.just_started = false;

        let len = clip.duration.max(0.0);
        let (segments, finished_none) =
            self.advance_inner(clip.loop_mode, len, delta_secs, include_from);

        let mut output = StepOutput::default();
        for seg in &segments {
            collect_method_calls(clip, *seg, &mut output.method_calls);
        }

        let discrete_prev = segments.last().and_then(|seg| {
            if seg.include_from {
                None
            } else {
                Some(seg.from)
            }
        });
        output.prop_updates = eval_clip_props(clip, self.time, discrete_prev);

        self.apply_blend(library, delta_secs, &mut output);

        if finished_none {
            let finished_name = self.current_animation.clone();
            output.events.push(PlayerEvent::Finished(finished_name));
            if let Some(next_name) = self.queue.pop_front() {
                let next_events = self.play(library, Some(&next_name), -1.0, 1.0, false);
                output.events.extend(next_events);
            }
        }

        output
    }

    pub fn step(&mut self, library: &AnimationLibrary, delta_secs: f64) -> StepOutput {
        if !self.playing {
            return StepOutput::default();
        }
        self.advance(library, delta_secs)
    }

    pub fn queue(&mut self, name: impl Into<String>) {
        self.queue.push_back(name.into());
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn current_animation(&self) -> &str {
        &self.current_animation
    }

    pub fn position(&self) -> f64 {
        self.time
    }

    pub fn set_speed_scale(&mut self, scale: f64) {
        self.speed_scale = scale;
    }

    /// Used when `play` is given a negative `custom_blend`.
    pub fn set_default_blend_time(&mut self, blend_secs: f64) {
        self.default_blend_time = blend_secs.max(0.0);
    }

    pub fn eval_at(library: &AnimationLibrary, clip_name: &str, time: f64) -> Vec<PropUpdate> {
        let Some(clip) = library.clips.get(clip_name) else {
            return Vec::new();
        };
        let clamped = time.clamp(0.0, clip.duration.max(0.0));
        eval_clip_props(clip, clamped, None)
    }
}
