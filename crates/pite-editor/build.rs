// SPDX-License-Identifier: MIT OR Apache-2.0
//! Generates `pite.pyi` (type stubs) and `pite.py` (source sibling for the
//! type checker) into `$OUT_DIR`. `lsp.rs` embeds them via
//! `include_str!(concat!(env!("OUT_DIR"), "/pite.pyi"))`, so the shipped
//! stubs can never drift from the schema — adding a type to
//! `pite_core::NODE_SCHEMAS` auto-adds its stub class.
//!
//! The pyclass hierarchy is flatter than the schema chain because abstract
//! bases (`Control`, `CollisionObject2D`, `PhysicsBody2D`) have no Python
//! class. The generator walks schema inheritance and skips abstract nodes.

use std::fmt::Write;

use pite_core::{NodeTypeSchema, NODE_SCHEMAS};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../pite-core/src/schema.rs");
    println!("cargo:rerun-if-changed=../pite-core/src/nodes");

    // The list of types is schema-derived; the class *bodies* are hand-
    // mapped below (see `class_members`) to match each pyclass's actual
    // `pite_props!` declarations exactly. A test in `src/lsp.rs` fails if
    // a concrete schema type has no emitted class, so schema additions
    // can't silently land without a stub.
    let stubs = generate_stub();
    let source = generate_source();
    let out = std::env::var("OUT_DIR").expect("OUT_DIR set by cargo");
    std::fs::write(std::path::Path::new(&out).join("pite.pyi"), &stubs).expect("write pite.pyi");
    std::fs::write(std::path::Path::new(&out).join("pite.py"), source).expect("write pite.py");

    // Optional copy at a caller-chosen path. The PyPI job sets this so the
    // published wheel and the editor's embedded stubs are the same bytes.
    println!("cargo:rerun-if-env-changed=PITE_STUB_OUT");
    if let Ok(dest) = std::env::var("PITE_STUB_OUT") {
        if let Some(parent) = std::path::Path::new(&dest).parent() {
            std::fs::create_dir_all(parent).expect("create PITE_STUB_OUT parent");
        }
        std::fs::write(&dest, stubs).expect("write PITE_STUB_OUT");
    }

    generate_docs();
}

/// Concrete types, parent-first. `Node` is the root; `pite_core::NODE_SCHEMAS`
/// already lists types in a topological order that respects the parent
/// relationship, so a straight filter preserves it.
fn concrete_types() -> Vec<&'static NodeTypeSchema> {
    NODE_SCHEMAS
        .iter()
        .copied()
        .filter(|s| !s.abstract_class)
        .collect()
}

fn python_parent(type_name: &str) -> Option<&'static str> {
    let mut current = pite_core::node_type_schema(type_name)?.inherits;
    while let Some(name) = current {
        let schema = pite_core::node_type_schema(name)?;
        if !schema.abstract_class {
            return Some(schema.type_name);
        }
        current = schema.inherits;
    }
    None
}

/// The exact member list a pyclass exposes. Kept in hand-parity with
/// `crates/pite-script/src/python/nodes/*.rs` — every entry here corresponds to a
/// `pite_props!` accessor, an explicit `#[getter]`, or a `#[pymethods]`
/// callable. The `generated_stub_covers_pyclass_surface` test in `src/lsp.rs`
/// catches missing *classes*; missing *members* fall through to
/// `__getattr__`/`__setattr__` on `Node` and stay silent at runtime, so
/// they're caught by inspection rather than a test. When adding a pyclass
/// accessor, add it here too.
fn class_members(type_name: &str) -> &'static [&'static str] {
    match type_name {
        "Node" => &[
            "node_path: str",
            "def get_node(self, path: str) -> Node: ...",
            "def get_custom_property(self, key: str) -> Any: ...",
            "def set_custom_property(self, key: str, value: Any) -> None: ...",
            "def remove_custom_property(self, key: str) -> bool: ...",
            "def _ready(self) -> None: ...",
            "def _process(self, delta: float) -> None: ...",
            "def _physics_process(self, delta: float) -> None: ...",
            "def __getattr__(self, name: str) -> Any: ...",
            "def __setattr__(self, name: str, value: Any) -> None: ...",
        ],
        "Node2D" => &["position: Vec2", "rotation: float"],
        "Sprite2D" => &["texture: str", "atlas: str", "frame: str"],
        "AnimatedSprite2D" => &[
            "atlas: str",
            "animation: str",
            "frame: int",
            "speed_scale: float",
            "playing: bool",
            "autoplay: str",
            "animation_finished: Signal",
            "animation_looped: Signal",
            "def play(self, animation: str | None = None, loop_override: bool | None = None) -> None: ...",
            "def pause(self) -> None: ...",
            "def stop(self) -> None: ...",
            "def is_playing(self) -> bool: ...",
        ],
        "AnimationPlayer" => &[
            "library: str",
            "autoplay: str",
            "current_animation: str",
            "speed_scale: float",
            "playing: bool",
            "process_mode: str",
            "blend_time: float",
            "animation_started: Signal",
            "animation_finished: Signal",
            "animation_changed: Signal",
            "def play(self, name: str | None = None, custom_blend: float = -1.0, custom_speed: float = 1.0, from_end: bool = False) -> None: ...",
            "def play_backwards(self, name: str | None = None, custom_blend: float = -1.0) -> None: ...",
            "def pause(self) -> None: ...",
            "def stop(self, keep_state: bool = False) -> None: ...",
            "def seek(self, seconds: float, update: bool = True, fire_methods: bool = False) -> None: ...",
            "def advance(self, delta: float) -> None: ...",
            "def queue(self, name: str) -> None: ...",
            "def clear_queue(self) -> None: ...",
            "def is_playing(self) -> bool: ...",
            "def get_current_animation_position(self) -> float: ...",
            "def get_current_animation_length(self) -> float: ...",
            "def has_animation(self, name: str) -> bool: ...",
            "def get_animation_list(self) -> list[str]: ...",
        ],
        "Camera2D" => &[
            "zoom: float",
            "smoothing: bool",
            "smoothing_speed: float",
            "limit_left: int",
            "limit_top: int",
            "limit_right: int",
            "limit_bottom: int",
        ],
        "CollisionShape2D" => &[
            "shape: str",
            "size: Vec2",
            "radius: float",
            "height: float",
            "disabled: bool",
        ],
        "Area2D" => &[
            "collision_layer: int",
            "collision_mask: int",
            "body_entered: Signal",
            "body_exited: Signal",
            "area_entered: Signal",
            "area_exited: Signal",
        ],
        "StaticBody2D" => &[
            "collision_layer: int",
            "collision_mask: int",
            "friction: float",
            "restitution: float",
        ],
        "CharacterBody2D" => &[
            "velocity: Vec2",
            "up_direction: Vec2",
            "friction: float",
            "restitution: float",
            "collision_layer: int",
            "collision_mask: int",
            "is_on_floor: bool",
            "is_on_wall: bool",
            "is_on_ceiling: bool",
            "def move_and_slide(self) -> bool: ...",
        ],
        "RigidBody2D" => &[
            "mass: float",
            "gravity_scale: float",
            "restitution: float",
            "friction: float",
            "lock_rotation: bool",
            "collision_layer: int",
            "collision_mask: int",
            "def apply_impulse(self, impulse: tuple[float, float] | Vec2) -> None: ...",
            "def apply_force(self, force: tuple[float, float] | Vec2) -> None: ...",
        ],
        "Timer" => &[
            "wait_time: float",
            "current_elapsed: float",
            "timeout: Signal",
        ],
        "Label" => &[
            "text: str",
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "font_size: float",
            "font: str",
            "color: tuple[int, int, int, int]",
        ],
        "Button" => &[
            "text: str",
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "font_size: float",
            "font: str",
            "color: tuple[int, int, int, int]",
            "disabled: bool",
            "pressed: Signal",
        ],
        "HBoxContainer" | "VBoxContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "spacing: float",
            "alignment: str",
        ],
        "CenterContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "use_top_left: bool",
        ],
        "HFlowContainer" | "VFlowContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "h_separation: float",
            "v_separation: float",
            "alignment: str",
        ],
        "GridContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "columns: int",
            "h_separation: float",
            "v_separation: float",
        ],
        "MarginContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "margin_left: float",
            "margin_top: float",
            "margin_right: float",
            "margin_bottom: float",
        ],
        "ScrollContainer" => &[
            "size: Vec2",
            "custom_minimum_size: Vec2",
            "size_flags_horizontal: str",
            "size_flags_vertical: str",
            "color: tuple[int, int, int, int]",
            "font_size: float",
            "font: str",
            "scroll_horizontal: float",
            "scroll_vertical: float",
            "horizontal_scroll_mode: str",
            "vertical_scroll_mode: str",
        ],
        _ => &[],
    }
}

fn emit_class(out: &mut String, schema: &'static NodeTypeSchema) {
    match python_parent(schema.type_name) {
        Some(parent) => {
            let _ = writeln!(out, "class {}({}):", schema.type_name, parent);
        }
        None => {
            let _ = writeln!(out, "class {}:", schema.type_name);
        }
    }
    let members = class_members(schema.type_name);
    if members.is_empty() {
        out.push_str("    ...\n\n");
        return;
    }
    for m in members {
        out.push_str("    ");
        out.push_str(m);
        out.push('\n');
    }
    out.push('\n');
}

/// Module-level surface — `Signal`, `Vec2`, `InputQuery`, free functions.
/// Hand-written because it's not schema-derived (no node type owns these).
/// Kept in sync with `crates/pite-script/src/python/mod.rs` and `vec2.rs`.
const HEADER: &str = "\
# SPDX-License-Identifier: MIT OR Apache-2.0
# AUTO-GENERATED from pite_core::NODE_SCHEMAS — do not edit by hand.
# Regenerate by building pite-editor; source in crates/pite-editor/build.rs.
from __future__ import annotations

from typing import Any, Callable, Generic, Iterator, TypeVar, overload

_T = TypeVar(\"_T\")

class Signal(Generic[_T]):
    def emit(self, *values: _T) -> None: ...
    def connect(self, handler: Callable[..., None]) -> None: ...

@overload
def signal() -> Signal[None]: ...
@overload
def signal(first: type[_T], *rest: type[object]) -> Signal[_T]: ...

class Vec2:
    x: float
    y: float
    def __init__(self, x: float = 0.0, y: float = 0.0) -> None: ...
    def __add__(self, other: Vec2 | tuple[float, float]) -> Vec2: ...
    def __sub__(self, other: Vec2 | tuple[float, float]) -> Vec2: ...
    def __mul__(self, scalar: float) -> Vec2: ...
    def __rmul__(self, scalar: float) -> Vec2: ...
    def __truediv__(self, scalar: float) -> Vec2: ...
    def __iadd__(self, other: Vec2 | tuple[float, float]) -> Vec2: ...
    def __isub__(self, other: Vec2 | tuple[float, float]) -> Vec2: ...
    def __imul__(self, scalar: float) -> Vec2: ...
    def __itruediv__(self, scalar: float) -> Vec2: ...
    def __len__(self) -> int: ...
    def __getitem__(self, idx: int) -> float: ...
    def __setitem__(self, idx: int, val: float) -> None: ...
    def __iter__(self) -> Iterator[float]: ...
    def length(self) -> float: ...
    def normalized(self) -> Vec2: ...
    def to_tuple(self) -> tuple[float, float]: ...

class InputQuery:
    def __getattr__(self, name: str) -> bool: ...

class InputAction:
    def held(self, name: str) -> bool: ...
    def pressed(self, name: str) -> bool: ...
    def released(self, name: str) -> bool: ...
    def axis(self, negative: str, positive: str) -> float: ...
    def vector(self, left: str, right: str, up: str, down: str) -> Vec2: ...

class PropertyTweener:
    def ease(self, name: str) -> PropertyTweener: ...
    def trans(self, name: str) -> PropertyTweener: ...
    def from_(self, val: Any) -> PropertyTweener: ...
    def delay(self, seconds: float) -> PropertyTweener: ...
    def property(self, target: Any, prop: str, final_val: Any, duration: float) -> PropertyTweener: ...
    def callback(self, func: Any, delay: float = ...) -> Tween: ...
    def interval(self, duration: float) -> Tween: ...
    def parallel(self) -> Tween: ...
    def loops(self, count: int) -> Tween: ...
    def on_finished(self, func: Any) -> Tween: ...
    def kill(self) -> None: ...

class Tween:
    def property(self, target: Any, prop: str, final_val: Any, duration: float) -> PropertyTweener: ...
    def callback(self, func: Any, delay: float = ...) -> Tween: ...
    def interval(self, duration: float) -> Tween: ...
    def parallel(self) -> Tween: ...
    def loops(self, count: int) -> Tween: ...
    def on_finished(self, func: Any) -> Tween: ...
    def pause(self) -> Tween: ...
    def play(self) -> Tween: ...
    def stop(self) -> Tween: ...
    def kill(self) -> None: ...
    def is_running(self) -> bool: ...

def tween() -> Tween: ...

held: InputQuery
pressed: InputQuery
released: InputQuery
action: InputAction

class ChildDescriptor:
    def __get__(self, instance: object, owner: type[object] | None = None) -> Node: ...

class NodeDescriptor:
    def __get__(self, instance: object, owner: type[object] | None = None) -> Node: ...

def mouse() -> Vec2: ...
def frames(atlas: str) -> list[str]: ...
def play(path: str, volume: float = ..., bus: str = ...) -> int: ...
def stop(id: int) -> None: ...
def set_volume(id: int, volume: float) -> None: ...
def is_playing(id: int) -> bool: ...
def set_bus_volume(bus: str, volume: float) -> None: ...
def bus_volume(bus: str) -> float: ...
def set_bus_muted(bus: str, muted: bool) -> None: ...
def is_bus_muted(bus: str) -> bool: ...
def stop_bus(bus: str) -> None: ...
def save(name: str, data: Any) -> str: ...
def load(name: str, default: Any = ...) -> Any: ...
def user_path(rel: str = ...) -> str: ...
def change_scene(path: str) -> None: ...
def reload_scene() -> None: ...
def child(name: str) -> ChildDescriptor: ...
def node(path: str) -> NodeDescriptor: ...
def raycast(from_pos: tuple[float, float] | Vec2, to_pos: tuple[float, float] | Vec2, mask: int = ...) -> dict[str, Any] | None: ...

";

fn generate_stub() -> String {
    let mut out = String::from(HEADER);
    for schema in concrete_types() {
        emit_class(&mut out, schema);
    }
    out
}

fn generate_source() -> String {
    "\
# SPDX-License-Identifier: MIT OR Apache-2.0
\"\"\"Source sibling for the shipped `pite.pyi` stubs.

The real `pite` module is native, registered from Rust via PyO3
(`append_to_inittab!`); there is no Python implementation. This file exists
only so type checkers resolve `import pite` to a source file — types always
come from `pite.pyi`. Never imported at runtime; never put on `sys.path`.
\"\"\"
"
    .to_string()
}

// ---------------------------------------------------------------------------
// docs/reference/nodes/*.md — one markdown file per concrete node type,
// plus an index. Written into the workspace `docs/` tree (skipped when
// unchanged so `git status` stays quiet unless the schema actually moved).
// ---------------------------------------------------------------------------

fn node_has_children(type_name: &str) -> bool {
    NODE_SCHEMAS.iter().any(|s| s.inherits == Some(type_name))
}

fn node_doc_rel_path(type_name: &str) -> String {
    if node_has_children(type_name) {
        format!("{type_name}/index.md")
    } else {
        format!("{type_name}.md")
    }
}

fn generate_docs() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let root = std::path::Path::new(&manifest)
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let dir = root.join("docs").join("reference").join("nodes");
    std::fs::create_dir_all(&dir).expect("create docs dir");

    for schema in NODE_SCHEMAS {
        let rel = node_doc_rel_path(schema.type_name);
        let dest = dir.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).expect("create node docs subdir");
        }
        write_if_changed(&dest, &render_node_doc(schema));

        // Remove stale flat/nested counterpart if a node gained or lost children.
        let flat = dir.join(format!("{}.md", schema.type_name));
        let nested_dir = dir.join(schema.type_name);
        if node_has_children(schema.type_name) {
            if flat.is_file() {
                let _ = std::fs::remove_file(&flat);
            }
        } else if nested_dir.is_dir() {
            let _ = std::fs::remove_dir_all(&nested_dir);
        }
    }

    let mut index = String::from(
        "---\n\
         icon: lucide/network\n\
         ---\n\n\
         # Node Reference\n\n\
         Every node type in the engine, derived from `pite_core::NODE_SCHEMAS` \
         at build time. Do not edit these files by hand — `crates/pite-editor/build.rs` \
         rewrites them whenever the schema changes.\n\n",
    );
    render_node_tree(None, 0, &mut index);
    write_if_changed(&dir.join("index.md"), &index);
}

fn render_node_tree(parent: Option<&str>, depth: usize, out: &mut String) {
    let mut children: Vec<&pite_core::NodeTypeSchema> = NODE_SCHEMAS
        .iter()
        .copied()
        .filter(|s| s.inherits == parent)
        .collect();
    children.sort_unstable_by_key(|s| s.type_name);

    let indent = "    ".repeat(depth);
    for child in children {
        let name = child.type_name;
        let desc = child.description;
        let abstract_tag = if child.abstract_class {
            " *(abstract)*"
        } else {
            ""
        };
        let link = node_doc_rel_path(name);
        out.push_str(&format!(
            "{indent}- [`{name}`]({link}){abstract_tag} — {desc}\n"
        ));
        render_node_tree(Some(name), depth + 1, out);
    }
}

fn write_if_changed(path: &std::path::Path, content: &str) {
    if let Ok(existing) = std::fs::read_to_string(path) {
        if existing == content {
            return;
        }
    }
    std::fs::write(path, content).expect("write docs file");
}

fn render_node_doc(schema: &pite_core::NodeTypeSchema) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", schema.type_name));
    if schema.abstract_class {
        out.push_str("*Abstract base node — cannot be instantiated directly.*\n\n");
    }
    out.push_str(&format!("{}\n\n", schema.description));

    let chain = pite_core::inheritance_chain(schema.type_name);
    let ancestors: Vec<&str> = chain
        .iter()
        .copied()
        .filter(|n| *n != schema.type_name)
        .collect();
    if !ancestors.is_empty() {
        let links: Vec<String> = ancestors.iter().map(|n| format!("`{n}`")).collect();
        out.push_str(&format!("**Inherits:** {}\n\n", links.join(" → ")));
    }

    let mut seen_keys = std::collections::HashSet::new();
    let mut sections: Vec<(&str, Vec<&pite_core::PropSchema>)> = Vec::new();
    for owner in &chain {
        let props = pite_core::type_props(owner);
        let unshadowed: Vec<&pite_core::PropSchema> =
            props.iter().filter(|p| seen_keys.insert(p.key)).collect();
        if !unshadowed.is_empty() {
            sections.push((*owner, unshadowed));
        }
    }
    if sections.is_empty() {
        out.push_str("_No properties._\n");
        return out;
    }
    out.push_str("## Properties\n\n");
    for (owner, props) in sections {
        out.push_str(&format!("### {}\n\n", owner));
        out.push_str("| Property | Type | Default | Description |\n");
        out.push_str("|---|---|---|---|\n");
        for p in props {
            let ty = default_type_name(&p.default_value);
            let default = format_default(&p.default_value);
            let doc = if p.doc.is_empty() { "—" } else { p.doc };
            out.push_str(&format!(
                "| `{}` | {} | {} | {} |\n",
                p.key, ty, default, doc
            ));
        }
        out.push('\n');
    }
    out
}

fn default_type_name(v: &pite_core::DefaultPropValue) -> &'static str {
    use pite_core::DefaultPropValue::*;
    match v {
        Str(_) => "str",
        Num(_) => "number",
        Int(_) => "int",
        Bool(_) => "bool",
        Vec2(_, _) => "vec2",
        Color(_) => "color",
    }
}

fn format_default(v: &pite_core::DefaultPropValue) -> String {
    use pite_core::DefaultPropValue::*;
    match v {
        Str(s) => format!("`{:?}`", s),
        Num(n) => format!("`{}`", n),
        Int(i) => format!("`{}`", i),
        Bool(b) => format!("`{}`", b),
        Vec2(x, y) => format!("`({}, {})`", x, y),
        Color([r, g, b, a]) => format!("`#{:02x}{:02x}{:02x}{:02x}`", r, g, b, a),
    }
}
