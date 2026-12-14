// SPDX-License-Identifier: MIT OR Apache-2.0
//! ScrollContainer: clips and scrolls Control children inside its viewport rect.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "ScrollContainer",
    description: "Clips and scrolls Control children within its bounding rectangle.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "scroll_horizontal",
        label: "Scroll Horizontal",
        doc: "Horizontal scroll offset in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 100_000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "scroll_vertical",
        label: "Scroll Vertical",
        doc: "Vertical scroll offset in world units.",
        default_value: DefaultPropValue::Num(0.0),
        hint: PropHint::Num {
            speed: 1.0,
            min: 0.0,
            max: 100_000.0,
        },
        read_only: false,
    },
    PropSchema {
        key: "horizontal_scroll_mode",
        label: "H Scroll Mode",
        doc: "Horizontal scrolling policy (`auto`, `always`, or `disabled`).",
        default_value: DefaultPropValue::Str("auto"),
        hint: PropHint::Enum(&["auto", "always", "disabled"]),
        read_only: false,
    },
    PropSchema {
        key: "vertical_scroll_mode",
        label: "V Scroll Mode",
        doc: "Vertical scrolling policy (`auto`, `always`, or `disabled`).",
        default_value: DefaultPropValue::Str("auto"),
        hint: PropHint::Enum(&["auto", "always", "disabled"]),
        read_only: false,
    },
];
