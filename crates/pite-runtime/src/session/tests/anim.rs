// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for runtime animation playback and track updates.

use super::*;

fn sprite_pos(session: &GameSession, id: &str) -> (f64, f64) {
    session.host.with_tree(|t| {
        match t
            .get(&NodeId::from(id.to_string()))
            .and_then(|n| n.props.get("position"))
        {
            Some(PropValue::Vec2(x, y)) => (*x, *y),
            other => panic!("expected Vec2 position for {id}, got {other:?}"),
        }
    })
}

fn sprite_modulate(session: &GameSession, id: &str) -> (u8, u8, u8, u8) {
    session.host.with_tree(|t| {
        match t
            .get(&NodeId::from(id.to_string()))
            .and_then(|n| n.props.get("modulate"))
        {
            Some(PropValue::Color(r, g, b, a)) => (*r, *g, *b, *a),
            other => panic!("expected Color modulate for {id}, got {other:?}"),
        }
    })
}

fn label_text(session: &GameSession, id: &str) -> String {
    session.host.with_tree(|t| {
        match t
            .get(&NodeId::from(id.to_string()))
            .and_then(|n| n.props.get("text"))
        {
            Some(PropValue::Str(s)) => s.clone(),
            _ => String::new(),
        }
    })
}

#[test]
fn animation_player_autoplay_animates_props_calls_method_and_fires_finished() {
    const RECEIVER_PY: &str = r#"import pite

class Receiver(pite.Node2D):
    def _ready(self):
        self.get_node("../Anim").animation_finished.connect(self.on_finished)

    def on_step(self, label):
        self.get_node("../StepLog").text = str(label)

    def on_finished(self, anim_name):
        self.get_node("../FinishLog").text = str(anim_name)
"#;

    const PTANIM: &str = r#"format_version = 1

[clips.walk]
length = 0.2
loop_mode = "none"
fps = 30.0

[[clips.walk.tracks]]
kind = "bezier"
node = "sprite"
property = "position.x"
keyframes = [
  { time = 0.0, value = 0.0, in_handle = [0.0, 0.0], out_handle = [0.1, 0.0], mode = "free" },
  { time = 0.2, value = 100.0, in_handle = [-0.1, 0.0], out_handle = [0.0, 0.0], mode = "free" },
]

[[clips.walk.tracks]]
kind = "property"
node = "sprite"
property = "modulate"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = { color = [255, 255, 255, 255] } },
  { time = 0.2, value = { color = [255, 0, 0, 255] } },
]

[[clips.walk.tracks]]
kind = "method"
node = "receiver"
keyframes = [
  { time = 0.1, method = "on_step", args = ["left"] },
]

[[clips.walk.tracks]]
kind = "property"
node = "nonexistent_node"
property = "position.x"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = 1.0 },
  { time = 0.2, value = 2.0 },
]
"#;

    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pite-sess-anim-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("anims")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"t\"\n").unwrap();
    std::fs::write(dir.join("anims").join("walk.ptanim"), PTANIM).unwrap();
    std::fs::write(dir.join("scripts").join("receiver.py"), RECEIVER_PY).unwrap();
    std::fs::write(
        dir.join("scenes").join("main.ptscn"),
        r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "root"

[[node]]
id = "receiver"
type = "Node2D"
name = "Receiver"
parent = "root"

[node.script]
path = "res://scripts/receiver.py"
class = "Receiver"

[[node]]
id = "step_log"
type = "Label"
name = "StepLog"
parent = "root"

[node.props]
text = ""

[[node]]
id = "finish_log"
type = "Label"
name = "FinishLog"
parent = "root"

[node.props]
text = ""

[[node]]
id = "anim"
type = "AnimationPlayer"
name = "Anim"
parent = "root"

[node.props]
library = "res://anims/walk.ptanim"
autoplay = "walk"
"#,
    )
    .unwrap();

    let scene = dir.join("scenes").join("main.ptscn");
    let mut session = GameSession::open(&scene, true).unwrap();

    // Step to t = 0.1s
    session.update(0.1);
    let (px, py) = sprite_pos(&session, "sprite");
    assert!(
        (px - 50.0).abs() < 5.0,
        "expected position.x near 50.0 at t=0.1, got {px}"
    );
    assert_eq!(py, 0.0);

    let mod_mid = sprite_modulate(&session, "sprite");
    assert_eq!(mod_mid.0, 255);
    assert!(
        mod_mid.1 > 100 && mod_mid.1 < 150,
        "expected green near 127, got {:?}",
        mod_mid
    );
    assert_eq!(label_text(&session, "step_log"), "left");
    assert_eq!(label_text(&session, "finish_log"), "");

    // Step past end (t = 0.2s+)
    session.update(0.15);
    let (px_end, _) = sprite_pos(&session, "sprite");
    assert!(
        (px_end - 100.0).abs() < 1e-6,
        "expected position.x == 100.0 at end, got {px_end}"
    );
    assert_eq!(sprite_modulate(&session, "sprite"), (255, 0, 0, 255));
    assert_eq!(label_text(&session, "finish_log"), "walk");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn animation_player_instanced_scene_physics_mode_and_commands() {
    const CHILD_PTANIM: &str = r#"format_version = 1

[clips.bob]
length = 0.2
loop_mode = "none"
fps = 60.0

[[clips.bob.tracks]]
kind = "property"
node = "sprite"
property = "position.y"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = 0.0 },
  { time = 0.2, value = 20.0 },
]
"#;

    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pite-sess-anim-inst-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("anims")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"t\"\n").unwrap();
    std::fs::write(dir.join("anims").join("bob.ptanim"), CHILD_PTANIM).unwrap();

    std::fs::write(
        dir.join("scenes").join("enemy.ptscn"),
        r#"format_version = 1
root = "enemy_root"

[[node]]
id = "enemy_root"
type = "Node2D"
name = "Enemy"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "enemy_root"

[[node]]
id = "anim"
type = "AnimationPlayer"
name = "Anim"
parent = "enemy_root"

[node.props]
library = "res://anims/bob.ptanim"
process_mode = "physics"
"#,
    )
    .unwrap();

    std::fs::write(
        dir.join("scenes").join("main.ptscn"),
        r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "root"

[[instance]]
scene = "res://scenes/enemy.ptscn"
prefix = "e1_"
parent = "root"
"#,
    )
    .unwrap();

    let scene = dir.join("scenes").join("main.ptscn");
    let mut session = GameSession::open(&scene, true).unwrap();

    // Verify snapshot before playing
    let snap = session.host().anim_snapshot("e1_anim");
    assert!(!snap.is_playing);
    assert_eq!(snap.animation_list, vec!["bob".to_string()]);
    assert_eq!(snap.clip_lengths.get("bob"), Some(&0.2));

    // Issue Play command via AnimCommand bridge
    session
        .host()
        .push_anim_command(pite_script::AnimCommand::Play {
            node_id: "e1_anim".to_string(),
            name: Some("bob".to_string()),
            custom_blend: -1.0,
            custom_speed: 1.0,
            from_end: false,
        });

    // Step 6 physics ticks (~0.1s)
    session.update(0.1);

    let (_, child_y) = sprite_pos(&session, "e1_sprite");
    let (_, main_y) = sprite_pos(&session, "sprite");
    assert!(
        child_y > 8.0 && child_y < 12.0,
        "expected e1_sprite position.y ~10, got {child_y}"
    );
    assert_eq!(
        main_y, 0.0,
        "main scene sprite must not be affected by instanced player"
    );

    let snap_mid = session.host().anim_snapshot("e1_anim");
    assert!(snap_mid.is_playing);
    assert_eq!(snap_mid.current_animation, "bob");

    // Missing method / missing node on call_method returns Err without panicking
    assert!(session
        .host()
        .call_method("nonexistent", "foo", &[])
        .is_err());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn animation_player_command_queued_before_rebuild_is_preserved() {
    const PTANIM: &str = r#"format_version = 1

[clips.walk]
length = 0.2
loop_mode = "none"
fps = 30.0

[[clips.walk.tracks]]
kind = "property"
node = "sprite"
property = "position.x"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = 0.0 },
  { time = 0.2, value = 100.0 },
]
"#;

    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pite-sess-anim-ready-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("anims")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"t\"\n").unwrap();
    std::fs::write(dir.join("anims").join("walk.ptanim"), PTANIM).unwrap();
    std::fs::write(
        dir.join("scenes").join("main.ptscn"),
        r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "root"

[[node]]
id = "anim"
type = "AnimationPlayer"
name = "Anim"
parent = "root"

[node.props]
library = "res://anims/walk.ptanim"
"#,
    )
    .unwrap();

    let scene = dir.join("scenes").join("main.ptscn");
    let mut session = GameSession::open(&scene, true).unwrap();
    assert!(!session.host().anim_snapshot("anim").is_playing);

    // Simulate a command queued during `_ready()` before `anim_manager.rebuild()`.
    session
        .host()
        .push_anim_command(pite_script::AnimCommand::Play {
            node_id: "anim".to_string(),
            name: Some("walk".to_string()),
            custom_blend: -1.0,
            custom_speed: 1.0,
            from_end: false,
        });

    let scene_dir = session.scene_dir.clone();
    let project_dir = session.project_dir.clone();
    let resolve = |p: &str| {
        resolve_script(p, &scene_dir, project_dir.as_deref()).unwrap_or_else(|| PathBuf::from(p))
    };
    session.anim_manager.rebuild(&session.host, resolve);
    session
        .anim_manager
        .process_commands(&session.host, resolve);

    let snap = session.host().anim_snapshot("anim");
    assert!(
        snap.is_playing,
        "command queued before anim_manager.rebuild should start playback"
    );
    assert_eq!(snap.current_animation, "walk");

    session.update(0.1);
    let (px, _) = sprite_pos(&session, "sprite");
    assert!(
        (px - 50.0).abs() < 5.0,
        "expected position.x near 50.0 at t=0.1, got {px}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn py_animation_player_script_api() {
    const ANIM_PY: &str = r#"import pite

class PlayerAnim(pite.AnimationPlayer):
    def _ready(self):
        self.started_log = []
        self.finished_log = []
        self.animation_started.connect(self.on_started)
        self.animation_finished.connect(self.on_finished)
        self.play("idle")
        self.queue("run")
        self.seek(0.25)

    def on_started(self, name):
        self.started_log.append(str(name))
        self.get_node("../StartLog").text = ",".join(self.started_log)

    def on_finished(self, name):
        self.finished_log.append(str(name))
        self.get_node("../FinishLog").text = ",".join(self.finished_log)

    def _process(self, delta):
        assert self.has_animation("idle")
        assert not self.has_animation("missing")
        anims = sorted(self.get_animation_list())
        assert anims == ["idle", "run"], f"unexpected anims: {anims}"
        playing = self.is_playing()
        pos = self.get_current_animation_position()
        length = self.get_current_animation_length()
        self.get_node("../StateLog").text = f"{playing}:{length:.2f}:{pos:.2f}"
"#;

    const PTANIM: &str = r#"format_version = 1

[clips.idle]
length = 0.5
loop_mode = "none"
fps = 30.0

[[clips.idle.tracks]]
kind = "property"
node = "sprite"
property = "position.x"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = 0.0 },
  { time = 0.5, value = 100.0 },
]

[clips.run]
length = 0.4
loop_mode = "none"
fps = 30.0

[[clips.run.tracks]]
kind = "property"
node = "sprite"
property = "position.y"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = 0.0 },
  { time = 0.4, value = 80.0 },
]
"#;

    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("pite-sess-py-anim-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("anims")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"t\"\n").unwrap();
    std::fs::write(dir.join("scripts").join("anim.py"), ANIM_PY).unwrap();
    std::fs::write(dir.join("anims").join("hero.ptanim"), PTANIM).unwrap();
    std::fs::write(
        dir.join("scenes").join("main.ptscn"),
        r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "sprite"
type = "Sprite2D"
name = "Sprite"
parent = "root"

[[node]]
id = "anim"
type = "AnimationPlayer"
name = "Anim"
parent = "root"

[node.script]
path = "res://scripts/anim.py"
class = "PlayerAnim"

[node.props]
library = "res://anims/hero.ptanim"

[[node]]
id = "start_log"
type = "Label"
name = "StartLog"
parent = "root"

[[node]]
id = "finish_log"
type = "Label"
name = "FinishLog"
parent = "root"

[[node]]
id = "state_log"
type = "Label"
name = "StateLog"
parent = "root"
"#,
    )
    .unwrap();

    let scene = dir.join("scenes").join("main.ptscn");
    let mut session = GameSession::open(&scene, true).unwrap();

    // First frame: process_commands runs play("idle"), queue("run"), seek(0.25),
    // then anim steps, then _process reads snapshot.
    session.update(0.1);
    assert_eq!(label_text(&session, "start_log"), "idle");
    let state = label_text(&session, "state_log");
    assert!(
        state.starts_with("True:0.50:"),
        "expected playing idle (len 0.50), got {state}"
    );

    // Step past 0.5s total so "idle" finishes and queued "run" starts
    session.update(0.25);
    assert_eq!(label_text(&session, "finish_log"), "idle");
    assert_eq!(label_text(&session, "start_log"), "idle,run");

    std::fs::remove_dir_all(&dir).ok();
}
