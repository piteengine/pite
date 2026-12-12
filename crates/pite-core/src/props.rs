// SPDX-License-Identifier: MIT OR Apache-2.0
//! Defines dynamic property values, typed accessors, colors, and property maps.

use std::{collections::HashMap, fmt};

use serde::{
    de::{self, MapAccess, Visitor},
    ser::SerializeMap,
    Deserialize, Deserializer, Serialize, Serializer,
};

/// An 8-bit per channel sRGB color with straight (unmultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const BLACK: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const TRANSPARENT: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (case-insensitive, `#` optional).
    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#').unwrap_or(s);
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        let nibble = |i: usize| u8::from_str_radix(hex.get(i..i + 1)?, 16).ok();
        match hex.len() {
            3 => Some(Self::new(
                nibble(0)? * 17,
                nibble(1)? * 17,
                nibble(2)? * 17,
                255,
            )),
            6 => Some(Self::new(byte(0)?, byte(2)?, byte(4)?, 255)),
            8 => Some(Self::new(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    /// Formats as lowercase `#rrggbbaa`.
    pub fn to_hex(self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "#{:02x}{:02x}{:02x}{:02x}",
            self.r, self.g, self.b, self.a
        )
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

impl From<[u8; 4]> for Color {
    fn from(v: [u8; 4]) -> Self {
        Self {
            r: v[0],
            g: v[1],
            b: v[2],
            a: v[3],
        }
    }
}

impl From<Color> for [u8; 4] {
    fn from(c: Color) -> Self {
        [c.r, c.g, c.b, c.a]
    }
}

/// Dynamically-typed property values supported by the engine's scene and node model.
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    /// String text value.
    Str(String),
    /// Floating-point number.
    Num(f64),
    /// Signed integer value.
    Int(i64),
    /// Boolean flag.
    Bool(bool),
    /// 2D vector coordinate pair `(x, y)`.
    Vec2(f64, f64),
    /// RGBA color represented as 8-bit channels `(r, g, b, a)`.
    Color(u8, u8, u8, u8),
}

impl PropValue {
    /// Returns the value as a string slice if this is [`PropValue::Str`].
    pub fn as_str(&self) -> Option<&str> {
        match self {
            PropValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the value as `f64`, coercing [`PropValue::Int`] to `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            PropValue::Num(n) => Some(*n),
            PropValue::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    /// Returns the value as `i64`, truncating [`PropValue::Num`] to `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            PropValue::Int(i) => Some(*i),
            PropValue::Num(n) => Some(*n as i64),
            _ => None,
        }
    }

    /// Returns the value as `bool` if this is [`PropValue::Bool`].
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            PropValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Returns the value as `(x, y)` if this is [`PropValue::Vec2`].
    pub fn as_vec2(&self) -> Option<(f64, f64)> {
        match self {
            PropValue::Vec2(x, y) => Some((*x, *y)),
            _ => None,
        }
    }

    /// Returns the value as [`Color`] if this is a [`PropValue::Color`] variant.
    pub fn as_color(&self) -> Option<Color> {
        match self {
            PropValue::Color(r, g, b, a) => Some(Color::new(*r, *g, *b, *a)),
            _ => None,
        }
    }

    /// Returns the canonical type name string (e.g. `"string"`, `"vec2"`), used in diagnostics.
    pub const fn type_name(&self) -> &'static str {
        match self {
            PropValue::Str(_) => "string",
            PropValue::Num(_) => "number",
            PropValue::Int(_) => "int",
            PropValue::Bool(_) => "bool",
            PropValue::Vec2(_, _) => "vec2",
            PropValue::Color(_, _, _, _) => "color",
        }
    }
}

impl Serialize for PropValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Str(s) => serializer.serialize_str(s),
            Self::Num(n) => serializer.serialize_f64(*n),
            Self::Int(i) => serializer.serialize_i64(*i),
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Vec2(x, y) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("vec2", &[*x, *y])?;
                map.end()
            }
            Self::Color(r, g, b, a) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("color", &[*r, *g, *b, *a])?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for PropValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PropValueVisitor;

        impl<'de> Visitor<'de> for PropValueVisitor {
            type Value = PropValue;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string, number, boolean, or { vec2 = [x, y] } / { color = [r, g, b, a] } table")
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(PropValue::Bool(v))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(PropValue::Int(v))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                i64::try_from(v)
                    .map(PropValue::Int)
                    .map_err(|_| E::custom(format!("integer {v} out of i64 range")))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(PropValue::Num(v))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(PropValue::Str(v.to_string()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(PropValue::Str(v))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let Some(key) = map.next_key::<String>()? else {
                    return Err(de::Error::custom(
                        "expected a { vec2 = ... } or { color = ... } table",
                    ));
                };
                let value = match key.as_str() {
                    "vec2" => {
                        let [x, y]: [f64; 2] = map.next_value()?;
                        PropValue::Vec2(x, y)
                    }
                    "color" => {
                        let [r, g, b, a]: [u8; 4] = map.next_value()?;
                        PropValue::Color(r, g, b, a)
                    }
                    other => {
                        return Err(de::Error::unknown_field(other, &["vec2", "color"]));
                    }
                };
                if let Some(extra) = map.next_key::<String>()? {
                    return Err(de::Error::custom(format!(
                        "unexpected extra field '{extra}' in PropValue table"
                    )));
                }
                Ok(value)
            }
        }

        deserializer.deserialize_any(PropValueVisitor)
    }
}

/// Supported type declarations permitted in manifest `[props]` tables.
pub const CUSTOM_PROP_TYPES: &[&str] = &["string", "int", "number", "bool", "vec2", "color"];

/// Key-value property map associated with a [`Node`](crate::Node).
///
/// Unrecognized property keys are safely preserved during deserialization and serialization.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props(pub HashMap<String, PropValue>);

impl Props {
    /// Retrieves a reference to a property value by key.
    pub fn get(&self, key: &str) -> Option<&PropValue> {
        self.0.get(key)
    }

    /// Retrieves a string property value by key.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(PropValue::as_str)
    }

    /// Retrieves a numeric property value as `f64` (coercing `Int` to `f64`).
    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(PropValue::as_f64)
    }

    /// Retrieves an integer property value as `i64` (truncating `Num` to `i64`).
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(PropValue::as_i64)
    }

    /// Retrieves a boolean property value by key.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(PropValue::as_bool)
    }

    /// Retrieves a 2D vector property value by key.
    pub fn get_vec2(&self, key: &str) -> Option<(f64, f64)> {
        self.get(key).and_then(PropValue::as_vec2)
    }

    /// Retrieves a color property value by key.
    pub fn get_color(&self, key: &str) -> Option<Color> {
        self.get(key).and_then(PropValue::as_color)
    }

    /// Inserts or updates a property value by key.
    pub fn insert(&mut self, key: impl Into<String>, value: PropValue) {
        self.0.insert(key.into(), value);
    }
}
