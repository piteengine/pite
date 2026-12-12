// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes audio playback and bus volume controls to embedded Python scripts.

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;

#[pyfunction]
#[pyo3(signature = (path, volume = 1.0, bus = "master"))]
pub fn play(path: &str, volume: f32, bus: &str) -> PyResult<u64> {
    pite_audio::play_file_on_bus(path, volume, bus)
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
pub fn stop(id: u64) {
    pite_audio::stop_voice(id);
}

#[pyfunction]
pub fn set_volume(id: u64, volume: f32) {
    pite_audio::set_voice_volume(id, volume);
}

#[pyfunction]
pub fn is_playing(id: u64) -> bool {
    pite_audio::voice_playing(id)
}

#[pyfunction]
pub fn set_bus_volume(bus: &str, volume: f32) {
    pite_audio::set_bus_volume(bus, volume);
}

#[pyfunction]
pub fn bus_volume(bus: &str) -> f32 {
    pite_audio::bus_volume(bus)
}

#[pyfunction]
pub fn set_bus_muted(bus: &str, muted: bool) {
    pite_audio::set_bus_muted(bus, muted);
}

#[pyfunction]
pub fn is_bus_muted(bus: &str) -> bool {
    pite_audio::is_bus_muted(bus)
}

#[pyfunction]
pub fn stop_bus(bus: &str) {
    pite_audio::stop_bus(bus);
}
