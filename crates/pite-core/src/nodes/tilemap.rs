// SPDX-License-Identifier: MIT OR Apache-2.0
//! TileMap2D: renders 2D tilemaps defined in an external .ptmap TOML sidecar.

use crate::schema::{DefaultPropValue, NodeTypeSchema, PropHint, PropSchema};

pub static SCHEMA: NodeTypeSchema = NodeTypeSchema {
    type_name: "TileMap2D",
    description: "Renders 2D multi-layer grid tilemaps with automatic physics colliders.",
    inherits: Some("Node2D"),
    abstract_class: false,
    props: PROPS,
    signals: &[],
};

pub static PROPS: &[PropSchema] = &[
    PropSchema {
        key: "tilemap",
        label: "TileMap",
        doc: "Path to a tilemap sidecar (`.ptmap`).",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset { filter: &["ptmap"] },
        read_only: false,
    },
    PropSchema {
        key: "normal_texture",
        label: "Normal Texture",
        doc: "Optional res:// normal map image matching the tilemap atlas sheet for dynamic 2D lighting.",
        default_value: DefaultPropValue::Str(""),
        hint: PropHint::Asset {
            filter: &["png", "jpg", "jpeg", "webp"],
        },
        read_only: false,
    },
];
