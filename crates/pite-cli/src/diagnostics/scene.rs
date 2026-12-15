// SPDX-License-Identifier: MIT OR Apache-2.0
//! Constructs scene, node, and script diagnostic findings for `pite check`.

use crate::text::Spans;

use super::{Finding, Kind, Location};

impl Finding {
    pub fn scene_root_missing(scene: &str, root: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::file(scene),
            Spans::new()
                .plain("Root node ")
                .info(root)
                .plain(" is missing from the node list."),
            Spans::new()
                .plain("The scene header declares ")
                .info("root")
                .plain(", but no node with that id exists."),
            Spans::new()
                .plain("Add the node, or point ")
                .info("root")
                .plain(" at an existing node id."),
        )
    }

    pub fn unregistered_type(scene: &str, node: &str, ty: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new().plain("Unknown node type ").info(ty).plain("."),
            Spans::text("The engine can only instantiate types that are in its node registry."),
            Spans::new()
                .plain("Use a registered type such as ")
                .info("Sprite2D")
                .plain(", ")
                .info("Node2D")
                .plain(", or ")
                .info("CharacterBody2D")
                .plain("."),
        )
    }

    pub fn unknown_parent(scene: &str, node: &str, parent: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new()
                .plain("Parent node ")
                .info(parent)
                .plain(" does not exist."),
            Spans::new()
                .plain("Every ")
                .info("parent")
                .plain(" must name a node in the same scene."),
            Spans::new()
                .plain("Point ")
                .info("parent")
                .plain(" at an existing node id, or remove it to attach to the root."),
        )
    }

    pub fn missing_script(scene: &str, node: &str, script: &str) -> Self {
        Self::warning(
            Kind::Script,
            Location::node(scene, node),
            Spans::new()
                .plain("Script ")
                .strong(script)
                .plain(" does not exist."),
            Spans::text("The node falls back to an inert placeholder at runtime."),
            Spans::new()
                .plain("Create the file at that ")
                .info("res://")
                .plain(" path, or remove the ")
                .info("script")
                .plain(" binding."),
        )
    }

    pub fn reserved_class(scene: &str, node: &str, class: &str) -> Self {
        Self::warning(
            Kind::Script,
            Location::node(scene, node),
            Spans::new()
                .plain("Script class ")
                .info(class)
                .plain(" is reserved by the engine."),
            Spans::text("The name collides with an engine signal dispatcher."),
            Spans::text("Rename the class in the script and in its scene binding."),
        )
    }

    pub fn third_party_import(scene: &str, node: &str, module: &str) -> Self {
        Self::warning(
            Kind::Script,
            Location::node(scene, node),
            Spans::new()
                .plain("Third-party module ")
                .info(module)
                .plain(" is not vendored."),
            Spans::new()
                .plain("Exports drop host ")
                .info("site-packages")
                .plain(", so the import fails at runtime."),
            Spans::new()
                .plain("Run ")
                .strong(format!("pite vendor add {module}"))
                .plain(" to vendor it into ")
                .info("vendor/")
                .plain("."),
        )
    }

    pub fn missing_audio(scene: &str, node: &str, asset: &str) -> Self {
        Self::error(
            Kind::Audio,
            Location::node(scene, node),
            Spans::new()
                .plain("Audio asset ")
                .strong(asset)
                .plain(" is missing."),
            Spans::new()
                .plain("A ")
                .info("pite.play()")
                .plain(" call references a file that does not exist."),
            Spans::new()
                .plain("Add the file at that ")
                .info("res://")
                .plain(" path, or update the ")
                .info("play()")
                .plain(" call."),
        )
    }

    pub fn undecodable_audio(scene: &str, node: &str, asset: &str, error: &str) -> Self {
        Self::error(
            Kind::Audio,
            Location::node(scene, node),
            Spans::new()
                .plain("Audio asset ")
                .strong(asset)
                .plain(" cannot be decoded."),
            Spans::new()
                .faded(error)
                .plain(" Supported formats are WAV, OGG, MP3, and FLAC."),
            Spans::text("Re-encode or replace the file with a valid WAV, OGG, MP3, or FLAC."),
        )
    }

    pub fn animated_requires_atlas(scene: &str, node: &str, prop: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new()
                .plain("AnimatedSprite2D ")
                .info(prop)
                .plain(" requires an ")
                .info("atlas")
                .plain("."),
            Spans::text("Animations and autoplay read their frames from an atlas sidecar."),
            Spans::new()
                .plain("Set ")
                .info("atlas = \"res://…\"")
                .plain(" on the node."),
        )
    }

    pub fn invalid_tilemap(scene: &str, node: &str, map: &str, error: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new()
                .plain("Tilemap ")
                .strong(map)
                .plain(" is invalid."),
            Spans::new()
                .faded(error)
                .plain(" The ")
                .info(".ptmap")
                .plain(" sidecar could not be loaded."),
            Spans::text("Fix the tilemap file and the atlas it references."),
        )
    }

    pub fn invalid_shader(scene: &str, node: &str, shader: &str, error: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new()
                .plain("Shader ")
                .strong(shader)
                .plain(" is invalid."),
            Spans::new()
                .faded(error)
                .plain(" The ")
                .info(".wgsl")
                .plain(" shader failed validation."),
            Spans::text("Define a valid `@fragment fn fs(...)` entry point in the WGSL file."),
        )
    }

    pub fn missing_asset(scene: &str, node: &str, asset: &str) -> Self {
        Self::error(
            Kind::Asset,
            Location::node(scene, node),
            Spans::new()
                .plain("Asset ")
                .strong(asset)
                .plain(" does not exist."),
            Spans::text("The node points at a resource file that is not on disk."),
            Spans::new()
                .plain("Add the file at that ")
                .info("res://")
                .plain(" path, or update the property."),
        )
    }

    pub fn moved_asset(scene: &str, node: &str, asset: &str, new_path: &str) -> Self {
        Self::error(
            Kind::Asset,
            Location::node(scene, node),
            Spans::new()
                .plain("Asset moved: ")
                .strong(asset)
                .plain(" → ")
                .strong(new_path)
                .plain("."),
            Spans::text("The file was renamed or moved outside the editor."),
            Spans::new()
                .plain("Update the reference to ")
                .strong(new_path)
                .plain(", or run ")
                .info("pite check --reimport-assets")
                .plain(" to rewrite it."),
        )
    }

    pub fn custom_prop_type(scene: &str, node: &str, key: &str, error: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new()
                .plain("Custom property ")
                .info(key)
                .plain(" has the wrong type."),
            Spans::new()
                .plain("The scene value does not match the type declared under ")
                .info("[props]")
                .plain(" in ")
                .info("pite.toml")
                .plain(": ")
                .faded(error),
            Spans::new()
                .plain("Change the value to match, or edit the declared type under ")
                .info("[props]")
                .plain("."),
        )
    }

    pub fn unknown_prop(scene: &str, node: &str, key: &str) -> Self {
        Self::warning(
            Kind::Scene,
            Location::node(scene, node),
            Spans::new().plain("Unknown property ").info(key).plain("."),
            Spans::new()
                .plain("It is not a schema property and is not declared under ")
                .info("[props]")
                .plain(" in ")
                .info("pite.toml")
                .plain("."),
            Spans::new()
                .plain("Declare it under ")
                .info("[props]")
                .plain(" to silence this, or remove it from the scene."),
        )
    }

    pub fn instance_load(scene: &str, instance: &str, error: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::file(scene),
            Spans::new()
                .plain("Child scene ")
                .strong(instance)
                .plain(" cannot load."),
            Spans::new()
                .faded(error)
                .plain(" The referenced scene file is missing or invalid."),
            Spans::text("Make sure the child scene exists and loads cleanly."),
        )
    }

    pub fn instance_parent(scene: &str, instance: &str, parent: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::file(scene),
            Spans::new()
                .plain("Instance of ")
                .strong(instance)
                .plain(" attaches to unknown parent ")
                .info(parent)
                .plain("."),
            Spans::new()
                .plain("The ")
                .info("parent")
                .plain(" id does not exist in this scene."),
            Spans::new()
                .plain("Attach it to an existing node id, or drop ")
                .info("parent")
                .plain(" to attach at the root."),
        )
    }

    pub fn instance_override(scene: &str, instance: &str, key: &str) -> Self {
        Self::error(
            Kind::Scene,
            Location::file(scene),
            Spans::new()
                .plain("Instance of ")
                .strong(instance)
                .plain(" has a bad override target ")
                .info(key)
                .plain("."),
            Spans::new()
                .plain("Override keys must be ")
                .info("node_id.prop")
                .plain(" for a node in the child scene."),
            Spans::text("Point the override at a node in the child scene, or remove it."),
        )
    }

    /// A benign scene-load warning (stale cache, forward-compatible field).
    pub fn scene_warning(scene: &str, raw: &str) -> Self {
        Self::warning(
            Kind::Scene,
            Location::file(scene),
            Spans::text(raw.trim_end_matches('.').to_string() + "."),
            Spans::text("The scene loaded, but the loader reported a compatibility note."),
            Spans::new()
                .plain("Rebuild the scene cache (")
                .info("_cache/")
                .plain("), or bring the field up to the current scene format."),
        )
    }
}
