// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines error types for scene-tree operations, paths, and schema validation.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("node id must not be empty")]
    EmptyNodeId,

    #[error("node `{0}` already exists in the tree")]
    DuplicateNode(String),

    #[error("node `{id}` does not exist")]
    UnknownNode { id: String },

    #[error("node `{child}` references parent `{parent}`, which does not exist")]
    MissingParent { child: String, parent: String },

    #[error("the root node cannot be removed")]
    RemoveRoot,

    #[error("node type `{0}` is not registered")]
    UnknownNodeType(String),

    #[error("node `{0}` has an empty name")]
    EmptyNodeName(String),

    #[error("reparenting `{child}` under `{parent}` would create a cycle")]
    Cycle { child: String, parent: String },
}

pub type Result<T> = std::result::Result<T, CoreError>;
