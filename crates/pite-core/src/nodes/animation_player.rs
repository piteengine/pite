// SPDX-License-Identifier: MIT OR Apache-2.0
//! AnimationPlayer: plays keyframe and method-call animation clips from a `.ptanim` library.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema, SignalTypeSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "AnimationPlayer",
    description: "Plays keyframe and method-call animation clips from a `.ptanim` library.",
    inherits: Some("Node"),
    abstract_class: false,
    props: PROPS,
    signals: SIGNALS,
};

pub static SIGNALS: &[SignalTypeSchema] = &[
    SignalTypeSchema {
        name: "animation_started",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "animation_finished",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "animation_changed",
        payload: &["str", "str"],
    },
];

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "library",
        label: "Library",
        doc: "Path to an animation library asset (`.ptanim`).",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["ptanim"],
        },
        read_only: false,
    },
    PropSchema {
        key: "autoplay",
        label: "Autoplay",
        doc: "Animation clip name to begin playing automatically on ready.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "current_animation",
        label: "Current Animation",
        doc: "Name of the currently active animation clip.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "speed_scale",
        label: "Speed Scale",
        doc: "Playback speed multiplier for the active animation.",
        default_value: DefaultPropValue::Num(1.0),
        hint: PropHint::Num {
            speed: 0.1,
            min: -100.0,
            max: 100.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "playing",
        label: "Playing",
        doc: "Whether the animation is currently playing.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "process_mode",
        label: "Process Mode",
        doc: "Callback phase used to advance playback (`process` or `physics`).",
        default_value: DefaultPropValue::Str("process"),
        hint: PropHint::Enum(&["process", "physics"]),
        read_only: false,
    },
    PropSchema {
        key: "blend_time",
        label: "Blend Time",
        doc: "Default crossfade duration in seconds when switching animations.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 0.05,
            min: 0.0,
            max: 10.0,
        },
        read_only: false,
    },
];
