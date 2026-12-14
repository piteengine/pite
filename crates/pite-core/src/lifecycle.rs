// SPDX-License-Identifier: MIT OR Apache-2.0
//! Node lifecycle dispatch trait (`_ready`, `_process`).

use crate::node::NodeId;

/// Missing lifecycle callbacks are treated as no-ops rather than errors.
pub trait LifecycleSink {
    fn on_ready(&mut self, _node: &NodeId) {}

    fn on_process(&mut self, _node: &NodeId, _delta: f32) {}
}

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct NoopSink;

impl LifecycleSink for NoopSink {}
