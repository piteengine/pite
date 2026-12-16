// SPDX-License-Identifier: MIT OR Apache-2.0
//! LightOccluder2D: shadow-casting hull sharing shape presets with CollisionShape2D.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "LightOccluder2D",
    description: "2D shadow occluder hull using box, circle, capsule, or polygon presets.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "shape",
        label: "Shape",
        doc: "Geometry preset: `box`, `circle`, `capsule`, or `polygon`.",
        default_value: DefaultPropValue::Str("box"),
        hint: PropHint::Enum(&["box", "circle", "capsule", "polygon"]),
        read_only: false,
    },
    PropSchema {
        key: "size",
        label: "Size",
        doc: "Bounding box size in world units when `shape = \"box\"`.",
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
        key: "occluder_self_lit",
        label: "Self Lit",
        doc: "When true, pixels inside this occluder remain illuminated instead of shadowing themselves.",
        default_value: DefaultPropValue::Bool(true),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "enabled",
        label: "Enabled",
        doc: "Whether this occluder casts shadows.",
        default_value: DefaultPropValue::Bool(true),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "light_mask",
        label: "Light Mask",
        doc: "Bitmask matching lights that this occluder blocks.",
        default_value: DefaultPropValue::Int(1),
        hint: PropHint::Int {
            speed: 1.0,
            min: 0,
            max: 65535,
        },
        read_only: false,
    },
];

/// Parse space-separated `x,y` polygon vertex pairs into local-space `(x, y)` points.
pub fn parse_polygon_points(raw: &str) -> Vec<(f64, f64)> {
    raw.split_whitespace()
        .filter_map(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .collect()
}

/// Format local-space `(x, y)` polygon vertices back to the canonical `x,y` string.
pub fn format_polygon_points(pts: &[(f64, f64)]) -> String {
    pts.iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ")
}
