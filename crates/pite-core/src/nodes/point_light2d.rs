// SPDX-License-Identifier: MIT OR Apache-2.0
//! PointLight2D: radial 2D dynamic light with optional shadow casting.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "PointLight2D",
    description: "Radial 2D light source with distance falloff and optional shadow occlusion.",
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
        key: "radius",
        label: "Radius",
        doc: "Light attenuation radius in world pixels.",
        default_value: DefaultPropValue::Num(128.0),
        hint: PropHint::Num {
            speed: 2.0,
            min: 1.0,
            max: 4096.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "shadow_enabled",
        label: "Shadow Enabled",
        doc: "When true, LightOccluder2D nodes cast shadows from this light.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "shadow_softness",
        label: "Shadow Softness",
        doc: "Penumbra softness factor for cast shadows.",
        default_value: DefaultPropValue::Num(2.0),
        hint: PropHint::Num {
            speed: 0.1,
            min: 0.0,
            max: 32.0,
        },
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
        doc: "Bitmask selecting which occluders and lit surfaces interact with this light.",
        default_value: DefaultPropValue::Int(1),
        hint: PropHint::Int {
            speed: 1.0,
            min: 0,
            max: 65535,
        },
        read_only: false,
    },
];
