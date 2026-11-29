<!-- markdownlint-disable MD041 -->
<p align="center">
  <img src="assets/logo.svg" width="128" alt="Pite logo" />
</p>

# Pite

[![GitHub Release](https://img.shields.io/github/v/release/piteengine/pite?style=flat-square&color=0b9387)](https://github.com/piteengine/pite/releases/latest)
[![Docs](https://img.shields.io/badge/docs-piteengine.github.io-0b9387?style=flat-square)](https://piteengine.github.io/pite)
[![crates.io](https://img.shields.io/crates/v/pite?style=flat-square&color=0b9387)](https://crates.io/crates/pite)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-0b9387?style=flat-square)](LICENSE-MIT)

**A 2D game engine that's handy to use, to change, to own.**  
Rust core, Python 3.12 scripting, visual editor, and single-command desktop exports. Build games from scenes and nodes (not ECS).

<p align="center">
  <img src="docs/images/editor.png" width="800" alt="Pite editor" />
  <br/>
  <em>The Pite editor running the "Gem Collector" example</em>
</p>

## What It Looks Like

```python
import pite

class Player(pite.Node2D):
    speed: float = 220.0

    def _process(self, delta: float):
        move = pite.action.vector(
            "move_left",
            "move_right",
            "move_up",
            "move_down"
        )
        self.position += move * self.speed * delta
```

## What's in the Box

| Area                    | Capabilities                                                                                                                         |
| :---------------------- | :----------------------------------------------------------------------------------------------------------------------------------- |
| **Scene Tree**          | Human-readable `.ptscn` TOML scenes, content-hashed binary `_cache/`, reusable scene instances                                       |
| **2D Rendering**        | Pure-Rust `wgpu` batch renderer, `z_index` layering, `modulate` tinting, `AnimatedSprite2D` (`.ptatlas`), `TileMap2D` (`.ptmap`)     |
| **Physics & Audio**     | `rapier2d` 2D physics & character controller; WAV/OGG/MP3/FLAC audio with silent-simulation fallback                                 |
| **Visual Editor**       | Viewport pan/zoom & 2D transform gizmo, Scene Tree, Inspector, Visual Atlas Editor, built-in Pyright LSP, Undo/Redo                  |
| **Scripting & Plugins** | Embedded Python 3.12, `pite.tween()`, `pite.action` input mapping, live hot reload, project-local plugins (`plugins/`)               |
| **Export & Tooling**    | `pite check` static validation, `assets.pite.toml` hash tracking, `pite export linux\|windows\|macos` (~20–52 MB standalone)         |

## Quickstart

Install the engine bundle (engine + player binaries for all platforms, so any machine
exports for any platform) — latest stable, verified on download:

Linux / macOS Terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/piteengine/pite/main/install.sh | sh
```

Windows PowerShell:

```powershell
irm https://raw.githubusercontent.com/piteengine/pite/main/install.ps1 | iex
```

Or install with `cargo`:

```sh
cargo install pite
```

Then:

```sh
# Create a new project (blank by default, or pass --template minimal-2d)
pite new hello

# Enter the project and launch the visual editor (or run `pite edit`)
cd hello
pite

# Run the game (defaults to main_scene, or pass a scene path)
pite run

# Validate assets, scripts, and scenes (add --reimport-assets to sync moved files)
pite check
```

Install once, then use `pite`. Running plain `pite` inside a project opens the visual editor. `new` scaffolds a project (blank or templated), `run` plays a scene (defaults to the project's main scene), `edit` opens the visual editor, `check` validates project integrity (`--reimport-assets` syncs moved assets and hashes), `toolchain` manages standalone runtimes for offline export, and `vendor` pins third-party Python packages. Building from source instead: `cargo build --release -p pite -p pite-player` (needs CPython 3.12 dev headers, see `CONTRIBUTING.md`).

### Export & Toolchains

```sh
# Pre-cache toolchains (CPython + player binaries) for offline export
pite toolchain download

# Export a standalone game for any platform
pite export linux
```

`export linux|windows|macos` writes a runnable directory (`dist/<name>-<platform>/`) with the lean player binary (no editor), a launcher script, a manual for how to run, and only the referenced game content. Provides `[export] include` in `pite.toml` for extra files, plus `vendor/` for third-party Python packages. The player is resolved as `--binary`, else a `pite-player` sibling of `pite` — engine bundles ship player binaries for all platforms, so any machine exports for any platform with no download and no compiler. When a player sibling is absent, export falls back to downloading and caching the platform's player template into `~/.cache/pite/toolchains`. Use `pite toolchain status|download|verify|clean` to manage these toolchain artifacts.

Python is bundled: export fetches a pinned CPython 3.12 (checksum-verified, cached under `~/.cache/pite/toolchains`) and ships in the exported game. The exported game runs with no system Python installed. Passing `--no-bundle-python` falls back to end-user's system Python 3.12 (`PITE_PYTHON` overrides detection).

## Why it's built this way

- **Python for scripting, Rust at the core:** Gameplay logic stays in standard Python 3.12, while 2D rendering (`wgpu`), physics (`rapier2d`), scene traversal, and audio decoding run in native Rust.
- **Scene Tree & TOML (`.ptscn`):** Scenes are human-readable TOML files with clean git diffs and automatic content-hashed binary caching (`_cache/`).
- **Static verification (`pite check`):** Detects orphan assets, tracks file moves via `assets.pite.toml` content hashes, validates decoding, and warns on unvendored imports.
- **Thoughtful defaults:** Silent audio fallback when hardware is missing, live hot reload preserving state/velocities, built-in Pyright LSP, and one-command standalone exports (no system Python required).

### Compared to other engines

- **Godot:** Use Godot if GDScript fits your workflow; Pite targets developers who want standard Python, lean exports (~20–52 MB), and a smaller 2D-only toolset.
- **Bevy:** Bevy is code-first ECS in Rust; Pite is Scene Tree + visual editor + Python scripting.
- **Pygame / LÖVE:** Code-only frameworks; Pite adds an integrated visual editor, declarative scenes, built-in physics/audio, and zero-config desktop export.

## Scope & Status

Pite is dedicated to **2D desktop games** (Linux, Windows, macOS) and is in the **0.x** release series (3D, mobile, and web are out of scope). See [`docs/changelog.md`](docs/changelog.md) for full release notes.

## Workspace

Pite is structured as a modular Rust workspace consisting of 13 crates, all located in [`crates/`](crates). For crate roles, crate dependencies, and architecture documentation, see the [Rust Architecture Reference](https://piteengine.github.io/pite/developer/rust-docs/).

```mermaid
flowchart LR
    CLI["pite (CLI)"] --> RT["pite-runtime"]
    CLI --> ED["pite-editor"]
    CLI --> EX["pite-export"]
    RT --> CORE["pite-core (Scene Tree)"]
    RT --> SCENE["pite-scene (.ptscn)"]
    RT --> SCRIPT["pite-script (Python 3.12)"]
    RT --> RENDER["pite-render (wgpu)"]
    RT --> PHYS["pite-physics (rapier2d)"]
    RT --> AUDIO["pite-audio"]
    RT --> ASSETS["pite-assets"]
    EX --> PLAYER["pite-player (Standalone)"]
```

All 13 crates are published in lockstep with the engine on [crates.io](https://crates.io) and documented on [docs.rs](https://docs.rs).

### AI Agent Integration

Autonomous coding assistants operating in this repository follow [`AGENTS.md`](AGENTS.md) for workspace conventions, CI commands, and crate boundaries.

## Docs

Documentation is available online at **[piteengine.github.io/pite](https://piteengine.github.io/pite)**.

All documentation source files are located in the [`docs/`](docs) folder. Node class reference documentation is automatically generated from the engine schema defined in [`crates/pite-core/src/schema.rs`](crates/pite-core/src/schema.rs) and [`crates/pite-core/src/nodes/`](crates/pite-core/src/nodes) (with Python bindings in [`crates/pite-script/src/python/nodes/`](crates/pite-script/src/python/nodes)).

## Contributing

We accept contributions, and we help newcomers. Review our core contribution and governance guides:

- [Contributing Guide](CONTRIBUTING.md) — Local development workflow, testing, and PR conventions.
- [Code of Conduct](CODE_OF_CONDUCT.md) — Community standards, pledge, and enforcement responsibilities.
- [Security Policy](SECURITY.md) — Vulnerability reporting, supported versions, and memory safety invariants.
- [Accessibility Statement](ACCESSIBILITY.md) — Accessibility baseline, supported assistive tech, and barrier reporting.

Ways to participate:

- Found a bug or have an idea? Open an issue.
- Want to fix or build something? Open a PR.
- Not sure where to start, or just want to talk? Join the discussions.

## License

Dual-licensed MIT + Apache-2.0 (Rust standard): [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE).
New source files carry an SPDX header (`SPDX-License-Identifier: MIT OR Apache-2.0`); see [`CONTRIBUTING.md`](CONTRIBUTING.md).

Pite is built by Mahan Khalili (@mkh-user) as a long-term bet that Python-native game development deserves a real engine. Contributions and feedback are welcome.
