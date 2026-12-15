// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for player binary resolution and single-file packed exports.
use super::{fixture, opts};
use crate::*;
use pite_core::PYTHON_VERSION;

fn bin_opts(platform: &str, binary: Option<PathBuf>) -> ExportOptions {
    ExportOptions {
        platform: platform.to_string(),
        out_dir: None,
        binary,
        skip_python_check: true,
        bundle_python: false,
        unpacked: true,
        stub_binary: None,
    }
}

fn sel_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pite-sel-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn explicit_binary_wins_over_sibling() {
    let dir = sel_dir("explicit");
    let fake_exe = dir.join("pite");
    let explicit = dir.join("custom-player");
    let sibling = dir.join(player_bin_name(std::env::consts::OS));
    for p in [&fake_exe, &explicit, &sibling] {
        std::fs::write(p, "x").unwrap();
    }
    let got = select_binary_from(
        &bin_opts(std::env::consts::OS, Some(explicit.clone())),
        Some(fake_exe),
        &mut (),
    )
    .unwrap();
    assert_eq!(got, explicit);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn sibling_player_serves_native_export() {
    let dir = sel_dir("sibling");
    let fake_exe = dir.join("pite");
    let sibling = dir.join(player_bin_name(std::env::consts::OS));
    std::fs::write(&fake_exe, "x").unwrap();
    std::fs::write(&sibling, "x").unwrap();
    let got = select_binary_from(
        &bin_opts(std::env::consts::OS, None),
        Some(fake_exe),
        &mut (),
    )
    .unwrap();
    assert_eq!(got, sibling);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_sibling_fails_with_build_hint() {
    let _guard = SERIAL.lock().unwrap();
    let dir = sel_dir("nosibling");
    let fake_exe = dir.join("pite");
    std::fs::write(&fake_exe, "x").unwrap();
    let empty_cache = dir.join("empty_cache");
    std::fs::create_dir_all(&empty_cache).unwrap();
    std::env::set_var("PITE_PLAYER_DIR", &empty_cache);
    std::env::set_var("PITE_PLAYER_URL", "http://127.0.0.1:9/nonexistent");
    let err = select_binary_from(
        &bin_opts(std::env::consts::OS, None),
        Some(fake_exe),
        &mut (),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("pite-player"), "got: {err}");
    assert!(err.contains("--binary"), "got: {err}");
    std::env::remove_var("PITE_PLAYER_DIR");
    std::env::remove_var("PITE_PLAYER_URL");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_sibling_uses_cached_player() {
    let _guard = SERIAL.lock().unwrap();
    let dir = sel_dir("cached_player");
    let fake_exe = dir.join("pite");
    std::fs::write(&fake_exe, "x").unwrap();
    let cache = dir.join("cache");
    let platform = std::env::consts::OS;
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let cached_bin = cache
        .join(&version)
        .join(platform)
        .join(player_bin_name(platform));
    std::fs::create_dir_all(cached_bin.parent().unwrap()).unwrap();
    std::fs::write(&cached_bin, "cached-binary-content").unwrap();

    std::env::set_var("PITE_PLAYER_DIR", &cache);
    let got = select_binary_from(&bin_opts(platform, None), Some(fake_exe), &mut ()).unwrap();
    assert_eq!(got, cached_bin);
    std::env::remove_var("PITE_PLAYER_DIR");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_sibling_downloads_and_unpacks_player_tar_gz() {
    let _guard = SERIAL.lock().unwrap();
    let dir = sel_dir("dl_tar_gz");
    let fake_exe = dir.join("pite");
    std::fs::write(&fake_exe, "x").unwrap();
    let cache = dir.join("cache");
    let archive_src = dir.join("src");
    std::fs::create_dir_all(&archive_src).unwrap();
    let bin_src = archive_src.join("pite-player-linux");
    std::fs::write(&bin_src, "downloaded-player-content").unwrap();
    let archive_tar = dir.join("pite-player-v0.4.0-linux.tar.gz");

    let status = std::process::Command::new("tar")
        .args([
            "-czf",
            archive_tar.to_str().unwrap(),
            "-C",
            archive_src.to_str().unwrap(),
            "pite-player-linux",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    std::env::set_var("PITE_PLAYER_DIR", &cache);
    std::env::set_var(
        "PITE_PLAYER_URL",
        format!("file://{}", archive_tar.display()),
    );
    let got = select_binary_from(&bin_opts("linux", None), Some(fake_exe), &mut ()).unwrap();
    assert!(got.is_file());
    let content = std::fs::read_to_string(&got).unwrap();
    assert_eq!(content, "downloaded-player-content");

    std::env::remove_var("PITE_PLAYER_DIR");
    std::env::remove_var("PITE_PLAYER_URL");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_sibling_downloads_and_unpacks_player_zip() {
    let _guard = SERIAL.lock().unwrap();
    let dir = sel_dir("dl_zip");
    let fake_exe = dir.join("pite");
    std::fs::write(&fake_exe, "x").unwrap();
    let cache = dir.join("cache");
    let archive_zip = dir.join("pite-player-v0.4.0-windows.zip");

    {
        let file = std::fs::File::create(&archive_zip).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("pite-player-windows.exe", options).unwrap();
        std::io::Write::write_all(&mut zip, b"windows-player-content").unwrap();
        zip.finish().unwrap();
    }

    std::env::set_var("PITE_PLAYER_DIR", &cache);
    std::env::set_var(
        "PITE_PLAYER_URL",
        format!("file://{}", archive_zip.display()),
    );
    let got = select_binary_from(&bin_opts("windows", None), Some(fake_exe), &mut ()).unwrap();
    assert!(got.is_file());
    let content = std::fs::read_to_string(&got).unwrap();
    assert_eq!(content, "windows-player-content");

    std::env::remove_var("PITE_PLAYER_DIR");
    std::env::remove_var("PITE_PLAYER_URL");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn foreign_platform_uses_bundled_sibling() {
    // Engine bundles ship both players, so a foreign-named sibling next
    // to the exe is picked with no download and no compiler involved.
    let foreign = if std::env::consts::OS == "windows" {
        "linux"
    } else {
        "windows"
    };
    let dir = sel_dir("foreign");
    let fake_exe = dir.join("pite");
    let sibling = dir.join(player_bin_name(foreign));
    std::fs::write(&fake_exe, "x").unwrap();
    std::fs::write(&sibling, "x").unwrap();
    let got = select_binary_from(&bin_opts(foreign, None), Some(fake_exe), &mut ()).unwrap();
    assert_eq!(got, sibling);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn foreign_macos_uses_bundled_sibling() {
    let dir = sel_dir("foreign-macos");
    let fake_exe = dir.join("pite");
    let sibling = dir.join("pite-player-macos");
    std::fs::write(&fake_exe, "x").unwrap();
    std::fs::write(&sibling, "x").unwrap();
    let got = select_binary_from(&bin_opts("macos", None), Some(fake_exe), &mut ()).unwrap();
    assert_eq!(got, sibling);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn macos_export_layout_without_bundle() {
    let (dir, bin) = fixture("mac-layout");
    let report = export_project(
        &dir,
        &ExportOptions {
            platform: "macos".to_string(),
            out_dir: None,
            binary: Some(bin),
            skip_python_check: true,
            bundle_python: false,
            unpacked: true,
            stub_binary: None,
        },
        &mut (),
    )
    .unwrap();
    let out = &report.out_dir;
    assert!(out.join("bin").join("fixt").is_file());
    assert!(out.join("run.sh").is_file());
    let sh = std::fs::read_to_string(out.join("run.sh")).unwrap();
    assert!(sh.contains(format!("needs system Python {PYTHON_VERSION}").as_str()));
    assert!(sh.contains("game/scenes/main.ptscn"));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(out).ok();
}

#[test]
fn unix_launcher_sets_both_ld_and_dyld_library_paths() {
    let bundle = python_bundle::StagedBundle {
        root: PathBuf::from("/game/python"),
        lib: PathBuf::from("/game/python/lib/libpython3.12.dylib"),
        stdlib_zip: PathBuf::from("/game/python/python312.zip"),
    };
    let sh = unix_launcher(
        "game",
        "bin",
        "main.ptscn",
        Path::new("/game"),
        Some(&bundle),
    );
    assert!(sh.contains("LD_LIBRARY_PATH"));
    assert!(sh.contains("DYLD_LIBRARY_PATH"));
    assert!(sh.contains("PYTHONPATH"));
}

#[test]
fn unknown_platform_fails_loudly() {
    let (dir, bin) = fixture("plat");
    let err = export_project(
        &dir,
        &ExportOptions {
            platform: "ps5".to_string(),
            ..opts(&bin)
        },
        &mut (),
    )
    .unwrap_err();
    assert!(err.to_string().contains("unsupported export platform"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn export_bundles_enabled_runtime_plugins_and_strips_editor_code() {
    let (dir, bin) = fixture("plug-export");
    std::fs::write(
        dir.join("pite.toml"),
        "[project]\nname = \"fixt\"\nmain_scene = \"res://scenes/main.ptscn\"\n\n[plugins]\ndialogue = true\ndisabled_plug = true\n",
    )
    .unwrap();
    // Flip disabled_plug to false cleanly:
    std::fs::write(
        dir.join("pite.toml"),
        "[project]\nname = \"fixt\"\nmain_scene = \"res://scenes/main.ptscn\"\n\n[plugins]\ndialogue = true\ndisabled_plug = false\n",
    )
    .unwrap();

    let d_dir = dir.join("plugins").join("dialogue");
    std::fs::create_dir_all(&d_dir).unwrap();
    std::fs::write(
        d_dir.join("plugin.toml"),
        "id = \"dialogue\"\nversion = \"0.1.0\"\nruntime = \"runtime:Plugin\"\neditor = \"editor:EditorPlugin\"\n",
    )
    .unwrap();
    std::fs::write(d_dir.join("__init__.py"), "").unwrap();
    std::fs::write(d_dir.join("runtime.py"), "class Plugin: pass\n").unwrap();
    std::fs::write(d_dir.join("editor.py"), "class EditorPlugin: pass\n").unwrap();

    let off_dir = dir.join("plugins").join("disabled_plug");
    std::fs::create_dir_all(&off_dir).unwrap();
    std::fs::write(off_dir.join("plugin.toml"), "id = \"disabled_plug\"\n").unwrap();
    std::fs::write(off_dir.join("runtime.py"), "class Plugin: pass\n").unwrap();

    let report = export_project(&dir, &opts(&bin), &mut ()).unwrap();
    let game = report.out_dir.join("game");
    assert!(game.join("plugins/dialogue/plugin.toml").is_file());
    assert!(game.join("plugins/dialogue/runtime.py").is_file());
    assert!(
        !game.join("plugins/dialogue/editor.py").exists(),
        "editor-only plugin module must be stripped on export"
    );
    assert!(
        !game.join("plugins/disabled_plug").exists(),
        "disabled plugin must not be exported"
    );

    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&report.out_dir).ok();
}

#[test]
fn packed_single_file_embeds_runtime_and_game_files() {
    use pite_core::vfs::VfsProvider;
    use pite_runtime::pack::ZipVfsProvider;

    let (dir, bin) = fixture("packed");
    let fake_stub = dir.join("fake-stub");
    std::fs::write(&fake_stub, b"FAKESTUB").unwrap();

    let report = export_project(
        &dir,
        &ExportOptions {
            platform: "linux".to_string(),
            out_dir: None,
            binary: Some(bin),
            skip_python_check: true,
            bundle_python: false,
            unpacked: false,
            stub_binary: Some(fake_stub),
        },
        &mut (),
    )
    .unwrap();

    assert!(report.binary.is_file(), "packed binary must exist");
    assert!(!report.out_dir.join("game").exists(), "no loose game/ dir");
    assert!(
        !report.out_dir.join("run.sh").exists(),
        "no run.sh launcher"
    );

    let raw = std::fs::read(&report.binary).unwrap();
    assert!(raw.starts_with(b"FAKESTUB"));
    assert!(raw.ends_with(pite_core::vfs::PACK_MAGIC));

    let vfs = ZipVfsProvider::from_packed_exe(&report.binary).unwrap();
    assert!(vfs.exists("pite.toml"));
    assert!(vfs.exists("scenes/main.ptscn"));
    assert!(vfs.exists("scripts/m.py"));
    assert!(vfs.exists("assets/a.png"));
    assert!(!vfs.exists("assets/unused.png"));

    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&report.out_dir).ok();
}

#[test]
fn packed_windows_export_writes_cache_root_relative_pth() {
    use std::io::{Cursor, Read};
    use zip::ZipArchive;

    let Some(spec) = python_bundle::pinned("windows") else {
        panic!("windows must have a pinned bundle");
    };
    if !python_bundle::archive_path(&spec).is_file() {
        eprintln!("skipped: windows archive not cached (export once to populate it)");
        return;
    }
    let _guard = SERIAL.lock().unwrap();
    let (dir, bin) = fixture("packed_win");
    let fake_stub = dir.join("fake-stub.exe");
    std::fs::write(&fake_stub, b"FAKESTUB").unwrap();

    let report = export_project(
        &dir,
        &ExportOptions {
            platform: "windows".to_string(),
            out_dir: None,
            binary: Some(bin),
            skip_python_check: false,
            bundle_python: true,
            unpacked: false,
            stub_binary: Some(fake_stub),
        },
        &mut (),
    )
    .expect("packed windows export must succeed");

    let raw = std::fs::read(&report.binary).unwrap();
    let footer_start = raw.len() - 16;
    let offset =
        u64::from_le_bytes(raw[footer_start..footer_start + 8].try_into().unwrap()) as usize;
    let mut archive = ZipArchive::new(Cursor::new(&raw[offset..footer_start])).unwrap();

    let pth_name = spec.pth_name.expect("windows needs a loader config");
    let mut pth_entry = archive
        .by_name(&format!("runtime/{pth_name}"))
        .expect("runtime/python312._pth must be packed");
    let mut pth_body = String::new();
    pth_entry.read_to_string(&mut pth_body).unwrap();
    drop(pth_entry);
    assert_eq!(pth_body, "python\\python312.zip\r\n.\r\n");

    assert!(
        archive.by_name("python/python312.zip").is_ok(),
        "python/python312.zip must be packed"
    );

    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&report.out_dir).ok();
}
