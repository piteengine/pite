# pite-anim

Animation library format (`.ptanim`), tracks, and keyframe evaluation for the [Pite](https://piteengine.github.io/docs) game engine.

## Responsibilities

- Parse, validate, and serialize `.ptanim` animation library files.
- Evaluate property, Bezier, and method-call tracks with safe `NaN` guards.
- Power the `AnimationPlayer` node in both the editor and standalone runtime.

## License

Dual-licensed MIT OR Apache-2.0. See the [Pite documentation](https://piteengine.github.io/docs) and [docs.rs](https://docs.rs/pite-anim).
