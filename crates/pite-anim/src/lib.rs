// SPDX-License-Identifier: MIT OR Apache-2.0
//! Data model for timeline animation libraries, clips, tracks, and keyframes.

pub mod eval;
pub mod format;
pub mod player;

use std::collections::BTreeMap;
use std::fmt;

use pite_core::PropValue;
use serde::{Deserialize, Serialize};

pub use eval::{blend_animated_values, eval_bezier_track, eval_property_track};
pub use format::{load_library, save_library, AnimFormatError};
pub use player::{AnimationPlayerState, MethodCall, PlayerEvent, PropUpdate, StepOutput};

pub const FORMAT_VERSION: u32 = 1;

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

impl AnimationLibrary {
    pub fn first_clip_name(&self) -> String {
        self.clips.keys().next().cloned().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimationClip {
    pub duration: f64,
    pub loop_mode: LoopMode,
    pub fps: f64,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    #[default]
    None,
    Loop,
    PingPong,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrackTarget {
    pub node: String,
    pub property: String,
    pub channel: Option<ScalarSubChannel>,
}

impl TrackTarget {
    pub fn parse(node: impl Into<String>, property_path: &str) -> Self {
        let (property, channel) = match property_path.rsplit_once('.') {
            Some((prop, suffix)) => match ScalarSubChannel::from_str(suffix) {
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

    pub fn property_path(&self) -> String {
        match self.channel {
            Some(ch) => format!("{}.{}", self.property, ch.as_str()),
            None => self.property.clone(),
        }
    }
}

impl fmt::Display for TrackTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.node, self.property_path())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarSubChannel {
    X,
    Y,
    R,
    G,
    B,
    A,
}

impl ScalarSubChannel {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Nearest,
    #[default]
    Linear,
    Cubic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    #[default]
    Continuous,
    Discrete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BezierHandleMode {
    #[default]
    Free,
    Aligned,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyKeyframe {
    pub time: f64,
    pub value: PropValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BezierKeyframe {
    pub time: f64,
    pub value: f64,
    pub in_handle: [f64; 2],
    pub out_handle: [f64; 2],
    #[serde(default)]
    pub mode: BezierHandleMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MethodKeyframe {
    pub time: f64,
    pub method: String,
    #[serde(default)]
    pub args: Vec<PropValue>,
}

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
