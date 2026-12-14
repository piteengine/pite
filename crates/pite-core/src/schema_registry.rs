// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runtime node schema registry supporting built-in engine nodes and plugin-defined types.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::node::Node;
use crate::props::PropValue;
use crate::registry::NodeTypeRegistry;
use crate::schema::{
    NodeTypeSchema, PropHint, PropSchema, SchemaError, SignalTypeSchema, NODE_SCHEMAS,
};

#[derive(Clone, PartialEq, Debug)]
pub enum RuntimePropHint {
    Vec2 { speed: f64 },
    AngleDeg,
    Num { speed: f64, min: f64, max: f64 },
    Int { speed: f64, min: i64, max: i64 },
    Bool,
    Text,
    Enum(Vec<Cow<'static, str>>),
    Color,
    Asset { filter: Vec<Cow<'static, str>> },
}

fn borrowed_cows(items: &'static [&'static str]) -> Vec<Cow<'static, str>> {
    items.iter().copied().map(Cow::Borrowed).collect()
}

impl From<PropHint> for RuntimePropHint {
    fn from(hint: PropHint) -> Self {
        match hint {
            PropHint::Vec2 { speed } => Self::Vec2 { speed },
            PropHint::AngleDeg => Self::AngleDeg,
            PropHint::Num { speed, min, max } => Self::Num { speed, min, max },
            PropHint::Int { speed, min, max } => Self::Int { speed, min, max },
            PropHint::Bool => Self::Bool,
            PropHint::Text => Self::Text,
            PropHint::Enum(options) => Self::Enum(borrowed_cows(options)),
            PropHint::Color => Self::Color,
            PropHint::Asset { filter } => Self::Asset {
                filter: borrowed_cows(filter),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct RuntimePropSchema {
    pub key: Cow<'static, str>,
    pub label: Cow<'static, str>,
    pub doc: Cow<'static, str>,
    pub default_value: PropValue,
    pub hint: RuntimePropHint,
    pub read_only: bool,
}

impl RuntimePropSchema {
    pub fn matches_default(&self, value: &PropValue) -> bool {
        self.default_value.approx_eq(value)
    }
}

impl From<&'static PropSchema> for RuntimePropSchema {
    fn from(prop: &'static PropSchema) -> Self {
        Self {
            key: Cow::Borrowed(prop.key),
            label: Cow::Borrowed(prop.label),
            doc: Cow::Borrowed(prop.doc),
            default_value: prop.default_value.to_prop_value(),
            hint: RuntimePropHint::from(prop.hint),
            read_only: prop.read_only,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RuntimeSignalSchema {
    pub name: Cow<'static, str>,
    pub payload: Vec<Cow<'static, str>>,
}

impl From<&'static SignalTypeSchema> for RuntimeSignalSchema {
    fn from(sig: &'static SignalTypeSchema) -> Self {
        Self {
            name: Cow::Borrowed(sig.name),
            payload: borrowed_cows(sig.payload),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RuntimeNodeTypeSchema {
    pub type_name: Cow<'static, str>,
    pub description: Cow<'static, str>,
    pub inherits: Option<Cow<'static, str>>,
    pub props: Vec<RuntimePropSchema>,
    pub signals: Vec<RuntimeSignalSchema>,
    pub abstract_class: bool,
    /// `None` for built-in node types.
    pub plugin_id: Option<String>,
}

impl From<&'static NodeTypeSchema> for RuntimeNodeTypeSchema {
    fn from(schema: &'static NodeTypeSchema) -> Self {
        Self {
            type_name: Cow::Borrowed(schema.type_name),
            description: Cow::Borrowed(schema.description),
            inherits: schema.inherits.map(Cow::Borrowed),
            props: schema.props.iter().map(RuntimePropSchema::from).collect(),
            signals: schema
                .signals
                .iter()
                .map(RuntimeSignalSchema::from)
                .collect(),
            abstract_class: schema.abstract_class,
            plugin_id: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NodeSchemaRegistry {
    schemas: Vec<RuntimeNodeTypeSchema>,
    by_name: HashMap<String, usize>,
}

impl NodeSchemaRegistry {
    pub fn new() -> Self {
        let mut reg = Self {
            schemas: Vec::with_capacity(NODE_SCHEMAS.len()),
            by_name: HashMap::with_capacity(NODE_SCHEMAS.len()),
        };
        for &schema in NODE_SCHEMAS {
            let idx = reg.schemas.len();
            reg.by_name.insert(schema.type_name.to_string(), idx);
            reg.schemas.push(RuntimeNodeTypeSchema::from(schema));
        }
        reg
    }

    pub fn register(
        &mut self,
        schema: RuntimeNodeTypeSchema,
    ) -> std::result::Result<(), SchemaError> {
        let type_name = schema.type_name.as_ref();
        ensure_non_empty_type(type_name)?;
        self.ensure_unique_type(&schema)?;
        self.ensure_valid_base(type_name, schema.inherits.as_deref())?;
        if let Some(key) = first_duplicate(schema.props.iter().map(|p| p.key.as_ref())) {
            return Err(SchemaError::DuplicateProp {
                type_name: type_name.to_string(),
                key: key.to_string(),
            });
        }
        if let Some(name) = first_duplicate(schema.signals.iter().map(|s| s.name.as_ref())) {
            return Err(SchemaError::DuplicateSignal {
                type_name: type_name.to_string(),
                name: name.to_string(),
            });
        }

        let idx = self.schemas.len();
        self.by_name.insert(type_name.to_string(), idx);
        self.schemas.push(schema);
        Ok(())
    }

    fn ensure_unique_type(
        &self,
        schema: &RuntimeNodeTypeSchema,
    ) -> std::result::Result<(), SchemaError> {
        let type_name = schema.type_name.as_ref();
        if let Some(existing) = self.get(type_name) {
            return Err(SchemaError::DuplicateNodeType {
                type_name: type_name.to_string(),
                existing_owner: format_owner(existing.plugin_id.as_deref()),
                new_owner: format_owner(schema.plugin_id.as_deref()),
            });
        }
        Ok(())
    }

    fn ensure_valid_base(
        &self,
        type_name: &str,
        inherits: Option<&str>,
    ) -> std::result::Result<(), SchemaError> {
        let Some(parent) = inherits else {
            return Err(SchemaError::MissingBaseType {
                type_name: type_name.to_string(),
            });
        };
        if parent == type_name {
            return Err(SchemaError::InheritanceCycle {
                type_name: type_name.to_string(),
            });
        }
        if !self.contains(parent) {
            return Err(SchemaError::UnknownBaseType {
                type_name: type_name.to_string(),
                inherits: parent.to_string(),
            });
        }
        Ok(())
    }

    pub fn get(&self, type_name: &str) -> Option<&RuntimeNodeTypeSchema> {
        self.by_name
            .get(type_name)
            .and_then(|&idx| self.schemas.get(idx))
    }

    pub fn contains(&self, type_name: &str) -> bool {
        self.by_name.contains_key(type_name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &RuntimeNodeTypeSchema> {
        self.schemas.iter()
    }

    /// Any inheritance tree starts from `"Node"`.
    pub fn parent(&self, type_name: &str) -> Option<&str> {
        match self.get(type_name) {
            Some(schema) => schema.inherits.as_deref(),
            None if type_name != "Node" => Some("Node"),
            None => None,
        }
    }

    fn find_in_chain<'a, T>(
        &'a self,
        type_name: &'a str,
        mut visit: impl FnMut(&'a str) -> Option<T>,
    ) -> Option<T> {
        let mut current = Some(type_name);
        while let Some(curr) = current {
            if let Some(found) = visit(curr) {
                return Some(found);
            }
            current = self.parent(curr);
        }
        None
    }

    pub(crate) fn is_control(&self, type_name: &str) -> bool {
        self.is_subtype_of(type_name, "Control")
    }

    pub(crate) fn is_container(&self, type_name: &str) -> bool {
        self.is_subtype_of(type_name, "Container")
    }

    pub fn is_subtype_of(&self, type_name: &str, base: &str) -> bool {
        self.find_in_chain(type_name, |curr| (curr == base).then_some(()))
            .is_some()
    }

    pub fn find_prop(&self, type_name: &str, key: &str) -> Option<&RuntimePropSchema> {
        self.find_in_chain(type_name, |curr| {
            self.direct_props(curr).iter().find(|p| p.key == key)
        })
    }

    /// Walks from leaf to root; unknown types fall through to `"Node"`.
    pub fn inheritance_chain<'a>(&'a self, type_name: &'a str) -> Vec<&'a str> {
        let mut chain = Vec::new();
        let mut current = Some(type_name);
        while let Some(curr) = current {
            chain.push(curr);
            current = self.parent(curr);
        }
        chain
    }

    pub fn direct_props(&self, type_name: &str) -> &[RuntimePropSchema] {
        self.get(type_name)
            .map(|s| s.props.as_slice())
            .unwrap_or(&[])
    }

    /// Leaf declarations shadow ancestors.
    pub fn all_props(&self, type_name: &str) -> Vec<&RuntimePropSchema> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        for owner in self.inheritance_chain(type_name) {
            for prop in self.direct_props(owner) {
                if seen.insert(prop.key.as_ref()) {
                    out.push(prop);
                }
            }
        }
        out
    }

    pub fn all_signals(&self, type_name: &str) -> Vec<&RuntimeSignalSchema> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        for owner in self.inheritance_chain(type_name) {
            if let Some(schema) = self.get(owner) {
                for sig in &schema.signals {
                    if seen.insert(sig.name.as_ref()) {
                        out.push(sig);
                    }
                }
            }
        }
        out
    }

    pub fn to_node_type_registry(&self) -> NodeTypeRegistry {
        let mut reg = NodeTypeRegistry::empty();
        for schema in &self.schemas {
            let type_name = schema.type_name.to_string();
            let factory_type = type_name.clone();
            reg.register(
                type_name,
                Box::new(move |id| Node::new(id, factory_type.clone())),
            );
        }
        reg
    }
}

impl Default for NodeSchemaRegistry {
    /// Pre-populated with all built-in node schemas.
    fn default() -> Self {
        Self::new()
    }
}

fn ensure_non_empty_type(type_name: &str) -> std::result::Result<(), SchemaError> {
    if type_name.is_empty() {
        return Err(SchemaError::EmptyNodeType);
    }
    Ok(())
}

fn format_owner(plugin_id: Option<&str>) -> String {
    plugin_id
        .map(|id| format!("plugin `{id}`"))
        .unwrap_or_else(|| "built-in engine".to_string())
}

fn first_duplicate<'a>(items: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut seen = HashSet::new();
    items.into_iter().find(|&item| !seen.insert(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_matches_static_schemas() {
        let reg = NodeSchemaRegistry::new();
        for &static_schema in NODE_SCHEMAS {
            let dyn_schema = reg
                .get(static_schema.type_name)
                .expect("built-in type must exist");
            assert_eq!(dyn_schema.abstract_class, static_schema.abstract_class);
            assert_eq!(dyn_schema.inherits.as_deref(), static_schema.inherits);
            let static_keys: Vec<&str> = crate::schema::all_props(static_schema.type_name)
                .into_iter()
                .map(|p| p.key)
                .collect();
            let dyn_keys: Vec<&str> = reg
                .all_props(static_schema.type_name)
                .into_iter()
                .map(|p| p.key.as_ref())
                .collect();
            assert_eq!(dyn_keys, static_keys);
        }
        assert_eq!(reg.signal_names("Button"), vec!["pressed"]);
        assert_eq!(
            reg.signal_names("Area2D"),
            vec!["body_entered", "body_exited", "area_entered", "area_exited"]
        );
        assert_eq!(
            reg.signal_signatures("AnimationPlayer"),
            vec![
                ("animation_started", vec!["str"]),
                ("animation_finished", vec!["str"]),
                ("animation_changed", vec!["str", "str"]),
            ]
        );
    }

    #[test]
    fn plugin_node_inherits_props_signals_and_overrides_leaf_defaults() {
        let mut reg = NodeSchemaRegistry::new();
        reg.register(dialogue_schema("DialogueBox", "Button", "dialogue"))
            .unwrap();

        assert_eq!(
            reg.inheritance_chain("DialogueBox"),
            vec!["DialogueBox", "Button", "Control", "Node2D", "Node"]
        );

        let props = reg.all_props("DialogueBox");
        assert_eq!(props.iter().filter(|p| p.key == "color").count(), 1);
        let color = props.iter().find(|p| p.key == "color").unwrap();
        assert_eq!(color.default_value, PropValue::Color(200, 220, 255, 255));
        assert!(props.iter().any(|p| p.key == "typing_speed"));
        assert!(props.iter().any(|p| p.key == "position"));
        assert_eq!(
            reg.signal_names("DialogueBox"),
            vec!["dialogue_finished", "pressed"]
        );

        let node_reg = reg.to_node_type_registry();
        assert!(node_reg.contains("DialogueBox"));
        let created = node_reg
            .create(crate::NodeId::from("dlg"), "DialogueBox")
            .unwrap();
        assert_eq!(created.type_name, "DialogueBox");
    }

    #[test]
    fn register_rejects_invalid_schemas() {
        let mut reg = NodeSchemaRegistry::new();
        reg.register(dialogue_schema("DialogueBox", "Control", "dialogue"))
            .unwrap();

        assert!(matches!(
            reg.register_dialogue_err("", "Node", "dialogue"),
            SchemaError::EmptyNodeType
        ));

        let dup = reg.register_dialogue_err("DialogueBox", "Control", "other_plugin");
        assert!(matches!(dup, SchemaError::DuplicateNodeType { .. }));
        assert!(dup.to_string().contains("plugin `dialogue`"));
        assert!(dup.to_string().contains("plugin `other_plugin`"));

        let builtin_dup = reg.register_dialogue_err("Sprite2D", "Node2D", "other_plugin");
        assert!(builtin_dup.to_string().contains("built-in engine"));

        let mut no_base = dialogue_schema("NoBase", "Node", "dialogue");
        no_base.inherits = None;
        assert!(matches!(
            reg.register(no_base).unwrap_err(),
            SchemaError::MissingBaseType { .. }
        ));

        assert!(matches!(
            reg.register_dialogue_err("Orphan", "DoesNotExist", "dialogue"),
            SchemaError::UnknownBaseType { .. }
        ));
        assert!(matches!(
            reg.register_dialogue_err("LoopNode", "LoopNode", "dialogue"),
            SchemaError::InheritanceCycle { .. }
        ));

        let mut dup_prop = dialogue_schema("DupProp", "Node", "dialogue");
        dup_prop.props.push(dup_prop.props[0].clone());
        assert!(matches!(
            reg.register(dup_prop).unwrap_err(),
            SchemaError::DuplicateProp { .. }
        ));

        let mut dup_signal = dialogue_schema("DupSig", "Node", "dialogue");
        dup_signal.signals.push(dup_signal.signals[0].clone());
        assert!(matches!(
            reg.register(dup_signal).unwrap_err(),
            SchemaError::DuplicateSignal { .. }
        ));
    }

    #[test]
    fn queries_respect_inheritance_and_shadowing() {
        let mut reg = NodeSchemaRegistry::new();
        reg.register(dialogue_schema("DialogueBox", "Button", "dialogue"))
            .unwrap();

        assert!(reg.is_subtype_of("DialogueBox", "DialogueBox"));
        assert!(reg.is_subtype_of("DialogueBox", "Button"));
        assert!(reg.is_subtype_of("DialogueBox", "Control"));
        assert!(reg.is_subtype_of("DialogueBox", "Node"));
        assert!(!reg.is_subtype_of("DialogueBox", "Sprite2D"));
        assert!(reg.is_subtype_of("UnknownCustom", "Node"));
        assert!(!reg.is_subtype_of("UnknownCustom", "Node2D"));
        assert_eq!(reg.parent("DialogueBox"), Some("Button"));
        assert_eq!(reg.parent("Node"), None);
        assert_eq!(reg.parent("UnknownCustom"), Some("Node"));

        let color = reg.find_prop("DialogueBox", "color").unwrap();
        assert_eq!(color.default_value, PropValue::Color(200, 220, 255, 255));
        assert!(color.matches_default(&PropValue::Color(200, 220, 255, 255)));
        assert!(!color.matches_default(&PropValue::Color(0, 0, 0, 255)));
        assert!(reg.find_prop("DialogueBox", "position").is_some());
        assert!(reg.find_prop("DialogueBox", "no_such_prop").is_none());
    }

    #[test]
    fn prop_value_approx_eq_handles_floats_and_mismatched_variants() {
        assert!(PropValue::Num(0.1 + 0.2).approx_eq(&PropValue::Num(0.3)));
        assert!(!PropValue::Num(1.0).approx_eq(&PropValue::Num(2.0)));
        assert!(PropValue::Vec2(0.1 + 0.2, 2.0).approx_eq(&PropValue::Vec2(0.3, 2.0)));
        assert!(!PropValue::Int(1).approx_eq(&PropValue::Num(1.0)));
    }

    impl NodeSchemaRegistry {
        fn signal_names(&self, type_name: &str) -> Vec<&str> {
            self.all_signals(type_name)
                .into_iter()
                .map(|s| s.name.as_ref())
                .collect()
        }

        fn signal_signatures(&self, type_name: &str) -> Vec<(&str, Vec<&str>)> {
            self.all_signals(type_name)
                .into_iter()
                .map(|s| {
                    (
                        s.name.as_ref(),
                        s.payload.iter().map(AsRef::as_ref).collect(),
                    )
                })
                .collect()
        }

        fn register_dialogue_err(
            &mut self,
            type_name: &str,
            inherits: &str,
            plugin: &str,
        ) -> SchemaError {
            self.register(dialogue_schema(type_name, inherits, plugin))
                .unwrap_err()
        }
    }

    fn dialogue_schema(type_name: &str, inherits: &str, plugin: &str) -> RuntimeNodeTypeSchema {
        RuntimeNodeTypeSchema {
            type_name: Cow::Owned(type_name.to_string()),
            description: Cow::Borrowed("Interactive dialogue box."),
            inherits: Some(Cow::Owned(inherits.to_string())),
            props: vec![
                RuntimePropSchema {
                    key: Cow::Borrowed("typing_speed"),
                    label: Cow::Borrowed("Typing Speed"),
                    doc: Cow::Borrowed("Characters revealed per second."),
                    default_value: PropValue::Num(30.0),
                    hint: RuntimePropHint::Num {
                        speed: 1.0,
                        min: 1.0,
                        max: 200.0,
                    },
                    read_only: false,
                },
                RuntimePropSchema {
                    key: Cow::Borrowed("color"),
                    label: Cow::Borrowed("Color"),
                    doc: Cow::Borrowed("Dialogue text tint."),
                    default_value: PropValue::Color(200, 220, 255, 255),
                    hint: RuntimePropHint::Color,
                    read_only: false,
                },
            ],
            signals: vec![RuntimeSignalSchema {
                name: Cow::Borrowed("dialogue_finished"),
                payload: vec![Cow::Borrowed("str")],
            }],
            abstract_class: false,
            plugin_id: Some(plugin.to_string()),
        }
    }
}
