// SPDX-License-Identifier: MIT OR Apache-2.0
//! HFlowContainer: arranges Control children horizontally, wrapping onto new rows.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "HFlowContainer",
    description: "Arranges Control children horizontally and wraps onto new rows.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "h_separation",
        label: "H Separation",
        doc: "Horizontal gap between children on the same row.",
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
        doc: "Vertical gap between wrapped rows.",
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
        doc: "Row alignment when children do not fill the container width.",
        default_value: DefaultPropValue::Str("begin"),
        hint: PropHint::Enum(&["begin", "center", "end"]),
        read_only: false,
    },
];
