// SPDX-License-Identifier: MIT OR Apache-2.0
use pite_core::NodeId;
use rapier2d::prelude::*;

use crate::shape::ShapeConfig;

use super::{ColliderProps, CollisionData, PhysicsWorld};

impl PhysicsWorld {
    pub fn add_static_body(&mut self, id: NodeId, position: (f32, f32), rotation: f32) {
        self.remove_node(&id);
        let rb = RigidBodyBuilder::fixed()
            .translation(Vector::new(position.0, position.1))
            .rotation(rotation)
            .build();
        let handle = self.rigid_body_set.insert(rb);
        self.node_to_body.insert(id.clone(), handle);
        self.body_to_node.insert(handle, id.clone());
        self.static_nodes.insert(id);
    }

    /// Add a CharacterBody2D (kinematic position-based) to the physics world.
    pub fn add_character_body(&mut self, id: NodeId, position: (f32, f32), rotation: f32) {
        self.remove_node(&id);
        let rb = RigidBodyBuilder::kinematic_position_based()
            .translation(Vector::new(position.0, position.1))
            .rotation(rotation)
            .build();
        let handle = self.rigid_body_set.insert(rb);
        self.node_to_body.insert(id.clone(), handle);
        self.body_to_node.insert(handle, id.clone());
        self.character_nodes.insert(id);
    }

    /// Add a RigidBody2D (dynamic) to the physics world.
    pub fn add_rigid_body(
        &mut self,
        id: NodeId,
        position: (f32, f32),
        rotation: f32,
        mass: f32,
        gravity_scale: f32,
        lock_rotation: bool,
    ) {
        self.remove_node(&id);
        let mut builder = RigidBodyBuilder::dynamic()
            .translation(Vector::new(position.0, position.1))
            .rotation(rotation)
            .gravity_scale(gravity_scale)
            .additional_mass(mass.max(0.001));
        if lock_rotation {
            builder = builder.lock_rotations();
        }
        let handle = self.rigid_body_set.insert(builder.build());
        self.node_to_body.insert(id.clone(), handle);
        self.body_to_node.insert(handle, id.clone());
        self.rigid_nodes.insert(id);
    }

    /// Add an Area2D to the physics world.
    pub fn add_area(&mut self, id: NodeId, position: (f32, f32), rotation: f32) {
        self.remove_node(&id);
        let rb = RigidBodyBuilder::fixed()
            .translation(Vector::new(position.0, position.1))
            .rotation(rotation)
            .build();
        let handle = self.rigid_body_set.insert(rb);
        self.node_to_body.insert(id.clone(), handle);
        self.body_to_node.insert(handle, id.clone());
        self.area_nodes.insert(id);
    }

    /// Attach a CollisionShape2D collider to a parent body or area.
    pub fn attach_shape(
        &mut self,
        body_id: &NodeId,
        shape_node_id: NodeId,
        config: ShapeConfig,
        collision: &CollisionData,
        props: ColliderProps,
    ) {
        if let Some(old_handle) = self.node_to_collider.remove(&shape_node_id) {
            self.collider_to_node.remove(&old_handle);
            self.collider_to_body.remove(&old_handle);
            self.collider_set.remove(
                old_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
        }
        if let Some(&body_handle) = self.node_to_body.get(body_id) {
            let shared_shape = config.to_shared_shape();
            let mut collider_builder = ColliderBuilder::new(shared_shape)
                .translation(Vector::new(props.offset.0, props.offset.1))
                .rotation(props.rotation)
                .friction(props.friction)
                .restitution(props.restitution)
                .active_events(ActiveEvents::COLLISION_EVENTS)
                .active_collision_types(ActiveCollisionTypes::all());

            if props.is_sensor || self.area_nodes.contains(body_id) {
                collider_builder = collider_builder.sensor(true);
            }

            // Set collision filter groups
            let memberships = Group::from_bits_truncate(collision.layer);
            let filter = Group::from_bits_truncate(collision.mask);
            collider_builder = collider_builder.collision_groups(InteractionGroups::new(
                memberships,
                filter,
                InteractionTestMode::And,
            ));

            let collider = collider_builder.build();
            let collider_handle = self.collider_set.insert_with_parent(
                collider,
                body_handle,
                &mut self.rigid_body_set,
            );

            if let Some(c) = self.collider_set.get(collider_handle) {
                let aabb =
                    c.compute_broad_phase_aabb(&self.integration_parameters, &self.rigid_body_set);
                self.broad_phase
                    .set_aabb(&self.integration_parameters, collider_handle, aabb);
            }

            self.node_to_collider
                .insert(shape_node_id.clone(), collider_handle);
            self.collider_to_node
                .insert(collider_handle, shape_node_id.clone());
            self.collider_to_body
                .insert(collider_handle, body_id.clone());
            self.shape_configs.insert(
                shape_node_id,
                (config, Vector::new(props.offset.0, props.offset.1)),
            );
        }
    }

    /// Add static merged colliders for a TileMap2D layer.
    pub fn add_tilemap_colliders(
        &mut self,
        tilemap_node_id: &NodeId,
        layer_idx: usize,
        origin: (f32, f32),
        tile_size: (f32, f32),
        solid_cells: &[(i32, i32)],
        collision: CollisionData,
    ) {
        let merged = crate::tilemap::merge_tile_cells(solid_cells);
        if merged.is_empty() {
            return;
        }

        let layer_body_id = NodeId::from(format!("{tilemap_node_id}_layer_{layer_idx}"));
        self.add_static_body(layer_body_id.clone(), origin, 0.0);

        for (i, rect) in merged.into_iter().enumerate() {
            let shape_id = NodeId::from(format!("{layer_body_id}_rect_{i}"));
            let w_world = rect.width as f32 * tile_size.0;
            let h_world = rect.height as f32 * tile_size.1;
            let offset_x = (rect.col as f32 + rect.width as f32 * 0.5) * tile_size.0;
            let offset_y = (rect.row as f32 + rect.height as f32 * 0.5) * tile_size.1;

            self.attach_shape(
                &layer_body_id,
                shape_id,
                ShapeConfig::Box {
                    width: w_world,
                    height: h_world,
                },
                &collision,
                ColliderProps {
                    offset: (offset_x, offset_y),
                    ..Default::default()
                },
            );
        }
    }

    /// Remove a node (body or shape) from the physics world.
    pub fn remove_node(&mut self, id: &NodeId) {
        if let Some(body_handle) = self.node_to_body.remove(id) {
            self.body_to_node.remove(&body_handle);
            self.area_nodes.remove(id);
            self.character_nodes.remove(id);
            self.rigid_nodes.remove(id);
            self.static_nodes.remove(id);
            self.rigid_body_set.remove(
                body_handle,
                &mut self.island_manager,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                &mut self.soft_body_set,
                true,
            );
        }
        if let Some(collider_handle) = self.node_to_collider.remove(id) {
            self.collider_to_node.remove(&collider_handle);
            self.collider_to_body.remove(&collider_handle);
            self.shape_configs.remove(id);
            self.collider_set.remove(
                collider_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
        }
    }
}
