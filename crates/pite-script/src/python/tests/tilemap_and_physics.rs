// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for Python tilemap, physics body, and user-persistence APIs.

use super::{fixture, test_dir};
use crate::python::*;
use crate::ScriptBackend;

#[test]
fn tilemap2d_python_api_methods() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    crate::python::ensure_init();

    pyo3::Python::attach(|py| {
        let host = std::sync::Arc::new(crate::host::ScriptHost::new(pite_core::NodeTree::new()));
        crate::host::set_current_host(host.clone());

        let mut doc = pite_scene::tilemap::TileMapDoc::new("res://tiles.ptatlas", 16, 16);
        let layer = pite_scene::tilemap::TileMapLayer::new("ground");
        doc.layers.push(layer);
        doc.set_cell(0, 1, 2, "grass");
        host.set_tilemap_doc("Root/Map", doc);

        let pite_mod = py.import("pite").unwrap();
        let tilemap_cls = pite_mod.getattr("TileMap2D").unwrap();
        let node = tilemap_cls.call0().unwrap();
        node.setattr("node_path", "Root/Map").unwrap();

        // tile_size
        let ts: (u32, u32) = node.getattr("tile_size").unwrap().extract().unwrap();
        assert_eq!(ts, (16, 16));

        // layers
        let layers: Vec<String> = node.getattr("layers").unwrap().extract().unwrap();
        assert_eq!(layers, vec!["ground"]);

        // get_cell
        let cell: Option<String> = node
            .call_method1("get_cell", (1, 2))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(cell, Some("grass".to_string()));

        // set_cell
        node.call_method1("set_cell", (3, 4, "stone")).unwrap();
        let cell2: Option<String> = node
            .call_method1("get_cell", (3, 4))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(cell2, Some("stone".to_string()));

        // get_used_cells
        let used: Vec<(i32, i32)> = node
            .call_method1("get_used_cells", (0,))
            .unwrap()
            .extract()
            .unwrap();
        assert!(used.contains(&(1, 2)));
        assert!(used.contains(&(3, 4)));

        // erase_cell
        let erased: bool = node
            .call_method1("erase_cell", (1, 2))
            .unwrap()
            .extract()
            .unwrap();
        assert!(erased);
        let cell_erased: Option<String> = node
            .call_method1("get_cell", (1, 2))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(cell_erased, None);

        // world_to_map / map_to_world
        let coord: (i32, i32) = node
            .call_method1("world_to_map", (32.0, 48.0))
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(coord, (2, 3));
        let wpos: pyo3::Bound<'_, pyo3::PyAny> = node.call_method1("map_to_world", (2, 3)).unwrap();
        let wx: f32 = wpos.getattr("x").unwrap().extract().unwrap();
        let wy: f32 = wpos.getattr("y").unwrap().extract().unwrap();
        assert_eq!((wx, wy), (40.0, 56.0));

        // clear
        node.call_method0("clear").unwrap();
        let used_after: Vec<(i32, i32)> = node
            .call_method1("get_used_cells", (0,))
            .unwrap()
            .extract()
            .unwrap();
        assert!(used_after.is_empty());
    });
}

#[test]
fn noop_pass_process_is_skipped_and_inheritance_works() {
    let dir = std::env::temp_dir().join(format!("pite-noop-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("inherit.py");
    std::fs::write(
        &script,
        r#"
import pite

class BasePass(pite.Node2D):
    def _process(self, delta: float) -> None:
        pass

class ChildPass(BasePass):
    pass

class ChildOverride(BasePass):
    def _process(self, delta: float) -> None:
        self.position.x += delta

class BaseActive(pite.Node2D):
    def _process(self, delta: float) -> None:
        self.position.x += delta

class ChildInheritActive(BaseActive):
    pass
"#,
    )
    .unwrap();

    let mut base_pass = Pyo3Backend::new("a");
    base_pass
        .load(script.to_str().unwrap(), "BasePass")
        .unwrap();
    assert!(!base_pass.has_process());

    let mut child_pass = Pyo3Backend::new("b");
    child_pass
        .load(script.to_str().unwrap(), "ChildPass")
        .unwrap();
    assert!(!child_pass.has_process());

    let mut child_override = Pyo3Backend::new("c");
    child_override
        .load(script.to_str().unwrap(), "ChildOverride")
        .unwrap();
    assert!(child_override.has_process());

    let mut child_inherit_active = Pyo3Backend::new("d");
    child_inherit_active
        .load(script.to_str().unwrap(), "ChildInheritActive")
        .unwrap();
    assert!(child_inherit_active.has_process());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_save_load_and_user_path_round_trip() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    let dir = test_dir("user-save");
    crate::set_user_dir(Some(dir.clone()));

    let script = fixture(
        &dir,
        "save_test.py",
        r#"
import pite

class SaveTester(pite.Node):
    def _ready(self):
        assert pite.load("missing") is None
        assert pite.load("missing", {"hp": 100}) == {"hp": 100}
        saved = pite.save("slot1", {"hp": 80, "items": ["sword"]})
        assert saved.endswith("slot1.json")
        assert pite.load("user://slot1.json") == {"hp": 80, "items": ["sword"]}
        raw = pite.user_path("user://custom/notes.txt")
        assert raw.endswith("notes.txt")
        with open(raw, "w") as f:
            f.write("ok")
        try:
            pite.save("../escape", {"bad": 1})
            raise AssertionError("traversal should have failed")
        except ValueError:
            pass
"#,
    );

    let host = std::sync::Arc::new(crate::ScriptHost::new(pite_core::NodeTree::new()));
    let mut b = Pyo3Backend::new("tester");
    b.load(&script, "SaveTester").unwrap();
    crate::host::with_current_host(&host, || b.call_ready().unwrap());
    assert_eq!(
        std::fs::read_to_string(dir.join("custom").join("notes.txt")).unwrap(),
        "ok"
    );

    std::fs::write(dir.join("corrupt.json"), "{bad json").unwrap();
    let corrupt_script = fixture(
        &dir,
        "corrupt_test.py",
        r#"
import pite

class CorruptTester(pite.Node):
    def _ready(self):
        try:
            pite.load("corrupt")
            raise AssertionError("corrupt save should have failed")
        except RuntimeError:
            pass
"#,
    );
    let mut c = Pyo3Backend::new("corrupt");
    c.load(&corrupt_script, "CorruptTester").unwrap();
    let host2 = std::sync::Arc::new(crate::ScriptHost::new(pite_core::NodeTree::new()));
    crate::host::with_current_host(&host2, || c.call_ready().unwrap());

    crate::set_user_dir(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rigid_body2d_area2d_and_custom_props_round_trip() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    let dir = test_dir("rb_area");

    let mut tree = pite_core::NodeTree::new();
    let mut rb_props = pite_core::Props::default();
    rb_props.insert("mass", pite_core::PropValue::Num(2.5));
    rb_props.insert("gravity_scale", pite_core::PropValue::Num(1.0));
    rb_props.insert("restitution", pite_core::PropValue::Num(0.2));
    rb_props.insert("friction", pite_core::PropValue::Num(0.5));
    rb_props.insert("lock_rotation", pite_core::PropValue::Bool(false));
    rb_props.insert("collision_layer", pite_core::PropValue::Int(1));
    rb_props.insert("collision_mask", pite_core::PropValue::Int(1));
    tree.insert(pite_core::NodeDesc {
        id: pite_core::NodeId::from("rb"),
        name: "rb".into(),
        type_name: "RigidBody2D".into(),
        parent: None,
        props: rb_props,
        script: None,
    })
    .unwrap();

    let mut area_props = pite_core::Props::default();
    area_props.insert("collision_layer", pite_core::PropValue::Int(2));
    area_props.insert("collision_mask", pite_core::PropValue::Int(3));
    tree.insert(pite_core::NodeDesc {
        id: pite_core::NodeId::from("area"),
        name: "area".into(),
        type_name: "Area2D".into(),
        parent: None,
        props: area_props,
        script: None,
    })
    .unwrap();

    let rb_script = fixture(
        &dir,
        "rb_test.py",
        r#"
import pite

class RbTester(pite.RigidBody2D):
    def _ready(self):
        assert self.mass == 2.5
        self.mass = 4.0
        assert self.mass == 4.0
        self.gravity_scale = 0.5
        self.restitution = 0.8
        self.friction = 0.1
        self.lock_rotation = True
        self.collision_layer = 4
        self.collision_mask = 8
        self.apply_impulse((10.0, -20.0))
        self.apply_force((5.0, 0.0))
        assert self.get_custom_property("custom_k") is None
        try:
            self.set_custom_property("custom_k", "v1")
            raise AssertionError("undeclared custom prop should fail")
        except ValueError:
            pass
        assert self.remove_custom_property("custom_k") is False
"#,
    );

    let area_script = fixture(
        &dir,
        "area_test.py",
        r#"
import pite

class AreaTester(pite.Area2D):
    def _ready(self):
        assert self.collision_layer == 2
        assert self.collision_mask == 3
        self.collision_layer = 5
        self.collision_mask = 6
        assert self.collision_layer == 5
        assert self.collision_mask == 6
        self.body_entered.connect(lambda _id: None)
        self.body_exited.connect(lambda _id: None)
        self.area_entered.connect(lambda _id: None)
        self.area_exited.connect(lambda _id: None)
"#,
    );

    let host = std::sync::Arc::new(crate::ScriptHost::new(tree));
    host.declare_signals(
        "area",
        ["body_entered", "body_exited", "area_entered", "area_exited"]
            .into_iter()
            .map(|sig| (sig.to_string(), vec!["str".to_string()]))
            .collect(),
    )
    .unwrap();
    let mut rb_b = Pyo3Backend::new("rb");
    rb_b.load(&rb_script, "RbTester").unwrap();
    let mut area_b = Pyo3Backend::new("area");
    area_b.load(&area_script, "AreaTester").unwrap();

    crate::host::with_current_host(&host, || {
        rb_b.call_ready().unwrap();
        area_b.call_ready().unwrap();
    });

    let _ = std::fs::remove_dir_all(&dir);
}
