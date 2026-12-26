---
name: pite-gamedev
description: Build, edit, validate, and playtest 2D games in the Pite engine using its scene-tree architecture, Python 3.12 API, and MCP tools.
---

# Pite Game Development Skill

Pite is a **2D scene-tree game engine** (not ECS) with a Rust core and embedded Python 3.12 scripting. Use the `pite` MCP server (`pite mcp`) for all scene inspection, schema discovery, scene mutation, validation, and runtime testing.

## Core Mental Model and Hard Rules

- **Scene tree, not ECS**: Games are trees of typed nodes (`Node`, `Node2D`, `Sprite2D`, `AnimatedSprite2D`, `SpriteStack2D`, `CharacterBody2D`, `Area2D`, `Label`, `Button`, `Timer`, `Camera2D`, `TileMap2D`, `PointLight2D`, `DirectionalLight2D`, `LightOccluder2D`, `WorldEnvironment2D`, `CPUParticles2D`, `CanvasLayer`, `Parallax2D`, etc.) saved in human-readable `.ptscn` TOML files.
- **Never edit `_cache/` or `.pite/`**: Binary `_cache/<stem>.<hash>.bin` files and `.pite/bridge.json` are derived/ephemeral. Always mutate `.ptscn` via MCP tools or TOML.
- **Always use `res://` paths**: Every scene, script, texture, font, and audio reference must be `res://`-prefixed relative to the project root. Absolute filesystem paths are forbidden.
- **Keep `[[instance]]` entries intact**: Never inline sub-scenes. Instance edits belong in `overrides` as `"child_id.prop"`.
- **One Python file = one node class**: Name scripts in `snake_case.py` and inherit from `pite.*` (e.g. `pite.CharacterBody2D`). Missing `_ready` or `_process` is a valid no-op.
- **Cross-node calls**: Use `self.get_node("../Sibling")` or `self.get_node("Child")` (raises `KeyError` if missing).
- **Signals**: Declare custom signals with `pite.signal(int)`. **Never** declare engine-owned signals (`Button.pressed`, `Timer.timeout`, `Area2D.body_entered`) — only `.connect(...)` them.
- **Pure-Python dependencies only**: C-extension Python packages are out of scope. Any third-party pure-Python package must be vendored with `pite vendor add <pkg>==<ver>` into `vendor/` so it continues working in standalone exported games (`pite export` omits host `site-packages`).
- **Reference examples**: To inspect a complete working project, check `examples/gem-collector/` in the Pite repository or scaffold it with `pite new <name> --template gem-collector`.

---

## Minimal Scene and Script Patterns

### Minimal `.ptscn` Scene

```toml
format_version = 1
root = "world"

[[node]]
id = "world"
type = "Node2D"
name = "World"

[[node]]
id = "player"
type = "CharacterBody2D"
name = "Player"
parent = "world"

[node.props]
position = [400.0, 300.0]

[node.script]
path = "res://scripts/player.py"
class = "Player"

[[instance]]
scene = "res://scenes/coin.ptscn"
parent = "world"
prefix = "coin_1_"
overrides = { "coin.position" = [520.0, 300.0] }
```

### Minimal Python 3.12 Script

```python
import pite


class Player(pite.CharacterBody2D):
    speed: float = 240.0

    def _ready(self) -> None:
        self.velocity = pite.Vec2(0.0, 0.0)

    def _process(self, dt: float) -> None:
        direction = pite.action.vector("move_left", "move_right", "move_up", "move_down")
        self.velocity = direction * self.speed
        self.move_and_slide()
```

---

## Agentic Workflow with Pite MCP

Follow this loop whenever building or debugging a Pite game:

1. **Discover before guessing**:
    - Call `project_info` to see `pite.toml`, scenes, scripts, plugins, and vendored packages.
    - Call `list_node_types` and `get_node_schema` to check exact property names, types, defaults, and signals before writing `.ptscn` props.
    - Call `get_scripting_api` (or read `pite://scripting/stubs`) to verify Python 3.12 `pite.*` methods and signatures.
2. **Author cleanly**:
    - Call `editor_status` first. If a live `pite edit` session is connected, prefer `editor_mutate_scene` so your edits appear immediately in the viewport and remain undoable (`Ctrl+Z`).
    - Otherwise, use `scene_read`, `scene_add_node`, `scene_set_prop`, `scene_remove_prop`, `scene_attach_script`, `scene_add_instance`, `scene_rename_node`, `scene_reparent_node`, and `scene_remove_node`.
    - After moving or renaming asset files on disk, call `asset_reimport` so `assets.pite.toml` and `res://` references stay consistent.
3. **Validate statically**:
    - Run `check_project` after every batch of scene or script changes. Fix all errors and warnings (broken `res://` refs, unknown props, unvendored imports) before running.
4. **Verify at runtime (crash-isolated headless loop)**:
    - Call `headless_start` on the target scene.
    - Drive gameplay with `headless_inject_input` (`action`, `key`, `mouse_button`, `mouse_move`) and `headless_step` (`frames`, `dt`).
    - Assert state with `headless_inspect_tree` and check `headless_logs` for Python `print()` output or tracebacks.
    - Optionally capture a frame with `headless_screenshot` when a GPU adapter is available.
    - Always finish with `headless_stop`.
5. **Visual & LSP inspection (when `pite edit` is open)**:
    - Use `editor_lsp_diagnostics` to catch Pyright type/import issues in scripts.
    - Use `editor_playtest` (`start` / `pause` / `stop` / `step`), `editor_console_logs`, and `editor_screenshot` to visually verify layout, sprites, and UI.
