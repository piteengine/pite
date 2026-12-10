// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bundling a pinned CPython 3.12 so an exported game runs on a machine with
//! no Python installed.
//!
//! Shape follows the "embedded" distribution: the shared library plus a stdlib
//! **zip** and nothing else. `pite` is a native module registered from Rust, so
//! no `site-packages` ship. The archive is cached under the toolchain dir
//! (`PITE_TOOLCHAIN_DIR`, default `~/.cache/pite/toolchains`) and never vendored
//! in the repo; a checksum mismatch or an offline machine is a loud error, and
//! `--no-bundle-python` keeps the older system-Python gate.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::{io_err, ExportError, Result};
use crate::platform_label;
use crate::progress::Progress;

/// Pinned upstream build: astral-sh/python-build-standalone, `install_only`.
/// Checksums come from the release's `SHA256SUMS`.
pub const PINNED_BUILD: &str = "20250317";
pub const PINNED_PYTHON: &str = "3.12.9";

/// Every member path in these archives sits under this directory.
pub const ARCHIVE_ROOT: &str = "python";

const RELEASE_BASE: &str = "https://github.com/astral-sh/python-build-standalone/releases/download";

/// One platform's pinned artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleSpec {
    pub platform: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    /// Shared library inside the archive, relative to [`ARCHIVE_ROOT`].
    pub lib: &'static str,
    /// Stdlib directory inside the archive, relative to [`ARCHIVE_ROOT`].
    pub stdlib: &'static str,
    /// Stdlib zip name used by the interpreter.
    pub zip_name: &'static str,
    /// Loader config file the interpreter reads from beside [`Self::lib`].
    /// `None` where `PYTHONPATH` alone is enough to find the stdlib zip.
    pub pth_name: Option<&'static str>,
}

/// The `install_only` archives do not agree on layout: Linux and macOS nest the
/// stdlib under `lib/python3.12/`, Windows puts it straight in `Lib/`. Windows
/// also ships `python3.dll` next to `python312.dll`, but the first is a 56 KB
/// forwarder onto the second, so only the versioned library can be staged.
const LINUX: BundleSpec = BundleSpec {
    platform: "linux",
    file: "cpython-3.12.9+20250317-x86_64-unknown-linux-gnu-install_only.tar.gz",
    sha256: "ef382fb88cbb41a3b0801690bd716b8a1aec07a6c6471010bcc6bd14cd575226",
    lib: "lib/libpython3.12.so.1.0",
    stdlib: "lib/python3.12",
    zip_name: "python312.zip",
    pth_name: None,
};

const WINDOWS: BundleSpec = BundleSpec {
    platform: "windows",
    file: "cpython-3.12.9+20250317-x86_64-pc-windows-msvc-install_only.tar.gz",
    sha256: "d15361fd202dd74ae9c3eece1abdab7655f1eba90bf6255cad1d7c53d463ed4d",
    lib: "python312.dll",
    stdlib: "Lib",
    zip_name: "python312.zip",
    pth_name: Some("python312._pth"),
};

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const MACOS: BundleSpec = BundleSpec {
    platform: "macos",
    file: "cpython-3.12.9+20250317-x86_64-apple-darwin-install_only.tar.gz",
    sha256: "1ee1b1bb9fbce5c145c4bec9a3c98d7a4fa22543e09a7c1d932bc8599283c2dc",
    lib: "lib/libpython3.12.dylib",
    stdlib: "lib/python3.12",
    zip_name: "python312.zip",
    pth_name: None,
};

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
const MACOS: BundleSpec = BundleSpec {
    platform: "macos",
    file: "cpython-3.12.9+20250317-aarch64-apple-darwin-install_only.tar.gz",
    sha256: "7c7fd9809da0382a601a79287b5d62d61ce0b15f5a5ee836233727a516e85381",
    lib: "lib/libpython3.12.dylib",
    stdlib: "lib/python3.12",
    zip_name: "python312.zip",
    pth_name: None,
};

/// The pinned artifact for `platform`, or `None` when we do not ship one.
pub fn pinned(platform: &str) -> Option<BundleSpec> {
    match platform {
        "linux" => Some(LINUX),
        "windows" => Some(WINDOWS),
        "macos" => Some(MACOS),
        _ => None,
    }
}

/// Every platform whose bundle artifact is pinned and checksummed.
pub fn pinned_platforms() -> Vec<&'static str> {
    vec!["linux", "windows", "macos"]
}

/// Where downloaded toolchains live. Never inside the project or repo.
///
/// Honors `PITE_TOOLCHAIN_DIR` when non-empty, then `XDG_CACHE_HOME`, then
/// `LOCALAPPDATA` / `APPDATA` on Windows, then `HOME/.cache` (and
/// `USERPROFILE/.cache` on Windows), falling back to `std::env::temp_dir()`.
pub fn toolchain_dir() -> PathBuf {
    let non_empty = |key: &str| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    };
    if let Some(dir) = non_empty("PITE_TOOLCHAIN_DIR") {
        return dir;
    }
    let base = non_empty("XDG_CACHE_HOME")
        .or_else(|| {
            #[cfg(windows)]
            {
                non_empty("LOCALAPPDATA").or_else(|| non_empty("APPDATA"))
            }
            #[cfg(not(windows))]
            {
                None
            }
        })
        .or_else(|| non_empty("HOME").map(|h| h.join(".cache")))
        .or_else(|| {
            #[cfg(windows)]
            {
                non_empty("USERPROFILE").map(|h| h.join(".cache"))
            }
            #[cfg(not(windows))]
            {
                None
            }
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("pite").join("toolchains")
}

pub fn archive_path(spec: &BundleSpec) -> PathBuf {
    toolchain_dir()
        .join(spec.platform)
        .join(PINNED_PYTHON)
        .join(spec.file)
}

/// Fetch the pinned archive into the toolchain cache and verify it.
/// A cached file is re-verified every time: a bad cache is never trusted.
pub fn ensure_archive(spec: &BundleSpec, progress: &mut dyn Progress) -> Result<PathBuf> {
    let path = archive_path(spec);
    if path.is_file() {
        verify(spec, &path, progress)?;
        return Ok(path);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| io_err(format!("cannot create {}", parent.display()), e))?;
    }
    progress.pending(&format!(
        "downloading pinned Python {} runtime for {} ({})...",
        PINNED_PYTHON,
        platform_label(spec.platform),
        spec.file
    ));
    let url = format!("{RELEASE_BASE}/{PINNED_BUILD}/{}", spec.file);
    download(&url, &path)?;
    progress.complete(&format!(
        "downloaded pinned Python {} runtime for {} ({})",
        PINNED_PYTHON,
        platform_label(spec.platform),
        spec.file
    ));
    if let Err(e) = verify(spec, &path, progress) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// SHA-256 of `bytes`, lowercase hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Checksum gate. Never warns, never repairs: a mismatch is fatal.
pub fn verify(spec: &BundleSpec, path: &Path, progress: &mut dyn Progress) -> Result<()> {
    progress.pending(&format!(
        "verifying pinned Python runtime ({})...",
        spec.file
    ));
    let bytes =
        std::fs::read(path).map_err(|e| io_err(format!("cannot read {}", path.display()), e))?;
    let actual = sha256_hex(&bytes);
    if actual.eq_ignore_ascii_case(spec.sha256) {
        progress.complete(&format!("verified pinned Python runtime ({})", spec.file));
        return Ok(());
    }
    progress.warn(&format!("checksum mismatch for {}", path.display()));
    if spec.sha256 == "REPLACE_WINDOWS_SHA256" {
        return Err(ExportError::Message(format!(
            "no pinned checksum recorded for {} (expected placeholder); refusing to use {}",
            spec.file,
            path.display()
        )));
    }
    Err(ExportError::Message(format!(
        "checksum mismatch for {}: expected {}, got {}. Delete the cached file and retry.",
        path.display(),
        spec.sha256,
        actual
    )))
}

pub(crate) fn find_curl() -> Option<&'static str> {
    ["curl", "curl.exe"].into_iter().find(|tool| {
        Command::new(tool)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

pub(crate) fn download(url: &str, dest: &Path) -> Result<()> {
    use std::io::IsTerminal;
    let tool = downloader()?;
    let mut cmd = Command::new(tool);
    cmd.args(["--fail", "--location", "--retry", "3", "--retry-delay", "3"]);
    if std::io::stderr().is_terminal() {
        cmd.arg("--progress-bar");
    } else {
        cmd.args(["--silent", "--show-error"]);
    }
    let result = cmd.arg(url).arg("--output").arg(dest).status();
    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(ExportError::Message(format!(
            "download of {url} failed ({status}). Export needs network access to fetch the \
             pinned Python; retry with network, or pass --no-bundle-python to keep the \
             system-Python requirement."
        ))),
        Err(e) => Err(ExportError::Message(format!(
            "cannot run {tool} to download {url}: {e}. Export needs network access to \
             fetch the pinned Python; or pass --no-bundle-python to keep the \
             system-Python requirement."
        ))),
    }
}

fn downloader() -> Result<&'static str> {
    find_curl().ok_or_else(|| {
        ExportError::Message(format!(
            "no downloader found (need curl). Fetch {} manually into {} , or pass \
             --no-bundle-python to keep the system-Python requirement.",
            LINUX.file,
            toolchain_dir().display()
        ))
    })
}

/// What an exported directory needs to find the bundled interpreter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedBundle {
    pub root: PathBuf,
    pub lib: PathBuf,
    pub stdlib_zip: PathBuf,
}

/// Extract the shared library, pack the stdlib into a zip, and lay both out
/// under `dest` (`<out>/python`). `site-packages` is deliberately dropped.
pub fn stage(
    spec: &BundleSpec,
    archive: &Path,
    dest: &Path,
    progress: &mut dyn Progress,
) -> Result<StagedBundle> {
    progress.pending(&format!(
        "staging bundled Python runtime ({})...",
        spec.zip_name
    ));
    let work = dest.join(".staging");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)
        .map_err(|e| io_err(format!("cannot create {}", work.display()), e))?;
    unpack(spec, archive, &work)?;

    let lib_src = work.join(ARCHIVE_ROOT).join(spec.lib);
    if !lib_src.is_file() {
        return Err(ExportError::Message(format!(
            "archive {} does not contain {ARCHIVE_ROOT}/{}",
            archive.display(),
            spec.lib
        )));
    }
    let lib_dir = dest.join("lib");
    std::fs::create_dir_all(&lib_dir)
        .map_err(|e| io_err(format!("cannot create {}", lib_dir.display()), e))?;
    let lib_name = lib_src
        .file_name()
        .expect("lib file has a name")
        .to_string_lossy()
        .into_owned();
    let lib = lib_dir.join(&lib_name);
    std::fs::copy(&lib_src, &lib)
        .map_err(|e| io_err(format!("cannot copy {}", lib_src.display()), e))?;
    strip_debug(&lib);

    let stdlib_dir = work.join(ARCHIVE_ROOT).join(spec.stdlib);
    if !stdlib_dir.is_dir() {
        return Err(ExportError::Message(format!(
            "archive {} does not contain {ARCHIVE_ROOT}/{}",
            archive.display(),
            spec.stdlib
        )));
    }
    let stdlib_zip = dest.join(spec.zip_name);
    zip_dir(&stdlib_dir, &stdlib_zip)?;
    let _ = std::fs::remove_dir_all(&work);
    progress.complete(&format!(
        "staged bundled Python runtime ({})",
        spec.zip_name
    ));
    Ok(StagedBundle {
        root: dest.to_path_buf(),
        lib,
        stdlib_zip,
    })
}

/// Drop debug symbols from a staged file best-effort. Upstream ships the
/// Linux shared library unstripped (~205 MB → ~36 MB after), and the engine
/// binary carries its symbol table too (~34 MB → ~25 MB). Non-ELF files
/// (e.g. the already-stripped Windows DLL/exe) and machines without `strip`
/// keep the copy as-is: a missed strip only costs bytes, never correctness.
pub(crate) fn strip_debug(lib: &Path) {
    let mut magic = [0u8; 4];
    let is_elf = std::fs::File::open(lib)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
        .is_ok()
        && magic == [0x7f, b'E', b'L', b'F'];
    if !is_elf {
        return;
    }
    let _ = std::process::Command::new("strip")
        .arg("--strip-unneeded")
        .arg(lib)
        .output();
}

/// Directories never shipped. `pite` registers its module from Rust, so an
/// exported game needs the stdlib and nothing else — no installer, no REPL
/// tooling, no virtualenv support. `venv` is the bulky one (8 MB of the
/// Windows stdlib) and is dead weight for an embedded interpreter.
const EXCLUDED: &[&str] = &[
    "site-packages",
    "test",
    "idlelib",
    "tkinter",
    "ensurepip",
    "__pycache__",
    "venv",
    "lib2to3",
    "pydoc_data",
    "turtledemo",
    "msilib",
];

/// Versionless ABI forwarders. They dispatch *to* the versioned interpreter
/// rather than being one, so a copy of these cannot satisfy the loader.
#[cfg(test)]
const FORWARDERS: &[&str] = &["python3.dll", "libpython3.so", "libpython3.dylib"];

fn unpack(_spec: &BundleSpec, archive: &Path, work: &Path) -> Result<()> {
    let tar = if cfg!(windows) { "tar.exe" } else { "tar" };
    let out = std::process::Command::new(tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(work)
        .output();
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(ExportError::Message(format!(
            "cannot unpack {} with tar ({}); install tar or pass --no-bundle-python",
            archive.display(),
            o.status
        ))),
        Err(e) => Err(ExportError::Message(format!(
            "cannot run {tar} to unpack {}: {e}; or pass --no-bundle-python",
            archive.display()
        ))),
    }
}

/// Deflated entries in sorted order, no directory members: the shape the
/// interpreter imports. Compression roughly thirds the stdlib (~9 MB raw)
/// and `zipimport` reads deflated entries, so nothing else changes.
fn zip_dir(dir: &Path, zip_path: &Path) -> Result<()> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    collect(dir, dir, &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let file = std::fs::File::create(zip_path)
        .map_err(|e| io_err(format!("cannot write {}", zip_path.display()), e))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, path) in &entries {
        let data = std::fs::read(path)
            .map_err(|e| io_err(format!("cannot read {}", path.display()), e))?;
        zip.start_file(name, options)?;
        zip.write_all(&data)
            .map_err(|e| io_err(format!("cannot write zip entry {name}"), e))?;
    }
    zip.finish()?;
    Ok(())
}

fn collect(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in
        std::fs::read_dir(dir).map_err(|e| io_err(format!("cannot read {}", dir.display()), e))?
    {
        let entry = entry.map_err(|e| io_err(format!("cannot read {}", dir.display()), e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if EXCLUDED.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            collect(base, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base)
                .expect("entry under base")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

/// Env the launcher must set for a staged bundle. Proved on Linux and macOS:
/// the process runs with no Python on `PATH`.
pub fn launcher_env(bundle: &StagedBundle) -> Vec<(String, String)> {
    vec![
        (
            "LD_LIBRARY_PATH".to_string(),
            bundle
                .lib
                .parent()
                .unwrap_or(&bundle.root)
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "DYLD_LIBRARY_PATH".to_string(),
            bundle
                .lib
                .parent()
                .unwrap_or(&bundle.root)
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "PYTHONPATH".to_string(),
            bundle.stdlib_zip.to_string_lossy().into_owned(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("pite-bundle-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pinned_specs_exist_for_supported_platforms() {
        for platform in pinned_platforms() {
            let spec = pinned(platform).expect("pinned");
            assert_eq!(spec.platform, platform);
            assert!(
                !spec.sha256.starts_with("REPLACE"),
                "{platform} must ship a real checksum"
            );
            assert!(spec.file.starts_with("cpython-3.12"));
        }
        assert!(pinned("ps5").is_none());
    }

    #[test]
    fn sha256_matches_published_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&b"a".repeat(1_000_000)),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn checksum_mismatch_is_loud_and_leaves_nothing_usable() {
        let dir = tmpdir("sum");
        let archive = dir.join("fake.tar.gz");
        std::fs::write(&archive, b"not the pinned archive").unwrap();
        let err = verify(&LINUX, &archive, &mut ()).unwrap_err().to_string();
        assert!(err.contains("checksum mismatch"), "got: {err}");
        assert!(err.contains(LINUX.sha256), "got: {err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn offline_download_is_loud_and_suggests_the_opt_out() {
        let _guard = crate::SERIAL.lock().unwrap();
        let mut spec = LINUX;
        spec.file = "cpython-offline-probe.tar.gz";
        let dir = tmpdir("offline");
        std::env::set_var("PITE_TOOLCHAIN_DIR", &dir);
        let err = ensure_archive(&spec, &mut ()).unwrap_err().to_string();
        assert!(err.contains("--no-bundle-python"), "got: {err}");
        std::env::remove_var("PITE_TOOLCHAIN_DIR");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stdlib_zip_is_deflated_and_sorted_with_spec_crcs() {
        let dir = tmpdir("stored");
        let stdlib = dir.join("stdlib");
        std::fs::create_dir_all(stdlib.join("sub")).unwrap();
        std::fs::write(stdlib.join("b.py"), b"b = 1\n").unwrap();
        std::fs::write(stdlib.join("sub").join("a.py"), b"a = 2\n").unwrap();
        let zip = dir.join("python312.zip");
        zip_dir(&stdlib, &zip).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert_eq!(names, ["b.py", "sub/a.py"]);
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            assert_eq!(entry.compression(), CompressionMethod::Deflated);
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            assert_eq!(entry.crc32(), crc32fast::hash(&data));
        }
        assert_eq!(crc32fast::hash(b"123456789"), 0xCBF43926);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stdlib_zip_excludes_site_packages() {
        let dir = tmpdir("zip");
        let stdlib = dir.join("stdlib");
        std::fs::create_dir_all(stdlib.join("site-packages")).unwrap();
        std::fs::create_dir_all(stdlib.join("__pycache__")).unwrap();
        std::fs::write(stdlib.join("os.py"), b"import sys\n").unwrap();
        std::fs::write(stdlib.join("site-packages").join("junk.py"), b"x = 1\n").unwrap();
        std::fs::write(stdlib.join("__pycache__").join("os.pyc"), b"junk").unwrap();
        let zip_path = dir.join("python312.zip");
        zip_dir(&stdlib, &zip_path).unwrap();

        // Inspect with the `zip` crate (same one that wrote the archive), so
        // the assertion runs everywhere without shelling out to `python3`
        // — which is `python.exe` on Windows, not `python3`.
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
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
            !names.iter().any(|n| n.starts_with("__pycache__/")),
            "__pycache__ leaked into the stdlib zip: {names:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The archive layout is an assumption `stage()` bails on halfway through a
    /// user's export, and the Windows one was wrong: `install_only` puts the
    /// stdlib at `Lib/` there, not `lib/python3.12/`. Read the real archive when
    /// it is cached so a layout change fails here instead of in the wild.
    #[test]
    fn pinned_layouts_match_the_cached_real_archives() {
        for platform in pinned_platforms() {
            let spec = pinned(platform).expect("pinned");
            let archive = archive_path(&spec);
            if !archive.is_file() {
                eprintln!(
                    "skipped {platform}: nothing cached at {} (run an export once to populate it)",
                    archive.display()
                );
                continue;
            }
            let out = std::process::Command::new("tar")
                .arg("-tf")
                .arg(&archive)
                .output()
                .expect("tar runs");
            assert!(out.status.success(), "cannot list {}", archive.display());
            let listing = String::from_utf8_lossy(&out.stdout);
            let lib = format!("{ARCHIVE_ROOT}/{}", spec.lib);
            let stdlib = format!("{ARCHIVE_ROOT}/{}", spec.stdlib);
            let has = |needle: &str| {
                listing
                    .lines()
                    .map(|l| l.trim_end_matches('/'))
                    .any(|l| l == needle || l.starts_with(&format!("{needle}/")))
            };
            assert!(has(&lib), "{platform}: archive has no interpreter at {lib}");
            assert!(
                has(&stdlib),
                "{platform}: archive has no stdlib at {stdlib}"
            );
            let stem = spec.lib.rsplit('/').next().unwrap_or(spec.lib);
            assert!(
                !FORWARDERS.contains(&stem),
                "{platform}: {} is an ABI forwarder, not the interpreter \
                 (it dispatches to the versioned library instead of being one)",
                spec.lib
            );
        }
    }

    #[test]
    fn launcher_env_points_at_lib_and_stdlib() {
        let bundle = StagedBundle {
            root: PathBuf::from("/game"),
            lib: PathBuf::from("/game/python/lib/libpython3.12.so.1.0"),
            stdlib_zip: PathBuf::from("/game/python/python312.zip"),
        };
        let env = launcher_env(&bundle);
        assert!(env.contains(&("LD_LIBRARY_PATH".into(), "/game/python/lib".into())));
        assert!(env.contains(&("PYTHONPATH".into(), "/game/python/python312.zip".into())));
    }

    #[test]
    fn toolchain_dir_never_uses_relative_project_fallback() {
        let _guard = crate::SERIAL.lock().unwrap();
        let keys = [
            "PITE_TOOLCHAIN_DIR",
            "XDG_CACHE_HOME",
            "LOCALAPPDATA",
            "APPDATA",
            "HOME",
            "USERPROFILE",
        ];
        let saved: Vec<(&str, Option<std::ffi::OsString>)> =
            keys.iter().map(|&k| (k, std::env::var_os(k))).collect();
        for &k in &keys {
            std::env::remove_var(k);
        }

        // Without any env vars, it falls back to temp_dir rather than a relative path.
        let fallback = toolchain_dir();
        assert!(
            fallback.is_absolute(),
            "expected absolute path, got {fallback:?}"
        );
        assert_eq!(
            fallback,
            std::env::temp_dir().join("pite").join("toolchains")
        );

        // On Windows, LOCALAPPDATA is preferred when XDG_CACHE_HOME is unset.
        #[cfg(windows)]
        {
            std::env::set_var("LOCALAPPDATA", r"C:\Users\Alice\AppData\Local");
            assert_eq!(
                toolchain_dir(),
                PathBuf::from(r"C:\Users\Alice\AppData\Local\pite\toolchains")
            );
            std::env::remove_var("LOCALAPPDATA");
        }

        // XDG_CACHE_HOME overrides platform defaults.
        std::env::set_var("XDG_CACHE_HOME", "/tmp/xdg-cache");
        assert_eq!(
            toolchain_dir(),
            PathBuf::from("/tmp/xdg-cache")
                .join("pite")
                .join("toolchains")
        );

        // PITE_TOOLCHAIN_DIR overrides everything.
        std::env::set_var("PITE_TOOLCHAIN_DIR", "/tmp/custom-toolchain");
        assert_eq!(toolchain_dir(), PathBuf::from("/tmp/custom-toolchain"));

        for (k, v) in saved {
            match v {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
    }
}
