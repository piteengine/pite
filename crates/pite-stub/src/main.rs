// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lightweight launcher stub for packed single-file Pite exports.
//!
//! Reads the appended zip payload (`[zip][offset: u64 LE][PITEPCK1]`), extracts
//! `runtime/` and `python/` once to a deterministic cache directory, and
//! executes `pite-player --pack <self> <main_scene>` so game assets and Python
//! scripts stay in-memory inside the packed executable.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use zip::ZipArchive;

const PACK_MAGIC: &[u8; 8] = b"PITEPCK1";

struct PackConfig {
    main_scene: String,
    player_bin: String,
    python_bundled: bool,
    python_lib_rel: Option<String>,
    python_stdlib_rel: Option<String>,
    cache_key: String,
}

impl PackConfig {
    fn parse(text: &str) -> Result<Self, String> {
        let mut map = HashMap::new();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim(), v.trim().to_string());
            }
        }
        Ok(Self {
            main_scene: map
                .remove("main_scene")
                .ok_or_else(|| "missing main_scene in pack.cfg".to_string())?,
            player_bin: map
                .remove("player_bin")
                .ok_or_else(|| "missing player_bin in pack.cfg".to_string())?,
            python_bundled: map
                .get("python_bundled")
                .map(|v| v == "true")
                .unwrap_or(false),
            python_lib_rel: map.remove("python_lib_rel"),
            python_stdlib_rel: map.remove("python_stdlib_rel"),
            cache_key: map
                .remove("cache_key")
                .ok_or_else(|| "missing cache_key in pack.cfg".to_string())?,
        })
    }
}

fn cache_base_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(dir).join("pite");
        }
        std::env::temp_dir().join("pite")
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
            return PathBuf::from(xdg).join("pite");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".cache").join("pite");
        }
        std::env::temp_dir().join("pite")
    }
}

fn read_pack_zip(exe_path: &Path) -> io::Result<Vec<u8>> {
    let mut f = File::open(exe_path)?;
    let file_len = f.metadata()?.len();
    if file_len < 16 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "executable has no PITEPCK1 footer",
        ));
    }
    f.seek(SeekFrom::End(-16))?;
    let mut footer = [0u8; 16];
    f.read_exact(&mut footer)?;
    if &footer[8..16] != PACK_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid PITEPCK1 magic in footer",
        ));
    }
    let offset = u64::from_le_bytes([
        footer[0], footer[1], footer[2], footer[3], footer[4], footer[5], footer[6], footer[7],
    ]);
    let zip_len = file_len
        .checked_sub(16)
        .and_then(|end| end.checked_sub(offset))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid zip offset"))?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; zip_len as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

fn extract_runtime(archive: &mut ZipArchive<Cursor<Vec<u8>>>, cache_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(cache_dir)?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .replace('\\', "/");
        let dest_rel = if let Some(rel) = name.strip_prefix("runtime/") {
            PathBuf::from(rel)
        } else if name.starts_with("python/") {
            PathBuf::from(&name)
        } else {
            continue;
        };
        let dest = cache_dir.join(dest_rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&dest)?;
        io::copy(&mut entry, &mut out)?;
        #[cfg(unix)]
        if name.starts_with("runtime/") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
        }
    }
    fs::write(cache_dir.join(".ready"), b"ok")?;
    Ok(())
}

fn prepend_env_path(cmd: &mut Command, var: &str, dir: &Path) {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let val = match std::env::var_os(var) {
        Some(existing) if !existing.is_empty() => {
            format!("{}{sep}{}", dir.display(), existing.to_string_lossy())
        }
        _ => dir.display().to_string(),
    };
    cmd.env(var, val);
}

fn run() -> Result<i32, String> {
    let exe_path =
        std::env::current_exe().map_err(|e| format!("cannot locate current exe: {e}"))?;
    let zip_bytes =
        read_pack_zip(&exe_path).map_err(|e| format!("cannot read packed payload: {e}"))?;
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("cannot open packed zip: {e}"))?;

    let cfg_text = {
        let mut entry = archive
            .by_name("pack.cfg")
            .map_err(|e| format!("missing pack.cfg in packed zip: {e}"))?;
        let mut s = String::new();
        entry
            .read_to_string(&mut s)
            .map_err(|e| format!("cannot read pack.cfg: {e}"))?;
        s
    };
    let cfg = PackConfig::parse(&cfg_text)?;

    let cache_dir = cache_base_dir().join(format!("pack-{}", cfg.cache_key));
    if !cache_dir.join(".ready").is_file() {
        extract_runtime(&mut archive, &cache_dir)
            .map_err(|e| format!("cannot extract runtime cache: {e}"))?;
    }

    let player_path = cache_dir.join(&cfg.player_bin);
    let mut cmd = Command::new(&player_path);
    cmd.arg("--pack").arg(&exe_path).arg(&cfg.main_scene);
    cmd.args(std::env::args_os().skip(1));

    if cfg.python_bundled {
        if let Some(lib_rel) = &cfg.python_lib_rel {
            let lib_path = cache_dir.join(lib_rel);
            if let Some(lib_dir) = lib_path.parent() {
                prepend_env_path(&mut cmd, "LD_LIBRARY_PATH", lib_dir);
                prepend_env_path(&mut cmd, "DYLD_LIBRARY_PATH", lib_dir);
            }
        }
        if let Some(stdlib_rel) = &cfg.python_stdlib_rel {
            cmd.env("PYTHONPATH", cache_dir.join(stdlib_rel));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(format!("cannot exec {}: {err}", player_path.display()))
    }
    #[cfg(not(unix))]
    {
        let status = cmd
            .status()
            .map_err(|e| format!("cannot launch {}: {e}", player_path.display()))?;
        Ok(status.code().unwrap_or(1))
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code as u8),
        Err(err) => {
            eprintln!("pite-stub: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn unique_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pite_stub_test_{name}_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pack_config_parses_valid_and_rejects_missing_fields() {
        let cfg = PackConfig::parse(
            "main_scene = res://scenes/main.ptscn\n\
             player_bin = pite-player\n\
             python_bundled = true\n\
             python_lib_rel = python/libpython3.12.so\n\
             python_stdlib_rel = python/stdlib.zip\n\
             cache_key = abc123\n",
        )
        .unwrap();
        assert_eq!(cfg.main_scene, "res://scenes/main.ptscn");
        assert_eq!(cfg.player_bin, "pite-player");
        assert!(cfg.python_bundled);
        assert_eq!(
            cfg.python_lib_rel.as_deref(),
            Some("python/libpython3.12.so")
        );
        assert_eq!(cfg.python_stdlib_rel.as_deref(), Some("python/stdlib.zip"));
        assert_eq!(cfg.cache_key, "abc123");

        assert!(PackConfig::parse("player_bin = p\ncache_key = k\n").is_err());
        assert!(PackConfig::parse("main_scene = m\ncache_key = k\n").is_err());
        assert!(PackConfig::parse("main_scene = m\nplayer_bin = p\n").is_err());
    }

    #[test]
    fn read_pack_zip_validates_footer_and_extracts_payload() {
        let dir = unique_temp_dir("read_pack");
        let exe = dir.join("game.bin");

        // Too short
        fs::write(&exe, b"short").unwrap();
        assert!(read_pack_zip(&exe).is_err());

        // Bad magic
        fs::write(&exe, vec![0u8; 32]).unwrap();
        assert!(read_pack_zip(&exe).is_err());

        // Invalid offset (> file_len - 16)
        let mut bad_offset = vec![0u8; 32];
        bad_offset[16..24].copy_from_slice(&999u64.to_le_bytes());
        bad_offset[24..32].copy_from_slice(PACK_MAGIC);
        fs::write(&exe, &bad_offset).unwrap();
        assert!(read_pack_zip(&exe).is_err());

        // Valid packed payload: stub bytes + zip + offset + magic
        let mut buf = b"STUB_HEADER".to_vec();
        let offset = buf.len() as u64;
        let zip_payload = b"PK_FAKE_ZIP";
        buf.extend_from_slice(zip_payload);
        buf.extend_from_slice(&offset.to_le_bytes());
        buf.extend_from_slice(PACK_MAGIC);
        fs::write(&exe, &buf).unwrap();

        let extracted = read_pack_zip(&exe).unwrap();
        assert_eq!(extracted, zip_payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_runtime_writes_runtime_and_python_only() {
        let dir = unique_temp_dir("extract_rt");
        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut zip_buf);
            let opts = SimpleFileOptions::default();
            w.start_file("runtime/pite-player", opts).unwrap();
            w.write_all(b"player_bytes").unwrap();
            w.start_file("python/stdlib.zip", opts).unwrap();
            w.write_all(b"stdlib_bytes").unwrap();
            w.start_file("scenes/main.ptscn", opts).unwrap();
            w.write_all(b"scene_bytes").unwrap();
            w.finish().unwrap();
        }
        let mut archive = ZipArchive::new(Cursor::new(zip_buf.into_inner())).unwrap();
        let cache = dir.join("cache");
        extract_runtime(&mut archive, &cache).unwrap();

        assert_eq!(
            fs::read(cache.join("pite-player")).unwrap(),
            b"player_bytes"
        );
        assert_eq!(
            fs::read(cache.join("python/stdlib.zip")).unwrap(),
            b"stdlib_bytes"
        );
        assert!(!cache.join("scenes/main.ptscn").exists());
        assert!(cache.join(".ready").is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_base_dir_and_prepend_env_path_work() {
        assert!(cache_base_dir().ends_with("pite"));
        let mut cmd = Command::new("echo");
        prepend_env_path(
            &mut cmd,
            "PITE_TEST_NONEXISTENT_VAR",
            Path::new("/tmp/pite"),
        );
    }
}
