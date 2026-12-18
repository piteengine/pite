// SPDX-License-Identifier: MIT OR Apache-2.0
//! Models, serializes, and converts coordinates for `.ptmap` tilemap documents.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Result, SceneError};

fn default_true() -> bool {
    true
}

fn default_one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileCell(pub i32, pub i32, pub String);

impl TileCell {
    pub fn new(col: i32, row: i32, frame: impl Into<String>) -> Self {
        Self(col, row, frame.into())
    }

    pub fn col(&self) -> i32 {
        self.0
    }

    pub fn row(&self) -> i32 {
        self.1
    }

    pub fn frame(&self) -> &str {
        &self.2
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileMapLayer {
    pub name: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub collision_enabled: bool,
    #[serde(default = "default_one")]
    pub collision_layer: u32,
    #[serde(default = "default_one")]
    pub collision_mask: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid_frames: Option<Vec<String>>,
    #[serde(default)]
    pub tiles: Vec<TileCell>,
}

impl TileMapLayer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            collision_enabled: false,
            collision_layer: 1,
            collision_mask: 1,
            solid_frames: None,
            tiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileMapDoc {
    pub atlas: String,
    pub tile_size: [u32; 2],
    #[serde(default, rename = "layer")]
    pub layers: Vec<TileMapLayer>,
}

impl TileMapDoc {
    pub fn new(atlas: impl Into<String>, tile_w: u32, tile_h: u32) -> Self {
        Self {
            atlas: atlas.into(),
            tile_size: [tile_w, tile_h],
            layers: Vec::new(),
        }
    }

    pub fn layer(&self, idx: usize) -> Option<&TileMapLayer> {
        self.layers.get(idx)
    }

    pub fn layer_mut(&mut self, idx: usize) -> Option<&mut TileMapLayer> {
        self.layers.get_mut(idx)
    }

    pub fn layer_names(&self) -> Vec<&str> {
        self.layers.iter().map(|l| l.name.as_str()).collect()
    }

    pub fn get_cell(&self, layer_idx: usize, col: i32, row: i32) -> Option<&str> {
        let layer = self.layers.get(layer_idx)?;
        layer
            .tiles
            .iter()
            .find(|t| t.0 == col && t.1 == row)
            .map(|t| t.2.as_str())
    }

    pub fn set_cell(&mut self, layer_idx: usize, col: i32, row: i32, frame: impl Into<String>) {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            let frame = frame.into();
            if let Some(cell) = layer.tiles.iter_mut().find(|t| t.0 == col && t.1 == row) {
                cell.2 = frame;
            } else {
                layer.tiles.push(TileCell(col, row, frame));
            }
        }
    }

    pub fn erase_cell(&mut self, layer_idx: usize, col: i32, row: i32) -> bool {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            if let Some(pos) = layer.tiles.iter().position(|t| t.0 == col && t.1 == row) {
                layer.tiles.remove(pos);
                return true;
            }
        }
        false
    }

    pub fn clear_layer(&mut self, layer_idx: usize) {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            layer.tiles.clear();
        }
    }

    pub fn used_cells(&self, layer_idx: usize) -> Vec<(i32, i32)> {
        let Some(layer) = self.layers.get(layer_idx) else {
            return Vec::new();
        };
        layer.tiles.iter().map(|t| (t.0, t.1)).collect()
    }

    /// Empty when collision is disabled; filters by `solid_frames` when set.
    pub fn solid_cells(&self, layer_idx: usize) -> Vec<(i32, i32)> {
        let Some(layer) = self.layers.get(layer_idx) else {
            return Vec::new();
        };
        if !layer.collision_enabled {
            return Vec::new();
        }
        match &layer.solid_frames {
            Some(solids) => {
                let solid_set: HashSet<&str> = solids.iter().map(String::as_str).collect();
                layer
                    .tiles
                    .iter()
                    .filter(|t| solid_set.contains(t.2.as_str()))
                    .map(|t| (t.0, t.1))
                    .collect()
            }
            None => layer.tiles.iter().map(|t| (t.0, t.1)).collect(),
        }
    }
}

fn effective_tile_size(tile_size: (f64, f64)) -> (f64, f64) {
    (
        if tile_size.0 <= 0.0 {
            16.0
        } else {
            tile_size.0
        },
        if tile_size.1 <= 0.0 {
            16.0
        } else {
            tile_size.1
        },
    )
}

pub fn world_to_map(world: (f64, f64), origin: (f64, f64), tile_size: (f64, f64)) -> (i32, i32) {
    let (w, h) = effective_tile_size(tile_size);
    let col = ((world.0 - origin.0) / w).floor() as i32;
    let row = ((world.1 - origin.1) / h).floor() as i32;
    (col, row)
}

pub fn map_to_world(cell: (i32, i32), origin: (f64, f64), tile_size: (f64, f64)) -> (f64, f64) {
    let (w, h) = effective_tile_size(tile_size);
    (
        origin.0 + (cell.0 as f64 + 0.5) * w,
        origin.1 + (cell.1 as f64 + 0.5) * h,
    )
}

pub fn parse_tilemap_str(text: &str) -> Result<TileMapDoc> {
    toml::from_str(text).map_err(SceneError::InvalidTilemapToml)
}

pub fn load_tilemap(path: &Path) -> Result<TileMapDoc> {
    let text = std::fs::read_to_string(path).map_err(|source| SceneError::TilemapIo {
        op: "read",
        path: path.to_path_buf(),
        source,
    })?;
    parse_tilemap_str(&text).map_err(|err| match err {
        SceneError::InvalidTilemapToml(source) => SceneError::ParseTilemap {
            path: path.to_path_buf(),
            source,
        },
        other => other,
    })
}

/// Format a [`TileMapDoc`] as deterministic TOML with row-major sorted tiles (one per line).
pub fn serialize_tilemap(doc: &TileMapDoc) -> Result<String> {
    use std::fmt::Write as _;

    let mut out = String::new();
    let atlas_val = toml::Value::String(doc.atlas.clone()).to_string();
    let _ = writeln!(out, "atlas = {atlas_val}");
    let _ = writeln!(
        out,
        "tile_size = [{}, {}]",
        doc.tile_size[0], doc.tile_size[1]
    );

    for layer in &doc.layers {
        let _ = writeln!(out);
        let _ = writeln!(out, "[[layer]]");
        let name_val = toml::Value::String(layer.name.clone()).to_string();
        let _ = writeln!(out, "name = {name_val}");
        let _ = writeln!(out, "visible = {}", layer.visible);
        let _ = writeln!(out, "collision_enabled = {}", layer.collision_enabled);
        let _ = writeln!(out, "collision_layer = {}", layer.collision_layer);
        let _ = writeln!(out, "collision_mask = {}", layer.collision_mask);
        if let Some(frames) = &layer.solid_frames {
            let items: Vec<String> = frames
                .iter()
                .map(|f| toml::Value::String(f.clone()).to_string())
                .collect();
            let _ = writeln!(out, "solid_frames = [{}]", items.join(", "));
        }
        if layer.tiles.is_empty() {
            let _ = writeln!(out, "tiles = []");
        } else {
            let mut sorted = layer.tiles.clone();
            sorted.sort_by(|a, b| (a.1, a.0, &a.2).cmp(&(b.1, b.0, &b.2)));
            let _ = writeln!(out, "tiles = [");
            for cell in &sorted {
                let frame_val = toml::Value::String(cell.2.clone()).to_string();
                let _ = writeln!(out, "    [{}, {}, {frame_val}],", cell.0, cell.1);
            }
            let _ = writeln!(out, "]");
        }
    }

    Ok(out)
}

pub fn save_tilemap(path: &Path, doc: &TileMapDoc) -> Result<()> {
    let text = serialize_tilemap(doc)?;
    std::fs::write(path, text).map_err(|source| SceneError::TilemapIo {
        op: "write",
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_tilemap_toml() {
        let toml_src = r#"atlas = "res://assets/tileset.ptatlas"
tile_size = [16, 16]

[[layer]]
name = "ground"
visible = true
collision_enabled = false
collision_layer = 1
collision_mask = 1
tiles = [
  [0, 0, "grass"],
  [1, 0, "grass"],
  [2, 0, "path"],
]

[[layer]]
name = "walls"
visible = true
collision_enabled = true
collision_layer = 2
collision_mask = 1
solid_frames = ["wall_brick"]
tiles = [
  [0, 1, "wall_brick"],
  [1, 1, "wall_window"],
]
"#;
        let doc = parse_tilemap_str(toml_src).unwrap();
        assert_eq!(doc.atlas, "res://assets/tileset.ptatlas");
        assert_eq!(doc.tile_size, [16, 16]);
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.get_cell(0, 0, 0), Some("grass"));
        assert_eq!(doc.get_cell(0, 2, 0), Some("path"));
        assert_eq!(doc.get_cell(0, 3, 0), None);

        let solids = doc.solid_cells(1);
        assert_eq!(solids, vec![(0, 1)]);

        let serialized = toml::to_string(&doc).unwrap();
        let doc2 = parse_tilemap_str(&serialized).unwrap();
        assert_eq!(doc, doc2);
    }

    #[test]
    fn coordinate_conversion() {
        let origin = (100.0, 200.0);
        let size = (16.0, 16.0);

        let cell = (2, 3);
        let world = map_to_world(cell, origin, size);
        assert_eq!(world, (100.0 + 2.5 * 16.0, 200.0 + 3.5 * 16.0));

        let back_cell = world_to_map(world, origin, size);
        assert_eq!(back_cell, cell);

        let neg_cell = (-3, -5);
        let neg_world = map_to_world(neg_cell, origin, size);
        let back_neg = world_to_map(neg_world, origin, size);
        assert_eq!(back_neg, neg_cell);
    }

    #[test]
    fn mutations() {
        let mut doc = TileMapDoc::new("res://tiles.ptatlas", 16, 16);
        doc.layers.push(TileMapLayer::new("main"));
        assert_eq!(doc.get_cell(0, 0, 0), None);

        doc.set_cell(0, 0, 0, "stone");
        assert_eq!(doc.get_cell(0, 0, 0), Some("stone"));

        doc.set_cell(0, 0, 0, "wood");
        assert_eq!(doc.get_cell(0, 0, 0), Some("wood"));

        assert!(doc.erase_cell(0, 0, 0));
        assert_eq!(doc.get_cell(0, 0, 0), None);
        assert!(!doc.erase_cell(0, 0, 0));
    }

    #[test]
    fn save_sorts_row_major_one_tile_per_line() {
        let mut doc = TileMapDoc::new("res://tiles.ptatlas", 32, 32);
        doc.layers.push(TileMapLayer::new("floor"));
        doc.set_cell(0, 2, 1, "stone");
        doc.set_cell(0, 0, 1, "stone");
        doc.set_cell(0, 1, 0, "stone");

        let text = serialize_tilemap(&doc).unwrap();
        assert!(
            text.contains("tiles = [\n    [1, 0, \"stone\"],\n    [0, 1, \"stone\"],\n    [2, 1, \"stone\"],\n]"),
            "unexpected serialized tilemap:\n{text}"
        );
        let reparsed = parse_tilemap_str(&text).unwrap();
        assert_eq!(reparsed.get_cell(0, 1, 0), Some("stone"));
        assert_eq!(reparsed.get_cell(0, 0, 1), Some("stone"));
        assert_eq!(reparsed.get_cell(0, 2, 1), Some("stone"));
    }
}
