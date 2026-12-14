// SPDX-License-Identifier: MIT OR Apache-2.0
//! End-to-end tests for game sessions and multi-node interactions.
use super::misc::node_x;
use super::*;

#[test]
fn animated_sprite_playback_and_signals_e2e() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());

    let dir = std::env::temp_dir().join(format!("pite-anim-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"anim-test\"\n").unwrap();

    let atlas = r#"format_version = 1
texture = "res://assets/sheet.png"
size = [64, 32]

[frames.f1]
x = 0
y = 0
w = 32
h = 32

[frames.f2]
x = 32
y = 0
w = 32
h = 32

[animations.walk]
frames = ["f1", "f2"]
fps = 10.0
loop = true

[animations.attack]
frames = ["f1", "f2"]
fps = 10.0
loop = false
"#;
    std::fs::write(dir.join("assets").join("sheet.ptatlas"), atlas).unwrap();

    let script = r#"import pite

class Hero(pite.AnimatedSprite2D):
    def _ready(self):
        self.finished_name = ""
        self.looped_name = ""
        self.get_node(".").animation_finished.connect(self.on_finished)
        self.get_node(".").animation_looped.connect(self.on_looped)

    def on_finished(self, name):
        self.finished_name = name

    def on_looped(self, name):
        self.looped_name = name
"#;
    std::fs::write(dir.join("scripts").join("hero.py"), script).unwrap();

    let scene = r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "hero"
type = "AnimatedSprite2D"
name = "Hero"
parent = "root"

[node.props]
atlas = "res://assets/sheet.ptatlas"
autoplay = "walk"

[node.script]
path = "res://scripts/hero.py"
class = "Hero"
"#;
    std::fs::write(dir.join("scenes").join("main.ptscn"), scene).unwrap();

    let mut session = GameSession::open(&dir.join("scenes").join("main.ptscn"), true).unwrap();

    // Autoplay should have set animation = "walk" and playing = true
    let (anim, playing, frame) = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("hero".to_string())).unwrap();
        let anim = match n.props.get("animation") {
            Some(PropValue::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let playing = match n.props.get("playing") {
            Some(PropValue::Bool(b)) => *b,
            _ => false,
        };
        let frame = match n.props.get("frame") {
            Some(PropValue::Int(i)) => *i,
            _ => -1,
        };
        (anim, playing, frame)
    });
    assert_eq!(anim, "walk");
    assert!(playing);
    assert_eq!(frame, 0);

    // Update by 0.1s (1 frame duration at 10 FPS)
    session.update(0.1);
    let frame1 = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("hero".to_string())).unwrap();
        match n.props.get("frame") {
            Some(PropValue::Int(i)) => *i,
            _ => -1,
        }
    });
    assert_eq!(frame1, 1, "frame should advance to 1");

    // Update by 0.1s: walk is looping, so wraps to 0 and fires animation_looped
    session.update(0.1);
    let frame2 = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("hero".to_string())).unwrap();
        match n.props.get("frame") {
            Some(PropValue::Int(i)) => *i,
            _ => -1,
        }
    });
    assert_eq!(frame2, 0, "looping animation should wrap to 0");

    use pite_script::pyo3::{self, types::PyAnyMethods};
    pyo3::Python::attach(|py| {
        let inst = session.host.lookup_instance(py, "hero").unwrap();
        let looped_name: String = inst
            .bind(py)
            .getattr("looped_name")
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(
            looped_name, "walk",
            "animation_looped signal should have fired with 'walk'"
        );

        // Test play("attack") via Python method call
        inst.bind(py).call_method1("play", ("attack",)).unwrap();
    });

    let (anim_attack, playing_attack, frame_attack) = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("hero".to_string())).unwrap();
        let anim = match n.props.get("animation") {
            Some(PropValue::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let playing = match n.props.get("playing") {
            Some(PropValue::Bool(b)) => *b,
            _ => false,
        };
        let frame = match n.props.get("frame") {
            Some(PropValue::Int(i)) => *i,
            _ => -1,
        };
        (anim, playing, frame)
    });
    assert_eq!(anim_attack, "attack");
    assert!(playing_attack);
    assert_eq!(frame_attack, 0);

    // Advance 0.1s -> frame 1
    session.update(0.1);
    // Advance 0.1s -> attack is non-looping, so stops on frame 1 and fires animation_finished
    session.update(0.1);

    let (playing_after, frame_after) = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("hero".to_string())).unwrap();
        let playing = match n.props.get("playing") {
            Some(PropValue::Bool(b)) => *b,
            _ => false,
        };
        let frame = match n.props.get("frame") {
            Some(PropValue::Int(i)) => *i,
            _ => -1,
        };
        (playing, frame)
    });
    assert!(!playing_after, "non-looping animation should stop playing");
    assert_eq!(frame_after, 1, "should remain on final frame");

    pyo3::Python::attach(|py| {
        let inst = session.host.lookup_instance(py, "hero").unwrap();
        let finished_name: String = inst
            .bind(py)
            .getattr("finished_name")
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(
            finished_name, "attack",
            "animation_finished signal should have fired with 'attack'"
        );
        let is_p: bool = inst
            .bind(py)
            .call_method0("is_playing")
            .unwrap()
            .extract()
            .unwrap();
        assert!(!is_p, "is_playing() should be false");
    });

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn safe_mode_skips_python_until_trusted() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pite-sess-safe-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let marker = dir.join("ran.txt");
    let script_src = format!(
        "import pathlib\nimport pite\npathlib.Path({:?}).write_text(\"import\\n\")\n\nclass Mover(pite.Sprite2D):\n    def _ready(self):\n        pathlib.Path({:?}).write_text(\"ready\\n\")\n    def _process(self, delta):\n        self.position.x += 10.0\n",
        marker.to_string_lossy(),
        marker.to_string_lossy(),
    );
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"safe\"\n").unwrap();
    let scene_path = dir.join("scenes").join("main.ptscn");
    std::fs::write(
        &scene_path,
        "format_version = 1\nroot = \"root\"\n\n[[node]]\nid = \"root\"\ntype = \"Node2D\"\nname = \"Main\"\n\n[[node]]\nid = \"mover\"\ntype = \"Sprite2D\"\nname = \"Mover\"\nparent = \"root\"\n\n[node.script]\npath = \"res://scripts/mover.py\"\nclass = \"Mover\"\n",
    )
    .unwrap();
    let script_path = dir.join("scripts").join("mover.py");
    std::fs::write(&script_path, script_src).unwrap();

    let mut session = GameSession::open_with_options(
        &scene_path,
        SessionOptions {
            no_reload: true,
            safe_mode: true,
            allow_plugin_errors: false,
        },
    )
    .unwrap();
    assert!(session.is_safe_mode());
    assert_eq!(session.tree_len(), 2);
    assert_eq!(session.instance_count(), 0);
    assert_eq!(session.scripted_count(), 0);
    assert!(!marker.exists(), "safe mode must not import or run scripts");

    let mut renderer = pite_render::NoopRenderer;
    session.draw_into(&mut renderer).unwrap();
    #[cfg(feature = "hot-reload")]
    assert!(!session.reload_script_path(&script_path));
    session.frame(0.016);
    assert!(
        !marker.exists(),
        "safe mode frame/reload must not run scripts"
    );

    session.set_safe_mode(false).unwrap();
    assert!(!session.is_safe_mode());
    assert_eq!(session.scripted_count(), 1);
    assert_eq!(
        std::fs::read_to_string(&marker)
            .unwrap()
            .replace("\r\n", "\n"),
        "ready\n"
    );

    session.frame(0.016);
    assert!((node_x(&session, "mover") - 10.0).abs() < 1e-6);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn custom_schema_inherits_signals_and_render_role() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use std::borrow::Cow;

    let mut schemas = pite_core::NodeSchemaRegistry::new();
    schemas
        .register(pite_core::RuntimeNodeTypeSchema {
            type_name: Cow::Borrowed("GlowingSprite"),
            description: Cow::Borrowed("Plugin sprite"),
            inherits: Some(Cow::Borrowed("Sprite2D")),
            props: vec![pite_core::RuntimePropSchema {
                key: Cow::Borrowed("glow"),
                label: Cow::Borrowed("Glow"),
                doc: Cow::Borrowed("Glow intensity"),
                default_value: PropValue::Num(1.5),
                hint: pite_core::RuntimePropHint::Num {
                    speed: 0.1,
                    min: 0.0,
                    max: 10.0,
                },
                read_only: false,
            }],
            signals: vec![pite_core::RuntimeSignalSchema {
                name: Cow::Borrowed("pulsed"),
                payload: Vec::new(),
            }],
            abstract_class: false,
            plugin_id: Some("fx".to_string()),
        })
        .unwrap();

    let dir = std::env::temp_dir().join(format!("pite-sess-dyn-schema-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"dyn\"\n").unwrap();
    let scene_path = dir.join("scenes").join("main.ptscn");
    std::fs::write(
        &scene_path,
        "format_version = 1\nroot = \"root\"\n\n[[node]]\nid = \"root\"\ntype = \"Node2D\"\nname = \"Main\"\n\n[[node]]\nid = \"glow\"\ntype = \"GlowingSprite\"\nname = \"Glow\"\nparent = \"root\"\n",
    )
    .unwrap();

    let mut session = GameSession::open_with_options(
        &scene_path,
        SessionOptions {
            no_reload: true,
            safe_mode: true,
            allow_plugin_errors: false,
        },
    )
    .unwrap();
    session.set_schemas(Arc::new(schemas));
    session.rebuild().unwrap();

    // Schema default populated and signal declared from NodeSchemaRegistry.
    let glow_val = session.host.with_tree(|t| {
        t.get(&NodeId::from("glow".to_string()))
            .and_then(|n| n.props.get("glow").cloned())
    });
    assert_eq!(glow_val, Some(PropValue::Num(1.5)));
    assert!(session.host.has_signal("glow", "pulsed"));

    // Render role resolved via inheritance chain (`GlowingSprite` -> `Sprite2D`).
    let node_draw = session.host.with_tree(|t| {
        let n = t.get(&NodeId::from("glow".to_string())).unwrap();
        crate::session::render::extract_draw(session.schemas(), n, t)
    });
    assert!(matches!(
        node_draw,
        Some(crate::session::render::NodeDraw::Sprite { .. })
    ));

    std::fs::remove_dir_all(&dir).ok();
}
