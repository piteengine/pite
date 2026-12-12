// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    AnimationClip, AnimationLibrary, BezierKeyframe, Interpolation, LoopMode, MethodKeyframe,
    PropertyKeyframe, Track, TrackTarget, UpdateMode, FORMAT_VERSION,
};

/// Errors returned when loading or saving `.ptanim` TOML files.
#[derive(Debug, Error)]
pub enum AnimFormatError {
    #[error("failed to parse .ptanim TOML: {0}")]
    TomlDeserialize(#[from] toml::de::Error),
    #[error("failed to serialize .ptanim TOML: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("unsupported .ptanim format_version {0} (expected {FORMAT_VERSION})")]
    UnsupportedFormatVersion(u32),
}

#[derive(Serialize, Deserialize)]
struct RawLibrary {
    format_version: u32,
    #[serde(default)]
    clips: BTreeMap<String, RawClip>,
}

#[derive(Serialize, Deserialize)]
struct RawClip {
    length: f64,
    #[serde(default)]
    loop_mode: LoopMode,
    fps: f64,
    #[serde(default)]
    tracks: Vec<RawTrack>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum RawTrack {
    Property {
        node: String,
        property: String,
        #[serde(default)]
        interpolation: Interpolation,
        #[serde(default)]
        update_mode: UpdateMode,
        #[serde(default)]
        keyframes: Vec<PropertyKeyframe>,
    },
    Bezier {
        node: String,
        property: String,
        #[serde(default)]
        keyframes: Vec<BezierKeyframe>,
    },
    Method {
        node: String,
        #[serde(default)]
        keyframes: Vec<MethodKeyframe>,
    },
}

/// Loads an [`AnimationLibrary`] from a `.ptanim` TOML string, sorting keyframes by time.
pub fn load_library(toml_str: &str) -> Result<AnimationLibrary, AnimFormatError> {
    let raw: RawLibrary = toml::from_str(toml_str)?;
    if raw.format_version != FORMAT_VERSION {
        return Err(AnimFormatError::UnsupportedFormatVersion(
            raw.format_version,
        ));
    }
    let mut clips = BTreeMap::new();
    for (name, raw_clip) in raw.clips {
        let tracks = raw_clip
            .tracks
            .into_iter()
            .map(|rt| {
                let mut track = match rt {
                    RawTrack::Property {
                        node,
                        property,
                        interpolation,
                        update_mode,
                        keyframes,
                    } => Track::Property {
                        target: TrackTarget::parse(node, &property),
                        interpolation,
                        update_mode,
                        keyframes,
                    },
                    RawTrack::Bezier {
                        node,
                        property,
                        keyframes,
                    } => Track::Bezier {
                        target: TrackTarget::parse(node, &property),
                        keyframes,
                    },
                    RawTrack::Method { node, keyframes } => Track::Method { node, keyframes },
                };
                sort_track_keyframes(&mut track);
                track
            })
            .collect();
        clips.insert(
            name,
            AnimationClip {
                duration: raw_clip.length,
                loop_mode: raw_clip.loop_mode,
                fps: raw_clip.fps,
                tracks,
            },
        );
    }
    Ok(AnimationLibrary {
        format_version: raw.format_version,
        clips,
    })
}

/// Serializes an [`AnimationLibrary`] to a deterministic `.ptanim` TOML string.
pub fn save_library(lib: &AnimationLibrary) -> Result<String, AnimFormatError> {
    let mut clips = BTreeMap::new();
    for (name, clip) in &lib.clips {
        let tracks = clip
            .tracks
            .iter()
            .map(|t| {
                let mut sorted = t.clone();
                sort_track_keyframes(&mut sorted);
                match sorted {
                    Track::Property {
                        target,
                        interpolation,
                        update_mode,
                        keyframes,
                    } => RawTrack::Property {
                        node: target.node.clone(),
                        property: target.property_path(),
                        interpolation,
                        update_mode,
                        keyframes,
                    },
                    Track::Bezier { target, keyframes } => RawTrack::Bezier {
                        node: target.node.clone(),
                        property: target.property_path(),
                        keyframes,
                    },
                    Track::Method { node, keyframes } => RawTrack::Method { node, keyframes },
                }
            })
            .collect();
        clips.insert(
            name.clone(),
            RawClip {
                length: clip.duration,
                loop_mode: clip.loop_mode,
                fps: clip.fps,
                tracks,
            },
        );
    }
    let raw = RawLibrary {
        format_version: lib.format_version,
        clips,
    };
    Ok(toml::to_string_pretty(&raw)?)
}

fn sort_track_keyframes(track: &mut Track) {
    match track {
        Track::Property { keyframes, .. } => {
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
        Track::Bezier { keyframes, .. } => {
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
        Track::Method { keyframes, .. } => {
            keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScalarSubChannel;

    #[test]
    fn ptanim_toml_roundtrip_preserves_all_track_types() {
        let input = r#"
format_version = 1

[clips.idle]
length = 1.0
loop_mode = "loop"
fps = 30.0

[[clips.idle.tracks]]
kind = "property"
node = "player_sprite"
property = "modulate"
interpolation = "linear"
update_mode = "continuous"
keyframes = [
  { time = 0.0, value = { color = [255, 255, 255, 255] } },
  { time = 0.5, value = { color = [255, 200, 200, 255] } },
]

[[clips.idle.tracks]]
kind = "bezier"
node = "player_sprite"
property = "position.y"
keyframes = [
  { time = 0.0, value = 0.0, in_handle = [-0.1, 0.0], out_handle = [0.1, -12.0], mode = "aligned" },
  { time = 0.5, value = -16.0, in_handle = [-0.15, 0.0], out_handle = [0.15, 0.0], mode = "auto" },
]

[[clips.idle.tracks]]
kind = "method"
node = "player"
keyframes = [
  { time = 0.25, method = "on_footstep", args = ["left", 1.0] },
]
"#;
        let lib = load_library(input).expect("load");
        let saved = save_library(&lib).expect("save");
        let reloaded = load_library(&saved).expect("reload");
        assert_eq!(lib, reloaded);
    }

    #[test]
    fn track_target_parses_and_formats_channels() {
        let t1 = TrackTarget::parse("sprite", "position.y");
        assert_eq!(t1.node, "sprite");
        assert_eq!(t1.property, "position");
        assert_eq!(t1.channel, Some(ScalarSubChannel::Y));
        assert_eq!(t1.property_path(), "position.y");

        let t2 = TrackTarget::parse("sprite", "modulate");
        assert_eq!(t2.property, "modulate");
        assert_eq!(t2.channel, None);
        assert_eq!(t2.property_path(), "modulate");

        for (suffix, expected) in [
            ("x", ScalarSubChannel::X),
            ("y", ScalarSubChannel::Y),
            ("r", ScalarSubChannel::R),
            ("g", ScalarSubChannel::G),
            ("b", ScalarSubChannel::B),
            ("a", ScalarSubChannel::A),
        ] {
            let t = TrackTarget::parse("n", &format!("prop.{suffix}"));
            assert_eq!(t.channel, Some(expected));
            assert_eq!(t.property_path(), format!("prop.{suffix}"));
        }
    }

    #[test]
    fn keyframes_are_sorted_by_time_on_load_and_save() {
        let input = r#"
format_version = 1

[clips.walk]
length = 1.0
loop_mode = "ping_pong"
fps = 24.0

[[clips.walk.tracks]]
kind = "property"
node = "n"
property = "position"
keyframes = [
  { time = 0.5, value = { vec2 = [10.0, 20.0] } },
  { time = 0.0, value = { vec2 = [0.0, 0.0] } },
]
"#;
        let lib = load_library(input).expect("load");
        let Track::Property { keyframes, .. } = &lib.clips["walk"].tracks[0] else {
            panic!("expected property track");
        };
        assert_eq!(keyframes[0].time, 0.0);
        assert_eq!(keyframes[1].time, 0.5);
    }

    #[test]
    fn unsupported_format_version_errors() {
        let input = "format_version = 99\n";
        let err = load_library(input).expect_err("should fail");
        assert!(matches!(err, AnimFormatError::UnsupportedFormatVersion(99)));
    }
}
