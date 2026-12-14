// SPDX-License-Identifier: MIT OR Apache-2.0
//! Abstract base for UI layout containers.

use crate::schema::{NodeTypeSchema, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Container",
    description: "Abstract base for UI layout containers that arrange Control children.",
    inherits: Some("Control"),
    abstract_class: true,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[];
