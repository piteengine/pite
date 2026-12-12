// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::{
    AnimationClip, Interpolation, LoopMode, MethodKeyframe, PropertyKeyframe, Track, UpdateMode,
};

fn num_clip(length: f64, loop_mode: LoopMode, start: f64, end: f64) -> AnimationClip {
    AnimationClip {
        duration: length,
        loop_mode,
        fps: 60.0,
        tracks: vec![Track::Property {
            target: TrackTarget::parse("Sprite", "position.x"),
            interpolation: Interpolation::Linear,
            update_mode: UpdateMode::Continuous,
            keyframes: vec![
                PropertyKeyframe {
                    time: 0.0,
                    value: AnimatedValue::Num(start),
                },
                PropertyKeyframe {
                    time: length,
                    value: AnimatedValue::Num(end),
                },
            ],
        }],
    }
}

#[test]
fn loop_mode_none_emits_finished_and_advances_queue() {
    let mut lib = AnimationLibrary::default();
    lib.clips.insert(
        "intro".to_string(),
        num_clip(1.0, LoopMode::None, 0.0, 10.0),
    );
    lib.clips.insert(
        "idle".to_string(),
        num_clip(2.0, LoopMode::Loop, 10.0, 20.0),
    );

    let mut player = AnimationPlayerState::new();
    let events = player.play(&lib, Some("intro"), -1.0, 1.0, false);
    assert_eq!(events, vec![PlayerEvent::Started("intro".to_string())]);
    player.queue("idle");

    let out1 = player.step(&lib, 0.5);
    assert!(out1.events.is_empty());
    assert!((player.position() - 0.5).abs() < 1e-9);

    let out2 = player.step(&lib, 0.6);
    assert_eq!(
        out2.events,
        vec![
            PlayerEvent::Finished("intro".to_string()),
            PlayerEvent::Changed {
                old: "intro".to_string(),
                new: "idle".to_string(),
            },
            PlayerEvent::Started("idle".to_string()),
        ]
    );
    assert_eq!(player.current_animation(), "idle");
    assert!(player.is_playing());
}

#[test]
fn loop_mode_loop_wraps_and_fires_method_at_zero_once_per_cycle() {
    let mut lib = AnimationLibrary::default();
    lib.clips.insert(
        "run".to_string(),
        AnimationClip {
            duration: 1.0,
            loop_mode: LoopMode::Loop,
            fps: 60.0,
            tracks: vec![Track::Method {
                node: "Player".to_string(),
                keyframes: vec![MethodKeyframe {
                    time: 0.0,
                    method: "footstep".to_string(),
                    args: vec![AnimatedValue::Int(1)],
                }],
            }],
        },
    );

    let mut player = AnimationPlayerState::new();
    player.play(&lib, Some("run"), -1.0, 1.0, false);

    // First step from 0.0 -> 0.3 fires t=0.0 once.
    let out1 = player.step(&lib, 0.3);
    assert_eq!(out1.method_calls.len(), 1);
    assert_eq!(out1.method_calls[0].method, "footstep");

    // Mid-cycle step 0.3 -> 0.8 does not fire t=0.0.
    let out2 = player.step(&lib, 0.5);
    assert_eq!(out2.method_calls.len(), 0);

    // Wrapping step 0.8 -> 1.2 (wraps to 0.2) fires t=0.0 once.
    let out3 = player.step(&lib, 0.4);
    assert_eq!(out3.method_calls.len(), 1);
    assert!((player.position() - 0.2).abs() < 1e-9);

    // Next step 0.2 -> 0.5 does not fire t=0.0 again.
    let out4 = player.step(&lib, 0.3);
    assert_eq!(out4.method_calls.len(), 0);
}

#[test]
fn loop_mode_ping_pong_reverses_direction_at_bounds() {
    let mut lib = AnimationLibrary::default();
    lib.clips.insert(
        "pulse".to_string(),
        num_clip(1.0, LoopMode::PingPong, 0.0, 10.0),
    );

    let mut player = AnimationPlayerState::new();
    player.play(&lib, Some("pulse"), -1.0, 1.0, false);

    // 0.0 -> 0.8
    let _ = player.step(&lib, 0.8);
    assert!((player.position() - 0.8).abs() < 1e-9);

    // 0.8 + 0.5 = 1.3 -> bounces at 1.0 back to 0.7
    let out = player.step(&lib, 0.5);
    assert!((player.position() - 0.7).abs() < 1e-9);
    match &out.prop_updates[0].value {
        AnimatedValue::Num(v) => assert!((v - 7.0).abs() < 1e-9, "expected ~7.0, got {v}"),
        other => panic!("unexpected value: {other:?}"),
    }

    // 0.7 - 0.9 = -0.2 -> bounces at 0.0 forward to 0.2
    let out2 = player.step(&lib, 0.9);
    assert!((player.position() - 0.2).abs() < 1e-9);
    match &out2.prop_updates[0].value {
        AnimatedValue::Num(v) => assert!((v - 2.0).abs() < 1e-9, "expected ~2.0, got {v}"),
        other => panic!("unexpected value: {other:?}"),
    }
}

#[test]
fn seek_without_fire_methods_suppresses_method_calls() {
    let mut lib = AnimationLibrary::default();
    lib.clips.insert(
        "cutscene".to_string(),
        AnimationClip {
            duration: 2.0,
            loop_mode: LoopMode::None,
            fps: 60.0,
            tracks: vec![
                Track::Property {
                    target: TrackTarget::parse("Sprite", "position.x"),
                    interpolation: Interpolation::Linear,
                    update_mode: UpdateMode::Continuous,
                    keyframes: vec![
                        PropertyKeyframe {
                            time: 0.0,
                            value: AnimatedValue::Num(0.0),
                        },
                        PropertyKeyframe {
                            time: 2.0,
                            value: AnimatedValue::Num(20.0),
                        },
                    ],
                },
                Track::Method {
                    node: "Audio".to_string(),
                    keyframes: vec![MethodKeyframe {
                        time: 0.5,
                        method: "boom".to_string(),
                        args: vec![],
                    }],
                },
            ],
        },
    );

    let mut player = AnimationPlayerState::new();
    player.play(&lib, Some("cutscene"), -1.0, 1.0, false);

    let out = player.seek(&lib, 1.0, true, false);
    assert!(out.method_calls.is_empty());
    assert_eq!(
        out.prop_updates,
        vec![PropUpdate {
            target: TrackTarget::parse("Sprite", "position.x"),
            value: AnimatedValue::Num(10.0),
        }]
    );
}

#[test]
fn crossfade_blend_interpolates_between_previous_and_new_clip() {
    let mut lib = AnimationLibrary::default();
    lib.clips
        .insert("a".to_string(), num_clip(1.0, LoopMode::Loop, 0.0, 0.0));
    lib.clips
        .insert("b".to_string(), num_clip(1.0, LoopMode::Loop, 10.0, 10.0));

    let mut player = AnimationPlayerState::new();
    player.play(&lib, Some("a"), -1.0, 1.0, false);
    let _ = player.step(&lib, 0.1);

    // Crossfade from "a" (0.0) to "b" (10.0) over 0.4s.
    player.play(&lib, Some("b"), 0.4, 1.0, false);

    // At elapsed = 0.2s (alpha = 0.5), value should be 5.0.
    let out_mid = player.step(&lib, 0.2);
    assert_eq!(
        out_mid.prop_updates,
        vec![PropUpdate {
            target: TrackTarget::parse("Sprite", "position.x"),
            value: AnimatedValue::Num(5.0),
        }]
    );

    // At elapsed = 0.4s (alpha = 1.0), blend completes and value is 10.0.
    let out_end = player.step(&lib, 0.2);
    assert_eq!(
        out_end.prop_updates,
        vec![PropUpdate {
            target: TrackTarget::parse("Sprite", "position.x"),
            value: AnimatedValue::Num(10.0),
        }]
    );
}
