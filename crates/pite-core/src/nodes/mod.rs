// SPDX-License-Identifier: MIT OR Apache-2.0
//! One file per node type. Each module owns its `SCHEMA` and `PROPS`.
//!
//! Abstract classes (`Control`, `CollisionObject2D`, `PhysicsBody2D`) exist
//! so subclasses inherit shared props without redeclaring them; the engine
//! still registers them (for compatibility with existing scenes), but the
//! editor's add-node menu filters them out.

pub mod animated_sprite2d;
pub mod animation_player;
pub mod area2d;
pub mod button;
pub mod camera2d;
pub mod canvas_layer;
pub mod center_container;
pub mod character_body2d;
pub mod collision_object2d;
pub mod collision_shape2d;
pub mod container;
pub mod control;
pub mod cpu_particles2d;
pub mod directional_light2d;
pub mod grid_container;
pub mod hbox_container;
pub mod hflow_container;
pub mod label;
pub mod light_occluder2d;
pub mod margin_container;
pub mod node;
pub mod node2d;
pub mod parallax2d;
pub mod physics_body2d;
pub mod point_light2d;
pub mod rigid_body2d;
pub mod scroll_container;
pub mod sprite2d;
pub mod sprite_stack2d;
pub mod static_body2d;
pub mod tilemap;
pub mod timer;
pub mod vbox_container;
pub mod vflow_container;
pub mod world_environment2d;

use crate::schema::NodeTypeSchema;

/// Every node schema, concrete and abstract, in a stable order.
/// `pite-core::schema::NODE_SCHEMAS` re-exports this.
pub static ALL_NODES: &[&NodeTypeSchema] = &[
    &animated_sprite2d::SCHEMA,
    &animation_player::SCHEMA,
    &area2d::SCHEMA,
    &button::SCHEMA,
    &camera2d::SCHEMA,
    &canvas_layer::SCHEMA,
    &center_container::SCHEMA,
    &character_body2d::SCHEMA,
    &collision_object2d::SCHEMA,
    &collision_shape2d::SCHEMA,
    &container::SCHEMA,
    &control::SCHEMA,
    &cpu_particles2d::SCHEMA,
    &directional_light2d::SCHEMA,
    &grid_container::SCHEMA,
    &hbox_container::SCHEMA,
    &hflow_container::SCHEMA,
    &label::SCHEMA,
    &light_occluder2d::SCHEMA,
    &margin_container::SCHEMA,
    &node::SCHEMA,
    &node2d::SCHEMA,
    &parallax2d::SCHEMA,
    &physics_body2d::SCHEMA,
    &point_light2d::SCHEMA,
    &rigid_body2d::SCHEMA,
    &scroll_container::SCHEMA,
    &sprite2d::SCHEMA,
    &sprite_stack2d::SCHEMA,
    &static_body2d::SCHEMA,
    &tilemap::SCHEMA,
    &timer::SCHEMA,
    &vbox_container::SCHEMA,
    &vflow_container::SCHEMA,
    &world_environment2d::SCHEMA,
];
