// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pite_anim::{
    load_library, AnimatedValue, AnimationLibrary, AnimationPlayerState, PlayerEvent, PropUpdate,
    ScalarSubChannel, StepOutput,
};
use pite_core::{NodeId, NodeTree, PropValue};
use pite_script::{
    fire_animation_changed, fire_animation_finished, fire_animation_started, AnimCommand,
    AnimPlayerSnapshot, ScriptHost,
};

#[derive(Debug, Clone)]
struct PlayerEntry {
    state: AnimationPlayerState,
    library_path: String,
    resolved_library: PathBuf,
    process_mode: String,
}

/// Manages runtime `AnimationPlayer` state machines, `.ptanim` library caching,
/// property updates, method-track calls, and signal emission.
#[derive(Debug, Default)]
pub struct AnimationManager {
    libraries: HashMap<PathBuf, AnimationLibrary>,
    players: HashMap<String, PlayerEntry>,
}

impl AnimationManager {
    /// Creates an empty [`AnimationManager`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears cached libraries and player states, then initializes all `AnimationPlayer`
    /// nodes present in `host`'s current `NodeTree`.
    pub fn rebuild(&mut self, host: &ScriptHost, resolve_path: impl Fn(&str) -> PathBuf) {
        self.libraries.clear();
        self.players.clear();
        host.clear_anim_snapshots();

        struct CollectedAnimNode {
            id: String,
            library_path: String,
            autoplay: String,
            current_animation: String,
            speed_scale: f64,
            playing: bool,
            process_mode: String,
            blend_time: f64,
        }

        let nodes: Vec<CollectedAnimNode> = host.with_tree(|tree| {
            tree.iter()
                .filter(|n| n.type_name == "AnimationPlayer")
                .map(|n| {
                    let library_path = prop_str(n.props.get("library"));
                    let autoplay = prop_str(n.props.get("autoplay"));
                    let current_animation = prop_str(n.props.get("current_animation"));
                    let speed_scale = prop_f64(n.props.get("speed_scale"), 1.0);
                    let playing = matches!(n.props.get("playing"), Some(PropValue::Bool(true)));
                    let process_mode = match prop_str(n.props.get("process_mode")).as_str() {
                        "physics" => "physics".to_string(),
                        _ => "process".to_string(),
                    };
                    let blend_time = prop_f64(n.props.get("blend_time"), 0.0);
                    CollectedAnimNode {
                        id: n.id.to_string(),
                        library_path,
                        autoplay,
                        current_animation,
                        speed_scale,
                        playing,
                        process_mode,
                        blend_time,
                    }
                })
                .collect()
        });

        for CollectedAnimNode {
            id,
            library_path,
            autoplay,
            current_animation,
            speed_scale,
            playing,
            process_mode,
            blend_time,
        } in nodes
        {
            let resolved_library = if library_path.is_empty() {
                PathBuf::new()
            } else {
                let p = resolve_path(&library_path);
                self.ensure_library(&p);
                p
            };

            let mut state = AnimationPlayerState::new();
            state.set_speed_scale(speed_scale);
            state.set_default_blend_time(blend_time);

            let mut start_events = Vec::new();
            if let Some(lib) = self.libraries.get(&resolved_library) {
                let initial_clip = if !autoplay.is_empty() && lib.clips.contains_key(&autoplay) {
                    Some(autoplay.as_str())
                } else if playing
                    && !current_animation.is_empty()
                    && lib.clips.contains_key(&current_animation)
                {
                    Some(current_animation.as_str())
                } else {
                    None
                };

                if let Some(clip_name) = initial_clip {
                    start_events = state.play(lib, Some(clip_name), -1.0, 1.0, false);
                } else if !autoplay.is_empty() {
                    tracing::warn!(
                        player = %id,
                        clip = %autoplay,
                        "AnimationPlayer autoplay clip not found in library"
                    );
                }
            }

            let entry = PlayerEntry {
                state,
                library_path,
                resolved_library,
                process_mode,
            };
            sync_player_to_host(
                host,
                &id,
                &entry,
                self.libraries.get(&entry.resolved_library),
            );
            self.players.insert(id.clone(), entry);
            emit_events(host, &id, &start_events);
        }
    }

    /// Processes all pending [`AnimCommand`]s queued by Python `AnimationPlayer` scripts.
    pub fn process_commands(&mut self, host: &ScriptHost, resolve_path: impl Fn(&str) -> PathBuf) {
        let cmds = host.drain_anim_commands();
        for cmd in cmds {
            let node_id = match &cmd {
                AnimCommand::Play { node_id, .. }
                | AnimCommand::PlayBackwards { node_id, .. }
                | AnimCommand::Pause { node_id }
                | AnimCommand::Stop { node_id, .. }
                | AnimCommand::Seek { node_id, .. }
                | AnimCommand::Advance { node_id, .. }
                | AnimCommand::Queue { node_id, .. }
                | AnimCommand::ClearQueue { node_id } => node_id.clone(),
            };

            self.refresh_player_library(host, &node_id, &resolve_path);

            let Some(entry) = self.players.get_mut(&node_id) else {
                tracing::warn!(player = %node_id, "AnimCommand for unknown AnimationPlayer");
                continue;
            };

            let lib_opt = self.libraries.get(&entry.resolved_library);
            let mut events = Vec::new();
            let mut step_output: Option<StepOutput> = None;

            match cmd {
                AnimCommand::Play {
                    name,
                    custom_blend,
                    custom_speed,
                    from_end,
                    ..
                } => {
                    if let Some(lib) = lib_opt {
                        events = entry.state.play(
                            lib,
                            name.as_deref(),
                            custom_blend,
                            custom_speed,
                            from_end,
                        );
                    }
                }
                AnimCommand::PlayBackwards {
                    name, custom_blend, ..
                } => {
                    if let Some(lib) = lib_opt {
                        events = entry
                            .state
                            .play_backwards(lib, name.as_deref(), custom_blend);
                    }
                }
                AnimCommand::Pause { .. } => {
                    entry.state.pause();
                }
                AnimCommand::Stop { keep_state, .. } => {
                    entry.state.stop(keep_state);
                }
                AnimCommand::Seek {
                    seconds,
                    update,
                    fire_methods,
                    ..
                } => {
                    if let Some(lib) = lib_opt {
                        step_output = Some(entry.state.seek(lib, seconds, update, fire_methods));
                    }
                }
                AnimCommand::Advance { delta, .. } => {
                    if let Some(lib) = lib_opt {
                        step_output = Some(entry.state.advance(lib, delta));
                    }
                }
                AnimCommand::Queue { name, .. } => {
                    entry.state.queue(name);
                }
                AnimCommand::ClearQueue { .. } => {
                    entry.state.clear_queue();
                }
            }

            sync_player_to_host(host, &node_id, entry, lib_opt);
            emit_events(host, &node_id, &events);
            if let Some(out) = step_output {
                apply_step_output(host, &NodeId::from(node_id.clone()), out);
            }
        }
    }

    /// Advances all `AnimationPlayer` nodes whose `process_mode` matches `phase`
    /// (`"process"` or `"physics"`).
    pub fn step_phase(
        &mut self,
        host: &ScriptHost,
        phase: &str,
        delta: f64,
        resolve_path: impl Fn(&str) -> PathBuf,
    ) {
        self.process_commands(host, &resolve_path);

        let ids: Vec<String> = self.players.keys().cloned().collect();
        for id in ids {
            self.refresh_player_props(host, &id, &resolve_path);
            let Some(entry) = self.players.get_mut(&id) else {
                continue;
            };
            if entry.process_mode != phase {
                continue;
            }
            let Some(lib) = self.libraries.get(&entry.resolved_library) else {
                continue;
            };
            if !entry.state.is_playing() {
                continue;
            }
            let output = entry.state.step(lib, delta);
            sync_player_to_host(host, &id, entry, Some(lib));
            apply_step_output(host, &NodeId::from(id.clone()), output);
        }
    }

    fn ensure_library(&mut self, resolved: &Path) {
        if resolved.as_os_str().is_empty() || self.libraries.contains_key(resolved) {
            return;
        }
        match pite_core::vfs::read_to_string(resolved) {
            Ok(src) => match load_library(&src) {
                Ok(lib) => {
                    self.libraries.insert(resolved.to_path_buf(), lib);
                }
                Err(e) => {
                    tracing::warn!(path = %resolved.display(), "failed to parse .ptanim: {e:#}");
                }
            },
            Err(e) => {
                tracing::warn!(path = %resolved.display(), "failed to read .ptanim: {e:#}");
            }
        }
    }

    fn refresh_player_library(
        &mut self,
        host: &ScriptHost,
        node_id: &str,
        resolve_path: impl Fn(&str) -> PathBuf,
    ) {
        let lib_prop = host.with_tree(|tree| {
            tree.get(&NodeId::from(node_id.to_string()))
                .map(|n| prop_str(n.props.get("library")))
        });
        let Some(new_path) = lib_prop else {
            return;
        };
        let needs_reload = self
            .players
            .get(node_id)
            .is_some_and(|e| e.library_path != new_path);
        if needs_reload {
            let resolved = if new_path.is_empty() {
                PathBuf::new()
            } else {
                let p = resolve_path(&new_path);
                self.ensure_library(&p);
                p
            };
            if let Some(entry) = self.players.get_mut(node_id) {
                entry.library_path = new_path;
                entry.resolved_library = resolved;
            }
        }
    }

    fn refresh_player_props(
        &mut self,
        host: &ScriptHost,
        node_id: &str,
        resolve_path: impl Fn(&str) -> PathBuf,
    ) {
        self.refresh_player_library(host, node_id, resolve_path);
        let props = host.with_tree(|tree| {
            tree.get(&NodeId::from(node_id.to_string())).map(|n| {
                let speed_scale = prop_f64(n.props.get("speed_scale"), 1.0);
                let blend_time = prop_f64(n.props.get("blend_time"), 0.0);
                let process_mode = match prop_str(n.props.get("process_mode")).as_str() {
                    "physics" => "physics".to_string(),
                    _ => "process".to_string(),
                };
                (speed_scale, blend_time, process_mode)
            })
        });
        if let Some((speed_scale, blend_time, process_mode)) = props {
            if let Some(entry) = self.players.get_mut(node_id) {
                entry.state.set_speed_scale(speed_scale);
                entry.state.set_default_blend_time(blend_time);
                entry.process_mode = process_mode;
            }
        }
    }
}

/// Resolves a track's target node name relative to `player_id`, handling `[[instance]]`
/// prefixes (`"{inst}_{node}"`) before falling back to literal `target`.
pub fn resolve_target_node(tree: &NodeTree, player_id: &NodeId, target: &str) -> Option<NodeId> {
    if let Some(player_node) = tree.get(player_id) {
        let pid = player_id.as_str();
        let pname = player_node.name.as_str();
        if pid.len() > pname.len() && pid.ends_with(pname) {
            let prefix = &pid[..pid.len() - pname.len()];
            let prefixed = NodeId::from(format!("{prefix}{target}"));
            if tree.get(&prefixed).is_some() {
                return Some(prefixed);
            }
        }
        if let Some((inst, _)) = pid.rsplit_once('_') {
            let prefixed = NodeId::from(format!("{inst}_{target}"));
            if tree.get(&prefixed).is_some() {
                return Some(prefixed);
            }
        }
    }
    let literal = NodeId::from(target.to_string());
    if tree.get(&literal).is_some() {
        Some(literal)
    } else {
        None
    }
}

/// Applies a single evaluated [`PropUpdate`] to `tree`, resolving instanced prefixes
/// and patching scalar sub-channels (`position.x`, `modulate.r`, etc.).
pub fn apply_prop_update(tree: &mut NodeTree, player_id: &NodeId, update: &PropUpdate) {
    let Some(target_id) = resolve_target_node(tree, player_id, &update.target.node) else {
        tracing::warn!(
            player = %player_id,
            target = %update.target.node,
            property = %update.target.property_path(),
            "AnimationPlayer target node not found; skipping prop update"
        );
        return;
    };
    let Some(node) = tree.get_mut(&target_id) else {
        return;
    };

    let prop_name = &update.target.property;
    match update.target.channel {
        None => {
            node.props
                .insert(prop_name.clone(), anim_value_to_prop_value(&update.value));
        }
        Some(channel) => {
            let scalar = match &update.value {
                AnimatedValue::Num(n) => *n,
                AnimatedValue::Int(i) => *i as f64,
                other => {
                    tracing::warn!(
                        player = %player_id,
                        target = %target_id,
                        property = %update.target.property_path(),
                        "expected numeric value for scalar channel, got {other:?}"
                    );
                    return;
                }
            };
            match channel {
                ScalarSubChannel::X | ScalarSubChannel::Y => {
                    let (mut x, mut y) = match node.props.get(prop_name) {
                        Some(PropValue::Vec2(x, y)) => (*x, *y),
                        _ => (0.0, 0.0),
                    };
                    match channel {
                        ScalarSubChannel::X => x = scalar,
                        ScalarSubChannel::Y => y = scalar,
                        _ => {}
                    }
                    node.props.insert(prop_name.clone(), PropValue::Vec2(x, y));
                }
                ScalarSubChannel::R
                | ScalarSubChannel::G
                | ScalarSubChannel::B
                | ScalarSubChannel::A => {
                    let (mut r, mut g, mut b, mut a) = match node.props.get(prop_name) {
                        Some(PropValue::Color(r, g, b, a)) => (*r, *g, *b, *a),
                        _ => (255, 255, 255, 255),
                    };
                    let byte = scalar.clamp(0.0, 255.0).round() as u8;
                    match channel {
                        ScalarSubChannel::R => r = byte,
                        ScalarSubChannel::G => g = byte,
                        ScalarSubChannel::B => b = byte,
                        ScalarSubChannel::A => a = byte,
                        _ => {}
                    }
                    node.props
                        .insert(prop_name.clone(), PropValue::Color(r, g, b, a));
                }
            }
        }
    }
}

/// Converts an [`AnimValue`] into a [`PropValue`].
pub fn anim_value_to_prop_value(val: &AnimatedValue) -> PropValue {
    match val {
        AnimatedValue::Str(s) => PropValue::Str(s.clone()),
        AnimatedValue::Num(n) => PropValue::Num(*n),
        AnimatedValue::Int(i) => PropValue::Int(*i),
        AnimatedValue::Bool(b) => PropValue::Bool(*b),
        AnimatedValue::Vec2(x, y) => PropValue::Vec2(*x, *y),
        AnimatedValue::Color(r, g, b, a) => PropValue::Color(*r, *g, *b, *a),
    }
}

fn apply_step_output(host: &ScriptHost, player_id: &NodeId, output: StepOutput) {
    if !output.prop_updates.is_empty() {
        host.with_tree_mut(|tree| {
            for update in &output.prop_updates {
                apply_prop_update(tree, player_id, update);
            }
        });
    }

    for call in output.method_calls {
        let resolved_target =
            host.with_tree(|tree| resolve_target_node(tree, player_id, &call.node));
        let Some(target_id) = resolved_target else {
            tracing::warn!(
                player = %player_id,
                target = %call.node,
                method = %call.method,
                "AnimationPlayer method target node not found; skipping"
            );
            continue;
        };
        let args: Vec<PropValue> = call.args.iter().map(anim_value_to_prop_value).collect();
        if let Err(e) = host.call_method(target_id.as_str(), &call.method, &args) {
            tracing::warn!(
                player = %player_id,
                target = %target_id,
                method = %call.method,
                "AnimationPlayer method call failed: {e:#}"
            );
        }
    }

    emit_events(host, player_id.as_str(), &output.events);
}

fn emit_events(host: &ScriptHost, player_id: &str, events: &[PlayerEvent]) {
    for ev in events {
        match ev {
            PlayerEvent::Started(name) => {
                if let Err(e) = fire_animation_started(host, player_id, name) {
                    tracing::error!(player = %player_id, "animation_started error: {e:#}");
                }
            }
            PlayerEvent::Finished(name) => {
                if let Err(e) = fire_animation_finished(host, player_id, name) {
                    tracing::error!(player = %player_id, "animation_finished error: {e:#}");
                }
            }
            PlayerEvent::Changed { old, new } => {
                if let Err(e) = fire_animation_changed(host, player_id, old, new) {
                    tracing::error!(player = %player_id, "animation_changed error: {e:#}");
                }
            }
        }
    }
}

fn sync_player_to_host(
    host: &ScriptHost,
    node_id: &str,
    entry: &PlayerEntry,
    lib: Option<&AnimationLibrary>,
) {
    let is_playing = entry.state.is_playing();
    let current_animation = entry.state.current_animation().to_string();
    host.with_tree_mut(|tree| {
        if let Some(node) = tree.get_mut(&NodeId::from(node_id.to_string())) {
            node.props
                .insert("playing".to_string(), PropValue::Bool(is_playing));
            node.props.insert(
                "current_animation".to_string(),
                PropValue::Str(current_animation.clone()),
            );
        }
    });

    let mut clip_lengths = HashMap::new();
    let mut animation_list = Vec::new();
    if let Some(lib) = lib {
        for (name, clip) in &lib.clips {
            clip_lengths.insert(name.clone(), clip.duration);
            animation_list.push(name.clone());
        }
    }
    host.set_anim_snapshot(
        node_id,
        AnimPlayerSnapshot {
            is_playing,
            current_animation,
            position: entry.state.position(),
            clip_lengths,
            animation_list,
        },
    );
}

fn prop_str(val: Option<&PropValue>) -> String {
    match val {
        Some(PropValue::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn prop_f64(val: Option<&PropValue>, default: f64) -> f64 {
    match val {
        Some(PropValue::Num(n)) => *n,
        Some(PropValue::Int(i)) => *i as f64,
        _ => default,
    }
}
