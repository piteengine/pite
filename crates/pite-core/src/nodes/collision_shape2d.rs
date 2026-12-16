// SPDX-License-Identifier: MIT OR Apache-2.0
//! CollisionShape2D: geometric collider attached to a physics body or area.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "CollisionShape2D",
    description: "Geometric collider attached to a parent physics body or Area2D.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "shape",
        label: "Shape",
        doc: "Geometry kind: `box`, `circle`, `capsule`, or `polygon`.",
        default_value: DefaultPropValue::Str("box"),
        hint: PropHint::Enum(&["box", "circle", "capsule", "polygon"]),
        read_only: false,
    },
    PropSchema {
        key: "size",
        label: "Size",
        doc: "Bounding box size in world units. Only used when `shape = \"box\"`.",
        default_value: DefaultPropValue::Vec2(32.0, 32.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
    PropSchema {
        key: "radius",
        label: "Radius",
        doc: "Circle or capsule radius in world units.",
        default_value: DefaultPropValue::Num(16.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.1,
            max: 10000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "height",
        label: "Height",
        doc: "Capsule height in world units (excludes the two hemispherical caps).",
        default_value: DefaultPropValue::Num(32.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.1,
            max: 10000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "points",
        label: "Points",
        doc: "Space-separated `x,y` local vertices when `shape = \"polygon\"`.",
        default_value: DefaultPropValue::Str("-16,-16 16,-16 16,16 -16,16"),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "disabled",
        label: "Disabled",
        doc: "When true the collider is not registered with the physics world.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
];
