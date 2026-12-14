// SPDX-License-Identifier: MIT OR Apache-2.0
//! Abstract base for UI elements: size, color, font size.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Control",
    description: "Abstract base for UI elements: size, color, and font size.",
    inherits: Some("Node2D"),
    abstract_class: true,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "size",
        label: "Size",
        doc: "Bounding box size in world units.",
        default_value: DefaultPropValue::Vec2(100.0, 40.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
    PropSchema {
        key: "color",
        label: "Color",
        doc: "Fill color as sRGB hex with alpha, e.g. `#ffffffff`.",
        default_value: DefaultPropValue::Color([255, 255, 255, 255]),
        hint: PropHint::Color,
        read_only: false,
    },
    PropSchema {
        key: "font_size",
        label: "Font Size",
        doc: "Text size in world units; scales with camera zoom.",
        default_value: DefaultPropValue::Num(16.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 6.0,
            max: 128.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "font",
        label: "Font",
        doc: "Path to a .ttf or .otf font file; empty uses the project default font.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["ttf", "otf"],
        },
        read_only: false,
    },
    PropSchema {
        key: "custom_minimum_size",
        label: "Custom Minimum Size",
        doc: "Minimum size enforced by parent layout containers.",
        default_value: DefaultPropValue::Vec2(0.0, 0.0),
        hint: PropHint::Vec2 { speed: 1.0 },
        read_only: false,
    },
    PropSchema {
        key: "size_flags_horizontal",
        label: "Size Flags H",
        doc: "Horizontal sizing policy inside a parent container.",
        default_value: DefaultPropValue::Str("fill"),
        hint: PropHint::Enum(&[
            "fill",
            "expand",
            "expand_fill",
            "shrink_begin",
            "shrink_center",
            "shrink_end",
        ]),
        read_only: false,
    },
    PropSchema {
        key: "size_flags_vertical",
        label: "Size Flags V",
        doc: "Vertical sizing policy inside a parent container.",
        default_value: DefaultPropValue::Str("fill"),
        hint: PropHint::Enum(&[
            "fill",
            "expand",
            "expand_fill",
            "shrink_begin",
            "shrink_center",
            "shrink_end",
        ]),
        read_only: false,
    },
];
