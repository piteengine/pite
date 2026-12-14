// SPDX-License-Identifier: MIT OR Apache-2.0
//! GridContainer: arranges Control children into a fixed-column grid.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "GridContainer",
    description: "Arranges Control children into a grid with a configured column count.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "columns",
        label: "Columns",
        doc: "Number of columns in the grid (clamped to at least 1).",
        default_value: DefaultPropValue::Int(1),
        hint: PropHint::Int {
            speed: 1.0,
            min: 1,
            max: 128,
        },
        read_only: false,
    },
    PropSchema {
        key: "h_separation",
        label: "H Separation",
        doc: "Horizontal gap between columns.",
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
        doc: "Vertical gap between rows.",
        default_value: DefaultPropValue::Num(4.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
];
