# Changelog

All notable user-facing changes to the Pite game engine are documented here.

## [Unreleased](https://github.com/piteengine/pite/compare/v0.7.0...HEAD)

### Editor

- **Added:** Graphical **Project Manager** (`pite projects`, bare `pite` outside a project, and `Project → Project Manager…` in the editor) with in-process Manager ↔ Editor switching, unsaved-changes confirmation, recent/pinned persistence in `<config_dir>/projects.toml`, search/filter, New Project modal with template picker and optional AI agent file scaffolding, Import existing folder, detached Run button, Reveal in File Manager, and missing/invalid project indicators.

## [v0.7.0](https://github.com/piteengine/pite/compare/v0.6.0...v0.7.0) - 2026-12-26

### Rendering

- **Added:** Hardware depth buffer sorting, ordered Bayer (`bayer4`/`bayer8`) dithering, `[render]` manifest configuration (`stretch_mode`, `pixel_snap`, `bloom_intensity`, `vignette`, `crt`, `ambient_color`), and per-node blend modes (`normal`, `add`, `multiply`).
- **Added:** `SpriteStack2D` for 2.5D stacked sprite slices from `.ptatlas` `[stacks.*]` entries with slice spacing, camera-aligned rotation, and ambient occlusion.
- **Added:** 2D dynamic lighting and shadows via `PointLight2D`, `DirectionalLight2D`, `LightOccluder2D`, `WorldEnvironment2D`, and automatic `<stem>.normal.<ext>` normal-map pairing (`use_texture_normal`, default `true`) for sprites, animated sprites, sprite stacks, and tilemaps.
- **Added:** Custom per-node `.wgsl` fragment shaders (`shader` property + uniforms), `CPUParticles2D`, `CanvasLayer`, and `Parallax2D`.
- **Added:** `size` and `size_mode` (`auto`, `stretch`, `tile`) properties on `Sprite2D` and `AnimatedSprite2D` with interactive viewport bounding boxes.
- **Added:** Parent-to-child `rotation` inheritance and orbital `position` propagation across the scene tree, physics, and viewport gizmos.

### Editor

- **Added:** `examples/lantern-stack` mini-game (also embedded as the `lantern-stack` starter template for `pite new --template lantern-stack`) showcasing `SpriteStack2D`, 2D lighting/shadows, normal-mapped `TileMap2D`, `CPUParticles2D`, and ordered dithering.
- **Added:** Interactive `DirectionalLight2D` arrow gizmo, `LightOccluder2D` shape gizmos, WGSL syntax highlighting, and a `SpriteStack2D` live 2.5D stack editor tab in **Atlas Editor**.
- **Added:** Borderless TileMap2D viewport pill with `.ptmap` setup modal, layer solo/rename/delete modals, and disabled node selection while painting/erasing.
- **Changed:** Overhauled viewport gizmos and bounding boxes (center pointer crosshairs, real bounds for `TileMap2D` and `CollisionObject2D`, Move gizmos visible in Select mode, gizmos active outside the game frame when panned).
- **Changed:** Polished Atlas Editor to mirror Animation Editor's 24px icon toolbar and controls, added a bottom-dock expand/restore toggle, collapsed the bottom dock on Atlas/Animation close, and aligned Scene panel header/margins.
- **Fixed:** Preserved DFS tree and sibling node order across `.ptscn` saves, coalesced top/left resize position+size undo actions into single steps, matched off-state bool pill backgrounds, blocked viewport clicks under pills/popups, and rotated shape gizmos and handles with their node.
- **Fixed:** Clamped LSP completion prefix offsets and inspector script-path truncation to valid UTF-8 character boundaries so non-ASCII text does not panic.
- **Fixed:** Passed the plugin schema registry into `[[instance]]` save planning so schema defaults on plugin nodes are not recorded as overrides.
- **Fixed:** Preserved untouched non-scalar unknown TOML properties (tables and multi-element arrays) across scene load and save round-trips.

### Animation

- **Fixed:** Guarded property and Bezier track evaluation against `NaN` time inputs.

### Scripting

- **Fixed:** Ignored clicks and cleared armed state when `Button.disabled` is `true`.
- **Fixed:** Dropped target-bound callable signal connections when a target node is disconnected.
- **Fixed:** Prevented `tween_tick` from acquiring the Python GIL under tween/tree locks and kept empty tweens alive until steps are added.

### Physics

- **Fixed:** Cleaned up attached collider maps when removing a physics body node.

### CLI & Export

- **Added:** `pite mcp` stdio MCP server (`pite-mcp`), `pite mcp init`, `pite run --headless` IPC mode, live `pite edit` TCP bridge, and `skills/pite-gamedev/SKILL.md` scaffolded automatically by `pite new`.
- **Fixed:** Resolved the Windows toolchain cache directory to `%LOCALAPPDATA%\pite\toolchains` (with standard fallbacks) instead of a relative `.pitetoolchain/` folder inside the project.

### Docs

- **Added:** Documented the repository Code Style Guide in [Contributing](contributing.md).

## [v0.6.0](https://github.com/piteengine/pite/compare/v0.5.0...v0.6.0) - 2026-12-09

### Editor

- **Added:** Replaced the single move gizmo with a Godot-style viewport mode toolbar (**Select** `Q`, **Move** `W`, **Rotate** `E`, **Resize** `S`), snap toggle, `RMB` overlap picker, and `Ctrl`/`Alt` temporary mode overrides.
- **Added:** Dockable and floating panel tabs across the editor workspace and a top-bar **Viewport** / **Code** switcher.
- **Added:** Unified Undo/Redo (`Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z`) across Scene Tree edits, Inspector drags, TileMap strokes, and Atlas Editor changes.
- **Added:** Viewport middle-mouse/`Space` panning, cursor-centered zoom (`0.25x`–`8.0x`), `Ctrl+0` reset, and a zoom HUD pill.
- **Added:** Dedicated **Atlas Editor** dock tab for `.ptatlas` sheets with canvas zoom/pan, frame editing, animations, and grid slicing.
- **Added:** Redesigned **Input Map** tab in **Project Settings** with live key/mouse binding capture and resizable layout, plus a **Default Font** setting.
- **Added:** Playtest save guard pausing simulation and prompting before overwriting a scene during playtest, plus auto-save on fresh Play (`F5` / `Ctrl+R`).
- **Changed:** Grouped Assets panel creation actions under **Create New…**, updated **Add Node** to show collapsible abstract base classes, and right-aligned greyed shortcut hints in menus.
- **Changed:** Scope-limited `F5` / `Ctrl+R` / `Shift+F5` shortcuts so text inputs keep priority, and released held gameplay keys when modals open.
- **Fixed:** Guarded against instantiating a scene inside itself, blocked moving special project files in Assets, and initialized Python before attaching on untrusted workspaces.

### Animation

- **Added:** `AnimationPlayer` node and `.ptanim` animation libraries supporting **Property**, **Bezier**, and **Method** tracks with crossfade blending, signals, and Python bindings.
- **Added:** **Animation** bottom dock tab with an interactive Dope Sheet, track/keyframe inspector, inline Bezier Curve Editor, and live viewport preview.

### Scripting

- **Added:** `pite.tween()` API supporting `Num`/`Int`, `Vec2`, and `Color` interpolation, easing/transition curves, parallel steps, callbacks, intervals, and loops.
- **Added:** `pite.change_scene()` and `pite.reload_scene()` for deferred end-of-frame scene transitions across dev runs and packed exports.
- **Added:** `pite.save()`, `pite.load()`, and `pite.user_path()` for atomic JSON save data under `user://`.
- **Added:** `pite.action` (`held`, `pressed`, `released`, `axis`, `vector`) backed by `res://input.pite.toml` bindings and multi-key chords.
- **Changed:** Batched GIL acquisition, cached lifecycle lookups, and added early-exit fast paths for scenes without scripts, physics, or flipbook animations.

### Rendering

- **Added:** Automatic GPU texture eviction after 300 idle frames (~5 seconds at 60 FPS) to recycle unused texture slots.
- **Added:** Custom `.ttf`/`.otf` font loading on `Control` (`font`) and project-wide `default_font` with per-glyph fallback.
- **Added:** World-space scissor clipping for `ScrollContainer` and `Camera2D` exponential smoothing and viewport bounds clamping.
- **Changed:** Lowered GPU device limits to WebGL2 downlevel defaults (preserving max texture/display resolution) and enabled `WGPU_BACKEND` / `WGPU_POWER_PREFERENCE` env configuration.
- **Fixed:** Decoded sRGB instance colors to linear in the sprite vertex shader so `Button`, `ColorRect`, and tinted quads match authored colors.

### Physics

- **Fixed:** Removed stale colliders on repeated `attach_shape` calls.

### Audio

- **Added:** Named audio buses routing through `"master"` with `pite.play(..., bus=...)`, `set_bus_volume`, `set_bus_muted`, and `stop_bus`.

### Scene & Assets

- **Added:** Top-left origin for `Control` nodes, `custom_minimum_size`, size flags, and 8 layout containers (`HBoxContainer`, `VBoxContainer`, `CenterContainer`, `HFlowContainer`, `VFlowContainer`, `GridContainer`, `MarginContainer`, `ScrollContainer`).
- **Added:** `FontImporter` and atomic `assets.pite.toml` writes; symlink skipping during project file scans.

### CLI & Export

- **Added:** Single-file packed executables as the default for `pite export` (with `--unpacked` for legacy directory output) and lean `pite-player` runtime loading directly from the packed archive.
- **Changed:** Hardened packed archive extraction with streaming reads, Zip Slip rejection, and atomic cache writes; updated `pite toolchain` and `pite check` for `.ptanim`, `input.pite.toml`, and `default_font`.

### Docs

- **Changed:** Moved the published documentation site to `https://piteengine.github.io/docs` (with redirects from `/pite`).

## [v0.5.0](https://github.com/piteengine/pite/compare/v0.4.0...v0.5.0) - 2026-11-26

### Editor

- **Added:** Workspace Trust and Safe Mode: untrusted projects open without running Python scripts or hot reloads until explicitly trusted via the banner or Play modal.
- **Added:** Visual `.ptatlas` editor in the Inspector with interactive frame boxes, grid slicing, and animation sequence preview.
- **Added:** Plugin-contributed Inspector sections, bottom panel tabs, `Plugins` menu actions, viewport overlays, and `res://plugins/` in Pyright `extraPaths`.

### Scripting

- **Added:** Project-local plugin system (`res://plugins/<id>/`) with `plugin.toml`, dynamic node schemas/props/signals, `pite.plugin()`, `pite.autoload()`, and per-node `_draw(canvas)` rendering.
- **Added:** Standalone `pite-stubs` PyPI package generated from node schemas for external editors.

### Rendering

- **Added:** `z_index` draw ordering on `Node2D`, `modulate` RGBA tinting on sprites, instanced quad batching, and baked 16×16 `TileMap2D` chunks.

### Scene & Assets

- **Changed:** Switched sprite-sheet sidecars from `.atlas.json` to strict TOML `.ptatlas` (`format_version = 1`), with automatic migration via `pite check --reimport-assets`.
- **Changed:** Completed `assets.pite.toml` content-hashed path tracking and removed legacy opaque UIDs.
- **Security:** Sandboxed `res://` path resolution against directory traversal and bounded recursive scene/instance expansion.

### CLI & Export

- **Added:** `pite plugin new|add|enable|disable|remove|list` commands, `pite-export::Progress` structured progress sink (breaking for library callers), and uniform `--json` envelopes across all commands.
- **Changed:** Unified CLI output formatting across `check`, `new`, `export`, `vendor`, and `toolchain` with styled spans, summary bars, and stderr/stdout separation.
- **Changed:** Added `pre-commit` hooks and workspace Clippy enforcement in CI.

## [v0.4.0](https://github.com/piteengine/pite/compare/v0.3.0...v0.4.0) - 2026-11-13

### Editor

- **Added:** Simultaneous scene and script save (`Ctrl+S` / `Cmd+S`) with immediate hot reload.
- **Added:** Assets panel file management (`+ File`, `+ Folder`, Cut/Copy/Paste/Duplicate/Delete/Rename with reference rewriting, and OS drag-and-drop).
- **Added:** Overhauled Scene Tree (`Ctrl+A` modal, drag-and-drop reordering, `Ctrl+D` duplicate, `F2` rename, `Ctrl+Shift+A` instantiate) and collapsible inheritance-grouped Inspector with revert buttons and hex color editor.
- **Added:** Interactive `TileMap2D` tile palette and grid-snapped viewport painting, plus `AnimatedSprite2D` preview and atlas drag-and-drop.

### Animation

- **Added:** `AnimatedSprite2D` node with named frame sequences, `fps`, `loop`, `speed_scale` (including reverse playback), and `animation_finished` / `animation_looped` signals.

### Scripting

- **Added:** Custom project properties (`[props]` in `pite.toml`) accessible via `get_custom_property`, `set_custom_property`, and `remove_custom_property`.
- **Added:** Native `Color` property type with `#rgb`, `#rrggbb`, and `#rrggbbaa` hex support, `Node2D.rotation` accessors, and schema-generated `pite.pyi` stubs.
- **Changed:** `CharacterBody2D.is_on_floor`, `is_on_wall`, and `is_on_ceiling` are now property attributes instead of methods.
- **Fixed:** Printed full Python tracebacks on signal handler errors and treated empty `Sprite2D` `atlas`/`frame` strings as unset.

### Rendering

- **Added:** Frustum-culled batch rendering for `TileMap2D` and `Node2D.rotation` transform rendering.

### Physics

- **Added:** Greedy box-collider merging for adjacent solid `TileMap2D` tiles and pre-step synchronization of Python-mutated kinematic/static bodies and areas.

### Scene & Assets

- **Added:** `TileMap2D` multi-layer grid tilemaps via `.ptmap` TOML sidecars.
- **Changed:** Reparented `Control` under `Node2D` so `Label` and `Button` inherit `position` and `rotation`.

### CLI & Export

- **Added:** Structured What/Why/Fix diagnostic cards, `--color`, and `-v`/`--verbose` in `pite check`, plus `AnimatedSprite2D` and `.ptmap` validation.
- **Added:** Configured all workspace crates for `cargo install pite` on crates.io, bumped MSRV to Rust 1.95, and upgraded `rapier2d` to `0.36.1`.

## [v0.3.0](https://github.com/piteengine/pite/compare/v0.2.0...v0.3.0) - 2026-11-02

### Editor

- **Added:** Native `Scene`, `Project`, and `Help` menu bar with file dialogs, recent projects, and inline editing for config files (`pite.toml`, `.gitignore`).
- **Added:** Viewport wireframe overlays and Inspector controls for `CollisionShape2D` shapes.
- **Changed:** Continuous idle file watching reloads external script and scene edits while preserving Python state and physics velocities, and invalidates changed textures/atlases.

### Scripting

- **Changed:** Redesigned the Python API with native `Vec2` math, direct transform mutations, `pite.held`/`pressed`/`released` input attributes, `pite.child()`/`pite.node()` descriptors, and arbitrary callable signal connections.

### Physics

- **Added:** Rapier2D 60 Hz physics subsystem (`StaticBody2D`, `CharacterBody2D` with `move_and_slide()`, `RigidBody2D`, `Area2D`, `CollisionShape2D`) and `pite.raycast()`.

### Audio

- **Added:** Pure-Rust Symphonia decoding for `.ogg`, `.mp3`, `.flac`, and extended `.wav` formats.

### Scene & Assets

- **Changed:** Standardized the scene file extension to `.ptscn` across the engine, editor, templates, and docs.

### CLI & Export

- **Added:** `pite toolchain` manager, cross-platform installer scripts (`install.sh`, `install.ps1`), automatic `pite-player` archive downloads, and macOS export support.

## [v0.2.0](https://github.com/piteengine/pite/compare/v0.1.1...v0.2.0) - 2026-10-12

### Editor

- **Added:** Embedded Pyright LSP integration with autocomplete popups, hover info, diagnostics, and baked-in `pite.pyi` stubs.
- **Added:** Interactive **Project Settings** dialog, line-number gutter with error indicators, and syntax highlighting for Python and config formats (`toml`, `json`, `yaml`, `ini`).

### Rendering

- **Changed:** Updated default design resolution to 1280×720 with uniform aspect-ratio scaling, letterboxing, and scaled mouse coordinate mapping.

### CLI & Export

- **Added:** `pite vendor add|remove|list|verify` for vendoring Python wheels into `vendor/` with SHA-256 locking and `pite check` import auditing.

## [v0.1.1](https://github.com/piteengine/pite/compare/v0.1.0...v0.1.1) - 2026-10-11

### Scripting

- **Added:** Engine-owned `Timer.timeout` signal, `Button.size` `Vec2` property, and stricter signal type checking in `pite.pyi`.

### CLI & Export

- **Changed:** Deprecated unused `export.platforms` manifest key and validated project-root execution in `pite export`.

## [v0.1.0](https://github.com/piteengine/pite/releases/tag/v0.1.0) - 2026-10-09

### Editor

- **Added:** Desktop editor (`egui`/`eframe`) with 2D viewport, Scene Tree, Property Inspector, Assets browser, Code Editor, and Pite Teal dark theme.

### Scripting

- **Added:** Embedded CPython 3.12 runtime via PyO3 with `pite` bindings (`Node`, `Node2D`, `Sprite2D`, `Camera2D`, `Timer`, `Label`, `Button`), typed signals, `pite.pyi` stubs, and live hot reload.

### Rendering

- **Added:** `wgpu` 2D sprite/quad renderer with `.atlas.json` sprite-sheet batching.

### Audio

- **Added:** Multi-voice CPAL audio playback with silent simulation fallback when no audio device is present.

### Scene & Assets

- **Added:** Human-readable `.ptscn` TOML scenes with content-hashed binary caches, `[[instance]]` sub-scenes, `res://` paths, and `assets.pite.toml` tracking.

### CLI & Export

- **Added:** `pite check` validation (including `--reimport-assets`), standalone Linux/Windows desktop exports with bundled CPython and `pite-player`, and initial crates.io publication.
