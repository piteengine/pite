// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::shape::ShapeConfig;

#[test]
fn test_character_moves_and_hits_floor() {
    let mut world = PhysicsWorld::new();

    // Floor at y = 100, box 200 x 20
    let floor_id = NodeId::from("Floor");
    world.add_static_body(floor_id.clone(), (0.0, 100.0), 0.0);
    world.attach_shape(
        &floor_id,
        NodeId::from("FloorShape"),
        ShapeConfig::Box {
            width: 200.0,
            height: 20.0,
        },
        &CollisionData::default(),
        ColliderProps {
            friction: 0.5,
            ..Default::default()
        },
    );

    // Character starting at y = 70 with a box 20 x 20 (bottom at y = 80)
    let player_id = NodeId::from("Player");
    world.add_character_body(player_id.clone(), (0.0, 70.0), 0.0);
    world.attach_shape(
        &player_id,
        NodeId::from("PlayerShape"),
        ShapeConfig::Box {
            width: 20.0,
            height: 20.0,
        },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    // Move downward by 50 units (trying to reach y = 120, but floor top is at 90)
    let res = world.move_and_slide(&player_id, (0.0, 50.0), 1.0, (0.0, -1.0));
    assert!(res.is_on_floor);
    let pos = world.get_body_position(&player_id).unwrap();
    // Should have stopped around y = 80 (since player half-height = 10, floor top = 90)
    assert!((pos.1 - 80.0).abs() < 1.0, "Expected y ~ 80, got {}", pos.1);
}

#[test]
fn test_rigidbody_falls_under_gravity() {
    let mut world = PhysicsWorld::new();
    let crate_id = NodeId::from("Crate");
    world.add_rigid_body(crate_id.clone(), (0.0, 0.0), 0.0, 1.0, 1.0, false);
    world.attach_shape(
        &crate_id,
        NodeId::from("CrateShape"),
        ShapeConfig::Box {
            width: 10.0,
            height: 10.0,
        },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    // Step for 10 frames (1/60s each)
    for _ in 0..10 {
        world.step();
    }

    let pos = world.get_body_position(&crate_id).unwrap();
    assert!(pos.1 > 0.0, "RigidBody should have fallen under gravity");
}

#[test]
fn test_area2d_signals_on_overlap() {
    let mut world = PhysicsWorld::new();

    let area_id = NodeId::from("Coin");
    world.add_area(area_id.clone(), (0.0, 0.0), 0.0);
    world.attach_shape(
        &area_id,
        NodeId::from("CoinShape"),
        ShapeConfig::Circle { radius: 20.0 },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    let body_id = NodeId::from("Ball");
    world.add_rigid_body(body_id.clone(), (0.0, 0.0), 0.0, 1.0, 0.0, false);
    world.attach_shape(
        &body_id,
        NodeId::from("BallShape"),
        ShapeConfig::Circle { radius: 10.0 },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    world.step();
    let events = world.drain_events();
    assert!(
        events.contains(&PhysicsEvent::BodyEntered {
            area_id: area_id.clone(),
            body_id: body_id.clone()
        }),
        "Expected BodyEntered event for area and body"
    );
}

#[test]
fn test_character_triggers_area() {
    let mut world = PhysicsWorld::new();
    let area_id = NodeId::from("Area");
    world.add_area(area_id.clone(), (0.0, 20.0), 0.0);
    world.attach_shape(
        &area_id,
        NodeId::from("AreaShape"),
        ShapeConfig::Box {
            width: 50.0,
            height: 50.0,
        },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    let char_id = NodeId::from("Char");
    world.add_character_body(char_id.clone(), (0.0, 0.0), 0.0);
    world.attach_shape(
        &char_id,
        NodeId::from("CharShape"),
        ShapeConfig::Box {
            width: 20.0,
            height: 20.0,
        },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    world.move_and_slide(&char_id, (0.0, 200.0), 1.0 / 60.0, (0.0, -1.0));
    world.step();
    let events = world.drain_events();
    println!("Events: {events:?}");
    assert!(!events.is_empty());
}

#[test]
fn test_raycast_detects_solid() {
    let mut world = PhysicsWorld::new();

    let wall_id = NodeId::from("Wall");
    world.add_static_body(wall_id.clone(), (100.0, 0.0), 0.0);
    world.attach_shape(
        &wall_id,
        NodeId::from("WallShape"),
        ShapeConfig::Box {
            width: 20.0,
            height: 100.0,
        },
        &CollisionData::default(),
        ColliderProps::default(),
    );

    world.step(); // update query pipeline

    // Cast ray from (0, 0) to (200, 0)
    let hit = world
        .raycast((0.0, 0.0), (200.0, 0.0), 1)
        .expect("ray should hit wall");
    assert_eq!(hit.collider_node, NodeId::from("WallShape"));
    assert_eq!(hit.body_node, Some(wall_id));
    // Wall left face is at x = 90
    assert!((hit.point.0 - 90.0).abs() < 1.0);
    assert_eq!(hit.normal, (-1.0, 0.0));

    // Cast ray with non-matching mask
    let miss = world.raycast((0.0, 0.0), (200.0, 0.0), 2);
    assert!(miss.is_none());
}
