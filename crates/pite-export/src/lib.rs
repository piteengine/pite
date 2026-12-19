// SPDX-License-Identifier: MIT OR Apache-2.0
//! Packages standalone desktop Pite game distributions across platforms.

mod collect;
mod error;
mod launchers;
pub mod pack;
pub mod player;
pub mod progress;
pub mod python_bundle;

pub use error::{ExportError, Result};
pub use player::{candidate_player_names, player_bin_name};
pub use progress::Progress;

use std::path::{Path, PathBuf};

use collect::collect_referenced;
use error::io_err;
use launchers::{readme, unix_launcher, windows_launcher, windows_pth};
use pite_core::PYTHON_VERSION;
pub const SUPPORTED_PLATFORMS: &[&str] = &["linux", "windows", "macos"];

pub fn platform_label(platform: &str) -> &str {
    match platform {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        other => other,
    }
}

fn find_curl() -> Option<&'static str> {
    ["curl", "curl.exe"].into_iter().find(|tool| {
        std::process::Command::new(tool)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

pub(crate) fn download(url: &str, dest: &Path, hint: &str) -> Result<()> {
    run_curl_download(url, dest).map_err(|reason| ExportError::Message(format!("{reason}. {hint}")))
}

fn run_curl_download(url: &str, dest: &Path) -> std::result::Result<(), String> {
    use std::io::IsTerminal;
    let tool = find_curl().ok_or_else(|| format!("curl is required to download {url}"))?;
    let _ = std::fs::remove_file(dest);
    let progress_flags: &[&str] = if std::io::stderr().is_terminal() {
        &["--progress-bar"]
    } else {
        &["--silent", "--show-error"]
    };
    let status = std::process::Command::new(tool)
        .args(["--fail", "--location", "--retry", "3", "--retry-delay", "3"])
        .args(progress_flags)
        .arg(url)
        .arg("--output")
        .arg(dest)
        .status()
        .map_err(|e| {
            let _ = std::fs::remove_file(dest);
            format!("cannot run {tool} to download {url}: {e}")
        })?;
    if !status.success() {
        let _ = std::fs::remove_file(dest);
        return Err(format!("download of {url} failed ({status})"));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub platform: String,
    pub out_dir: Option<PathBuf>,
    pub binary: Option<PathBuf>,
    pub skip_python_check: bool,
    /// Bundle a pinned CPython so the export runs without system Python.
    pub bundle_python: bool,
    /// Emit the legacy unpacked directory layout instead of a single-file packed executable.
    pub unpacked: bool,
    /// Override path to the `pite-stub` launcher binary used for packed exports.
    pub stub_binary: Option<PathBuf>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            platform: String::new(),
            out_dir: None,
            binary: None,
            skip_python_check: false,
            bundle_python: true,
            unpacked: false,
            stub_binary: None,
        }
    }
}

/// How the exported launcher finds its interpreter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PythonChoice {
    /// A pinned CPython staged into `<out>/python`.
    Bundled { zip: PathBuf },
    /// Fall back to whatever Python the machine has. Must match pite_core::PYTHON_VERSION.
    System,
}

#[derive(Debug)]
pub struct ExportReport {
    pub out_dir: PathBuf,
    pub binary: PathBuf,
    pub files: Vec<PathBuf>,
    pub main_scene: String,
    pub python: PythonChoice,
}

pub fn find_python() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PITE_PYTHON") {
        let p = PathBuf::from(p);
        return is_python312(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for name in [
            format!("python{PYTHON_VERSION}"),
            format!("python{PYTHON_VERSION}.exe"),
        ] {
            let p = dir.join(name);
            if is_python312(&p) {
                return Some(p);
            }
        }
    }
    None
}

fn is_python312(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    let Ok(out) = std::process::Command::new(p).arg("--version").output() else {
        return false;
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    text.contains(&format!("Python {PYTHON_VERSION}"))
}

/// Owns the export directory for the length of an export. Every failure path is
/// a `?`, so without this a run that dies partway — a wrong archive layout once
/// left 136 MB of unpacked CPython behind — also wedges the next attempt,
/// because the exists-guard refuses to overwrite what the failed run left.
struct ExportDir {
    path: PathBuf,
    complete: bool,
}

impl ExportDir {
    fn commit(&mut self) {
        self.complete = true;
    }
}

impl Drop for ExportDir {
    fn drop(&mut self) {
        if !self.complete {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

pub fn export_project(
    root: &Path,
    opts: &ExportOptions,
    progress: &mut dyn Progress,
) -> Result<ExportReport> {
    if !SUPPORTED_PLATFORMS.contains(&opts.platform.as_str()) {
        return Err(ExportError::UnsupportedPlatform {
            platform: opts.platform.clone(),
        });
    }
    let manifest = pite_project::load_manifest(root)?;
    let game_name = manifest
        .export
        .binary_name
        .clone()
        .unwrap_or_else(|| manifest.project.name.clone());
    let out = opts.out_dir.clone().unwrap_or_else(|| {
        root.join("dist")
            .join(format!("{game_name}-{}", opts.platform))
    });
    if out.exists() {
        return Err(ExportError::OutputExists { path: out });
    }
    let mut owned = ExportDir {
        path: out.clone(),
        complete: false,
    };
    let bin_name = if opts.platform == "windows" {
        format!("{game_name}.exe")
    } else {
        game_name.clone()
    };

    if !opts.unpacked {
        return export_packed(root, opts, &manifest, &out, &bin_name, owned, progress);
    }

    let game_dir = out.join("game");
    let bin_dir = out.join("bin");
    std::fs::create_dir_all(&game_dir)
        .map_err(|e| io_err(format!("cannot create {}", game_dir.display()), e))?;
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| io_err(format!("cannot create {}", bin_dir.display()), e))?;

    // The player binary and the interpreter are separate sections: each is
    // fetched (or reused from the cache) before any game content is copied.
    progress.section("Binary");
    let binary_src = select_binary(opts, progress)?;

    let staged = if opts.bundle_python {
        progress.section("Python");
        let spec =
            python_bundle::pinned(&opts.platform).ok_or_else(|| ExportError::NoBundledPython {
                platform: opts.platform.clone(),
            })?;
        let archive = python_bundle::ensure_archive(&spec, progress)?;
        let mut staged = python_bundle::stage(&spec, &archive, &out.join("python"), progress)?;
        if opts.platform == "windows" {
            // Windows resolves DLLs from the exe's own directory before
            // PATH, so the interpreter DLL lives next to the binary and
            // the staged copy is dropped instead of shipped twice.
            let dll = staged
                .lib
                .file_name()
                .expect("lib file has a name")
                .to_string_lossy()
                .into_owned();
            let dest = bin_dir.join(&dll);
            std::fs::copy(&staged.lib, &dest)
                .map_err(|e| io_err("cannot place the interpreter DLL next to the binary", e))?;
            std::fs::remove_file(&staged.lib)
                .map_err(|e| io_err(format!("cannot remove {}", staged.lib.display()), e))?;
            staged.lib = dest;
        }
        if let Some(pth) = spec.pth_name {
            let pth_body = windows_pth(&bin_dir, &staged)?;
            std::fs::write(bin_dir.join(pth), pth_body)
                .map_err(|e| io_err("cannot write the interpreter loader config", e))?;
        }
        Some(staged)
    } else {
        if !opts.skip_python_check && find_python().is_none() {
            return Err(ExportError::MissingSystemPython);
        }
        None
    };

    let mut files = collect_referenced(root, &manifest)?;
    files.sort();
    progress.section("Files");
    progress.step(&format!("copying {} project files", files.len()));
    for abs in &files {
        let rel = abs
            .strip_prefix(root)
            .map_err(|_| ExportError::OutsideProject { path: abs.clone() })?;
        let dest = game_dir.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| io_err(format!("cannot create {}", parent.display()), e))?;
        }
        std::fs::copy(abs, &dest)
            .map_err(|e| io_err(format!("cannot copy {}", abs.display()), e))?;
        progress.detail(&format!("Copied {}", rel_to(root, abs)));
    }
    let manifest_src = root.join(pite_project::MANIFEST_FILE);
    std::fs::copy(&manifest_src, game_dir.join(pite_project::MANIFEST_FILE))
        .map_err(|e| io_err(format!("cannot copy {}", manifest_src.display()), e))?;

    let input_map_src = root.join(pite_project::INPUT_MAP_FILE);
    if input_map_src.is_file() {
        std::fs::copy(&input_map_src, game_dir.join(pite_project::INPUT_MAP_FILE))
            .map_err(|e| io_err(format!("cannot copy {}", input_map_src.display()), e))?;
    }

    let bin_dest = bin_dir.join(&bin_name);
    std::fs::copy(&binary_src, &bin_dest)
        .map_err(|e| io_err(format!("cannot copy {}", binary_src.display()), e))?;
    python_bundle::strip_debug(&bin_dest);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin_dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| io_err(format!("cannot chmod {}", bin_dest.display()), e))?;
    }

    let main_rel = if manifest.project.main_scene.starts_with("res://") {
        pite_core::parse_res_uri(&manifest.project.main_scene)?
            .to_string_lossy()
            .replace('\\', "/")
    } else {
        manifest.project.main_scene.clone()
    };
    if opts.platform == "windows" {
        let bat = out.join("run.bat");
        std::fs::write(
            &bat,
            windows_launcher(&game_name, &bin_name, &main_rel, staged.as_ref()),
        )
        .map_err(|e| io_err(format!("cannot write {}", bat.display()), e))?;
    } else {
        let sh = out.join("run.sh");
        std::fs::write(
            &sh,
            unix_launcher(&game_name, &bin_name, &main_rel, &out, staged.as_ref()),
        )
        .map_err(|e| io_err(format!("cannot write {}", sh.display()), e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sh, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| io_err(format!("cannot chmod {}", sh.display()), e))?;
        }
    }
    let python = match staged {
        Some(staged) => PythonChoice::Bundled {
            zip: staged.stdlib_zip,
        },
        None => PythonChoice::System,
    };
    let readme_path = out.join("README.txt");
    std::fs::write(&readme_path, readme(&game_name, &opts.platform, &python))
        .map_err(|e| io_err(format!("cannot write {}", readme_path.display()), e))?;

    owned.commit();
    Ok(ExportReport {
        out_dir: out,
        binary: bin_dest,
        files,
        main_scene: manifest.project.main_scene.clone(),
        python,
    })
}

fn export_packed(
    root: &Path,
    opts: &ExportOptions,
    manifest: &pite_project::PiteManifest,
    out: &Path,
    bin_name: &str,
    mut owned: ExportDir,
    progress: &mut dyn Progress,
) -> Result<ExportReport> {
    std::fs::create_dir_all(out)
        .map_err(|e| io_err(format!("cannot create {}", out.display()), e))?;

    progress.section("Binary");
    let binary_src = select_binary(opts, progress)?;
    let stub_src = pack::select_stub_binary(opts, progress)?;

    let stage_root = out.join(".python_stage");
    let staged = if opts.bundle_python {
        progress.section("Python");
        let spec =
            python_bundle::pinned(&opts.platform).ok_or_else(|| ExportError::NoBundledPython {
                platform: opts.platform.clone(),
            })?;
        let archive = python_bundle::ensure_archive(&spec, progress)?;
        let mut staged =
            python_bundle::stage(&spec, &archive, &stage_root.join("python"), progress)?;
        let stage_bin = stage_root.join("bin");
        std::fs::create_dir_all(&stage_bin)
            .map_err(|e| io_err(format!("cannot create {}", stage_bin.display()), e))?;
        if opts.platform == "windows" {
            let dll = staged
                .lib
                .file_name()
                .expect("lib file has a name")
                .to_string_lossy()
                .into_owned();
            let dest = stage_bin.join(&dll);
            std::fs::copy(&staged.lib, &dest)
                .map_err(|e| io_err("cannot place the interpreter DLL next to the binary", e))?;
            std::fs::remove_file(&staged.lib)
                .map_err(|e| io_err(format!("cannot remove {}", staged.lib.display()), e))?;
            staged.lib = dest;
        }
        if let Some(pth) = spec.pth_name {
            // `pite-stub` extracts `runtime/*` into `<cache_dir>/` and `python/*`
            // into `<cache_dir>/python/`, so at runtime the DLL and `._pth`
            // sit in the parent of `python/`, not in a sibling `bin/` directory.
            let pth_body = windows_pth(&stage_root, &staged)?;
            std::fs::write(stage_bin.join(pth), pth_body)
                .map_err(|e| io_err("cannot write the interpreter loader config", e))?;
        }
        Some(staged)
    } else {
        if !opts.skip_python_check && find_python().is_none() {
            return Err(ExportError::MissingSystemPython);
        }
        None
    };

    let mut files = collect_referenced(root, manifest)?;
    files.sort();
    let out_exe = out.join(bin_name);
    pack::write_packed_executable(
        pack::PackParams {
            root,
            out_exe: &out_exe,
            stub_src: &stub_src,
            player_src: &binary_src,
            player_bin_name: bin_name,
            main_scene: &manifest.project.main_scene,
            files: &files,
            staged_python: staged.as_ref(),
            python_stage_root: staged.as_ref().map(|_| stage_root.as_path()),
        },
        progress,
    )?;

    if stage_root.exists() {
        let _ = std::fs::remove_dir_all(&stage_root);
    }

    let python = match staged {
        Some(staged) => PythonChoice::Bundled {
            zip: staged.stdlib_zip,
        },
        None => PythonChoice::System,
    };
    owned.commit();
    Ok(ExportReport {
        out_dir: out.to_path_buf(),
        binary: out_exe,
        files,
        main_scene: manifest.project.main_scene.clone(),
        python,
    })
}

fn select_binary(opts: &ExportOptions, progress: &mut dyn Progress) -> Result<PathBuf> {
    select_binary_from(opts, std::env::current_exe().ok(), progress)
}

fn select_binary_from(
    opts: &ExportOptions,
    current_exe: Option<PathBuf>,
    progress: &mut dyn Progress,
) -> Result<PathBuf> {
    if let Some(p) = &opts.binary {
        if !p.is_file() {
            return Err(ExportError::BinaryNotFound { path: p.clone() });
        }
        let name = p
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string());
        progress.step(&format!("using provided player binary ({name})"));
        return Ok(p.clone());
    }
    if let Some(dir) = current_exe.as_ref().and_then(|e| e.parent()) {
        for name in candidate_player_names(&opts.platform, std::env::consts::OS) {
            let sibling = dir.join(&name);
            if sibling.is_file() {
                progress.step(&format!(
                    "using local player binary for {} ({name})",
                    platform_label(&opts.platform)
                ));
                return Ok(sibling);
            }
        }
    }
    match player::ensure_player_binary(&opts.platform, progress) {
        Ok(path) => Ok(path),
        Err(e) => Err(ExportError::Message(format!(
            "export needs a pite-player binary for {} next to {} (engine bundles ship player \
             binaries for all platforms), or pass --binary with a player binary; \
             download fallback failed: {e}",
            opts.platform,
            current_exe
                .as_deref()
                .unwrap_or(Path::new("pite"))
                .display()
        ))),
    }
}

/// Path of `target` relative to the export root, with `/` separators.
fn rel_to(root: &Path, target: &Path) -> String {
    target
        .strip_prefix(root)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| target.to_string_lossy().into_owned())
}

#[cfg(test)]
pub(crate) static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests;
