// SPDX-License-Identifier: MIT OR Apache-2.0
//! CanvasLayer: separates screen-space HUD/UI or background layers from the world camera.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "CanvasLayer",
    description: "Groups child nodes onto a dedicated screen-space or layered render plane.",
    inherits: Some("Node"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "layer",
        label: "Layer",
        doc: "Draw order layer; layers >= 0 render in the crisp UI overlay pass.",
        default_value: DefaultPropValue::Int(1),
        hint: PropHint::Int {
            speed: 1.0,
            min: -128,
            max: 128,
        },
        read_only: false,
    },
    PropSchema {
        key: "follow_viewport",
        label: "Follow Viewport",
        doc: "When true, children follow the world camera instead of staying screen-locked.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "offset",
        label: "Offset",
        doc: "Base pixel offset applied to all children on this CanvasLayer.",
        default_value: DefaultPropValue::Vec2(0.0, 0.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
];
