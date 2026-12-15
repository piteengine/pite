// SPDX-License-Identifier: MIT OR Apache-2.0
//! Generates platform launchers and resolves target player binaries for exports.

use pite_core::PYTHON_VERSION;
use std::path::Path;

use super::{python_bundle, rel_to, ExportError, PythonChoice, Result};
/// Bundled mode needs no Python on PATH: the loader finds `libpython` through
/// `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH` (or a `$ORIGIN` RUNPATH when the binary was built with one)
/// and the stdlib comes from the zip. Proved on Linux and macOS.
pub(super) fn unix_launcher(
    game: &str,
    bin: &str,
    main_rel: &str,
    out: &Path,
    bundle: Option<&python_bundle::StagedBundle>,
) -> String {
    match bundle {
        Some(bundle) => {
            let lib_dir = bundle.lib.parent().unwrap_or(&bundle.root);
            format!(
                "#!/bin/sh\n\
                 set -e\n\
                 HERE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
                 LD_LIBRARY_PATH=\"$HERE/{lib_rel}\"${{LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}}\n\
                 export LD_LIBRARY_PATH\n\
                 DYLD_LIBRARY_PATH=\"$HERE/{lib_rel}\"${{DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}}\n\
                 export DYLD_LIBRARY_PATH\n\
                 PYTHONPATH=\"$HERE/{zip_rel}\"\n\
                 export PYTHONPATH\n\
                 exec \"$HERE/bin/{bin}\" \"$HERE/game/{main_rel}\" \"$@\"\n",
                lib_rel = rel_to(out, lib_dir),
                zip_rel = rel_to(out, &bundle.stdlib_zip),
            )
        }
        None => format!(
            "#!/bin/sh\n\
             set -e\n\
             HERE=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
             if [ -n \"$PITE_PYTHON\" ]; then PY=\"$PITE_PYTHON\"; else PY=\"python{PYTHON_VERSION}\"; fi\n\
             if ! command -v \"$PY\" >/dev/null 2>&1; then\n\
             echo \"error: {game} needs system Python {PYTHON_VERSION} (tried $PY).\" >&2\n\
             echo \"This export has no bundled interpreter; install CPython {PYTHON_VERSION} or set PITE_PYTHON.\" >&2\n\
             exit 1\n\
             fi\n\
              exec \"$HERE/bin/{bin}\" \"$HERE/game/{main_rel}\" \"$@\"\n"
        ),
    }
}

/// Body of the Windows loader config. The interpreter reads this from beside its
/// own DLL and ignores `PYTHONPATH` entirely once it exists, so it is the only
/// thing that points it at the stdlib zip. Entries resolve against the DLL's
/// directory, and must stay relative: an absolute path would break the export as
/// soon as the folder is moved or copied to another machine.
pub(super) fn windows_pth(bin_dir: &Path, bundle: &python_bundle::StagedBundle) -> Result<String> {
    let python_dir = bundle
        .root
        .file_name()
        .ok_or_else(|| ExportError::Message("staged python directory has no name".into()))?
        .to_string_lossy();
    let zip = bundle
        .stdlib_zip
        .file_name()
        .ok_or_else(|| ExportError::Message("staged stdlib zip has no name".into()))?
        .to_string_lossy();
    if bundle.root.parent() == Some(bin_dir) {
        return Ok(format!("{python_dir}\\{zip}\r\n.\r\n"));
    }
    let parent = bin_dir
        .parent()
        .ok_or_else(|| ExportError::Message("bin directory has no parent".into()))?;
    if bundle.root.parent() != Some(parent) {
        return Err(ExportError::Message(format!(
            "staged python directory {} is not a sibling of {}; the loader config \
             cannot name a relative path to the stdlib",
            bundle.root.display(),
            bin_dir.display()
        )));
    }
    Ok(format!("..\\{python_dir}\\{zip}\r\n.\r\n"))
}

/// Windows resolves DLLs from the exe's own directory first, so the staged
/// interpreter sits next to `bin/<game>.exe`, and the `_pth` file beside it
/// carries the stdlib zip. No Python install, no PATH juggling.
pub(super) fn windows_launcher(
    game: &str,
    bin: &str,
    main_rel: &str,
    bundle: Option<&python_bundle::StagedBundle>,
) -> String {
    match bundle {
        Some(_) => format!(
            "@echo off\r\n\
             set HERE=%~dp0\r\n\
             \"%HERE%bin\\{bin}\" \"%HERE%game/{main_rel}\" %*\r\n"
        ),
        None => format!(
            "@echo off\r\n\
             set HERE=%~dp0\r\n\
             if defined PITE_PYTHON (set PY=%PITE_PYTHON%) else (set PY=python{PYTHON_VERSION})\r\n\
             where %PY% >nul 2>nul\r\n\
             if errorlevel 1 (\r\n\
             echo error: {game} needs system Python {PYTHON_VERSION} on PATH. 1>&2\r\n\
             echo This export has no bundled interpreter; install CPython {PYTHON_VERSION} or set PITE_PYTHON. 1>&2\r\n\
             exit /b 1\r\n\
             )\r\n\
             \"%HERE%bin\\{bin}\" \"%HERE%game/{main_rel}\" %*\r\n"
        ),
    }
}

/// Which binary an export ships: an explicit `--binary`, else a `pite-player`
/// sibling named for the target platform. Engine bundles ship player binaries
/// for all platforms. If no sibling binary is found beside the engine, export
/// automatically downloads and caches the target platform's player binary.
/// The full `pite` binary is never shipped: it carries the editor.
pub(super) fn readme(game: &str, platform: &str, python: &PythonChoice) -> String {
    let python_line = match python {
        PythonChoice::Bundled { .. } => format!(
            "Python: bundled CPython {} (pinned build {})
",
            python_bundle::PINNED_PYTHON,
            python_bundle::PINNED_BUILD
        ),
        PythonChoice::System => {
            format!("Requires system Python {PYTHON_VERSION} on PATH (PITE_PYTHON overrides detection).\n")
        }
    };
    format!(
        "{game} ({platform} export)\n\
         \n\
         Run: ./run.sh   (or run.bat on Windows)\n\
         {python_line}\
         Exported runs never watch files: hot reload is a dev-only feature.\n"
    )
}
