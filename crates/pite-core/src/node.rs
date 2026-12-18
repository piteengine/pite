// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines scene node identifiers, descriptors, script references, and node records.

use std::fmt;

use crate::{NodeSchemaRegistry, PropValue, Props};

#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(String);

impl NodeId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NodeId({:?})", self.0)
    }
}

impl From<&str> for NodeId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for NodeId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&String> for NodeId {
    fn from(value: &String) -> Self {
        Self::new(value)
    }
}

impl AsRef<str> for NodeId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptRef {
    pub path: String,
    pub class_name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub type_name: String,
    pub name: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub props: Props,
    pub script: Option<ScriptRef>,
}

impl Node {
    pub fn new(id: NodeId, type_name: impl Into<String>) -> Self {
        Self {
            id,
            type_name: type_name.into(),
            name: String::new(),
            ..Self::default()
        }
    }

    pub fn prop_or_default<'a>(
        &'a self,
        key: &str,
        schemas: &'a NodeSchemaRegistry,
    ) -> Option<&'a PropValue> {
        self.props.get(key).or_else(|| {
            schemas
                .find_prop(&self.type_name, key)
                .map(|p| &p.default_value)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeDesc {
    pub id: NodeId,
    pub type_name: String,
    pub name: String,
    pub parent: Option<NodeId>,
    pub props: Props,
    pub script: Option<ScriptRef>,
}

impl NodeDesc {
    pub fn new(id: impl Into<NodeId>, type_name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            type_name: type_name.into(),
            ..Self::default()
        }
    }
}
