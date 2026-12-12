// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared fixtures and unit tests for the embedded Python scripting runtime.

mod signals_and_nodes;
mod tilemap_and_physics;

use std::path::{Path, PathBuf};

use super::*;
use crate::ScriptBackend;

pub(super) fn fixture(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

pub(super) fn test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pite-py-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn vendor_wheels_lists_sorted_whls() {
    let dir = test_dir("wheels");
    assert!(vendor_wheels(&dir.join("missing")).is_empty());
    std::fs::write(dir.join("b-1.0-py3-none-any.whl"), b"w").unwrap();
    std::fs::write(dir.join("a-2.0-py3-none-any.whl"), b"w").unwrap();
    std::fs::write(dir.join("notes.txt"), b"w").unwrap();
    let got = vendor_wheels(&dir);
    assert_eq!(
        got.iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        vec![
            "a-2.0-py3-none-any.whl".to_string(),
            "b-1.0-py3-none-any.whl".to_string()
        ]
    );
    std::fs::remove_dir_all(&dir).ok();
}

const MOVER: &str = r#"
import pite

class Player(pite.Node2D):
    speed: float = 200.0

    def _ready(self):
        self.position = (100.0, 200.0)

    def _process(self, delta: float):
        x, y = self.position
        self.position = (x + self.speed * delta, y)
"#;

const BOOM: &str = r#"
import pite

class Boom(pite.Node2D):
    def _ready(self):
        raise RuntimeError("ready exploded")

    def _process(self, delta: float):
        raise RuntimeError("process exploded")
"#;

#[test]
fn python_moves_sprite_and_vec2_crosses() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("mover");
    let file = fixture(&dir, "player.py", MOVER);
    let mut tree = NodeTree::new();
    tree.insert(NodeDesc::new(
        NodeId::from("player".to_string()),
        "Sprite2D",
    ))
    .unwrap();
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut backend = Pyo3Backend::new("player");
    backend.set_host(host.clone());
    backend.load(&file, "Player").unwrap();
    host.set_prop("player", "position", pite_core::PropValue::Vec2(5.0, 6.0));
    backend.call_ready().unwrap();
    let p = host.get_vec2("player", "position");
    assert_eq!((p.x, p.y), (100.0, 200.0));
    backend.call_process(0.5).unwrap();
    let p = host.get_vec2("player", "position");
    assert_eq!((p.x, p.y), (200.0, 200.0));
    assert!(backend.last_error().is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn exception_is_reported_and_state_survives() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("boom");
    let file = fixture(&dir, "boom.py", BOOM);
    let mut tree = NodeTree::new();
    tree.insert(NodeDesc::new(NodeId::from("boom".to_string()), "Node2D"))
        .unwrap();
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut backend = Pyo3Backend::new("boom");
    backend.set_host(host.clone());
    backend.load(&file, "Boom").unwrap();
    host.set_prop("boom", "position", pite_core::PropValue::Vec2(1.0, 2.0));
    let err = backend.call_ready().unwrap_err();
    assert!(err.to_string().contains("ready exploded"));
    assert!(err.to_string().contains("boom.py"));
    let p = host.get_vec2("boom", "position");
    assert_eq!((p.x, p.y), (1.0, 2.0));
    assert!(backend.last_error().is_some());
    let err = backend.call_process(0.016).unwrap_err();
    assert!(err.to_string().contains("process exploded"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_method_is_noop() {
    let dir = test_dir("plain");
    let file = fixture(
        &dir,
        "plain_noop.py",
        "import pite\n\nclass Plain(pite.Node):\n    pass\n",
    );
    let mut backend = Pyo3Backend::new("/root/Plain");
    backend.load(&file, "Plain").unwrap();
    backend.call_ready().unwrap();
    backend.call_process(0.016).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

const VICTIM: &str = r#"
import pite

class Victim(pite.Node2D):
    def _ready(self):
        self.hp = 3

    def take_damage(self, amount):
        self.hp = self.hp - amount
"#;

const ATTACKER: &str = r#"
import pite

class Attacker(pite.Node2D):
    def _process(self, delta):
        if not getattr(self, "_hit", False):
            self._hit = True
            self.get_node("../Victim").take_damage(1)
"#;

#[test]
fn get_node_direct_call_hits_sibling() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("getnode");
    let victim_file = fixture(&dir, "victim.py", VICTIM);
    let attacker_file = fixture(&dir, "attacker.py", ATTACKER);

    let mut tree = NodeTree::new();
    let mut root = NodeDesc::new(NodeId::from("root".to_string()), "Node");
    root.name = "Root".to_string();
    tree.insert(root).unwrap();
    for (id, name) in [("a", "Attacker"), ("v", "Victim")] {
        let mut d = NodeDesc::new(NodeId::from(id.to_string()), "Node2D");
        d.name = name.to_string();
        d.parent = Some(NodeId::from("root".to_string()));
        d.props
            .insert("position".to_string(), pite_core::PropValue::Vec2(0.0, 0.0));
        tree.insert(d).unwrap();
    }
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut victim = Pyo3Backend::new("v");
    victim.set_host(host.clone());
    victim.load(&victim_file, "Victim").unwrap();
    victim.call_ready().unwrap();

    let mut attacker = Pyo3Backend::new("a");
    attacker.set_host(host.clone());
    attacker.load(&attacker_file, "Attacker").unwrap();
    attacker.call_process(0.016).unwrap();

    Python::attach(|py| {
        let inst = host.lookup_instance(py, "v").unwrap();
        let hp: i64 = inst.bind(py).getattr("hp").unwrap().extract().unwrap();
        assert_eq!(hp, 2);
    });
    std::fs::remove_dir_all(&dir).ok();
}

const LABELER: &str = r#"
import pite

class Hud(pite.Label):
    def _ready(self):
        self.text = "HP: 3"

    def _process(self, delta):
        self.text = "HP: 2"
"#;

#[test]
fn label_text_syncs_both_ways() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("label");
    let file = fixture(&dir, "hud.py", LABELER);
    let mut tree = NodeTree::new();
    tree.insert(NodeDesc::new(NodeId::from("hud".to_string()), "Label"))
        .unwrap();
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut backend = Pyo3Backend::new("hud");
    backend.set_host(host.clone());
    backend.load(&file, "Hud").unwrap();
    backend.call_ready().unwrap();
    assert_eq!(host.get_string("hud", "text"), "HP: 3");
    backend.call_process(0.016).unwrap();
    assert_eq!(host.get_string("hud", "text"), "HP: 2");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn label_inherits_node2d_position_and_rotation() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("label_pos");
    let file = fixture(
        &dir,
        "hud_pos.py",
        r#"
import pite

class HudPos(pite.Label):
    def _ready(self):
        self.position = (100.0, 200.0)
        self.rotation = 1.57
"#,
    );
    let mut tree = NodeTree::new();
    tree.insert(NodeDesc::new(NodeId::from("hud".to_string()), "Label"))
        .unwrap();
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut backend = Pyo3Backend::new("hud");
    backend.set_host(host.clone());
    backend.load(&file, "HudPos").unwrap();
    backend.call_ready().unwrap();
    assert_eq!(
        host.get_vec2("hud", "position"),
        pite_core::Vec2 { x: 100.0, y: 200.0 }
    );
    assert_eq!(host.get_f64("hud", "rotation"), 1.57);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn plain_node_has_no_text_channel() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    use pite_core::{NodeDesc, NodeId, NodeTree};
    use std::sync::Arc;

    let dir = test_dir("notetext");
    let file = fixture(
        &dir,
        "plain_notetext.py",
        "import pite\n\nclass Plain(pite.Node):\n    pass\n",
    );
    let mut tree = NodeTree::new();
    tree.insert(NodeDesc::new(NodeId::from("plain".to_string()), "Node"))
        .unwrap();
    let host = Arc::new(crate::ScriptHost::new(tree));
    crate::set_current_host(host.clone());

    let mut backend = Pyo3Backend::new("plain");
    backend.set_host(host.clone());
    backend.load(&file, "Plain").unwrap();
    backend.call_process(0.016).unwrap();
    Python::attach(|py| {
        use pyo3::types::PyAnyMethods;
        let inst = host.lookup_instance(py, "plain").unwrap();
        assert!(
            !inst.bind(py).hasattr("text").unwrap_or(true),
            "plain Node must not expose a `text` attribute"
        );
    });
    std::fs::remove_dir_all(&dir).ok();
}

const SIZER: &str = r#"
import pite

class Sizer(pite.Button):
    def _ready(self):
        self.size = (120.0, 40.0)

    def _process(self, delta):
        w, h = self.size
        self.size = (w + 1.0, h)
"#;
