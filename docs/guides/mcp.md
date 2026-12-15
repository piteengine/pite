---
icon: lucide/bot
---

# Agentic Game Development with MCP

Pite ships a built-in Model Context Protocol server (`pite mcp`) and an Agent Skills guide (`skills/pite-gamedev/SKILL.md`) so AI coding agents can inspect schemas, edit `.ptscn` scenes, validate projects, run crash-isolated headless simulations, and interact with a live `pite edit` session.

---

## Project Setup

New projects created with `pite new` automatically include `.mcp.json` and `.agents/skills/pite-gamedev/SKILL.md` (pass `--no-agent` to skip them).

To add MCP and skill files to an existing Pite project:

```sh title="Terminal"
pite mcp init
```

This creates:

- `.mcp.json` configured to run `pite mcp` over stdio.
- `.agents/skills/pite-gamedev/SKILL.md` with Pite's scene-tree rules, Python 3.12 patterns, and MCP workflow.
- A `.pite/` ignore rule in `.gitignore` for ephemeral live-editor bridge metadata.

---

## MCP Capabilities

### Project, Schema, and Validation

- `project_info` — Inspect `pite.toml`, scenes, scripts, plugins, and vendored packages.
- `check_project` — Run `pite check --json` static validation (with optional `strict: true`).
- `list_node_types` and `get_node_schema` — Query `NodeSchemaRegistry` for node classes, inheritance chains, properties, defaults, and signals.
- `get_scripting_api` — Search Pite's embedded Python 3.12 API reference.
- `asset_list` and `asset_reimport` — List `res://` assets and reconcile moved files by content hash.

### Scene Authoring

- `scene_read` — Inspect a `.ptscn` scene tree, scripts, and `[[instance]]` entries.
- `scene_add_node`, `scene_remove_node`, `scene_rename_node`, `scene_reparent_node` — Mutate the node tree safely.
- `scene_set_prop`, `scene_remove_prop` — Edit node properties or `[[instance]]` overrides with byte-stable TOML saves.
- `scene_attach_script`, `scene_add_instance` — Attach `res://` Python scripts and instantiate sub-scenes.

### Headless Simulation

- `headless_start`, `headless_step`, `headless_inspect_tree`, `headless_inject_input`, `headless_logs`, `headless_screenshot`, `headless_stop` — Spawn a crash-isolated `pite run --headless` child process to step frames, inject actions/keys/mouse input, inspect runtime positions, read Python logs/tracebacks, and capture offscreen PNG frames.

### Live Editor Bridge

When `pite edit` is open, it binds a localhost TCP port on `127.0.0.1` and writes discovery metadata (`pid`, `port`, `token`, `scene`) to `.pite/bridge.json` (cleaned up on exit):

- `editor_launch` — Launch `pite edit` detached and wait for the bridge.
- `editor_status`, `editor_get_scene` — Inspect the active editor scene, selection, and dirty state.
- `editor_mutate_scene` — Apply undoable scene edits (`Ctrl+Z` works in the editor).
- `editor_playtest` — Control `start`, `pause`, `stop`, and `step`.
- `editor_console_logs`, `editor_lsp_diagnostics` — Read runtime errors and Pyright LSP diagnostics.
- `editor_screenshot` — Capture the live editor viewport as a PNG image.
