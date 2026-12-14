// SPDX-License-Identifier: MIT OR Apache-2.0
//! VFlowContainer: arranges Control children vertically, wrapping onto new columns.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "VFlowContainer",
    description: "Arranges Control children vertically and wraps onto new columns.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "h_separation",
        label: "H Separation",
        doc: "Horizontal gap between wrapped columns.",
        default_value: DefaultPropValue::Num(4.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "v_separation",
        label: "V Separation",
        doc: "Vertical gap between children in the same column.",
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
        doc: "Column alignment when children do not fill the container height.",
        default_value: DefaultPropValue::Str("begin"),
        hint: PropHint::Enum(&["begin", "center", "end"]),
        read_only: false,
    },
];
