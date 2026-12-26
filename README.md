<!-- markdownlint-disable MD041 -->
<p align="center">
  <img src="assets/logo.svg" width="128" alt="Pite logo" />
</p>

# Pite

[![GitHub Release](https://img.shields.io/github/v/release/piteengine/pite?style=flat-square&color=0b9387)](https://github.com/piteengine/pite/releases/latest)
[![Docs](https://img.shields.io/badge/docs-piteengine.github.io-0b9387?style=flat-square)](https://piteengine.github.io/docs)
[![crates.io](https://img.shields.io/crates/v/pite?style=flat-square&color=0b9387)](https://crates.io/crates/pite)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-0b9387?style=flat-square)](LICENSE-MIT)

**A 2D game engine that stays readable, fast, and yours.**
Rust core, Python 3.12 scripting, visual editor, and single-command desktop exports. Build games from scenes and nodes (not ECS).

<p align="center">
  <img src="docs/images/editor.png" width="800" alt="Pite editor" />
  <br/>
  <em>The Pite editor running the "Lantern Stack" example</em>
</p>

## What It Looks Like

```python
import pite

class Player(pite.Node2D):
    speed: float = 200.0

    def _process(self, delta: float):
        if pite.held.right:
            self.position.x += self.speed * delta
```

## What's in the Box

| Area                    | Capabilities                                                                                                                                                   |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Scene Tree**          | Human-readable `.ptscn` TOML scenes, content-hashed binary `_cache/`, reusable `[[instance]]` sub-scenes, `AnimationPlayer` (`.ptanim`)                        |
| **2D Rendering**        | Pure-Rust `wgpu` renderer, 2D dynamic lighting & normal maps, `SpriteStack2D`, custom WGSL shaders, `CPUParticles2D`, `CanvasLayer`, `Parallax2D`, `TileMap2D` |
| **Physics & Audio**     | `rapier2d` 2D physics & character controller; WAV/OGG/MP3/FLAC audio with named buses and silent-simulation fallback                                           |
| **Visual Editor**       | Dockable panels, viewport pan/zoom & gizmos, Animation & Atlas editors, TileMap painting, UI layout containers, optional Pyright LSP integration, Undo/Redo    |
| **Scripting & Plugins** | Embedded Python 3.12, `pite.tween()`, `pite.action` input mapping, live hot reload, project-local plugins (`plugins/`, **beta**), `pite mcp` MCP server        |
| **Export & Tooling**    | `pite check` static validation, `assets.pite.toml` hash tracking, `pite export linux\|windows\|macos` (`~12 MB` Win / `~17 MB` macOS / `~24 MB` Linux)         |

## Quickstart

Install the engine bundle (engine + player binaries for all platforms, so any machine
exports for any platform) — latest stable, verified on download (~30 MB):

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
# Create a new project from the Lantern Stack template (or omit --template for blank)
pite new lantern-stack --template lantern-stack

# Enter the project and launch the visual editor (or run `pite edit`)
cd lantern-stack
pite

# Run the game (defaults to main_scene, or pass a scene path, with hot-reload)
pite run

# Validate assets, scripts, and scenes in milliseconds (add --reimport-assets to sync moved files)
pite check
```

Install once, then use `pite` command. Run `pite help` to see full command list. Use `pite new` to scaffold a project (blank or templated with `--template <name>`). See [Installation](https://piteengine.github.io/docs/getting-started/install/) for the complete guide.

### Export & Toolchains

```sh
pite export linux
```

`export linux|windows|macos` writes a executable or directory when passing `--unpacked` (`dist/<name>-<platform>/`). Only referenced assets are included. Provide `[export] include` in `pite.toml` for extra files. Any machine exports for any platform with no compiler. Use `pite toolchain status|download|verify|clean` to manage these toolchain artifacts.

The exported game runs with no system Python installed. Passing `--no-bundle-python` falls back to end-user's system Python 3.12.

## Why it's built this way

- **Python for scripting, Rust at the core:** Gameplay logic stays in standard Python 3.12, while 2D rendering (`wgpu`), physics (`rapier2d`), scene traversal, and audio decoding run in native Rust.
- **Scene Tree & TOML (`.ptscn`):** Scenes are human-readable TOML files with clean git diffs and automatic content-hashed binary caching (`_cache/`).
- **Static verification (`pite check`):** Detects orphan assets, tracks file moves via `assets.pite.toml` content hashes, validates decoding, and warns on unvendored imports.
- **Thoughtful defaults:** Silent audio fallback when hardware is missing, live hot reload preserving state/velocities, optional Pyright LSP integration (`pyright==1.1.411`) plus `pite-stubs`, and one-command standalone exports (no system Python required for players).

### Compared to other engines

- **Godot:** Use Godot if GDScript fits your workflow; Pite targets developers who want standard Python 3.12, lean single-file exports (`~12 MB` Win / `~17 MB` macOS / `~24 MB` Linux for `minimal-2d`), and a smaller 2D-only toolset.
- **Bevy:** Bevy is code-first ECS in Rust; Pite is Scene Tree + visual editor + Python scripting.
- **Pygame / LÖVE:** Code-only frameworks; Pite adds an integrated visual editor, declarative scenes, built-in physics/audio, and zero-config desktop export.

## Scope & Status

Pite is dedicated to **2D desktop games** (Linux, Windows, macOS) and is in the **0.x** release series (3D, mobile, and web are out of scope). See the [Progress Status treemap](https://piteengine.github.io/docs/progress-status/) for the full engine capability and gap breakdown, [Issue #1](https://github.com/piteengine/pite/issues/1) for current release focus and roadmap, and [`docs/changelog.md`](docs/changelog.md) for full release notes.

## Workspace

Pite is structured as a modular Rust workspace consisting of 16 crates, all located in [`crates/`](crates). For crate roles, crate dependencies, and architecture documentation, see the [Rust Architecture Reference](https://piteengine.github.io/docs/developer/rust-docs/).

```mermaid
flowchart LR
    CLI["pite (CLI)"] --> RT["pite-runtime"]
    CLI --> ED["pite-editor"]
    CLI --> EX["pite-export"]
    CLI --> MCP["pite-mcp (MCP Server)"]
    RT --> CORE["pite-core (Scene Tree)"]
    RT --> ANIM["pite-anim (.ptanim)"]
    RT --> SCENE["pite-scene (.ptscn)"]
    RT --> SCRIPT["pite-script (Python 3.12)"]
    RT --> RENDER["pite-render (wgpu)"]
    RT --> PHYS["pite-physics (rapier2d)"]
    RT --> AUDIO["pite-audio"]
    RT --> ASSETS["pite-assets"]
    RT --> PROJ["pite-project (pite.toml)"]
    EX --> PLAYER["pite-player (Standalone)"]
    EX --> STUB["pite-stub (Launcher)"]
```

All 16 crates are published in lockstep with the engine on [crates.io](https://crates.io) and documented on [docs.rs](https://docs.rs).

### AI Agent Integration

Autonomous coding assistants operating in this repository follow [`AGENTS.md`](AGENTS.md) for workspace conventions, CI commands, and crate boundaries.

## Docs

Documentation is available online at **[piteengine.github.io/docs](https://piteengine.github.io/docs)**.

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
