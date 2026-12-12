// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exposes tilemap cell queries and mutations on `ScriptHost` to scripts.

use super::{lock_or_recover, ScriptHost};

impl ScriptHost {
    pub fn get_tilemap_cell(
        &self,
        node_id: &str,
        layer: usize,
        col: i32,
        row: i32,
    ) -> Option<String> {
        let store = lock_or_recover(&self.tilemaps);
        let doc = store.docs.get(node_id)?;
        doc.get_cell(layer, col, row).map(|s| s.to_string())
    }

    pub fn set_tilemap_cell(&self, node_id: &str, layer: usize, col: i32, row: i32, frame: &str) {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            doc.set_cell(layer, col, row, frame);
            let chunk_col = col.div_euclid(16);
            let chunk_row = row.div_euclid(16);
            store
                .dirty_chunks
                .entry(node_id.to_string())
                .or_default()
                .insert((layer, chunk_col, chunk_row));
            *store.versions.entry(node_id.to_string()).or_default() += 1;
        }
    }

    pub fn erase_tilemap_cell(&self, node_id: &str, layer: usize, col: i32, row: i32) -> bool {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            let res = doc.erase_cell(layer, col, row);
            if res {
                let chunk_col = col.div_euclid(16);
                let chunk_row = row.div_euclid(16);
                store
                    .dirty_chunks
                    .entry(node_id.to_string())
                    .or_default()
                    .insert((layer, chunk_col, chunk_row));
                *store.versions.entry(node_id.to_string()).or_default() += 1;
            }
            res
        } else {
            false
        }
    }

    pub fn clear_tilemap(&self, node_id: &str, layer: Option<usize>) {
        let mut store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get_mut(node_id) {
            if let Some(l) = layer {
                doc.clear_layer(l);
            } else {
                for l in 0..doc.layers.len() {
                    doc.clear_layer(l);
                }
            }
            *store.versions.entry(node_id.to_string()).or_default() += 1;
            store.dirty_chunks.remove(node_id);
        }
    }

    pub fn get_tilemap_used_cells(&self, node_id: &str, layer: usize) -> Vec<(i32, i32)> {
        let store = lock_or_recover(&self.tilemaps);
        let Some(doc) = store.docs.get(node_id) else {
            return Vec::new();
        };
        doc.used_cells(layer)
    }

    pub fn get_tilemap_layers(&self, node_id: &str) -> Vec<String> {
        let store = lock_or_recover(&self.tilemaps);
        let Some(doc) = store.docs.get(node_id) else {
            return Vec::new();
        };
        doc.layers.iter().map(|l| l.name.clone()).collect()
    }

    pub fn get_tilemap_tile_size(&self, node_id: &str) -> (f64, f64) {
        let store = lock_or_recover(&self.tilemaps);
        if let Some(doc) = store.docs.get(node_id) {
            (doc.tile_size[0] as f64, doc.tile_size[1] as f64)
        } else {
            (16.0, 16.0)
        }
    }

    pub fn set_tilemap_doc(&self, node_id: &str, doc: pite_scene::TileMapDoc) {
        let mut store = lock_or_recover(&self.tilemaps);
        store.docs.insert(node_id.to_string(), doc);
        *store.versions.entry(node_id.to_string()).or_default() += 1;
        store.dirty_chunks.remove(node_id);
    }

    pub fn get_tilemap_doc(&self, node_id: &str) -> Option<pite_scene::TileMapDoc> {
        lock_or_recover(&self.tilemaps).docs.get(node_id).cloned()
    }

    pub fn get_tilemap_version(&self, node_id: &str) -> u64 {
        lock_or_recover(&self.tilemaps)
            .versions
            .get(node_id)
            .copied()
            .unwrap_or(0)
    }

    pub fn take_dirty_tile_chunks(
        &self,
        node_id: &str,
    ) -> Option<std::collections::HashSet<(usize, i32, i32)>> {
        lock_or_recover(&self.tilemaps).dirty_chunks.remove(node_id)
    }
}
