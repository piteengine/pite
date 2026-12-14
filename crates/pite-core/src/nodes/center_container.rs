// SPDX-License-Identifier: MIT OR Apache-2.0
//! CenterContainer: centers Control children inside its bounding rect.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "CenterContainer",
    description: "Centers Control children within its bounding rectangle.",
    inherits: Some("Container"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[PropSchema {
    key: "use_top_left",
    label: "Use Top Left",
    doc: "If true, places children at (0, 0) instead of centering them.",
    default_value: DefaultPropValue::Bool(false),
    hint: PropHint::Bool,
    read_only: false,
}];
