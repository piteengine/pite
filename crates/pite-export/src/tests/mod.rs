// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test fixtures and integration tests for export packaging and bundling.

mod binary_and_pack;
mod bundling;
use super::*;
use crate::SERIAL;

const MAIN: &str = r#"format_version = 1
root = "root"

[[node]]
id = "root"
type = "Node2D"
name = "Main"

[[node]]
id = "hero"
type = "Sprite2D"
name = "Hero"
parent = "root"

[node.props]
atlas = "res://assets/sheet.ptatlas"
frame = "player"

[[node]]
id = "spr"
type = "Sprite2D"
name = "Spr"
parent = "root"

[node.props]
texture = "res://assets/a.png"

[node.script]
path = "res://scripts/m.py"
class = "M"

[[instance]]
scene = "res://scenes/sub.ptscn"
parent = "root"
prefix = "s_"
"#;

const SUB: &str = r#"format_version = 1
root = "subroot"

[[node]]
id = "subroot"
type = "Node"
name = "Sub"

[[node]]
id = "pic"
type = "Sprite2D"
name = "Pic"
parent = "subroot"

[node.props]
texture = "res://assets/b.png"
"#;

const SCRIPT: &str = r#"import pite

class M(pite.Node):
    pass

def _once():
    pite.play("res://sfx/hit.wav")
    # play("res://sfx/comment.wav")
    display("res://sfx/nope.wav")
"#;

const ATLAS: &str = r#"format_version = 1
texture = "sheet.png"
size = [64, 32]

[frames.player]
x = 0
y = 0
w = 32
h = 32
"#;

pub(super) fn fixture(tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("pite-exp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::create_dir_all(dir.join("sfx")).unwrap();
    std::fs::write(dir.join("pite.toml"), "[project]\nname = \"fixt\"\n").unwrap();
    std::fs::write(dir.join("scenes").join("main.ptscn"), MAIN).unwrap();
    std::fs::write(dir.join("scenes").join("sub.ptscn"), SUB).unwrap();
    std::fs::write(dir.join("scripts").join("m.py"), SCRIPT).unwrap();
    std::fs::write(dir.join("assets").join("a.png"), "A").unwrap();
    std::fs::write(dir.join("assets").join("b.png"), "B").unwrap();
    std::fs::write(dir.join("assets").join("unused.png"), "U").unwrap();
    std::fs::write(dir.join("assets").join("sheet.ptatlas"), ATLAS).unwrap();
    std::fs::write(dir.join("assets").join("sheet.png"), "S").unwrap();
    std::fs::write(dir.join("assets").join("orphan.png"), "O").unwrap();
    std::fs::write(dir.join("sfx").join("hit.wav"), "W").unwrap();
    let fake_bin = dir.join("fakebin");
    std::fs::write(&fake_bin, "FAKEBIN").unwrap();
    (dir, fake_bin)
}

pub(super) fn opts(bin: &Path) -> ExportOptions {
    ExportOptions {
        platform: "linux".to_string(),
        out_dir: None,
        binary: Some(bin.to_path_buf()),
        skip_python_check: true,
        bundle_python: false,
        unpacked: true,
        stub_binary: None,
    }
}

pub(super) fn game_has(out: &Path, rel: &str) -> bool {
    out.join("game").join(rel).is_file()
}

#[test]
fn layout_copies_only_referenced_files() {
    let (dir, bin) = fixture("layout");
    let report = export_project(&dir, &opts(&bin), &mut ()).unwrap();
    let out = &report.out_dir;
    for rel in [
        "pite.toml",
        "scenes/main.ptscn",
        "scenes/sub.ptscn",
        "scripts/m.py",
        "assets/a.png",
        "assets/b.png",
        "assets/sheet.ptatlas",
        "assets/sheet.png",
        "sfx/hit.wav",
    ] {
        assert!(game_has(out, rel), "missing {rel}");
    }
    assert!(!game_has(out, "assets/unused.png"));
    assert!(!game_has(out, "assets/orphan.png"));
    assert!(out.join("bin").join("fixt").is_file());
    let sh = std::fs::read_to_string(out.join("run.sh")).unwrap();
    assert!(sh.contains("bin/fixt"));
    assert!(!sh.contains(" run "));
    assert!(sh.contains("game/scenes/main.ptscn"));
    assert!(out.join("README.txt").is_file());
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(out).ok();
}

#[test]
fn layout_stages_vendor_wheels() {
    let (dir, bin) = fixture("vendor-stage");
    std::fs::create_dir_all(dir.join("vendor")).unwrap();
    std::fs::write(
        dir.join("vendor").join("pure-1.0-py3-none-any.whl"),
        b"fake-wheel",
    )
    .unwrap();
    let report = export_project(&dir, &opts(&bin), &mut ()).unwrap();
    let out = &report.out_dir;
    assert!(
        game_has(out, "vendor/pure-1.0-py3-none-any.whl"),
        "missing wheel"
    );
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(out).ok();
}

#[test]
fn missing_python_fails_loudly() {
    let _guard = SERIAL.lock().unwrap();
    let prev = std::env::var_os("PITE_PYTHON");
    std::env::set_var("PITE_PYTHON", "/nonexistent/python3.12");
    let (dir, bin) = fixture("nopy");
    let err = export_project(
        &dir,
        &ExportOptions {
            skip_python_check: false,
            ..opts(&bin)
        },
        &mut (),
    )
    .unwrap_err();
    assert!(err.to_string().contains("Python 3.12"), "{err:#}");
    match prev {
        Some(v) => std::env::set_var("PITE_PYTHON", v),
        None => std::env::remove_var("PITE_PYTHON"),
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn python_override_passes_gate() {
    let _guard = SERIAL.lock().unwrap();
    let prev = std::env::var_os("PITE_PYTHON");
    let (dir, bin) = fixture("pyok");
    // Windows cannot exec a shebang script — it needs `.bat`/`.cmd`/`.exe`.
    // Give each platform its natural fake-Python shape.
    #[cfg(unix)]
    let fake = {
        let path = dir.join("fake312");
        std::fs::write(&path, "#!/bin/sh\necho \"Python 3.12.99\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    #[cfg(windows)]
    let fake = {
        let path = dir.join("fake312.bat");
        std::fs::write(&path, "@echo off\r\necho Python 3.12.99\r\n").unwrap();
        path
    };
    std::env::set_var("PITE_PYTHON", &fake);
    let report = export_project(
        &dir,
        &ExportOptions {
            skip_python_check: false,
            ..opts(&bin)
        },
        &mut (),
    )
    .unwrap();
    match prev {
        Some(v) => std::env::set_var("PITE_PYTHON", v),
        None => std::env::remove_var("PITE_PYTHON"),
    }
    std::fs::remove_dir_all(&report.out_dir).ok();
    std::fs::remove_dir_all(&dir).ok();
}
