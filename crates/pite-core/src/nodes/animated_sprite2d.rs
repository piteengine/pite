// SPDX-License-Identifier: MIT OR Apache-2.0
//! AnimatedSprite2D: plays 2D flipbook animations from a spritesheet atlas.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema, SignalTypeSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "AnimatedSprite2D",
    description: "Plays 2D flipbook animations from a spritesheet atlas.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: SIGNALS,
};

pub static SIGNALS: &[SignalTypeSchema] = &[
    SignalTypeSchema {
        name: "animation_finished",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "animation_looped",
        payload: &["str"],
    },
];

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "atlas",
        label: "Atlas",
        doc: "Path to a spritesheet sidecar (`.ptatlas`).",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["ptatlas"],
        },
        read_only: false,
    },
    PropSchema {
        key: "animation",
        label: "Animation",
        doc: "Named animation sequence inside the atlas.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "frame",
        label: "Frame",
        doc: "Current frame index of the playing animation.",
        default_value: DefaultPropValue::Int(0),
        hint: PropHint::Int {
            speed: 1.0,
            min: 0,
            max: 9999,
        },
        read_only: false,
    },
    PropSchema {
        key: "speed_scale",
        label: "Speed Scale",
        doc: "Playback speed multiplier for the animation.",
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
        key: "autoplay",
        label: "Autoplay",
        doc: "Animation name to begin playing automatically on ready.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "modulate",
        label: "Modulate",
        doc: "RGBA color multiplier applied to the sprite.",
        default_value: DefaultPropValue::Color([255, 255, 255, 255]),
        hint: PropHint::Color,
        read_only: false,
    },
    PropSchema {
        key: "size",
        label: "Size",
        doc: "Target draw size in world pixels when `size_mode` is not `auto` (`[0, 0]` = native).",
        default_value: DefaultPropValue::Vec2(0.0, 0.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
    PropSchema {
        key: "size_mode",
        label: "Size Mode",
        doc: "How `size` scales the sprite: `auto` (native), `stretch`, `keep_aspect`, or `tile`.",
        default_value: DefaultPropValue::Str("auto"),
        hint: PropHint::Enum(&["auto", "stretch", "keep_aspect", "tile"]),
        read_only: false,
    },
    PropSchema {
        key: "use_texture_normal",
        label: "Use Texture Normal",
        doc: "When true, automatically uses a sibling `<stem>.normal.<ext>` normal map if present.",
        default_value: DefaultPropValue::Bool(true),
        hint: PropHint::Bool,
        read_only: false,
    },
];
