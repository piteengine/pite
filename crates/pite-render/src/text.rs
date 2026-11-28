// SPDX-License-Identifier: MIT OR Apache-2.0
//! Font loading and software rasterization into CPU/GPU pixel buffers.

use std::collections::HashMap;
use std::path::Path;

use ab_glyph::{Font, FontArc, PxScale};
use anyhow::{Context, Result};

/// Bundled default font bytes (Inter Regular).
pub const FONT_BYTES: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");

/// Rasterized text raster image buffer in RGBA8 format.
pub struct BakedText {
    /// Contiguous RGBA8 pixel bytes.
    pub rgba: Vec<u8>,
    /// Pixel width.
    pub w: u32,
    /// Pixel height.
    pub h: u32,
}

/// Font renderer and text rasterizer backed by `ab_glyph`.
pub struct TextAtlas {
    font: FontArc,
    custom_fonts: HashMap<String, Option<FontArc>>,
}

impl TextAtlas {
    /// Creates a text rasterizer initialized with the bundled Inter font.
    pub fn new() -> Result<Self> {
        let font =
            FontArc::try_from_vec(FONT_BYTES.to_vec()).context("cannot parse bundled font")?;
        Ok(Self {
            font,
            custom_fonts: HashMap::new(),
        })
    }

    /// Drops a cached custom font so the next frame reloads it from disk/VFS.
    pub fn invalidate_font(&mut self, path: &str) {
        self.custom_fonts.remove(path);
    }

    fn resolve_font(&mut self, font_path: Option<&str>) -> &FontArc {
        let Some(path) = font_path.filter(|s| !s.is_empty()) else {
            return &self.font;
        };
        if !self.custom_fonts.contains_key(path) {
            let loaded = pite_core::vfs::read_bytes(Path::new(path))
                .ok()
                .and_then(|bytes| FontArc::try_from_vec(bytes).ok());
            if loaded.is_none() {
                tracing::warn!(
                    font = path,
                    "cannot load custom font, falling back to bundled Inter"
                );
            }
            self.custom_fonts.insert(path.to_string(), loaded);
        }
        self.custom_fonts
            .get(path)
            .and_then(|opt| opt.as_ref())
            .unwrap_or(&self.font)
    }

    /// Checks if the loaded font contains a glyph for the given character.
    pub fn has_glyph(&self, ch: char) -> bool {
        let gid = self.font.glyph_id(ch);
        gid.0 != 0
    }

    /// Bakes a string into an RGBA8 pixel bitmap using the bundled Inter font.
    pub fn bake(&self, text: &str, px: f32, color: [u8; 4]) -> BakedText {
        Self::bake_with(&self.font, text, px, color)
    }

    /// Bakes a string into an RGBA8 pixel bitmap using `font_path` (or bundled Inter as fallback).
    pub fn bake_with_font(
        &mut self,
        text: &str,
        px: f32,
        color: [u8; 4],
        font_path: Option<&str>,
    ) -> BakedText {
        match font_path.filter(|s| !s.is_empty()) {
            Some(p) => self.bake_with_chain(text, px, color, &[p]),
            None => Self::bake_with_fonts(&[&self.font], text, px, color),
        }
    }

    /// Bakes a string using an ordered fallback chain of font paths, ending with bundled Inter.
    /// Each character selects the first font in the chain containing a non-zero glyph ID.
    pub fn bake_with_chain(
        &mut self,
        text: &str,
        px: f32,
        color: [u8; 4],
        chain: &[&str],
    ) -> BakedText {
        let mut loaded: Vec<FontArc> = Vec::with_capacity(chain.len() + 1);
        for &path in chain {
            if path.is_empty() {
                continue;
            }
            let font = self.resolve_font(Some(path)).clone();
            loaded.push(font);
        }
        loaded.push(self.font.clone());
        let refs: Vec<&FontArc> = loaded.iter().collect();
        Self::bake_with_fonts(&refs, text, px, color)
    }

    fn bake_with(font: &FontArc, text: &str, px: f32, color: [u8; 4]) -> BakedText {
        Self::bake_with_fonts(&[font], text, px, color)
    }

    fn bake_with_fonts(fonts: &[&FontArc], text: &str, px: f32, color: [u8; 4]) -> BakedText {
        let primary = fonts[0];
        let px = px.max(1.0);
        let scale = PxScale::from(px);
        let primary_units = primary.units_per_em().unwrap_or(2048.0);
        let ascent = primary.ascent_unscaled() * px / primary_units;
        let descent = primary.descent_unscaled().abs() * px / primary_units;
        let mut width = 0.0f32;
        let mut glyphs = Vec::new();
        for ch in text.chars() {
            let (chosen, gid) = fonts
                .iter()
                .find_map(|&f| {
                    let g = f.glyph_id(ch);
                    (g.0 != 0).then_some((f, g))
                })
                .unwrap_or((primary, primary.glyph_id(ch)));
            let units = chosen.units_per_em().unwrap_or(2048.0);
            let advance = chosen.h_advance_unscaled(gid) * px / units;
            glyphs.push((chosen, gid, width));
            width += advance;
        }
        let w = width.ceil().max(1.0) as u32;
        let h = (ascent + descent).ceil().max(1.0) as u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (chosen, gid, pen_x) in glyphs {
            let positioned = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, ascent));
            let Some(outlined) = chosen.outline_glyph(positioned) else {
                continue;
            };
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, v| {
                let x = (bounds.min.x as i32 + gx as i32).clamp(0, w as i32 - 1);
                let y = (bounds.min.y as i32 + gy as i32).clamp(0, h as i32 - 1);
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                let a = (v * color[3] as f32).round() as u8;
                rgba[i] = color[0];
                rgba[i + 1] = color[1];
                rgba[i + 2] = color[2];
                rgba[i + 3] = rgba[i + 3].max(a);
            });
        }
        BakedText { rgba, w, h }
    }
}

pub fn glyph_cache_key(text: &str, px: u32, color: [u8; 4]) -> String {
    glyph_cache_key_for_font(text, px, color, None)
}

pub fn glyph_cache_key_for_font(
    text: &str,
    px: u32,
    color: [u8; 4],
    font_path: Option<&str>,
) -> String {
    format!(
        "text\0{}\0{text}\0{px}\0{}\0{}\0{}\0{}",
        font_path.unwrap_or(""),
        color[0],
        color[1],
        color[2],
        color[3]
    )
}

pub fn lru_touch(order: &mut std::collections::VecDeque<String>, key: &str, cap: usize) {
    order.retain(|k| k != key);
    order.push_back(key.to_string());
    while order.len() > cap {
        order.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_font_parses_and_covers_latin() {
        let atlas = TextAtlas::new().unwrap();
        assert!(atlas.has_glyph('H'));
        assert!(atlas.has_glyph('3'));
        assert!(atlas.has_glyph(':'));
    }

    #[test]
    fn baked_text_has_ink() {
        let atlas = TextAtlas::new().unwrap();
        let baked = atlas.bake("HP: 3", 20.0, [255, 255, 255, 255]);
        assert!(baked.w > 10 && baked.h > 10);
        let inked = baked.rgba.chunks(4).filter(|px| px[3] > 0).count();
        assert!(inked > 20, "expected visible glyphs, got {inked}");
    }

    #[test]
    fn empty_text_bakes_fully_transparent() {
        let atlas = TextAtlas::new().unwrap();
        let baked = atlas.bake("", 20.0, [255, 255, 255, 255]);
        assert_eq!(baked.w, 1);
        assert!(baked.rgba.iter().all(|b| *b == 0));
    }

    #[test]
    fn custom_font_loads_and_missing_falls_back() {
        let dir = std::env::temp_dir().join(format!("pite-font-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let font_path = dir.join("custom.ttf");
        std::fs::write(&font_path, FONT_BYTES).unwrap();

        let mut atlas = TextAtlas::new().unwrap();
        let custom = atlas.bake_with_font(
            "HP",
            20.0,
            [255, 255, 255, 255],
            Some(font_path.to_str().unwrap()),
        );
        assert!(custom.w > 5 && custom.h > 5);

        let fallback = atlas.bake_with_font(
            "HP",
            20.0,
            [255, 255, 255, 255],
            Some(dir.join("missing.ttf").to_str().unwrap()),
        );
        assert_eq!(fallback.w, custom.w);

        let chained = atlas.bake_with_chain(
            "HP",
            20.0,
            [255, 255, 255, 255],
            &[
                dir.join("missing.ttf").to_str().unwrap(),
                font_path.to_str().unwrap(),
            ],
        );
        assert_eq!(chained.w, custom.w);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
