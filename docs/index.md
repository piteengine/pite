---
title: Home
---

# Pite [![GitHub Release](https://img.shields.io/github/v/release/piteengine/pite?style=flat-square&label=%20&color=0b9387)](https://github.com/piteengine/pite/releases/latest)

**A 2D game engine that stays readable, fast, and yours.**

Pite is a **2D** game engine built to be **easy to learn and to use**, shaped around **what you know**: Python for scripting, interactive visual editor, node trees, single-command exports; While giving you speed and reliability under the hood.

[Get started](getting-started/install){ .md-button .md-button--primary }
[View on GitHub :fontawesome-brands-github:](https://github.com/piteengine/pite){ .md-button }

![Editor Window Editing "Lantern Stack" example](images/editor.png)

## Install

=== "Linux / macOS"
    Install script installs Pite engine on your device with one command from GitHub using:

    ```sh title="Terminal"
    curl -fsSL https://raw.githubusercontent.com/piteengine/pite/main/install.sh | sh
    ```

=== "Windows"
    Install script installs Pite engine on your device with one command from GitHub:

    ```pwsh title="PowerShell"
    irm https://raw.githubusercontent.com/piteengine/pite/main/install.ps1 | iex
    ```

=== "Cargo"
    Build from source is available from [crates.io](https://crates.io/crates/pite):
    ```sh title="Terminal"
    cargo install pite
    ```

    !!! Note
        Cargo installation method means build from source and has system requirements:

        - **Python 3.12** with development headers (e.g. `python3.12-dev` on Debian/Ubuntu, or Python 3.12 on macOS/Windows).
        - **ALSA headers** on Linux: `sudo apt-get install libasound2-dev pkg-config`.

More installation methods and details are available in [installation page](getting-started/install).

## Quickstart

Once Pite is installed, run these three commands in terminal to create a new project and open the editor:

```sh
pite new lantern-stack --template lantern-stack
cd lantern-stack
pite
```

Press the `▶` play button in the top-right corner of the editor to test the Lantern Stack demo! Also `pite run` inside the project folder starts the game directly.

## Why Pite?

<div class="grid cards" markdown>

- :material-language-python: **Python-first**
    Script in a high-level language you already know.

- :material-cube-outline: **Scene tree, not ECS**
    Readable, editable, source-controlled scenes.

- :material-package-variant-closed: **~12 MB exports**
    `minimal-2d` on Windows[^1]. No Python install needed for players.

- :material-hammer-wrench: **Real editor**
    Viewport, inspector, code completion, error gutter.

</div>

## Example Script

```py title="scripts/player.py"
import pite

class Player(pite.Node2D):
    speed: float = 200.0

    def _process(self, delta: float):
        if pite.held.right:
            self.position.x += self.speed * delta
```

## FAQ

??? Question "What platforms are supported in Pite now?"
    Pite currently supports **Windows, Linux, macOS** (major desktop platforms) as development environment and target. It means you can make games in one of these platforms and then you can export it to all of them.

??? Question "Do I have to install Rust and Python to export games?"
    **No Rust required.** Pite fetches the runner binary and a slim CPython 3.12 runtime at export time (storing them in `~/.cache/pite/toolchains` on Linux/macOS or `%LOCALAPPDATA%\pite\toolchains` on Windows). Players never need Rust or Python installed. For development (`pite edit`, `pite run`, and the Linux `pite` binary), **Python 3.12** is required on your machine.

    For more details on Python bundling and runtime resolution, see the [Export Guide](guides/export).

[^1]: Measured on the `minimal-2d` template with `pite v0.7.0` single-file packed export (Python 3.12 bundled): `12.03 MB` on Windows, `17.43 MB` on macOS, `23.72 MB` on Linux. The difference comes from each platform's runtime and dynamic libraries.
