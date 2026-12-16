// SPDX-License-Identifier: MIT OR Apache-2.0
//! SpriteStack2D: pseudo-3D stacked sprite slices backed by `.ptatlas` `[stacks]`.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "SpriteStack2D",
    description:
        "Renders a pseudo-3D stacked sprite from a .ptatlas [stacks] entry using the depth buffer.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "atlas",
        label: "Atlas",
        doc: "res:// path to the .ptatlas sidecar declaring frames and [stacks].",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["ptatlas"],
        },
        read_only: false,
    },
    PropSchema {
        key: "stack",
        label: "Stack",
        doc:
            "Name of the [stacks.<name>] entry in the .ptatlas file (defaults to the first stack).",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Text,
        read_only: false,
    },
    PropSchema {
        key: "layer_spacing",
        label: "Layer Spacing",
        doc: "Screen-up pixel offset between consecutive slices.",
        default_value: DefaultPropValue::Num(1.0),
        hint: PropHint::Num {
            speed: 0.1,
            min: 0.0,
            max: 32.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "ao_strength",
        label: "AO Strength",
        doc: "Ambient occlusion darkening applied to lower slices (0 = flat, 1 = dark base).",
        default_value: DefaultPropValue::Num(0.25),
        hint: PropHint::Num {
            speed: 0.02,
            min: 0.0,
            max: 1.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "alpha_cutoff",
        label: "Alpha Cutoff",
        doc: "Alpha threshold below which slice pixels are discarded before depth write.",
        default_value: DefaultPropValue::Num(0.5),
        hint: PropHint::Num {
            speed: 0.05,
            min: 0.0,
            max: 1.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "modulate",
        label: "Modulate",
        doc: "RGBA tint multiplied into all slices of the stack.",
        default_value: DefaultPropValue::Color([255, 255, 255, 255]),
        hint: PropHint::Color,
        read_only: false,
    },
    PropSchema {
        key: "blend_mode",
        label: "Blend Mode",
        doc: "Blending mode: normal, additive, multiply, or screen.",
        default_value: DefaultPropValue::Str("normal"),
        hint: PropHint::Enum(&["normal", "additive", "multiply", "screen"]),
        read_only: false,
    },
    PropSchema {
        key: "normal_texture",
        label: "Normal Texture",
        doc: "Optional res:// normal map image for dynamic 2D lighting.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["png", "jpg", "jpeg", "webp"],
        },
        read_only: false,
    },
];
