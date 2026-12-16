// SPDX-License-Identifier: MIT OR Apache-2.0
//! WorldEnvironment2D: runtime ambient, dithering, bloom, vignette, and CRT post-processing overrides.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "WorldEnvironment2D",
    description: "Configures scene-wide ambient tint, ordered dithering, bloom, vignette, and CRT post-processing.",
    inherits: Some("Node"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "enabled",
        label: "Enabled",
        doc: "When true, overrides `[render]` post-processing settings for the active scene.",
        default_value: DefaultPropValue::Bool(true),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "ambient_color",
        label: "Ambient Color",
        doc: "Multiplicative ambient color applied to the world pass before post-processing.",
        default_value: DefaultPropValue::Color([255, 255, 255, 255]),
        hint: PropHint::Color,
        read_only: false,
    },
    PropSchema {
        key: "dither_mode",
        label: "Dither Mode",
        doc: "Ordered dithering matrix: none, bayer4, or bayer8.",
        default_value: DefaultPropValue::Str("none"),
        hint: PropHint::Enum(&["none", "bayer4", "bayer8"]),
        read_only: false,
    },
    PropSchema {
        key: "dither_strength",
        label: "Dither Strength",
        doc: "Intensity of ordered dithering quantization (0 = off, 1 = standard).",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 0.02,
            min: 0.0,
            max: 2.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "dither_levels",
        label: "Dither Levels",
        doc: "Color channel quantization steps per RGB channel when dithering is enabled.",
        default_value: DefaultPropValue::Int(16),
        hint: PropHint::Int {
            speed: 1.0,
            min: 2,
            max: 256,
        },
        read_only: false,
    },
    PropSchema {
        key: "dither_ui",
        label: "Dither UI",
        doc: "Apply world post-processing and dithering to UI overlay nodes too.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "bloom_intensity",
        label: "Bloom Intensity",
        doc: "Additive highlight glow strength around bright pixels.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 0.02,
            min: 0.0,
            max: 4.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "vignette",
        label: "Vignette",
        doc: "Smooth edge darkening strength (0..1).",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 0.02,
            min: 0.0,
            max: 1.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "crt",
        label: "CRT",
        doc: "Retro CRT scanline and subtle barrel curvature strength (0..1).",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 0.02,
            min: 0.0,
            max: 1.0,
        },
        read_only: false,
    },
];
