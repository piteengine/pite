// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for Python stdlib bundling, launcher staging, and export layouts.
use super::{fixture, opts};
use crate::*;

#[test]
fn bundling_stages_runtime_and_stdlib_next_to_the_game() {
    let Some(spec) = python_bundle::pinned("linux") else {
        panic!("linux must have a pinned bundle");
    };
    let dir = std::env::temp_dir().join(format!("pite-stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("python/lib/python3.12/site-packages")).unwrap();
    std::fs::write(
        dir.join("python/lib").join("libpython3.12.so.1.0"),
        b"fake-so",
    )
    .unwrap();
    std::fs::write(
        dir.join("python/lib/python3.12").join("os.py"),
        b"import sys\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("python/lib/python3.12/site-packages")
            .join("pip.py"),
        b"raise SystemExit\n",
    )
    .unwrap();
    let archive = dir.join("archive.tar.gz");
    let tar = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&dir)
        .arg("python")
        .output();
    if !tar.as_ref().is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: tar unavailable");
        return;
    }
    let out = dir.join("out");
    let staged = python_bundle::stage(&spec, &archive, &out, &mut ()).unwrap();
    assert!(staged.lib.ends_with("libpython3.12.so.1.0"), "{staged:?}");
    assert!(staged.lib.is_file());
    assert!(staged.stdlib_zip.is_file());
    // Inspect the stdlib zip with the `zip` crate, not `python3`
    // (Windows names it `python.exe`; the crate is portable).
    let mut archive =
        zip::ZipArchive::new(std::fs::File::open(&staged.stdlib_zip).unwrap()).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
        .collect();
    assert!(
        names.iter().any(|n| n == "os.py"),
        "os.py missing, got: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("site-packages/")),
        "site-packages leaked into the stdlib zip: {names:?}"
    );
    assert!(
        !out.join(".staging").exists(),
        "staging dir must be cleaned up"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn macos_bundling_stages_runtime_and_stdlib_next_to_the_game() {
    let Some(spec) = python_bundle::pinned("macos") else {
        panic!("macos must have a pinned bundle");
    };
    let dir = std::env::temp_dir().join(format!("pite-stage-mac-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("python/lib/python3.12/site-packages")).unwrap();
    std::fs::write(
        dir.join("python/lib").join("libpython3.12.dylib"),
        b"fake-dylib",
    )
    .unwrap();
    std::fs::write(
        dir.join("python/lib/python3.12").join("os.py"),
        b"import sys\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("python/lib/python3.12/site-packages")
            .join("pip.py"),
        b"raise SystemExit\n",
    )
    .unwrap();
    let archive = dir.join("archive.tar.gz");
    let tar = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&dir)
        .arg("python")
        .output();
    if !tar.as_ref().is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: tar unavailable");
        return;
    }
    let out = dir.join("out");
    let staged = python_bundle::stage(&spec, &archive, &out, &mut ()).unwrap();
    assert!(staged.lib.ends_with("libpython3.12.dylib"), "{staged:?}");
    assert!(staged.lib.is_file());
    assert!(staged.stdlib_zip.is_file());
    let mut archive =
        zip::ZipArchive::new(std::fs::File::open(&staged.stdlib_zip).unwrap()).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
        .collect();
    assert!(
        names.iter().any(|n| n == "os.py"),
        "os.py missing, got: {names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("site-packages/")),
        "site-packages leaked into the stdlib zip: {names:?}"
    );
    assert!(
        !out.join(".staging").exists(),
        "staging dir must be cleaned up"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Real download + export layout. Gated: it fetches a pinned 60 MB archive
/// the first time, then runs from the local toolchain cache.
#[test]
fn bundled_export_layout_has_runtime_and_stdlib() {
    if std::env::var("PITE_BUNDLE_SMOKE").is_err() {
        eprintln!("skipped: set PITE_BUNDLE_SMOKE=1 (downloads the pinned Python once)");
        return;
    }
    let _guard = SERIAL.lock().unwrap();
    let (dir, bin) = fixture("bundle");
    let report = export_project(
        &dir,
        &ExportOptions {
            platform: "linux".to_string(),
            out_dir: None,
            binary: Some(bin.clone()),
            skip_python_check: false,
            bundle_python: true,
            unpacked: true,
            stub_binary: None,
        },
        &mut (),
    )
    .expect("bundled export must succeed");
    match &report.python {
        PythonChoice::Bundled { zip } => assert!(zip.is_file(), "{zip:?}"),
        other => panic!("expected a bundled interpreter, got {other:?}"),
    }
    let out = &report.out_dir;
    assert!(
        out.join("bin").join("fixt").is_file(),
        "engine binary missing"
    );
    assert!(
        python_bundle::pinned("linux").is_some_and(|spec| {
            let staged = spec.lib.rsplit('/').next().unwrap_or(spec.lib);
            out.join("python/lib").join(staged).is_file()
        }),
        "bundled libpython missing under python/lib"
    );
    assert!(
        out.join("python").join("python312.zip").is_file(),
        "stdlib zip missing"
    );
    let sh = std::fs::read_to_string(out.join("run.sh")).unwrap();
    assert!(sh.contains("LD_LIBRARY_PATH"), "{sh}");
    assert!(sh.contains("PYTHONPATH"), "{sh}");
    assert!(
        !sh.contains("needs system Python"),
        "bundled launcher must not gate"
    );
    let readme = std::fs::read_to_string(out.join("README.txt")).unwrap();
    assert!(readme.contains("bundled CPython"), "{readme}");
    std::fs::remove_dir_all(&report.out_dir).ok();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bundling_without_network_support_points_at_the_opt_out() {
    let _guard = SERIAL.lock().unwrap();
    let prev = std::env::var_os("PITE_TOOLCHAIN_DIR");
    let dir = std::env::temp_dir().join(format!("pite-offline-{}", std::process::id()));
    std::env::set_var("PITE_TOOLCHAIN_DIR", &dir);
    let err = export_project(
        &dir,
        &ExportOptions {
            platform: "ps5".to_string(),
            ..opts(Path::new("unused"))
        },
        &mut (),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("unsupported export platform"),
        "{err:#}"
    );
    match prev {
        Some(v) => std::env::set_var("PITE_TOOLCHAIN_DIR", v),
        None => std::env::remove_var("PITE_TOOLCHAIN_DIR"),
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn exported_manifest_runs_round_trip() {
    let (dir, bin) = fixture("roundtrip");
    let report = export_project(&dir, &opts(&bin), &mut ()).unwrap();
    let scene = report
        .out_dir
        .join("game")
        .join("scenes")
        .join("main.ptscn");
    let manifest = pite_project::load_manifest(&report.out_dir.join("game")).unwrap();
    assert_eq!(manifest.project.name, "fixt");
    let session = pite_runtime::GameSession::open(&scene, true).expect("exported scene must open");
    assert_eq!(session.tree_len(), 5);
    // Renamed from `script_count` in commit 7. Only the M script is
    // attached; every other node is a base pyclass instance.
    assert_eq!(session.scripted_count(), 1);
    std::fs::remove_dir_all(&report.out_dir).ok();
    std::fs::remove_dir_all(&dir).ok();
}

/// A run that dies after creating its output must not leave that directory
/// behind: the next attempt refuses to overwrite it, so the failure becomes
/// sticky. Unreadable engine binary fails the copy step, which runs after
/// the game and bin directories already exist.
#[cfg(unix)]
#[test]
fn failed_export_leaves_no_directory_behind() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = SERIAL.lock().unwrap();
    let (dir, bin) = fixture("rollback");
    let out = dir.join("rollback-out");
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&bin).is_ok() {
        eprintln!("skipped: cannot make the binary unreadable as this user");
        std::fs::remove_dir_all(&dir).ok();
        return;
    }
    let err = export_project(
        &dir,
        &ExportOptions {
            out_dir: Some(out.clone()),
            ..opts(&bin)
        },
        &mut (),
    )
    .unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("permission")
            || err.to_string().to_lowercase().contains("denied"),
        "expected the copy to fail on permissions, got: {err:#}"
    );
    assert!(!out.exists(), "failed export left {} behind", out.display());
    std::fs::remove_dir_all(&dir).ok();
}

/// The loader config is the only thing pointing the interpreter at the stdlib
/// once it exists, and its entries resolve against the DLL's directory. An
/// absolute path would work on the build machine and break the moment the
/// export is copied, so pin the exact shape.
#[test]
fn windows_loader_config_names_the_stdlib_relatively() {
    let bundle = python_bundle::StagedBundle {
        root: PathBuf::from("/game/python"),
        lib: PathBuf::from("/game/python/lib/python312.dll"),
        stdlib_zip: PathBuf::from("/game/python/python312.zip"),
    };
    let pth = windows_pth(Path::new("/game/bin"), &bundle).unwrap();
    assert_eq!(pth, "..\\python\\python312.zip\r\n.\r\n");
    assert!(
        !pth.contains("/game"),
        "loader config must stay relative: {pth:?}"
    );
    let packed_pth = windows_pth(Path::new("/game"), &bundle).unwrap();
    assert_eq!(packed_pth, "python\\python312.zip\r\n.\r\n");
}

/// A staged `python/` that is not a sibling of `bin/` has no nameable
/// relative path: error rather than write an entry that cannot resolve.
#[test]
fn windows_loader_config_rejects_an_unreachable_stdlib() {
    let bundle = python_bundle::StagedBundle {
        root: PathBuf::from("/elsewhere/python"),
        lib: PathBuf::from("/elsewhere/python/lib/python312.dll"),
        stdlib_zip: PathBuf::from("/elsewhere/python/python312.zip"),
    };
    let err = windows_pth(Path::new("/game/bin"), &bundle)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a sibling"), "{err}");
}

/// Windows export layout, end to end against the real pinned archive. Skips
/// when that archive is not cached, so CI stays offline.
#[test]
fn windows_export_ships_the_interpreter_beside_the_binary() {
    let Some(spec) = python_bundle::pinned("windows") else {
        panic!("windows must have a pinned bundle");
    };
    if !python_bundle::archive_path(&spec).is_file() {
        eprintln!("skipped: windows archive not cached (export once to populate it)");
        return;
    }
    let _guard = SERIAL.lock().unwrap();
    let (dir, bin) = fixture("winbundle");
    let report = export_project(
        &dir,
        &ExportOptions {
            platform: "windows".to_string(),
            out_dir: None,
            binary: Some(bin),
            skip_python_check: false,
            bundle_python: true,
            unpacked: true,
            stub_binary: None,
        },
        &mut (),
    )
    .expect("windows bundled export must succeed");
    let out = &report.out_dir;
    let dll = spec.lib.rsplit('/').next().unwrap_or(spec.lib);
    assert!(
        out.join("bin").join(dll).is_file(),
        "interpreter must sit next to the exe, not in python/lib"
    );
    assert!(
        !out.join("python/lib").join(dll).exists(),
        "interpreter must not ship twice"
    );
    let pth = out
        .join("bin")
        .join(spec.pth_name.expect("windows needs a loader config"));
    let body = std::fs::read_to_string(&pth).unwrap();
    assert!(
        body.contains("python312.zip") && !body.contains(&out.display().to_string()),
        "loader config must name the zip relatively: {body:?}"
    );
    let bat = std::fs::read_to_string(out.join("run.bat")).unwrap();
    assert!(!bat.contains("PYTHONPATH"), "{bat}");
    assert!(
        !bat.contains("needs system Python"),
        "bundled launcher must not gate"
    );
    assert!(
        !out.join("python/.staging").exists(),
        "staging dir must be cleaned up"
    );
    std::fs::remove_dir_all(&report.out_dir).ok();
    std::fs::remove_dir_all(&dir).ok();
}
