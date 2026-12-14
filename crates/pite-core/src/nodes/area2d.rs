// SPDX-License-Identifier: MIT OR Apache-2.0
//! Area2D: trigger zones for overlap detection. Inherits
//! collision_layer/collision_mask from CollisionObject2D.

use crate::schema::{NodeTypeSchema, SignalTypeSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "Area2D",
    description:
        "Trigger zone for overlap detection. Emits body_entered/body_exited and area_* signals.",
    inherits: Some("CollisionObject2D"),
    abstract_class: false,
    props: PROPS,
    signals: SIGNALS,
};

pub static SIGNALS: &[SignalTypeSchema] = &[
    SignalTypeSchema {
        name: "body_entered",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "body_exited",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "area_entered",
        payload: &["str"],
    },
    SignalTypeSchema {
        name: "area_exited",
        payload: &["str"],
    },
];

pub static PROPS: &[crate::schema::PropSchema] = &[];
