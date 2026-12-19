// SPDX-License-Identifier: MIT OR Apache-2.0
//! Data types and state-machine advancement for tween steps and entries.

use std::sync::Arc;

use pite_core::{NodeId, NodeTree};
use pyo3::prelude::*;

use super::curve::{eval_curve, EaseType, TransType, TweenValue};

pub(super) struct PropertyStep {
    pub(super) node_id: NodeId,
    pub(super) prop: String,
    pub(super) from: Option<TweenValue>,
    resolved_from: Option<TweenValue>,
    pub(super) to: TweenValue,
    pub(super) duration: f64,
    pub(super) ease: EaseType,
    pub(super) trans: TransType,
    pub(super) delay: f64,
}

impl PropertyStep {
    pub(super) fn new(node_id: NodeId, prop: String, to: TweenValue, duration: f64) -> Self {
        Self {
            node_id,
            prop,
            from: None,
            resolved_from: None,
            to,
            duration: duration.max(0.0),
            ease: EaseType::default(),
            trans: TransType::default(),
            delay: 0.0,
        }
    }

    fn reset(&mut self) {
        self.resolved_from = None;
    }

    /// Advance this property tween and return `true` when finished.
    fn advance(&mut self, tree: &mut NodeTree, elapsed: f64) -> bool {
        if elapsed < self.delay {
            return false;
        }
        let Some(node) = tree.get_mut(&self.node_id) else {
            return true;
        };
        let start = *self.resolved_from.get_or_insert_with(|| {
            self.from
                .or_else(|| node.props.get(&self.prop).and_then(TweenValue::from_prop))
                .unwrap_or(self.to)
        });
        let active_t = elapsed - self.delay;
        let progress = if self.duration <= 0.0 {
            1.0
        } else {
            (active_t / self.duration).clamp(0.0, 1.0)
        };
        let curved = eval_curve(self.trans, self.ease, progress);
        node.props
            .insert(self.prop.clone(), start.lerp(self.to, curved).into_prop());
        progress >= 1.0
    }
}

pub(super) enum TweenStepKind {
    Property(PropertyStep),
    Callback { func: Arc<Py<PyAny>>, delay: f64 },
    Interval { duration: f64 },
}

pub(super) struct TweenStep {
    pub(super) kind: TweenStepKind,
    elapsed: f64,
    done: bool,
}

impl TweenStep {
    pub(super) fn property(node_id: NodeId, prop: String, to: TweenValue, duration: f64) -> Self {
        Self {
            kind: TweenStepKind::Property(PropertyStep::new(node_id, prop, to, duration)),
            elapsed: 0.0,
            done: false,
        }
    }

    pub(super) fn callback(func: Arc<Py<PyAny>>, delay: f64) -> Self {
        Self {
            kind: TweenStepKind::Callback {
                func,
                delay: delay.max(0.0),
            },
            elapsed: 0.0,
            done: false,
        }
    }

    pub(super) fn interval(duration: f64) -> Self {
        Self {
            kind: TweenStepKind::Interval {
                duration: duration.max(0.0),
            },
            elapsed: 0.0,
            done: false,
        }
    }

    fn reset(&mut self) {
        if let TweenStepKind::Property(p) = &mut self.kind {
            p.reset();
        }
        self.elapsed = 0.0;
        self.done = false;
    }

    fn is_done(&self) -> bool {
        self.done
    }

    fn advance(&mut self, tree: &mut NodeTree, delta: f64, callbacks: &mut Vec<Arc<Py<PyAny>>>) {
        if self.done {
            return;
        }
        self.elapsed += delta;
        match &mut self.kind {
            TweenStepKind::Property(p) => {
                self.done = p.advance(tree, self.elapsed);
            }
            TweenStepKind::Callback { func, delay } => {
                if self.elapsed >= *delay {
                    self.done = true;
                    callbacks.push(Arc::clone(func));
                }
            }
            TweenStepKind::Interval { duration } => {
                if self.elapsed >= *duration {
                    self.done = true;
                }
            }
        }
    }
}

pub(super) struct TweenEntry {
    pub(super) id: u64,
    pub(super) groups: Vec<Vec<TweenStep>>,
    current_group: usize,
    pub(super) next_parallel: bool,
    /// `None` = infinite loops; `Some(n)` = remaining runs including the current one.
    pub(super) loops_remaining: Option<u32>,
    pub(super) paused: bool,
    pub(super) killed: bool,
    pub(super) on_finished: Option<Py<PyAny>>,
}

impl TweenEntry {
    pub(super) fn new(id: u64) -> Self {
        Self {
            id,
            groups: Vec::new(),
            current_group: 0,
            next_parallel: false,
            loops_remaining: Some(1),
            paused: false,
            killed: false,
            on_finished: None,
        }
    }

    pub(super) fn push_step(&mut self, step: TweenStep) -> (usize, usize) {
        let parallel = std::mem::take(&mut self.next_parallel);
        if parallel && !self.groups.is_empty() {
            let g_idx = self.groups.len() - 1;
            let s_idx = self.groups[g_idx].len();
            self.groups[g_idx].push(step);
            (g_idx, s_idx)
        } else {
            let g_idx = self.groups.len();
            self.groups.push(vec![step]);
            (g_idx, 0)
        }
    }

    pub(super) fn reset(&mut self) {
        self.current_group = 0;
        for group in &mut self.groups {
            for step in group {
                step.reset();
            }
        }
    }

    pub(super) fn advance(
        &mut self,
        tree: &mut NodeTree,
        delta: f64,
        callbacks: &mut Vec<Arc<Py<PyAny>>>,
    ) {
        if self.paused || self.killed || self.groups.is_empty() {
            return;
        }
        while self.current_group < self.groups.len() {
            let group = &mut self.groups[self.current_group];
            for step in group.iter_mut() {
                step.advance(tree, delta, callbacks);
            }
            if group.iter().all(TweenStep::is_done) {
                self.current_group += 1;
            } else {
                return;
            }
        }

        let repeat = match self.loops_remaining {
            None => true,
            Some(n) if n > 1 => {
                self.loops_remaining = Some(n - 1);
                true
            }
            Some(_) => false,
        };
        if repeat {
            self.reset();
        } else {
            self.killed = true;
            if let Some(cb) = self.on_finished.take() {
                callbacks.push(Arc::new(cb));
            }
        }
    }
}
