// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic CPU-simulated 2D particle pools for `CPUParticles2D`.

use std::collections::HashMap;

use pite_core::{global_position, Node, NodeTree, PropValue};
use pite_render::{BlendMode, DrawSpriteCmd, RenderLayer, Renderer2D};

#[derive(Clone, Debug)]
pub(crate) struct Particle {
    pub(crate) pos: (f64, f64),
    pub(crate) vel: (f64, f64),
    pub(crate) age: f64,
    pub(crate) max_age: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct EmitterState {
    pub(crate) particles: Vec<Particle>,
    pub(crate) spawn_accum: f64,
    pub(crate) rng: u64,
    pub(crate) finished_one_shot: bool,
}

impl EmitterState {
    fn new(id: &str) -> Self {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in id.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        if h == 0 {
            h = 0x9e37_79b9_7f4a_7c15;
        }
        Self {
            particles: Vec::new(),
            spawn_accum: 0.0,
            rng: h,
            finished_one_shot: false,
        }
    }

    fn next_f64(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

#[derive(Default)]
pub(crate) struct ParticleManager {
    pub(crate) emitters: HashMap<String, EmitterState>,
}

impl ParticleManager {
    pub(crate) fn step(&mut self, tree: &NodeTree, dt: f64) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        let mut active_ids = Vec::new();
        for node in tree.iter() {
            if node.type_name != "CPUParticles2D" {
                continue;
            }
            let id = node.id.as_str().to_string();
            active_ids.push(id.clone());
            let state = self
                .emitters
                .entry(id.clone())
                .or_insert_with(|| EmitterState::new(&id));
            step_emitter(state, node, global_position(tree, &node.id), dt);
        }
        self.emitters.retain(|k, _| active_ids.contains(k));
    }

    pub(crate) fn draw(
        &self,
        r: &mut dyn Renderer2D,
        tree: &NodeTree,
        resolve_tex: &dyn Fn(&str) -> String,
        layer: RenderLayer,
    ) -> anyhow::Result<()> {
        for node in tree.iter() {
            if node.type_name != "CPUParticles2D" {
                continue;
            }
            if matches!(node.props.get("visible"), Some(PropValue::Bool(false))) {
                continue;
            }
            let Some(state) = self.emitters.get(node.id.as_str()) else {
                continue;
            };
            let z_index = node.props.get_i64("z_index").unwrap_or(0) as i32;
            let scale_start = node.props.get_f64("scale_start").unwrap_or(4.0).max(0.0);
            let scale_end = node.props.get_f64("scale_end").unwrap_or(1.0).max(0.0);
            let c0 = node
                .props
                .get("color_start")
                .and_then(PropValue::as_color)
                .map_or([255, 255, 255, 255], |c| [c.r, c.g, c.b, c.a]);
            let c1 = node
                .props
                .get("color_end")
                .and_then(PropValue::as_color)
                .map_or([255, 255, 255, 0], |c| [c.r, c.g, c.b, c.a]);
            let blend_mode = match node.props.get_str("blend_mode") {
                Some("additive") => BlendMode::Additive,
                Some("multiply") => BlendMode::Multiply,
                Some("screen") => BlendMode::Screen,
                _ => BlendMode::Normal,
            };
            let tex = node
                .props
                .get_str("texture")
                .filter(|s| !s.is_empty())
                .map(resolve_tex)
                .unwrap_or_else(|| "__white__".to_string());

            for p in &state.particles {
                let t = (p.age / p.max_age.max(0.001)).clamp(0.0, 1.0);
                let sz = (scale_start + (scale_end - scale_start) * t).max(0.5) as f32;
                let color = [
                    lerp_u8(c0[0], c1[0], t),
                    lerp_u8(c0[1], c1[1], t),
                    lerp_u8(c0[2], c1[2], t),
                    lerp_u8(c0[3], c1[3], t),
                ];
                let mut cmd = DrawSpriteCmd::new(&tex, p.pos);
                cmd.size_px = Some((sz, sz));
                cmd.z_index = z_index;
                cmd.color = color;
                cmd.blend_mode = blend_mode;
                cmd.layer = layer;
                r.submit_sprite(cmd)?;
            }
        }
        Ok(())
    }
}

fn step_emitter(state: &mut EmitterState, node: &Node, origin: (f64, f64), dt: f64) {
    let emitting = node.props.get_bool("emitting").unwrap_or(true);
    let amount = node.props.get_i64("amount").unwrap_or(16).clamp(1, 2048) as usize;
    let lifetime = node.props.get_f64("lifetime").unwrap_or(1.0).max(0.05);
    let one_shot = node.props.get_bool("one_shot").unwrap_or(false);
    let explosiveness = node
        .props
        .get_f64("explosiveness")
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let gravity = node.props.get_vec2("gravity").unwrap_or((0.0, 200.0));

    for p in &mut state.particles {
        p.age += dt;
        p.vel.0 += gravity.0 * dt;
        p.vel.1 += gravity.1 * dt;
        p.pos.0 += p.vel.0 * dt;
        p.pos.1 += p.vel.1 * dt;
    }
    state.particles.retain(|p| p.age < p.max_age);

    if !emitting {
        state.finished_one_shot = false;
        return;
    }
    if one_shot && state.finished_one_shot {
        return;
    }

    let spawn_count = if explosiveness > 0.99 || (one_shot && state.particles.is_empty()) {
        let want = amount.saturating_sub(state.particles.len());
        if one_shot {
            state.finished_one_shot = true;
        }
        want
    } else {
        let rate = amount as f64 / lifetime;
        state.spawn_accum += rate * dt;
        let count = state.spawn_accum.floor() as usize;
        state.spawn_accum -= count as f64;
        count.min(amount.saturating_sub(state.particles.len()))
    };

    let shape = node.props.get_str("emission_shape").unwrap_or("point");
    let radius = node.props.get_f64("emission_radius").unwrap_or(16.0);
    let extents = node
        .props
        .get_vec2("emission_extents")
        .unwrap_or((16.0, 16.0));
    let dir = node.props.get_vec2("direction").unwrap_or((0.0, -1.0));
    let base_angle = dir.1.atan2(dir.0);
    let spread_rad = node
        .props
        .get_f64("spread_deg")
        .unwrap_or(45.0)
        .to_radians();
    let speed = node.props.get_f64("initial_velocity").unwrap_or(80.0);

    for _ in 0..spawn_count {
        let offset = match shape {
            "box" => (
                (state.next_f64() * 2.0 - 1.0) * extents.0,
                (state.next_f64() * 2.0 - 1.0) * extents.1,
            ),
            "circle" => {
                let a = state.next_f64() * std::f64::consts::TAU;
                let r = state.next_f64().sqrt() * radius;
                (a.cos() * r, a.sin() * r)
            }
            _ => (0.0, 0.0),
        };
        let angle = base_angle + (state.next_f64() * 2.0 - 1.0) * spread_rad;
        let spd = speed * (0.8 + 0.4 * state.next_f64());
        state.particles.push(Particle {
            pos: (origin.0 + offset.0, origin.1 + offset.1),
            vel: (angle.cos() * spd, angle.sin() * spd),
            age: 0.0,
            max_age: lifetime,
        });
    }
}

fn lerp_u8(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 + (b as f64 - a as f64) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use pite_core::NodeDesc;

    #[test]
    fn cpu_particles_step_deterministically_and_respect_one_shot() {
        let mut tree = NodeTree::new();
        tree.insert(NodeDesc {
            id: "root".into(),
            type_name: "Node2D".to_string(),
            name: "Root".to_string(),
            parent: None,
            props: Default::default(),
            script: None,
        })
        .unwrap();
        let mut props = pite_core::Props::default();
        props.insert("amount", PropValue::Int(8));
        props.insert("lifetime", PropValue::Num(0.5));
        props.insert("one_shot", PropValue::Bool(true));
        tree.insert(NodeDesc {
            id: "burst".into(),
            type_name: "CPUParticles2D".to_string(),
            name: "Burst".to_string(),
            parent: Some("root".into()),
            props,
            script: None,
        })
        .unwrap();

        let mut mgr = ParticleManager::default();
        mgr.step(&tree, 1.0 / 60.0);
        assert_eq!(mgr.emitters["burst"].particles.len(), 8);
        // After lifetime expires, one-shot must not respawn.
        for _ in 0..40 {
            mgr.step(&tree, 1.0 / 60.0);
        }
        assert_eq!(mgr.emitters["burst"].particles.len(), 0);
    }
}
