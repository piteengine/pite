---
icon: lucide/share
---

# Export Guide

Package your Pite project into self-contained, standalone distribution builds for Windows, Linux, and macOS.

By default, `pite export` produces a **single-file packed executable** (combining `pite-stub` with an appended zip payload containing `pite-player`, bundled CPython 3.12, and all reachable project assets). On first launch, `pite-stub` caches the runtime once and executes your game in-memory without writing raw game files to disk. Pass `--unpacked` if you prefer the legacy directory layout.

---

## Basic Export Command

To export your project, run `pite export` from your project directory and specify the target platform:

=== "Windows"
    ```sh title="Terminal"
    pite export windows
    ```

=== "Linux"
    ```sh title="Terminal"
    pite export linux
    ```

=== "macOS"
    ```sh title="Terminal"
    pite export macos
    ```

The command writes a single-file packed executable inside `dist/<project>-<platform>/` (or an unpacked directory layout when `--unpacked` is passed).

### Measured Single-File Export Sizes

Measured on the `minimal-2d` template with `pite v0.7.0` (default single-file packed export, Python 3.12 bundled):

| Platform    | Artifact         |                       Size |
| :---------- | :--------------- | -------------------------: |
| **Windows** | `minimal-2d.exe` | **12.03 MB** (`11.47 MiB`) |
| **macOS**   | `minimal-2d`     | **17.43 MB** (`16.62 MiB`) |
| **Linux**   | `minimal-2d`     | **23.72 MB** (`22.62 MiB`) |

---

## Command Options

```sh title="Terminal"
pite export <platform> [options]
```

| Flag / Option         | Description                                                      | Default                     |
| :-------------------- | :--------------------------------------------------------------- | :-------------------------- |
| `platform`            | Target platform (`windows`, `linux`, `macos`)                    | *(Required)*                |
| `--path <dir>`        | Path to the project root directory                               | Current directory           |
| `--out <dir>`         | Override destination directory                                   | `dist/<project>-<platform>` |
| `--binary <file>`     | Ship a custom player binary instead of the bundled default       | Auto-resolved               |
| `--no-bundle-python`  | Require system Python 3.12 instead of bundling embedded CPython  | `false`                     |
| `--skip-python-check` | Skip verifying host Python when preparing cross-platform exports | `false`                     |
| `--unpacked`          | Emit the legacy directory layout instead of a single-file binary | `false`                     |

---

## Cross-Platform Exporting

Pite supports exporting to any target platform from any development operating system. For example, you can build Windows `.exe` packages and macOS builds directly from Linux, or produce Linux builds on Windows.

### How It Works

1. **Standalone Player Binary**: Pite ships games using `pite-player`, a minimal runner that includes only the runtime engine (excluding the editor). If the target platform's player is not already present beside your `pite` executable, Pite automatically downloads and caches it in `~/.cache/pite/toolchains/player/` (Linux/macOS) or `%LOCALAPPDATA%\pite\toolchains\player\` (Windows).
2. **Bundled Python**: Pite fetches a slim CPython 3.12 archive for the target platform and bundles it alongside the executable.
3. **No Cross-Compilers Needed**: Because precompiled runner binaries and runtime distributions are resolved automatically, you do not need cross-compilers, toolchains, or virtual machines installed.

??? Tip "Pre-downloading for Offline Export"
    If you plan to export while offline or in isolated CI environments, pre-fetch all runners and Python packages beforehand:

    ```sh title="Terminal"
    pite toolchain download
    ```

---

## Bundled Python Environment

By default, exports include a pinned CPython 3.12 environment with a compressed Python standard library zip.

### System Python Alternative

If you prefer to keep exports smaller and require users to have Python 3.12 installed on their system:

```sh title="Terminal"
pite export windows --no-bundle-python
```

When `--no-bundle-python` is passed:

- The bundle omits the Python DLL/shared library and standard library archive.
- The launcher scripts (`run.sh` or `run.bat`) resolve the interpreter using the `PITE_PYTHON` environment variable, falling back to `python3.12` on the system `PATH`.

---

## Content Staging and Packaging

Pite analyzes project references so that only assets actually used by your game are packaged into the export:

- **Reachable Scenes**: Scenes referenced directly or transitively from `main_scene` via `[[instance]]` declarations.
- **Scripts**: Python scripts attached to nodes in reachable scenes.
- **Assets**: Textures, audio files, and atlases referenced in scene properties (`res://...`) or script literals (`pite.play("res://...")`).
- **Vendored Packages**: The entire `vendor/` directory containing third-party packages installed via `pite vendor add`.

### Including Extra Files

If your game relies on external text files, data files, or documentation, declare them in `pite.toml` under `[export]`:

```toml title="pite.toml" hl_lines="2"
[export]
include = ["README.txt", "data/levels.json"]
```

Files listed in `include` are copied directly into the exported game folder during packaging.

---

## Output Layout

### Single-File Packed Output (Default)

By default, `pite export` produces a single executable inside `dist/<project>-<platform>/`:

```text
dist/gem-collector-windows/
└── gem-collector.exe         # Self-contained launcher (pite-stub + player + Python 3.12 + assets)
```

On Linux and macOS the binary has no `.exe` extension (`dist/gem-collector-linux/gem-collector`, `dist/gem-collector-macos/gem-collector`).

### Unpacked Directory Layout (`--unpacked`)

Pass `--unpacked` to emit the legacy multi-file directory layout:

```text
dist/gem-collector-windows/
├── run.bat                   # Convenient launcher script
├── README.txt                # Included metadata
├── bin/
│   ├── gem-collector.exe     # Lean engine runner binary
│   └── python312.dll         # Embedded Python shared library
├── python/
│   └── python312.zip         # Compressed Python standard library
└── game/
    ├── pite.toml             # Project settings
    ├── scenes/               # Packaged scenes
    ├── scripts/              # Packaged scripts
    └── assets/               # Packaged textures and sounds
```

To test an unpacked build, open the folder and execute the launcher script (`run.bat` on Windows or `./run.sh` on Linux and macOS).
