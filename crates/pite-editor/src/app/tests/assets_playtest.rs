// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for asset browser operations and editor playtest sessions.

use crate::app::*;

#[test]
fn list_asset_dir_preserves_empty_folders_and_sorts_folders_first() {
    let dir = std::env::temp_dir().join(format!("pite-asset-scan-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("b_empty_folder")).unwrap();
    std::fs::create_dir_all(dir.join("a_folder")).unwrap();
    std::fs::write(dir.join("a_folder").join("nested.txt"), "hi").unwrap();
    std::fs::write(dir.join("z_file.py"), "# py").unwrap();
    std::fs::write(dir.join("a_file.txt"), "txt").unwrap();

    let (folders, files) = assets::list_asset_dir(&dir, "");
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[0].name, "a_folder");
    assert_eq!(folders[1].name, "b_empty_folder");

    assert_eq!(files.len(), 2);
    assert_eq!(files[0].name, "a_file.txt");
    assert_eq!(files[1].name, "z_file.py");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn resolve_unique_path_suffixes_collisions() {
    let dir = std::env::temp_dir().join(format!("pite-asset-uniq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let p1 = assets::resolve_unique_path(&dir, "sprite.png");
    assert_eq!(p1, dir.join("sprite.png"));
    std::fs::write(&p1, "data").unwrap();

    let p2 = assets::resolve_unique_path(&dir, "sprite.png");
    assert_eq!(p2, dir.join("sprite (1).png"));
    std::fs::write(&p2, "data").unwrap();

    let p3 = assets::resolve_unique_path(&dir, "sprite.png");
    assert_eq!(p3, dir.join("sprite (2).png"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn resolve_duplicate_path_copies() {
    let dir = std::env::temp_dir().join(format!("pite-asset-dup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("player.py");
    std::fs::write(&original, "code").unwrap();

    let d1 = assets::resolve_duplicate_path(&original);
    assert_eq!(d1, dir.join("player (copy).py"));
    std::fs::write(&d1, "code").unwrap();

    let d2 = assets::resolve_duplicate_path(&original);
    assert_eq!(d2, dir.join("player (copy 2).py"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn move_asset_rel_handles_files_and_cycles() {
    let dir = std::env::temp_dir().join(format!("pite-asset-move-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("hero.png"), "png").unwrap();

    // 1. Move file into subfolder
    let renames = assets::move_asset_rel(&dir, "hero.png", "sub").unwrap();
    assert_eq!(
        renames,
        vec![(
            "res://hero.png".to_string(),
            "res://sub/hero.png".to_string()
        )]
    );
    assert!(dir.join("sub").join("hero.png").exists());
    assert!(!dir.join("hero.png").exists());

    // 2. Reject cyclic move: folder into its own subfolder
    std::fs::create_dir_all(dir.join("parent").join("child")).unwrap();
    let cycle_err = assets::move_asset_rel(&dir, "parent", "parent/child").unwrap_err();
    assert!(format!("{cycle_err:#}").contains("Cannot move folder into itself"));

    // 3. Move file back to root
    let root_renames = assets::move_asset_rel(&dir, "sub/hero.png", "").unwrap();
    assert_eq!(
        root_renames,
        vec![(
            "res://sub/hero.png".to_string(),
            "res://hero.png".to_string()
        )]
    );
    assert!(dir.join("hero.png").exists());
    assert!(!dir.join("sub").join("hero.png").exists());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn move_asset_rel_rejects_special_project_files() {
    let dir = std::env::temp_dir().join(format!("pite-asset-prot-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    for name in ["pite.toml", "input.pite.toml", "assets.pite.toml"] {
        std::fs::write(dir.join(name), "").unwrap();
        let err = assets::move_asset_rel(&dir, name, "sub")
            .expect_err("special project file must not be movable");
        assert!(format!("{err:#}").contains("special project file"));
        assert!(dir.join(name).exists());
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn rename_asset_rel_and_reference_pairs() {
    let dir = std::env::temp_dir().join(format!("pite-asset-ren-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("old_dir")).unwrap();
    std::fs::write(dir.join("old_dir").join("script.py"), "# code").unwrap();

    let renames = assets::rename_asset_rel(&dir, "old_dir", "new_dir").unwrap();
    assert_eq!(
        renames,
        vec![(
            "res://old_dir/script.py".to_string(),
            "res://new_dir/script.py".to_string()
        )]
    );
    assert!(dir.join("new_dir").join("script.py").exists());
    assert!(!dir.join("old_dir").exists());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_all_saves_both_scene_and_open_code() {
    let dir = std::env::temp_dir().join(format!("pite-save-all-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    let script_path = dir.join("player.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&script_path, "# initial script").unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "child_node").unwrap();
    });

    app.code_file = Some(script_path.clone());
    app.code_text = "print('updated script')\n".to_string();

    app.save_all();

    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        saved_scene.contains("child_node"),
        "scene was not saved: {saved_scene}"
    );

    let saved_script = std::fs::read_to_string(&script_path).unwrap();
    assert_eq!(saved_script, "print('updated script')\n");

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_all_without_code_file_saves_scene_only() {
    let dir = std::env::temp_dir().join(format!("pite-save-all-no-code-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "solo_node").unwrap();
    });
    assert!(app.code_file.is_none());

    app.save_all();

    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        saved_scene.contains("solo_node"),
        "scene was not saved: {saved_scene}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn toggle_play_activates_viewport_tab() {
    let dir = std::env::temp_dir().join(format!("pite-toggle-play-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    let store = dir.join("config").join(pite_project::TRUST_STORE_FILE);
    pite_project::trust_workspace_in(&store, &dir).unwrap();

    let mut app = EditorApp::new_with_trust_store(&scene_path, Some(store))
        .expect("failed to open EditorApp");
    app.tab = Tab::Code;
    assert_eq!(app.tab, Tab::Code);
    assert!(!app.playing);

    app.toggle_play();
    assert!(app.playing);
    assert_eq!(app.tab, Tab::Viewport);

    app.toggle_play();
    assert!(!app.playing);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn toggle_play_saves_scene_and_script_on_fresh_run_only() {
    let dir = std::env::temp_dir().join(format!("pite-toggle-play-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    let script_path = dir.join("player.py");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    std::fs::write(&script_path, "# initial script").unwrap();
    let store = dir.join("config").join(pite_project::TRUST_STORE_FILE);
    pite_project::trust_workspace_in(&store, &dir).unwrap();

    let mut app = EditorApp::new_with_trust_store(&scene_path, Some(store))
        .expect("failed to open EditorApp");
    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "saved_before_play").unwrap();
    });
    app.code_file = Some(script_path.clone());
    app.code_text = "print('saved before play')\n".to_string();

    app.toggle_play();
    assert!(app.playing);
    assert!(app.play_session_active);
    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        saved_scene.contains("saved_before_play"),
        "fresh run did not save the scene: {saved_scene}"
    );
    assert_eq!(
        std::fs::read_to_string(&script_path).unwrap(),
        "print('saved before play')\n"
    );

    // Pausing and resuming continues the same playtest session: mutations
    // made after the first Play must not be written back to disk.
    app.toggle_play();
    assert!(!app.playing);
    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "playtest_only").unwrap();
    });
    app.toggle_play();
    assert!(app.playing);
    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        !saved_scene.contains("playtest_only"),
        "resuming a paused session saved playtest state: {saved_scene}"
    );

    app.stop();
    assert!(!app.play_session_active);
    assert!(!app.playing);

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_scene_is_blocked_during_playtest() {
    let dir = std::env::temp_dir().join(format!("pite-playtest-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    let store = dir.join("config").join(pite_project::TRUST_STORE_FILE);
    pite_project::trust_workspace_in(&store, &dir).unwrap();

    let mut app = EditorApp::new_with_trust_store(&scene_path, Some(store))
        .expect("failed to open EditorApp");
    app.toggle_play();
    assert!(app.play_session_active);

    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "playtest_only").unwrap();
    });
    app.save_all();

    assert!(app.playtest_save_modal_open);
    assert!(!app.playing, "the warning modal should pause playtesting");
    assert!(app.play_session_active, "pause keeps the playtest session");
    assert_eq!(app.playtest_save_action, Some(PlaytestSaveAction::Save));
    assert!(app.playtest_save_focus_default);
    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        !saved_scene.contains("playtest_only"),
        "playtest state was written to disk: {saved_scene}"
    );

    // Stopping reloads the scene from disk, after which saving works again.
    app.stop();
    assert!(!app.play_session_active);
    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "after_reset").unwrap();
    });
    app.save_scene();
    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(saved_scene.contains("after_reset"));
    assert!(!saved_scene.contains("playtest_only"));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn save_anyway_writes_playtest_state() {
    let dir =
        std::env::temp_dir().join(format!("pite-playtest-save-anyway-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();
    let store = dir.join("config").join(pite_project::TRUST_STORE_FILE);
    pite_project::trust_workspace_in(&store, &dir).unwrap();

    let mut app = EditorApp::new_with_trust_store(&scene_path, Some(store))
        .expect("failed to open EditorApp");
    app.toggle_play();
    assert!(app.play_session_active);

    app.session.host().with_tree_mut(|tree| {
        let root = tree.root().unwrap().clone();
        ops::add_node(tree, Some(root), "Node2D", "playtest_only").unwrap();
    });
    app.save_all();
    assert!(app.playtest_save_modal_open);

    // The modal's explicit Save Anyway action bypasses the guard.
    app.save_scene_unchecked();
    let saved_scene = std::fs::read_to_string(&scene_path).unwrap();
    assert!(
        saved_scene.contains("playtest_only"),
        "Save Anyway did not write playtest state: {saved_scene}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn clear_console_clears_log_buffer() {
    let dir = std::env::temp_dir().join(format!("pite-clear-console-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("main.ptscn");
    std::fs::write(&scene_path, EditorApp::blank_scene_text()).unwrap();

    let mut app = EditorApp::new(&scene_path).expect("failed to open EditorApp");
    app.log("Test log entry 1");
    app.log("Test log entry 2");
    assert!(!app.console.is_empty());

    app.clear_console();
    assert!(app.console.is_empty());

    std::fs::remove_dir_all(&dir).ok();
}
