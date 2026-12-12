// SPDX-License-Identifier: MIT OR Apache-2.0
//! Formats and parses hex colors for scene files.

use pite_core::Color;

/// Accepts `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (case-insensitive, `#` optional).
pub fn parse_hex_color(raw: &str) -> Option<Color> {
    Color::from_hex(raw)
}

/// Formats as lowercase `#rrggbbaa`.
pub fn format_hex_color(color: Color) -> String {
    color.to_hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        assert_eq!(parse_hex_color("#ff0000"), Some(Color::rgb(255, 0, 0)));
        assert_eq!(parse_hex_color("#f00"), Some(Color::rgb(255, 0, 0)));
        assert_eq!(parse_hex_color("#00000000"), Some(Color::TRANSPARENT));
        assert_eq!(parse_hex_color("junk"), None);
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(format_hex_color(Color::rgb(255, 0, 0)), "#ff0000ff");
        assert_eq!(format_hex_color(Color::TRANSPARENT), "#00000000");
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(parse_hex_color("#FF00AA"), Some(Color::rgb(255, 0, 170)));
        assert_eq!(parse_hex_color("#ff00aa"), Some(Color::rgb(255, 0, 170)));
    }
}
