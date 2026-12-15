// SPDX-License-Identifier: MIT OR Apache-2.0
//! Parallax2D: scrolls and optionally repeats child layers relative to the active Camera2D.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Parallax2D",
    description:
        "Applies parallax camera scroll scaling, autoscroll, and optional tiling to child nodes.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "scroll_scale",
        label: "Scroll Scale",
        doc: "Camera motion multiplier (0 = fixed background, 1 = normal world speed, <1 = distant).",
        default_value: DefaultPropValue::Vec2(0.5, 0.5),
        hint: PropHint::Vec2 { speed: 0.05 },
        read_only: false,
    },
    PropSchema {
        key: "autoscroll",
        label: "Autoscroll",
        doc: "Continuous scroll velocity in pixels per second.",
        default_value: DefaultPropValue::Vec2(0.0, 0.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
    PropSchema {
        key: "repeat_size",
        label: "Repeat Size",
        doc: "Tile period in pixels (0 = no repeat); repeats children seamlessly across the viewport.",
        default_value: DefaultPropValue::Vec2(0.0, 0.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
];
