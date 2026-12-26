# pite-stub

Self-extracting single-file launcher stub for packed desktop exports of the [Pite](https://piteengine.github.io/docs) game engine.

## Responsibilities

- Read the appended `PITEPCK1` zip payload containing `pite-player`, bundled CPython 3.12, and project assets.
- Cache the runtime once on first launch and run the game without dumping raw project files to disk.
- Provide the default output format for `pite export windows|linux|macos`.

## License

Dual-licensed MIT OR Apache-2.0. See the [Pite documentation](https://piteengine.github.io/docs) and [docs.rs](https://docs.rs/pite-stub).
