// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for code pane editing, completions, and editor plugin panels.

use crate::app::*;

#[test]
fn code_is_dirty_tracks_edits_and_clears_on_save() {
    let dir = std::env::temp_dir().join(format!("pite-code-dirty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    let script_path = dir.join("player.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&script_path, "x = 1\n").unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    assert!(!app.code_is_dirty());

    app.open_asset(&script_path);
    assert_eq!(app.tab, Tab::Code);
    assert!(!app.code_is_dirty());

    app.code_text.push_str("y = 2\n");
    assert!(app.code_is_dirty());

    app.save_code();
    assert!(!app.code_is_dirty());
    assert_eq!(
        std::fs::read_to_string(&script_path).unwrap(),
        "x = 1\ny = 2\n"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_asset_auto_saves_dirty_code_before_switching() {
    let dir = std::env::temp_dir().join(format!("pite-open-asset-dirty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    let script1 = dir.join("first.py");
    let script2 = dir.join("second.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&script1, "val = 1\n").unwrap();
    std::fs::write(&script2, "val = 2\n").unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.open_asset(&script1);
    app.code_text = "val = 99\n".to_string();
    assert!(app.code_is_dirty());

    // Re-opening the same asset must not overwrite unsaved edits
    app.open_asset(&script1);
    assert_eq!(app.code_text, "val = 99\n");

    // Opening another asset must auto-save first.py and load second.py
    app.open_asset(&script2);
    assert_eq!(std::fs::read_to_string(&script1).unwrap(), "val = 99\n");
    assert_eq!(app.code_file, Some(script2.clone()));
    assert_eq!(app.code_text, "val = 2\n");
    assert!(!app.code_is_dirty());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn atlas_editor_create_slice_rename_delete_and_open_asset() {
    let dir = std::env::temp_dir().join(format!("pite-atlas-editor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();

    let png_path = dir.join("hero.png");
    let ptatlas_path = dir.join("hero.ptatlas");
    std::fs::write(&png_path, pite_runtime::DEFAULT_ICON_PNG).unwrap();
    let (sw, sh) = pite_render::atlas::sheet_dimensions(&png_path).unwrap();
    assert!(sw > 0 && sh > 0);

    // 1. Create atlas sliced by half width/height
    let tw = (sw / 2).max(1);
    let th = (sh / 2).max(1);
    let mut state = super::inspector::AtlasEditorState::create_from_png(
        &png_path,
        &ptatlas_path,
        "res://hero.ptatlas".to_string(),
        Some((tw, th)),
    )
    .unwrap();
    assert!(!state.dirty);
    assert!(ptatlas_path.is_file());
    assert!(!state.atlas.frames.is_empty());

    // 2. Append frame range to a new animation and rename a referenced frame
    let first = state.atlas.frames.keys().next().unwrap().clone();
    let last = state.atlas.frames.keys().last().unwrap().clone();
    state.atlas.animations.insert(
        "idle".to_string(),
        pite_render::atlas::AtlasAnimation {
            frames: Vec::new(),
            fps: 8.0,
            looping: true,
        },
    );
    let count = state.append_frame_range_to_anim("idle", &first, &last);
    assert_eq!(count, state.atlas.frames.len());
    assert!(state.rename_frame(&first, "hero_start"));
    assert!(state.atlas.frames.contains_key("hero_start"));
    assert_eq!(state.atlas.animations["idle"].frames[0], "hero_start");

    // 3. Save and open via EditorApp::open_asset
    state.save().unwrap();
    assert!(!state.dirty);
    assert!(state.rename_animation("idle", "walk"));
    assert!(state.atlas.animations.contains_key("walk"));

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.open_asset(&ptatlas_path);
    assert!(app.atlas_editor.is_some());
    let bottom = app.dock_layout.slot_tabs(super::dock::DockSlot::Bottom);
    assert!(
        bottom.contains(&super::dock::DockTab::AtlasEditor),
        "opening an atlas should add the Atlas Editor tab to the bottom dock"
    );
    assert_eq!(
        app.dock_layout.active_tab(super::dock::DockSlot::Bottom),
        Some(&super::dock::DockTab::AtlasEditor),
        "opening an atlas should focus the Atlas Editor tab"
    );

    // 4. Delete frame prunes animation references
    let ed = app.atlas_editor.as_mut().unwrap();
    assert!(ed.delete_frame("hero_start"));
    assert!(!ed.atlas.frames.contains_key("hero_start"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn untrusted_workspace_opens_in_safe_mode_and_gates_play() {
    let dir = std::env::temp_dir().join(format!("pite-editor-trust-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let proj_untrusted = dir.join("untrusted");
    let proj_trusted = dir.join("trusted");
    let store = dir.join("config").join(pite_project::TRUST_STORE_FILE);
    let marker = proj_untrusted.join("ran.txt");

    for proj in [&proj_untrusted, &proj_trusted] {
        std::fs::create_dir_all(proj.join("scenes")).unwrap();
        std::fs::create_dir_all(proj.join("scripts")).unwrap();
        std::fs::write(proj.join("pite.toml"), "[project]\nname = \"test\"\n").unwrap();
        std::fs::write(
            proj.join("scenes").join("main.ptscn"),
            "format_version = 1\nroot = \"root\"\n\n[[node]]\nid = \"root\"\ntype = \"Node2D\"\nname = \"Main\"\n\n[[node]]\nid = \"mover\"\ntype = \"Sprite2D\"\nname = \"Mover\"\nparent = \"root\"\n\n[node.script]\npath = \"res://scripts/mover.py\"\nclass = \"Mover\"\n",
        )
        .unwrap();
    }
    std::fs::write(
        proj_untrusted.join("scripts").join("mover.py"),
        format!(
            "import pathlib\nimport pite\n\nclass Mover(pite.Sprite2D):\n    def _ready(self):\n        pathlib.Path({:?}).write_text(\"ran\\n\")\n",
            marker.to_string_lossy()
        ),
    )
    .unwrap();
    std::fs::write(
        proj_trusted.join("scripts").join("mover.py"),
        "import pite\n\nclass Mover(pite.Sprite2D):\n    pass\n",
    )
    .unwrap();

    pite_project::trust_workspace_in(&store, &proj_trusted).unwrap();

    // Opening untrusted project enters Safe Mode and skips Python execution.
    let mut app = EditorApp::new_with_trust_store(
        &proj_untrusted.join("scenes").join("main.ptscn"),
        Some(store.clone()),
    )
    .unwrap();
    assert!(!app.workspace_trusted);
    assert!(app.session.is_safe_mode());
    assert!(!marker.exists());

    // Pressing Play in Safe Mode opens the trust prompt instead of playing.
    app.toggle_play();
    assert!(!app.playing);
    assert!(app.trust_modal_open);
    assert!(!marker.exists());

    // Trusting enables scripts, persists trust, and runs _ready().
    assert!(app.trust_current_workspace());
    assert!(app.workspace_trusted);
    assert!(!app.trust_modal_open);
    assert!(!app.session.is_safe_mode());
    assert!(pite_project::is_workspace_trusted_in(
        &store,
        &proj_untrusted
    ));
    assert_eq!(
        std::fs::read_to_string(&marker)
            .unwrap()
            .replace("\r\n", "\n"),
        "ran\n"
    );

    // stop() preserves trusted state; toggle_play() now plays.
    app.toggle_play();
    assert!(app.playing);
    app.stop();
    assert!(!app.playing);
    assert!(!app.session.is_safe_mode());

    // Opening a trusted project stays trusted; untrusting then re-opening enters Safe Mode.
    pite_project::untrust_workspace_in(&store, &proj_untrusted).unwrap();
    app.open_scene_file(&proj_trusted.join("scenes").join("main.ptscn"));
    assert!(app.workspace_trusted);
    assert!(!app.session.is_safe_mode());

    let _ = std::fs::remove_file(&marker);
    app.open_scene_file(&proj_untrusted.join("scenes").join("main.ptscn"));
    assert!(!app.workspace_trusted);
    assert!(app.session.is_safe_mode());
    assert!(!marker.exists());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn dynamic_schema_appears_in_node_hierarchy_and_inherits_icons() {
    use std::borrow::Cow;

    let mut schemas = pite_core::NodeSchemaRegistry::new();
    schemas
        .register(pite_core::RuntimeNodeTypeSchema {
            type_name: Cow::Borrowed("DialogueBox"),
            description: Cow::Borrowed("Dialogue UI node"),
            inherits: Some(Cow::Borrowed("Control")),
            props: Vec::new(),
            signals: Vec::new(),
            abstract_class: false,
            plugin_id: Some("dialogue".to_string()),
        })
        .unwrap();

    // `Control` is abstract and inherits `Node2D`, so `Control` appears under `Node2D`
    // and `DialogueBox` appears under `Control`.
    let hierarchy = super::tree::build_node_hierarchy_from(&schemas);
    let node_branch = hierarchy
        .iter()
        .find(|n| n.type_name == "Node")
        .expect("root Node must exist");
    let node2d_branch = node_branch
        .children
        .iter()
        .find(|n| n.type_name == "Node2D")
        .expect("Node2D must exist under Node");
    let control_branch = node2d_branch
        .children
        .iter()
        .find(|c| c.type_name == "Control")
        .expect("abstract Control should appear under Node2D");
    assert!(control_branch.abstract_class);
    assert!(
        control_branch
            .children
            .iter()
            .any(|c| c.type_name == "DialogueBox" && !c.abstract_class),
        "DialogueBox should appear under Control"
    );

    // Inherits Control's icon and UI green color.
    assert!(
        icons::node_type_icon_in(&schemas, "DialogueBox") == icons::Icon::Control,
        "DialogueBox should inherit Control icon"
    );
    assert_eq!(
        icons::node_type_color_in(&schemas, "DialogueBox"),
        icons::node_type_color_in(&schemas, "Control")
    );
}

#[test]
fn abstract_branches_with_no_concrete_descendants_are_pruned_and_cannot_be_added() {
    use std::borrow::Cow;

    let mut schemas = pite_core::NodeSchemaRegistry::new();
    schemas
        .register(pite_core::RuntimeNodeTypeSchema {
            type_name: Cow::Borrowed("EmptyAbstractBase"),
            description: Cow::Borrowed("Abstract base with no concrete children"),
            inherits: Some(Cow::Borrowed("Node2D")),
            props: Vec::new(),
            signals: Vec::new(),
            abstract_class: true,
            plugin_id: Some("test".to_string()),
        })
        .unwrap();

    let hierarchy = super::tree::build_node_hierarchy_from(&schemas);
    let node2d = hierarchy
        .iter()
        .find(|n| n.type_name == "Node")
        .unwrap()
        .children
        .iter()
        .find(|n| n.type_name == "Node2D")
        .unwrap();
    assert!(
        !node2d
            .children
            .iter()
            .any(|c| c.type_name == "EmptyAbstractBase"),
        "abstract branch with no concrete descendants should be pruned"
    );

    // Built-in abstract hierarchy (e.g., CollisionObject2D -> PhysicsBody2D -> RigidBody2D) is preserved.
    let col_obj = node2d
        .children
        .iter()
        .find(|c| c.type_name == "CollisionObject2D")
        .expect("CollisionObject2D should appear under Node2D");
    assert!(col_obj.abstract_class);
    let phys_body = col_obj
        .children
        .iter()
        .find(|c| c.type_name == "PhysicsBody2D")
        .expect("PhysicsBody2D should appear under CollisionObject2D");
    assert!(phys_body.abstract_class);
    assert!(phys_body
        .children
        .iter()
        .any(|c| c.type_name == "RigidBody2D" && !c.abstract_class));

    // Backend safeguard rejects abstract types.
    let mut tree = pite_core::NodeTree::new();
    let err = crate::ops::add_node_with_schemas(&mut tree, None, "Control", "MyControl", &schemas)
        .expect_err("adding an abstract node type must fail");
    assert!(err.to_string().contains("abstract"));

    // Default expansion expands levels 1 and 2 (`Node`, `Node2D`) and collapses level 3+ (`Control`, `Container`, `CollisionObject2D`, `PhysicsBody2D`).
    let expanded = super::tree::default_expanded_node_types(&hierarchy);
    assert!(expanded.contains("Node"));
    assert!(expanded.contains("Node2D"));
    assert!(!expanded.contains("Control"));
    assert!(!expanded.contains("Container"));
    assert!(!expanded.contains("CollisionObject2D"));
    assert!(!expanded.contains("PhysicsBody2D"));
}

#[test]
fn editor_ui_stale_handle_fails_loudly_outside_scope() {
    use eframe::egui;
    use pite_script::pyo3::{self, types::PyAnyMethods};
    let ctx = egui::Context::default();
    let mut leaked_ui: Option<crate::plugins::PyEditorUI> = None;
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let (_scope, py_ui) = crate::plugins::EditorUiScope::enter(ui);
        leaked_ui = Some(py_ui);
    });
    out.textures_delta.clear();
    let leaked = leaked_ui.expect("EditorUiScope produced handle");
    pite_script::ensure_python_init();
    pyo3::Python::attach(|py| {
        let obj = pyo3::Bound::new(py, leaked).unwrap();
        let err = obj
            .call_method1("label", ("stale",))
            .expect_err("calling EditorUI outside scope must raise RuntimeError");
        assert!(err.to_string().contains("outside an active editor UI"));
    });
}

#[test]
fn editor_plugins_gate_on_trust_and_isolate_errors() {
    let dir = std::env::temp_dir().join(format!("pite-ed-plug-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("plugins/ed_plug")).unwrap();
    std::fs::create_dir_all(dir.join("plugins/bad_plug")).unwrap();

    std::fs::write(
        dir.join("pite.toml"),
        "[project]\nname = \"t\"\n\n[plugins]\ned_plug = { enabled = true }\nbad_plug = { enabled = true }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("plugins/ed_plug/plugin.toml"),
        "id = \"ed_plug\"\nname = \"Ed Plug\"\nversion = \"0.1.0\"\neditor = \"ed_plug.ed:EdPlugin\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("plugins/ed_plug/__init__.py"), "").unwrap();
    std::fs::write(
        dir.join("plugins/ed_plug/ed.py"),
        r#"
class EdPlugin:
    def on_enable(self, ctx):
        ctx.log("ed_plug enabled")

    def menu_items(self):
        return ["Bump Root"]

    def on_menu_action(self, label, ctx):
        if label == "Bump Root":
            ctx.set_prop("root", "text", "from_plugin")

    def on_bottom_panel(self, ui, ctx):
        ui.label("hi")
"#,
    )
    .unwrap();

    std::fs::write(
        dir.join("plugins/bad_plug/plugin.toml"),
        "id = \"bad_plug\"\nname = \"Bad Plug\"\nversion = \"0.1.0\"\neditor = \"bad_plug.missing:Nope\"\n",
    )
    .unwrap();

    let scene = dir.join("scenes/main.ptscn");
    std::fs::write(
        &scene,
        "format_version = 1\nroot = \"root\"\n\n[[node]]\nid = \"root\"\ntype = \"Node\"\nname = \"Root\"\n",
    )
    .unwrap();

    let trust_store = dir.join("trust.toml");
    let mut app = EditorApp::new_with_trust_store(&scene, Some(trust_store)).unwrap();
    assert!(!app.workspace_trusted);
    assert!(app.editor_plugins.bottom_panel_tabs().is_empty());
    assert!(app.editor_plugins.menu_actions().is_empty());

    assert!(app.trust_current_workspace());
    assert!(app.workspace_trusted);
    assert_eq!(
        app.editor_plugins.bottom_panel_tabs(),
        vec![("ed_plug".to_string(), "Ed Plug".to_string())]
    );
    assert_eq!(
        app.editor_plugins.menu_actions(),
        vec![("ed_plug".to_string(), "Bump Root".to_string())]
    );
    assert!(app.console.iter().any(|l| l.contains("ed_plug enabled")));
    assert!(app.console.iter().any(|l| l.contains("bad_plug")));

    let snapshot = app.editor_snapshot();
    let (errs, acts) = app
        .editor_plugins
        .trigger_menu_action("ed_plug", "Bump Root", snapshot);
    app.apply_plugin_feedback(errs, acts);
    let prop = app.session.host().with_tree(|t| {
        t.get(&pite_core::NodeId::from("root"))
            .and_then(|n| n.props.get("text").cloned())
    });
    assert_eq!(prop, Some(pite_core::PropValue::Str("from_plugin".into())));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn completion_filtered_clamps_non_char_boundary_offsets() {
    let dir = std::env::temp_dir().join(format!("pite-comp-utf8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.code_text = "élan".to_string();
    app.lsp_completion_offset = 1;
    app.lsp_completions = vec![
        crate::lsp::CompletionItem {
            label: "élan".to_string(),
            detail: String::new(),
        },
        crate::lsp::CompletionItem {
            label: "other".to_string(),
            detail: String::new(),
        },
    ];
    let filtered = app.completion_filtered(3);
    assert_eq!(filtered, vec![0]);

    let _ = std::fs::remove_dir_all(&dir);
}
