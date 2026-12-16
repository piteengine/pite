// SPDX-License-Identifier: MIT OR Apache-2.0
//! DirectionalLight2D: global parallel 2D light source.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "DirectionalLight2D",
    description: "Global directional 2D light (sun/moon) affecting the entire scene.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "color",
        label: "Color",
        doc: "RGBA light color.",
        default_value: DefaultPropValue::Color([255, 255, 255, 255]),
        hint: PropHint::Color,
        read_only: false,
    },
    PropSchema {
        key: "energy",
        label: "Energy",
        doc: "Light intensity multiplier.",
        default_value: DefaultPropValue::Num(1.0),
        hint: PropHint::Num {
            speed: 0.05,
            min: 0.0,
            max: 16.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "direction",
        label: "Direction",
        doc: "2D light travel direction vector (normalized in shader).",
        default_value: DefaultPropValue::Vec2(0.5, 0.866),
        hint: PropHint::Vec2 { speed: 0.02 },
        read_only: false,
    },
    PropSchema {
        key: "enabled",
        label: "Enabled",
        doc: "Whether this light contributes to the scene.",
        default_value: DefaultPropValue::Bool(true),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "light_mask",
        label: "Light Mask",
        doc: "Bitmask selecting which surfaces interact with this light.",
        default_value: DefaultPropValue::Int(1),
        hint: PropHint::Int {
            speed: 1.0,
            min: 0,
            max: 65535,
        },
        read_only: false,
    },
];
