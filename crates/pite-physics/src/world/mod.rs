// SPDX-License-Identifier: MIT OR Apache-2.0
mod bodies;
#[cfg(test)]
mod tests;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use pite_core::NodeId;
use rapier2d::control::{CharacterLength, KinematicCharacterController};
use rapier2d::dynamics::{CCDSolver, SoftBodyTearEvent};
use rapier2d::prelude::*;

use crate::character::CharacterMoveResult;
use crate::query::RaycastHit;
use crate::shape::ShapeConfig;

/// Physics events dispatched when bodies enter or exit trigger areas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhysicsEvent {
    /// A physics body entered an Area2D trigger zone.
    BodyEntered { area_id: NodeId, body_id: NodeId },
    /// A physics body exited an Area2D trigger zone.
    BodyExited { area_id: NodeId, body_id: NodeId },
    /// An Area2D overlapped with another Area2D trigger zone.
    AreaEntered {
        area_id: NodeId,
        other_area_id: NodeId,
    },
    /// An Area2D stopped overlapping with another Area2D trigger zone.
    AreaExited {
        area_id: NodeId,
        other_area_id: NodeId,
    },
}

#[derive(Default)]
struct PhysicsEventCollector {
    events: Mutex<Vec<CollisionEvent>>,
}

impl EventHandler for PhysicsEventCollector {
    fn handle_collision_event(
        &self,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        event: CollisionEvent,
        _: Option<&ContactPair>,
    ) {
        if let Ok(mut lock) = self.events.lock() {
            lock.push(event);
        }
    }

    fn handle_contact_force_event(
        &self,
        _dt: Real,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        _contact_pair: &ContactPair,
        _total_force_magnitude: Real,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _soft_bodies: &SoftBodySet, _event: &SoftBodyTearEvent) {}
}

/// 2D physics simulation world managing Rapier rigid bodies, colliders, and collision events.
pub struct PhysicsWorld {
    /// Global gravity vector applied to dynamic rigid bodies (pixels per second squared).
    pub gravity: Vector,
    integration_parameters: IntegrationParameters,
    physics_pipeline: PhysicsPipeline,
    island_manager: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    pub(super) rigid_body_set: RigidBodySet,
    pub(super) collider_set: ColliderSet,
    impulse_joint_set: ImpulseJointSet,
    multibody_joint_set: MultibodyJointSet,
    soft_body_set: SoftBodySet,
    ccd_solver: CCDSolver,
    character_controller: KinematicCharacterController,
    event_collector: PhysicsEventCollector,

    // Node <-> Handle mappings
    pub(super) node_to_body: HashMap<NodeId, RigidBodyHandle>,
    pub(super) body_to_node: HashMap<RigidBodyHandle, NodeId>,
    node_to_collider: HashMap<NodeId, ColliderHandle>,
    pub(super) collider_to_node: HashMap<ColliderHandle, NodeId>,
    collider_to_body: HashMap<ColliderHandle, NodeId>,

    // Shape configs and offsets
    shape_configs: HashMap<NodeId, (ShapeConfig, Vector)>,

    // Body kinds & tags
    pub(super) area_nodes: HashSet<NodeId>,
    pub(super) character_nodes: HashSet<NodeId>,
    pub(super) rigid_nodes: HashSet<NodeId>,
    static_nodes: HashSet<NodeId>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

pub struct CollisionData {
    pub layer: u32,
    pub mask: u32,
}

impl Default for CollisionData {
    fn default() -> Self {
        Self { layer: 1, mask: 1 }
    }
}

pub struct ColliderProps {
    pub offset: (f32, f32),
    pub rotation: f32,
    pub is_sensor: bool,
    pub friction: f32,
    pub restitution: f32,
}

impl Default for ColliderProps {
    fn default() -> Self {
        Self {
            offset: (0.0, 0.0),
            rotation: 0.0,
            is_sensor: false,
            friction: 0.0,
            restitution: 0.0,
        }
    }
}

impl PhysicsWorld {
    /// Return `true` when the physics world contains no rigid bodies or colliders.
    pub fn is_empty(&self) -> bool {
        self.rigid_body_set.is_empty() && self.collider_set.is_empty()
    }

    /// Creates a new 2D physics world initialized with 60 Hz fixed timestep and downward gravity.
    pub fn new() -> Self {
        let character_controller = KinematicCharacterController {
            up: Vector::new(0.0, -1.0), // Standard 2D coordinate system: -Y is up
            offset: CharacterLength::Absolute(0.01),
            slide: true,
            ..Default::default()
        };

        let integration_parameters = IntegrationParameters {
            dt: 1.0 / 60.0,
            ..Default::default()
        };

        Self {
            gravity: Vector::new(0.0, 980.0), // 980 pixels/sec^2
            integration_parameters,
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            ccd_solver: CCDSolver::new(),
            character_controller,
            event_collector: PhysicsEventCollector::default(),

            node_to_body: HashMap::new(),
            body_to_node: HashMap::new(),
            node_to_collider: HashMap::new(),
            collider_to_node: HashMap::new(),
            collider_to_body: HashMap::new(),

            shape_configs: HashMap::new(),

            area_nodes: HashSet::new(),
            character_nodes: HashSet::new(),
            rigid_nodes: HashSet::new(),
            static_nodes: HashSet::new(),
        }
    }

    /// Add a StaticBody2D to the physics world.
    /// Step the simulation by the fixed timestep.
    pub fn step(&mut self) {
        let physics_hooks = ();
        self.physics_pipeline.step(
            self.gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.soft_body_set,
            &mut self.ccd_solver,
            &physics_hooks,
            &self.event_collector,
        );
    }

    /// Execute `move_and_slide` for a `CharacterBody2D`.
    pub fn move_and_slide(
        &mut self,
        character_id: &NodeId,
        desired_velocity: (f32, f32),
        dt: f32,
        up_direction: (f32, f32),
    ) -> CharacterMoveResult {
        let Some(&body_handle) = self.node_to_body.get(character_id) else {
            return CharacterMoveResult::default();
        };

        let (rb_pos, first_collider) = match self.rigid_body_set.get(body_handle) {
            Some(b) => {
                let t = b.translation();
                let c = b.colliders().first().copied();
                (t, c)
            }
            None => return CharacterMoveResult::default(),
        };

        let Some(collider_handle) = first_collider else {
            // No colliders attached: simply move without collision
            let movement = (desired_velocity.0 * dt, desired_velocity.1 * dt);
            if let Some(b) = self.rigid_body_set.get_mut(body_handle) {
                b.set_translation(
                    Vector::new(rb_pos.x + movement.0, rb_pos.y + movement.1),
                    true,
                );
            }
            return CharacterMoveResult {
                movement,
                velocity: desired_velocity,
                is_on_floor: false,
                is_on_wall: false,
                is_on_ceiling: false,
            };
        };

        let collider = match self.collider_set.get(collider_handle) {
            Some(c) => c,
            None => return CharacterMoveResult::default(),
        };

        let shape = collider.shape();
        let current_pos = collider.position();
        let desired_translation = Vector::new(desired_velocity.0 * dt, desired_velocity.1 * dt);

        let up_vec = Vector::new(up_direction.0, up_direction.1);
        let up = if up_vec.length() > 0.0001 {
            up_vec.normalize()
        } else {
            Vector::new(0.0, -1.0)
        };
        self.character_controller.up = up;

        let filter = QueryFilter::default()
            .exclude_rigid_body(body_handle)
            .exclude_sensors();

        for (handle, collider) in self.collider_set.iter() {
            let aabb = collider
                .compute_broad_phase_aabb(&self.integration_parameters, &self.rigid_body_set);
            self.broad_phase
                .set_aabb(&self.integration_parameters, handle, aabb);
        }

        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );

        let mut is_on_floor = false;
        let mut is_on_wall = false;
        let mut is_on_ceiling = false;

        let movement = self.character_controller.move_shape(
            dt,
            &query_pipeline,
            shape,
            current_pos,
            desired_translation,
            |collision| {
                let normal = collision.hit.normal1;
                let dot = normal.dot(up);
                if dot > 0.7 {
                    is_on_floor = true;
                } else if dot < -0.7 {
                    is_on_ceiling = true;
                } else {
                    is_on_wall = true;
                }
            },
        );

        if movement.grounded {
            is_on_floor = true;
        }

        // Apply effective translation to character rigid body
        let actual_translation = movement.translation;
        let new_pos = Vector::new(
            rb_pos.x + actual_translation.x,
            rb_pos.y + actual_translation.y,
        );
        if let Some(b) = self.rigid_body_set.get_mut(body_handle) {
            b.set_translation(new_pos, true);
        }

        let effective_vel = if dt > 0.0 {
            (actual_translation.x / dt, actual_translation.y / dt)
        } else {
            desired_velocity
        };

        CharacterMoveResult {
            movement: (actual_translation.x, actual_translation.y),
            velocity: effective_vel,
            is_on_floor,
            is_on_wall,
            is_on_ceiling,
        }
    }

    /// Apply an impulse to a RigidBody2D.
    pub fn apply_impulse(&mut self, id: &NodeId, impulse: (f32, f32)) {
        if let Some(&body_handle) = self.node_to_body.get(id) {
            if let Some(body) = self.rigid_body_set.get_mut(body_handle) {
                body.apply_impulse(Vector::new(impulse.0, impulse.1), true);
            }
        }
    }

    /// Apply a continuous force to a RigidBody2D.
    pub fn apply_force(&mut self, id: &NodeId, force: (f32, f32)) {
        if let Some(&body_handle) = self.node_to_body.get(id) {
            if let Some(body) = self.rigid_body_set.get_mut(body_handle) {
                body.add_force(Vector::new(force.0, force.1), true);
            }
        }
    }

    pub fn is_rigid_body(&self, id: &NodeId) -> bool {
        self.rigid_nodes.contains(id)
    }

    /// Retrieve the current global position of a body.
    pub fn get_body_position(&self, id: &NodeId) -> Option<(f64, f64)> {
        let handle = self.node_to_body.get(id)?;
        let body = self.rigid_body_set.get(*handle)?;
        let t = body.translation();
        Some((t.x as f64, t.y as f64))
    }

    /// Set the position of a body.
    pub fn set_body_position(&mut self, id: &NodeId, pos: (f64, f64)) {
        if let Some(&handle) = self.node_to_body.get(id) {
            if let Some(body) = self.rigid_body_set.get_mut(handle) {
                body.set_translation(Vector::new(pos.0 as f32, pos.1 as f32), true);
            }
        }
    }

    /// Retrieve the current rotation of a body.
    pub fn get_body_rotation(&self, id: &NodeId) -> Option<f64> {
        let handle = self.node_to_body.get(id)?;
        let body = self.rigid_body_set.get(*handle)?;
        Some(body.rotation().angle() as f64)
    }

    /// Perform a 2D raycast query.
    pub fn raycast(&self, from: (f32, f32), to: (f32, f32), mask: u32) -> Option<RaycastHit> {
        let ray_origin = Vector::new(from.0, from.1);
        let dir = Vector::new(to.0 - from.0, to.1 - from.1);
        let max_toi = dir.length();
        if max_toi <= 0.0001 {
            return None;
        }
        let ray_dir = dir / max_toi;
        let ray = Ray::new(ray_origin, ray_dir);

        let groups = InteractionGroups::new(
            Group::all(),
            Group::from_bits_truncate(mask),
            InteractionTestMode::And,
        );
        let filter = QueryFilter::default().groups(groups);

        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );

        let (handle, intersection) = query_pipeline.cast_ray_and_get_normal(&ray, max_toi, true)?;

        let collider_node = self.collider_to_node.get(&handle)?.clone();
        let body_node = self.collider_to_body.get(&handle).cloned();
        let hit_point = ray.point_at(intersection.time_of_impact);
        let normal = intersection.normal;

        Some(RaycastHit {
            point: (hit_point.x, hit_point.y),
            normal: (normal.x, normal.y),
            distance: intersection.time_of_impact,
            collider_node,
            body_node,
        })
    }

    /// Drain queued collision events (body/area enter and exit).
    pub fn drain_events(&mut self) -> Vec<PhysicsEvent> {
        let mut raw_events = Vec::new();
        if let Ok(mut lock) = self.event_collector.events.lock() {
            raw_events.append(&mut *lock);
        }

        let mut events = Vec::new();
        for ev in raw_events {
            match ev {
                CollisionEvent::Started(h1, h2, _flags) => {
                    self.resolve_collision_pair(h1, h2, true, &mut events);
                }
                CollisionEvent::Stopped(h1, h2, _flags) => {
                    self.resolve_collision_pair(h1, h2, false, &mut events);
                }
            }
        }
        events
    }

    fn resolve_collision_pair(
        &self,
        h1: ColliderHandle,
        h2: ColliderHandle,
        started: bool,
        out: &mut Vec<PhysicsEvent>,
    ) {
        let b1 = self.collider_to_body.get(&h1);
        let b2 = self.collider_to_body.get(&h2);
        let Some(node1) = b1 else { return };
        let Some(node2) = b2 else { return };

        let is_area1 = self.area_nodes.contains(node1);
        let is_area2 = self.area_nodes.contains(node2);

        if is_area1 && is_area2 {
            if started {
                out.push(PhysicsEvent::AreaEntered {
                    area_id: node1.clone(),
                    other_area_id: node2.clone(),
                });
                out.push(PhysicsEvent::AreaEntered {
                    area_id: node2.clone(),
                    other_area_id: node1.clone(),
                });
            } else {
                out.push(PhysicsEvent::AreaExited {
                    area_id: node1.clone(),
                    other_area_id: node2.clone(),
                });
                out.push(PhysicsEvent::AreaExited {
                    area_id: node2.clone(),
                    other_area_id: node1.clone(),
                });
            }
        } else if is_area1 && !is_area2 {
            if started {
                out.push(PhysicsEvent::BodyEntered {
                    area_id: node1.clone(),
                    body_id: node2.clone(),
                });
            } else {
                out.push(PhysicsEvent::BodyExited {
                    area_id: node1.clone(),
                    body_id: node2.clone(),
                });
            }
        } else if !is_area1 && is_area2 {
            if started {
                out.push(PhysicsEvent::BodyEntered {
                    area_id: node2.clone(),
                    body_id: node1.clone(),
                });
            } else {
                out.push(PhysicsEvent::BodyExited {
                    area_id: node2.clone(),
                    body_id: node1.clone(),
                });
            }
        }
    }
}
