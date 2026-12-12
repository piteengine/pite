// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;

use pite_core::{NodeId, Vec2};

use super::{lock_or_recover, read_or_recover, write_or_recover, ScriptHost};

impl ScriptHost {
    pub(crate) fn prop_value_or_default(
        &self,
        node: &str,
        key: &str,
    ) -> Option<pite_core::PropValue> {
        let (existing, type_name) = self.with_tree(|tree| {
            tree.get(&NodeId::from(node.to_string()))
                .map(|n| (n.props.get(key).cloned(), n.type_name.clone()))
        })?;
        if let Some(val) = existing {
            return Some(val);
        }
        let schemas = self.schema_registry();
        schemas
            .all_props(&type_name)
            .into_iter()
            .find(|p| p.key == key)
            .map(|p| p.default_value.clone())
    }

    /// Read a prop, trusting the `to_node_tree` invariant that every schema
    /// prop exists on every node from creation.
    ///
    /// Missing **node** is a normal runtime scenario — a script or the editor
    /// can drop a node mid-play, and `pite-runtime` still holds slots for it
    /// until the next `rebuild`. Returning `T::default()` and logging keeps
    /// that recoverable (`dropped_button_disconnects_silently` depends on it).
    ///
    /// Missing **prop** on an *existing* node is the invariant violation that
    /// `to_node_tree` / `add_node` filling was introduced to eliminate, so
    /// debug builds of any *consumer* crate (`pite-runtime`, `pite-editor`,
    /// ...) panic. Gated to `cfg(not(test))` because `pite-script`'s own
    /// unit tests build minimal `NodeDesc` fixtures — only the props the
    /// test reads — which is the one scenario where the invariant doesn't
    /// apply. Release builds (either side) log and fall back to the schema
    /// default so a player never sees a crash.
    fn get_or_schema_default<T, F>(&self, node: &str, key: &str, extract: F) -> T
    where
        T: Default,
        F: Fn(&pite_core::PropValue) -> Option<T>,
    {
        let fallback_type = self.with_tree(|t| {
            let node_id = NodeId::from(node.to_string());
            let Some(n) = t.get(&node_id) else {
                tracing::error!(node = %node, key = %key, "node missing; returning type default");
                return Ok(None);
            };
            if let Some(v) = n.props.get(key).and_then(&extract) {
                return Ok(Some(v));
            }
            #[cfg(not(test))]
            debug_assert!(
                false,
                "prop {key:?} missing/mistyped on {node:?} (type {:?}); \
                 to_node_tree should have filled it",
                n.type_name
            );
            tracing::error!(
                node = %node,
                key = %key,
                ty = %n.type_name,
                "prop missing or wrong type; using schema default"
            );
            Err(n.type_name.clone())
        });
        match fallback_type {
            Ok(Some(v)) => v,
            Ok(None) => T::default(),
            Err(type_name) => self
                .schema_registry()
                .all_props(&type_name)
                .into_iter()
                .find(|p| p.key == key)
                .and_then(|p| extract(&p.default_value))
                .unwrap_or_default(),
        }
    }

    pub fn get_f64(&self, node: &str, key: &str) -> f64 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Num(f) => Some(*f),
            pite_core::PropValue::Int(i) => Some(*i as f64),
            _ => None,
        })
    }

    pub fn get_i64(&self, node: &str, key: &str) -> i64 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Int(i) => Some(*i),
            pite_core::PropValue::Num(f) => Some(*f as i64),
            _ => None,
        })
    }

    pub fn get_bool(&self, node: &str, key: &str) -> bool {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Bool(b) => Some(*b),
            _ => None,
        })
    }

    pub fn get_string(&self, node: &str, key: &str) -> String {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Str(s) => Some(s.clone()),
            _ => None,
        })
    }

    pub fn get_color_tuple(&self, node: &str, key: &str) -> (u8, u8, u8, u8) {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Color(r, g, b, a) => Some((*r, *g, *b, *a)),
            _ => None,
        })
    }

    pub fn get_vec2(&self, node: &str, key: &str) -> Vec2 {
        self.get_or_schema_default(node, key, |v| match v {
            pite_core::PropValue::Vec2(x, y) => Some(Vec2 { x: *x, y: *y }),
            _ => None,
        })
    }

    pub fn set_prop(&self, node: &str, key: &str, value: pite_core::PropValue) {
        let mut tree = lock_or_recover(&self.tree);
        if let Some(n) = tree.get_mut(&NodeId::from(node.to_string())) {
            n.props.insert(key.to_string(), value);
        }
    }

    /// Update one axis of a `Vec2` property under a single `NodeTree` lock, returning `(x, y)`.
    pub fn set_vec2_axis(&self, node: &str, key: &str, is_x: bool, val: f64) -> (f64, f64) {
        let mut tree = lock_or_recover(&self.tree);
        if let Some(n) = tree.get_mut(&NodeId::from(node.to_string())) {
            let (cx, cy) = match n.props.get(key) {
                Some(pite_core::PropValue::Vec2(x, y)) => (*x, *y),
                _ => (0.0, 0.0),
            };
            let next = if is_x { (val, cy) } else { (cx, val) };
            n.props
                .insert(key.to_string(), pite_core::PropValue::Vec2(next.0, next.1));
            return next;
        }
        if is_x {
            (val, 0.0)
        } else {
            (0.0, val)
        }
    }

    /// Install the project's `[props]` declarations. Called once by
    /// `GameSession::open` from the manifest; subsequent reloads must
    /// re-call if the manifest changed.
    pub fn set_custom_prop_schema(&self, schema: HashMap<String, String>) {
        *write_or_recover(&self.custom_prop_schema) = schema;
    }

    /// Whether `key` names a schema prop (inherited included) on a node of
    /// `type_name`. A prop that is schema-backed has its own typed accessor
    /// and must not go through the custom-prop API.
    fn is_schema_prop(&self, type_name: &str, key: &str) -> bool {
        self.schema_registry()
            .all_props(type_name)
            .iter()
            .any(|p| p.key == key)
    }

    /// Read a custom (non-schema) prop. `Ok(None)` when unset.
    ///
    /// Errors when the node doesn't exist, or when `key` names a schema
    /// prop (schema props live behind typed accessors — mixing routes would
    /// let a caller dodge `PropValue` type checks).
    pub fn get_custom_property(
        &self,
        node: &str,
        key: &str,
    ) -> anyhow::Result<Option<pite_core::PropValue>> {
        let tree = lock_or_recover(&self.tree);
        let n = tree
            .get(&NodeId::from(node.to_string()))
            .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
        if self.is_schema_prop(&n.type_name, key) {
            anyhow::bail!(
                "`{key}` is a schema prop on {}; use the typed accessor instead",
                n.type_name
            );
        }
        Ok(n.props.get(key).cloned())
    }

    /// Write a custom (non-schema) prop. The key must be declared in
    /// `[props]` with a type compatible with `value`; both errors surface
    /// as `anyhow::Error` (converted to `ValueError` by the Python wrapper).
    pub fn set_custom_property(
        &self,
        node: &str,
        key: &str,
        value: pite_core::PropValue,
    ) -> anyhow::Result<()> {
        let type_name = {
            let tree = lock_or_recover(&self.tree);
            let n = tree
                .get(&NodeId::from(node.to_string()))
                .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
            if self.is_schema_prop(&n.type_name, key) {
                anyhow::bail!(
                    "`{key}` is a schema prop on {}; use the typed setter instead",
                    n.type_name
                );
            }
            n.type_name.clone()
        };
        let declared = {
            let schema = read_or_recover(&self.custom_prop_schema);
            schema.get(key).cloned()
        };
        let declared = declared.ok_or_else(|| {
            anyhow::anyhow!(
                "`{key}` is not declared in [props]; add `{key} = \"<type>\"` to pite.toml"
            )
        })?;
        pite_core::validate_custom_prop_type(&declared, &value)
            .map_err(|e| anyhow::anyhow!("`{key}` on {type_name}: {e}"))?;
        self.set_prop(node, key, value);
        Ok(())
    }

    /// Remove a custom (non-schema) prop. Returns `true` if it was present.
    pub fn remove_custom_property(&self, node: &str, key: &str) -> anyhow::Result<bool> {
        let mut tree = lock_or_recover(&self.tree);
        let n = tree
            .get_mut(&NodeId::from(node.to_string()))
            .ok_or_else(|| anyhow::anyhow!("node `{node}` no longer exists"))?;
        if self.is_schema_prop(&n.type_name, key) {
            anyhow::bail!(
                "`{key}` is a schema prop on {}; use the reset button in the inspector instead",
                n.type_name
            );
        }
        Ok(n.props.0.remove(key).is_some())
    }
}
