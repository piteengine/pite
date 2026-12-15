// SPDX-License-Identifier: MIT OR Apache-2.0
//! UTF-8 text-buffer offset and identifier-range helpers.

use std::ops::Range;

pub(super) fn byte_offset_of_char(text: &str, char_offset: usize) -> usize {
    text.char_indices()
        .map(|(b, _)| b)
        .nth(char_offset)
        .unwrap_or(text.len())
}

pub(super) fn line_start_byte(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut seen = 1usize;
    for (b, c) in text.char_indices() {
        if c == '\n' {
            seen += 1;
            if seen >= line {
                return b + 1;
            }
        }
    }
    text.len()
}

pub(super) fn word_start_before(text: &str, byte_offset: usize) -> usize {
    let mut start = byte_offset.min(text.len());
    while start > 0 {
        match text[..start].chars().next_back() {
            Some(c) if c.is_alphanumeric() || c == '_' => start -= c.len_utf8(),
            _ => break,
        }
    }
    start
}

pub(super) fn word_end_after(text: &str, byte_offset: usize) -> usize {
    let mut end = byte_offset.min(text.len());
    for c in text[end..].chars() {
        if c.is_alphanumeric() || c == '_' {
            end += c.len_utf8();
        } else {
            break;
        }
    }
    end
}

pub(super) fn word_byte_range(text: &str, byte_offset: usize) -> Range<usize> {
    word_start_before(text, byte_offset)..word_end_after(text, byte_offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_and_word_offsets_map_utf8_boundaries() {
        let text = "ab\ncλd\n";
        assert_eq!(byte_offset_of_char(text, 0), 0);
        assert_eq!(byte_offset_of_char(text, 4), 4);
        assert_eq!(word_start_before("self.position", 13), 5);
        assert_eq!(word_start_before("self.position", 4), 0);
        assert_eq!(word_start_before("x = 1", 4), 4);
        assert_eq!(word_start_before("x = 1", 5), 4);
        assert_eq!(word_end_after("self.position", 5), 13);
        assert_eq!(word_end_after("self.position", 0), 4);
        assert_eq!(word_end_after("x = 1", 4), 5);
        assert_eq!(word_end_after("x = 1", 5), 5);
        assert_eq!(word_byte_range("self.position", 8), 5..13);
    }

    #[test]
    fn line_starts_land() {
        let text = "a\nbb\n\nc";
        assert_eq!(line_start_byte(text, 0), 0);
        assert_eq!(line_start_byte(text, 1), 0);
        assert_eq!(line_start_byte(text, 2), 2);
        assert_eq!(line_start_byte(text, 3), 5);
        assert_eq!(line_start_byte(text, 4), 6);
        assert_eq!(line_start_byte(text, 99), text.len());
    }
}
