// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sprite2D: draws a texture or one atlas frame at its global position.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Sprite2D",
    description: "Displays a 2D texture or one frame from a spritesheet atlas.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "texture",
        label: "Texture",
        doc: "Path to a `.png` image to draw. Mutually exclusive with `atlas`.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset { filter: &["png"] },
        read_only: false,
    },
    PropSchema {
        key: "atlas",
        label: "Atlas",
        doc: "Path to a spritesheet sidecar (`.ptatlas`). Requires `frame`.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["ptatlas"],
        },
        read_only: false,
    },
    PropSchema {
        key: "frame",
        label: "Frame",
        doc: "Named frame inside the atlas. Ignored without `atlas`.",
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
        key: "blend_mode",
        label: "Blend Mode",
        doc: "Blending mode: normal, additive, multiply, or screen.",
        default_value: DefaultPropValue::Str("normal"),
        hint: PropHint::Enum(&["normal", "additive", "multiply", "screen"]),
        read_only: false,
    },
    PropSchema {
        key: "shader",
        label: "Shader",
        doc: "Optional res:// path to a custom .wgsl fragment shader.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset { filter: &["wgsl"] },
        read_only: false,
    },
    PropSchema {
        key: "normal_texture",
        label: "Normal Texture",
        doc: "Optional res:// normal map image (tangent-space RGB) for dynamic 2D lighting.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["png", "jpg", "jpeg", "webp"],
        },
        read_only: false,
    },
];
