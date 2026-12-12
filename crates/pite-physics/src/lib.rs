// SPDX-License-Identifier: MIT OR Apache-2.0
//! Simulates 2D rigid bodies, kinematic characters, and spatial collision queries.

pub mod body;
pub mod character;
pub mod query;
pub mod shape;
pub mod tilemap;
pub mod world;

pub use body::BodyKind;
pub use character::CharacterMoveResult;
pub use query::RaycastHit;
pub use shape::ShapeConfig;
pub use tilemap::{merge_tile_cells, MergedTileRect};
pub use world::{PhysicsEvent, PhysicsWorld};
