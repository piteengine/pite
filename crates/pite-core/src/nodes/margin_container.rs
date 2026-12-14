// SPDX-License-Identifier: MIT OR Apache-2.0
//! MarginContainer: adds outer padding around Control children.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "MarginContainer",
    description: "Applies outer margins around Control children.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "margin_left",
        label: "Margin Left",
        doc: "Left padding in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "margin_top",
        label: "Margin Top",
        doc: "Top padding in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "margin_right",
        label: "Margin Right",
        doc: "Right padding in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "margin_bottom",
        label: "Margin Bottom",
        doc: "Bottom padding in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 1000.0,
        },
        read_only: false,
    },
];
