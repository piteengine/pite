// SPDX-License-Identifier: MIT OR Apache-2.0
//! Font loading and software rasterization into CPU/GPU pixel buffers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use fontdue::{Font, FontSettings};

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

/// Font renderer and text rasterizer backed by `fontdue`.
pub struct TextAtlas {
    font: Arc<Font>,
    custom_fonts: HashMap<String, Option<Arc<Font>>>,
}

impl TextAtlas {
    /// Creates a text rasterizer initialized with the bundled Inter font.
    pub fn new() -> Result<Self> {
        let font = Font::from_bytes(FONT_BYTES, FontSettings::default())
            .map(Arc::new)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .context("cannot parse bundled font")?;
        Ok(Self {
            font,
            custom_fonts: HashMap::new(),
        })
    }

    /// Drops a cached custom font so the next frame reloads it from disk/VFS.
    pub fn invalidate_font(&mut self, path: &str) {
        self.custom_fonts.remove(path);
    }

    fn resolve_font(&mut self, font_path: Option<&str>) -> &Arc<Font> {
        let Some(path) = font_path.filter(|s| !s.is_empty()) else {
            return &self.font;
        };
        if !self.custom_fonts.contains_key(path) {
            let loaded = pite_core::vfs::read_bytes(Path::new(path))
                .ok()
                .and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok())
                .map(Arc::new);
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
        self.font.lookup_glyph_index(ch) != 0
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
        let mut loaded: Vec<Arc<Font>> = Vec::with_capacity(chain.len() + 1);
        for &path in chain {
            if path.is_empty() {
                continue;
            }
            let font = self.resolve_font(Some(path)).clone();
            loaded.push(font);
        }
        loaded.push(self.font.clone());
        let refs: Vec<&Font> = loaded.iter().map(Arc::as_ref).collect();
        Self::bake_with_fonts(&refs, text, px, color)
    }

    fn bake_with(font: &Font, text: &str, px: f32, color: [u8; 4]) -> BakedText {
        Self::bake_with_fonts(&[font], text, px, color)
    }

    fn bake_with_fonts(fonts: &[&Font], text: &str, px: f32, color: [u8; 4]) -> BakedText {
        let primary = fonts[0];
        let px = px.max(1.0);
        let line = primary.horizontal_line_metrics(px);
        let ascent = line.map(|m| m.ascent).unwrap_or(px);
        let descent = line.map(|m| m.descent.abs()).unwrap_or(0.0);
        let mut width = 0.0f32;
        let mut glyphs = Vec::new();
        for ch in text.chars() {
            let (chosen, gid) = fonts
                .iter()
                .find_map(|&f| {
                    let g = f.lookup_glyph_index(ch);
                    (g != 0).then_some((f, g))
                })
                .unwrap_or((primary, primary.lookup_glyph_index(ch)));
            let (metrics, bitmap) = chosen.rasterize_indexed(gid, px);
            let advance = metrics.advance_width;
            glyphs.push((metrics, bitmap, width));
            width += advance;
        }
        let w = width.ceil().max(1.0) as u32;
        let h = (ascent + descent).ceil().max(1.0) as u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let baseline_y = ascent.round() as i32;
        for (metrics, bitmap, pen_x) in glyphs {
            let base_x = pen_x.round() as i32 + metrics.xmin;
            let base_y = baseline_y - metrics.ymin - metrics.height as i32;
            for gy in 0..metrics.height {
                for gx in 0..metrics.width {
                    let cov = bitmap[gy * metrics.width + gx];
                    if cov == 0 {
                        continue;
                    }
                    let x = (base_x + gx as i32).clamp(0, w as i32 - 1) as u32;
                    let y = (base_y + gy as i32).clamp(0, h as i32 - 1) as u32;
                    let i = ((y * w + x) * 4) as usize;
                    let a = ((cov as u16 * color[3] as u16 + 127) / 255) as u8;
                    rgba[i] = color[0];
                    rgba[i + 1] = color[1];
                    rgba[i + 2] = color[2];
                    rgba[i + 3] = rgba[i + 3].max(a);
                }
            }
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
