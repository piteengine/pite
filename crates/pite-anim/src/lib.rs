// SPDX-License-Identifier: MIT OR Apache-2.0

pub mod eval;
pub mod format;
pub mod player;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use eval::{blend_anim_values, eval_bezier_track, eval_property_track};
pub use format::{load_library, save_library, AnimFormatError};
pub use player::{AnimationPlayerState, MethodCall, PlayerEvent, PropUpdate, StepOutput};

/// Current `.ptanim` format version.
pub const FORMAT_VERSION: u32 = 1;

/// A typed value stored in animation keyframes and method arguments.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimValue {
    Str(String),
    Num(f64),
    Int(i64),
    Bool(bool),
    Vec2(f64, f64),
    Color(u8, u8, u8, u8),
}

/// A collection of named animation clips loaded from a `.ptanim` file.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationLibrary {
    pub format_version: u32,
    pub clips: BTreeMap<String, AnimationClip>,
}

impl Default for AnimationLibrary {
    fn default() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            clips: BTreeMap::new(),
        }
    }
}

/// A single animation clip containing tracks over a fixed duration.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClip {
    pub length: f64,
    pub loop_mode: LoopMode,
    pub fps: f64,
    pub tracks: Vec<Track>,
}

/// Playback looping behavior for an [`AnimationClip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    #[default]
    None,
    Loop,
    PingPong,
}

/// Identifies a node property (and optional scalar sub-channel) targeted by a track.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrackTarget {
    pub node: String,
    pub property: String,
    pub channel: Option<ScalarChannel>,
}

impl TrackTarget {
    /// Parses a node name and property path (such as `"position.y"`) into a [`TrackTarget`].
    pub fn parse(node: impl Into<String>, property_path: &str) -> Self {
        let (property, channel) = match property_path.rsplit_once('.') {
            Some((prop, suffix)) => match ScalarChannel::from_str(suffix) {
                Some(ch) => (prop.to_string(), Some(ch)),
                None => (property_path.to_string(), None),
            },
            None => (property_path.to_string(), None),
        };
        Self {
            node: node.into(),
            property,
            channel,
        }
    }

    /// Formats the property and optional channel back into a dotted path (e.g. `"position.y"`).
    pub fn property_path(&self) -> String {
        match self.channel {
            Some(ch) => format!("{}.{}", self.property, ch.as_str()),
            None => self.property.clone(),
        }
    }
}

impl fmt::Display for TrackTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.channel {
            Some(ch) => write!(f, "{}:{}.{}", self.node, self.property, ch.as_str()),
            None => write!(f, "{}:{}", self.node, self.property),
        }
    }
}

/// Scalar sub-channel of a vector or color property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarChannel {
    X,
    Y,
    R,
    G,
    B,
    A,
}

impl ScalarChannel {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "x" => Some(Self::X),
            "y" => Some(Self::Y),
            "r" => Some(Self::R),
            "g" => Some(Self::G),
            "b" => Some(Self::B),
            "a" => Some(Self::A),
            _ => None,
        }
    }

    /// Returns the lowercase channel suffix string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::R => "r",
            Self::G => "g",
            Self::B => "b",
            Self::A => "a",
        }
    }
}

/// Keyframe interpolation mode for property tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Nearest,
    #[default]
    Linear,
    Cubic,
}

/// Property track sampling behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    #[default]
    Continuous,
    Discrete,
}

/// Tangent handle constraint mode for a [`BezierKeyframe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BezierHandleMode {
    #[default]
    Free,
    Aligned,
    Auto,
}

/// A single keyframe on a property track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyKeyframe {
    pub time: f64,
    pub value: AnimValue,
}

/// A single keyframe on a scalar bezier curve track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BezierKeyframe {
    pub time: f64,
    pub value: f64,
    pub in_handle: [f64; 2],
    pub out_handle: [f64; 2],
    #[serde(default)]
    pub mode: BezierHandleMode,
}

/// A single keyframe on a method call track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodKeyframe {
    pub time: f64,
    pub method: String,
    #[serde(default)]
    pub args: Vec<AnimValue>,
}

/// A track within an [`AnimationClip`].
#[derive(Debug, Clone, PartialEq)]
pub enum Track {
    Property {
        target: TrackTarget,
        interpolation: Interpolation,
        update_mode: UpdateMode,
        keyframes: Vec<PropertyKeyframe>,
    },
    Bezier {
        target: TrackTarget,
        keyframes: Vec<BezierKeyframe>,
    },
    Method {
        node: String,
        keyframes: Vec<MethodKeyframe>,
    },
}
