// SPDX-License-Identifier: MIT OR Apache-2.0
//! HBoxContainer: arranges Control children horizontally in a row.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "HBoxContainer",
    description: "Arranges Control children horizontally from left to right.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "spacing",
        label: "Spacing",
        doc: "Horizontal gap between adjacent children in world units.",
        default_value: DefaultPropValue::Num(4.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "alignment",
        label: "Alignment",
        doc: "Main-axis alignment when children do not expand to fill the container.",
        default_value: DefaultPropValue::Str("begin"),
        hint: PropHint::Enum(&["begin", "center", "end"]),
        read_only: false,
    },
];
