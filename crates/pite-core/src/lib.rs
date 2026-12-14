// SPDX-License-Identifier: MIT OR Apache-2.0
//! Provides core scene-graph primitives: node tree, handles, properties, schemas, signals, and layout.

#![forbid(unsafe_code)]

mod error;
pub mod layout;
mod lifecycle;
mod math;
mod node;
pub mod nodes;
mod path;
mod props;
mod registry;
pub mod schema;
pub mod schema_registry;
mod signals;
mod tree;
pub mod vfs;

pub use error::{CoreError, Result};
pub use layout::layout_containers;
pub use lifecycle::LifecycleSink;
pub use math::{global_position, global_positions, Vec2};
pub use node::{Node, NodeDesc, NodeId, ScriptRef};
pub use path::{
    parse_rel_subpath, parse_res_rel, resolve_project_ref, resolve_res, resolve_user_path,
    to_res_path, user_data_dir, validate_entry_name, ResPathError,
};
pub use props::{Color, PropValue, Props, CUSTOM_PROP_TYPES};
pub use registry::{NodeFactory, NodeTypeRegistry};
pub use schema::{
    all_props, inheritance_chain, is_valid_custom_prop_type, node_type_schema, type_props,
    validate_custom_prop_type, DefaultPropValue, NodeTypeSchema, PropHint, PropSchema, SchemaError,
    SignalTypeSchema, NODE_SCHEMAS,
};
pub use schema_registry::{
    NodeSchemaRegistry, RuntimeNodeTypeSchema, RuntimePropHint, RuntimePropSchema,
    RuntimeSignalSchema,
};
pub use signals::{SignalDef, SignalRegistry};
pub use tree::NodeTree;
