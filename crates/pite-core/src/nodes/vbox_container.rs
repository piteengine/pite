// SPDX-License-Identifier: MIT OR Apache-2.0
//! VBoxContainer: arranges Control children vertically in a column.

use crate::schema::{DefaultPropVal, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "VBoxContainer",
    description: "Arranges Control children vertically from top to bottom.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "spacing",
        label: "Spacing",
        doc: "Vertical gap between adjacent children in world units.",
        default_value: DefaultPropVal::Num(4.0),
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
        default_value: DefaultPropVal::Str("begin"),
        hint: PropHint::Enum(&["begin", "center", "end"]),
        read_only: false,
    },
];
