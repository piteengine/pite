// SPDX-License-Identifier: MIT OR Apache-2.0
//! Single-file packed export builder (`[pite-stub][zip][offset: u64 LE][PITEPCK1]`).

use std::fs::File;
use std::io::{Cursor, Seek, Write};
use std::path::{Path, PathBuf};

use pite_core::vfs::PACK_MAGIC;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::{io_err, ExportError, Result};
use crate::player::ensure_executable;
use crate::progress::Progress;
use crate::python_bundle::StagedBundle;
use crate::{platform_label, rel_to, ExportOptions};

/// Candidate stub binary names for `platform`.
pub fn candidate_stub_names(platform: &str) -> Vec<String> {
    match platform {
        "windows" => vec![
            "pite-stub-windows.exe".to_string(),
            "pite-stub.exe".to_string(),
        ],
        "macos" => vec!["pite-stub-macos".to_string(), "pite-stub".to_string()],
        "linux" => vec!["pite-stub-linux".to_string(), "pite-stub".to_string()],
        _ => vec![format!("pite-stub-{platform}"), "pite-stub".to_string()],
    }
}

/// Locate a cached `pite-stub` binary in the player toolchain cache for `platform`.
pub fn find_cached_stub(platform: &str) -> Option<PathBuf> {
    let candidates = candidate_stub_names(platform);
    let version =
        std::env::var("PITE_VERSION").unwrap_or_else(|_| format!("v{}", env!("CARGO_PKG_VERSION")));
    let dirs = [
        crate::player::player_dir(platform),
        crate::player::player_cache_dir().join(&version),
        crate::player::player_cache_dir(),
    ];
    for dir in &dirs {
        for name in &candidates {
            let p = dir.join(name);
            if p.is_file() {
                ensure_executable(&p);
                return Some(p);
            }
        }
    }
    None
}

/// Locate the `pite-stub` launcher binary for `opts.platform`.
pub fn select_stub_binary(opts: &ExportOptions, progress: &mut dyn Progress) -> Result<PathBuf> {
    if let Some(p) = &opts.stub_binary {
        if !p.is_file() {
            return Err(ExportError::Message(format!(
                "stub binary not found: {}",
                p.display()
            )));
        }
        return Ok(p.clone());
    }
    let candidates = candidate_stub_names(&opts.platform);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in &candidates {
                let p = dir.join(name);
                if p.is_file() {
                    progress.detail(&format!("Using {}", p.display()));
                    return Ok(p);
                }
            }
        }
    }
    if let Some(dir) = std::env::var_os("PITE_STUB_DIR") {
        let dir = PathBuf::from(dir);
        for name in &candidates {
            let p = dir.join(name);
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    let player_dirs = [
        crate::player::player_dir(&opts.platform),
        crate::player::player_cache_dir(),
    ];
    for dir in &player_dirs {
        for name in &candidates {
            let p = dir.join(name);
            if p.is_file() {
                progress.detail(&format!("Using {}", p.display()));
                return Ok(p);
            }
        }
    }
    Err(ExportError::Message(format!(
        "no {} launcher stub (pite-stub) found next to pite; build it with `cargo build -p pite-stub` or pass --stub-binary",
        platform_label(&opts.platform),
    )))
}

fn compression_for_path(path: &Path) -> CompressionMethod {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "ogg" | "mp3" | "flac" | "zip" => {
            CompressionMethod::Stored
        }
        _ => CompressionMethod::Deflated,
    }
}

fn add_dir_recursive<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    src_dir: &Path,
    zip_prefix: &str,
    hasher: Option<&mut Sha256>,
) -> Result<()> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(src_dir)
        .map_err(|e| io_err(format!("cannot read {}", src_dir.display()), e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    let mut hasher = hasher;
    for path in entries {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| ExportError::Message(format!("non-UTF-8 path: {}", path.display())))?;
        let zip_path = format!("{zip_prefix}/{name}");
        if path.is_dir() {
            add_dir_recursive(zip, &path, &zip_path, hasher.as_deref_mut())?;
        } else if path.is_file() {
            let bytes = std::fs::read(&path)
                .map_err(|e| io_err(format!("cannot read {}", path.display()), e))?;
            if let Some(h) = hasher.as_deref_mut() {
                h.update(zip_path.as_bytes());
                h.update(&bytes);
            }
            let opts = SimpleFileOptions::default().compression_method(compression_for_path(&path));
            zip.start_file(&zip_path, opts)
                .map_err(|e| ExportError::Message(format!("zip error for {zip_path}: {e}")))?;
            zip.write_all(&bytes)
                .map_err(|e| io_err(format!("zip write error for {zip_path}"), e))?;
        }
    }
    Ok(())
}

/// Inputs required to assemble a single-file packed executable.
pub struct PackParams<'a> {
    pub root: &'a Path,
    pub out_exe: &'a Path,
    pub stub_src: &'a Path,
    pub player_src: &'a Path,
    pub player_bin_name: &'a str,
    pub main_scene: &'a str,
    pub files: &'a [PathBuf],
    pub staged_python: Option<&'a StagedBundle>,
    pub python_stage_root: Option<&'a Path>,
}

/// Write a single-file packed executable at `params.out_exe` combining `stub_src`,
/// `player_src`, optional `staged_python`, and all `game/` files.
pub fn write_packed_executable(params: PackParams<'_>, progress: &mut dyn Progress) -> Result<()> {
    let PackParams {
        root,
        out_exe,
        stub_src,
        player_src,
        player_bin_name,
        main_scene,
        files,
        staged_python,
        python_stage_root,
    } = params;
    let stub_bytes = std::fs::read(stub_src)
        .map_err(|e| io_err(format!("cannot open {}", stub_src.display()), e))?;
    let zip_offset = stub_bytes.len() as u64;

    let mut hasher = Sha256::new();
    let mut zip_buf = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut zip_buf);

    // 1. Add runtime/<player_bin_name>
    progress.step("packing player runtime");
    let player_bytes = std::fs::read(player_src)
        .map_err(|e| io_err(format!("cannot read {}", player_src.display()), e))?;
    let runtime_entry = format!("runtime/{player_bin_name}");
    hasher.update(runtime_entry.as_bytes());
    hasher.update(&player_bytes);
    zip.start_file(
        &runtime_entry,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| ExportError::Message(format!("zip error for {runtime_entry}: {e}")))?;
    zip.write_all(&player_bytes)
        .map_err(|e| io_err("cannot write player binary to pack", e))?;

    // 2. Add python/ if bundled (plus any Windows DLL/.pth placed in bin_dir)
    if let Some(stage_root) = python_stage_root {
        let python_dir = stage_root.join("python");
        if python_dir.is_dir() {
            add_dir_recursive(&mut zip, &python_dir, "python", Some(&mut hasher))?;
        }
        let bin_dir = stage_root.join("bin");
        if bin_dir.is_dir() {
            let mut bin_entries: Vec<PathBuf> = std::fs::read_dir(&bin_dir)
                .map_err(|e| io_err(format!("cannot read {}", bin_dir.display()), e))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .collect();
            bin_entries.sort();
            for p in bin_entries {
                if p.is_file() {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .ok_or_else(|| ExportError::Message("non-UTF-8 bin file".into()))?;
                    let zip_path = format!("runtime/{name}");
                    let bytes = std::fs::read(&p)
                        .map_err(|e| io_err(format!("cannot read {}", p.display()), e))?;
                    hasher.update(zip_path.as_bytes());
                    hasher.update(&bytes);
                    zip.start_file(
                        &zip_path,
                        SimpleFileOptions::default()
                            .compression_method(CompressionMethod::Deflated),
                    )
                    .map_err(|e| ExportError::Message(format!("zip error for {zip_path}: {e}")))?;
                    zip.write_all(&bytes)
                        .map_err(|e| io_err("cannot write python runtime file to pack", e))?;
                }
            }
        }
    }

    // 3. Add pack.cfg
    let digest = hasher.finalize();
    let cache_key: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let mut cfg = format!(
        "main_scene={main_scene}\nplayer_bin={player_bin_name}\npython_bundled={}\ncache_key={cache_key}\n",
        staged_python.is_some(),
    );
    if let (Some(staged), Some(stage_root)) = (staged_python, python_stage_root) {
        if let Ok(rel) = staged.lib.strip_prefix(stage_root) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let rel_str = rel_str.strip_prefix("bin/").unwrap_or(&rel_str);
            cfg.push_str(&format!("python_lib_rel={rel_str}\n"));
        }
        if let Ok(rel) = staged.stdlib_zip.strip_prefix(stage_root) {
            cfg.push_str(&format!(
                "python_stdlib_rel={}\n",
                rel.to_string_lossy().replace('\\', "/")
            ));
        }
    }
    zip.start_file(
        "pack.cfg",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| ExportError::Message(format!("zip error for pack.cfg: {e}")))?;
    zip.write_all(cfg.as_bytes())
        .map_err(|e| io_err("cannot write pack.cfg", e))?;

    // 4. Add game/ files
    progress.section("Files");
    progress.step(&format!("packing {} project files", files.len()));
    for abs in files {
        let rel = abs
            .strip_prefix(root)
            .map_err(|_| ExportError::OutsideProject { path: abs.clone() })?;
        let zip_path = format!("game/{}", rel.to_string_lossy().replace('\\', "/"));
        let bytes =
            std::fs::read(abs).map_err(|e| io_err(format!("cannot read {}", abs.display()), e))?;
        let opts = SimpleFileOptions::default().compression_method(compression_for_path(abs));
        zip.start_file(&zip_path, opts)
            .map_err(|e| ExportError::Message(format!("zip error for {zip_path}: {e}")))?;
        zip.write_all(&bytes)
            .map_err(|e| io_err(format!("cannot write {zip_path} to pack"), e))?;
        progress.detail(&format!("Packed {}", rel_to(root, abs)));
    }

    for extra in [pite_project::MANIFEST_FILE, pite_project::INPUT_MAP_FILE] {
        let src = root.join(extra);
        if src.is_file() {
            let zip_path = format!("game/{extra}");
            let bytes = std::fs::read(&src)
                .map_err(|e| io_err(format!("cannot read {}", src.display()), e))?;
            zip.start_file(
                &zip_path,
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .map_err(|e| ExportError::Message(format!("zip error for {zip_path}: {e}")))?;
            zip.write_all(&bytes)
                .map_err(|e| io_err(format!("cannot write {zip_path} to pack"), e))?;
        }
    }

    zip.finish()
        .map_err(|e| ExportError::Message(format!("cannot finalize packed zip: {e}")))?;
    let zip_bytes = zip_buf.into_inner();

    let mut out = File::create(out_exe)
        .map_err(|e| io_err(format!("cannot create {}", out_exe.display()), e))?;
    out.write_all(&stub_bytes)
        .map_err(|e| io_err(format!("cannot copy stub to {}", out_exe.display()), e))?;
    out.write_all(&zip_bytes)
        .map_err(|e| io_err("cannot write packed zip payload", e))?;
    out.write_all(&zip_offset.to_le_bytes())
        .map_err(|e| io_err("cannot write zip offset footer", e))?;
    out.write_all(PACK_MAGIC)
        .map_err(|e| io_err("cannot write pack magic footer", e))?;
    drop(out);

    ensure_executable(out_exe);
    Ok(())
}
