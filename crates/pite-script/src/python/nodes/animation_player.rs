// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes `AnimationPlayer` Python bindings for timeline clip playback.
use pyo3::prelude::*;
use pyo3::PyClassInitializer;

use crate::host::{AnimCommand, BoundSignal};

use super::node::PyNode;

#[pyclass(extends = PyNode, subclass, name = "AnimationPlayer")]
pub(crate) struct PyAnimationPlayer;

fn signal_getter(slf: &Bound<'_, PyAnimationPlayer>, name: &str) -> PyResult<BoundSignal> {
    let (host, node_path) = crate::python::host_and_path(slf.as_any())?;
    Ok(BoundSignal::with_host(host, node_path, name.to_string()))
}

#[pymethods]
impl PyAnimationPlayer {
    #[new]
    pub(crate) fn new() -> PyClassInitializer<Self> {
        PyClassInitializer::from(PyNode::new()).add_subclass(PyAnimationPlayer)
    }

    /// Play the animation `name` (or resume/restart the current animation if `None`).
    #[pyo3(signature = (name=None, custom_blend=-1.0, custom_speed=1.0, from_end=false))]
    fn play(
        slf: &Bound<'_, Self>,
        name: Option<&str>,
        custom_blend: f64,
        custom_speed: f64,
        from_end: bool,
    ) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Play {
            node_id,
            name: name.map(str::to_string),
            custom_blend,
            custom_speed,
            from_end,
        });
        Ok(())
    }

    /// Play the animation `name` backwards (or current animation if `None`).
    #[pyo3(signature = (name=None, custom_blend=-1.0))]
    fn play_backwards(
        slf: &Bound<'_, Self>,
        name: Option<&str>,
        custom_blend: f64,
    ) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::PlayBackwards {
            node_id,
            name: name.map(str::to_string),
            custom_blend,
        });
        Ok(())
    }

    /// Pause playback without resetting the current position.
    fn pause(slf: &Bound<'_, Self>) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Pause { node_id });
        Ok(())
    }

    /// Stop playback. If `keep_state` is false, resets the current position to 0.
    #[pyo3(signature = (keep_state=false))]
    fn stop(slf: &Bound<'_, Self>, keep_state: bool) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Stop {
            node_id,
            keep_state,
        });
        Ok(())
    }

    /// Seek to `seconds` in the current animation.
    #[pyo3(signature = (seconds, update=true, fire_methods=false))]
    fn seek(slf: &Bound<'_, Self>, seconds: f64, update: bool, fire_methods: bool) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Seek {
            node_id,
            seconds,
            update,
            fire_methods,
        });
        Ok(())
    }

    /// Manually advance the active animation by `delta` seconds.
    fn advance(slf: &Bound<'_, Self>, delta: f64) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Advance { node_id, delta });
        Ok(())
    }

    /// Queue `name` to play automatically after the current animation finishes.
    fn queue(slf: &Bound<'_, Self>, name: &str) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::Queue {
            node_id,
            name: name.to_string(),
        });
        Ok(())
    }

    /// Clear all queued animations.
    fn clear_queue(slf: &Bound<'_, Self>) -> PyResult<()> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        host.push_anim_command(AnimCommand::ClearQueue { node_id });
        Ok(())
    }

    /// Return true if an animation is currently playing.
    fn is_playing(slf: &Bound<'_, Self>) -> PyResult<bool> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        Ok(host.anim_snapshot(&node_id).is_playing)
    }

    /// Return the current playback position in seconds.
    fn get_current_animation_position(slf: &Bound<'_, Self>) -> PyResult<f64> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        Ok(host.anim_snapshot(&node_id).position)
    }

    /// Return the length in seconds of the currently active animation (0.0 if none).
    fn get_current_animation_length(slf: &Bound<'_, Self>) -> PyResult<f64> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        let snap = host.anim_snapshot(&node_id);
        Ok(snap
            .clip_lengths
            .get(&snap.current_animation)
            .copied()
            .unwrap_or(0.0))
    }

    /// Return true if the loaded animation library contains a clip named `name`.
    fn has_animation(slf: &Bound<'_, Self>, name: &str) -> PyResult<bool> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        Ok(host.anim_snapshot(&node_id).clip_lengths.contains_key(name))
    }

    /// Return the list of animation clip names in the loaded library.
    fn get_animation_list(slf: &Bound<'_, Self>) -> PyResult<Vec<String>> {
        let (host, node_id) = crate::python::host_and_path(slf.as_any())?;
        Ok(host.anim_snapshot(&node_id).animation_list)
    }

    #[getter]
    fn animation_started(slf: &Bound<'_, Self>) -> PyResult<BoundSignal> {
        signal_getter(slf, "animation_started")
    }

    #[getter]
    fn animation_finished(slf: &Bound<'_, Self>) -> PyResult<BoundSignal> {
        signal_getter(slf, "animation_finished")
    }

    #[getter]
    fn animation_changed(slf: &Bound<'_, Self>) -> PyResult<BoundSignal> {
        signal_getter(slf, "animation_changed")
    }
}

crate::pite_props! {
    PyAnimationPlayer {
        library: Str,
        autoplay: Str,
        current_animation: Str,
        speed_scale: Num,
        playing: Bool,
        process_mode: Str,
        blend_time: Num,
    }
}
