// SPDX-License-Identifier: MIT OR Apache-2.0
//! Camera2D: frames the view on its global position.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Camera2D",
    description: "Frames the view: the screen centers on this node's global position.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "zoom",
        label: "Zoom",
        doc:
            "View scale; larger values show less of the world. Multiplied by the window fit scale.",
        default_value: DefaultPropValue::Num(1.0),
        hint: PropHint::Num {
            speed: 0.05,
            min: 0.01,
            max: 100.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "smoothing",
        label: "Smoothing",
        doc: "Smoothly interpolate the camera toward its target position.",
        default_value: DefaultPropValue::Bool(false),
        hint: PropHint::Bool,
        read_only: false,
    },
    PropSchema {
        key: "smoothing_speed",
        label: "Smoothing Speed",
        doc: "Exponential smoothing rate when smoothing is enabled; higher values snap faster.",
        default_value: DefaultPropValue::Num(5.0),
        hint: PropHint::Num {
            speed: 0.25,
            min: 0.01,
            max: 100.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "limit_left",
        label: "Limit Left",
        doc: "Minimum world X coordinate visible on the left edge of the camera.",
        default_value: DefaultPropValue::Int(-10_000_000),
        hint: PropHint::Int {
            speed: 1.0,
            min: -10_000_000,
            max: 10_000_000,
        },
        read_only: false,
    },
    PropSchema {
        key: "limit_top",
        label: "Limit Top",
        doc: "Minimum world Y coordinate visible on the top edge of the camera.",
        default_value: DefaultPropValue::Int(-10_000_000),
        hint: PropHint::Int {
            speed: 1.0,
            min: -10_000_000,
            max: 10_000_000,
        },
        read_only: false,
    },
    PropSchema {
        key: "limit_right",
        label: "Limit Right",
        doc: "Maximum world X coordinate visible on the right edge of the camera.",
        default_value: DefaultPropValue::Int(10_000_000),
        hint: PropHint::Int {
            speed: 1.0,
            min: -10_000_000,
            max: 10_000_000,
        },
        read_only: false,
    },
    PropSchema {
        key: "limit_bottom",
        label: "Limit Bottom",
        doc: "Maximum world Y coordinate visible on the bottom edge of the camera.",
        default_value: DefaultPropValue::Int(10_000_000),
        hint: PropHint::Int {
            speed: 1.0,
            min: -10_000_000,
            max: 10_000_000,
        },
        read_only: false,
    },
];
