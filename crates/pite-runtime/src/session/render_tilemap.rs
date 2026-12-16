// SPDX-License-Identifier: MIT OR Apache-2.0
//! TileMap2D baking, chunk culling, and shared atlas-cache lookup for `GameSession`.

use std::path::Path;

use anyhow::Result;
use pite_render::atlas::Atlas;
use pite_render::Renderer2D;

use super::tilemap_cache::{BakedChunk, BakedTileMap, CHUNK_SIZE};
use super::GameSession;

impl GameSession {
    pub(super) fn cached_atlas(&mut self, node_id: &str, sidecar: &Path) -> Option<&Atlas> {
        match self.atlas_cache.entry(sidecar.to_path_buf()) {
            std::collections::hash_map::Entry::Occupied(e) => Some(&*e.into_mut()),
            std::collections::hash_map::Entry::Vacant(e) => {
                match pite_render::atlas::load_atlas(sidecar) {
                    Ok(a) => Some(&*e.insert(a)),
                    Err(err) => {
                        tracing::error!(
                            node = %node_id,
                            "cannot load atlas {}: {err:#}",
                            sidecar.display()
                        );
                        None
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_tilemap(
        &mut self,
        r: &mut dyn Renderer2D,
        id: &str,
        pos: (f64, f64),
        use_texture_normal: bool,
        z_index: i32,
        y_sort: bool,
        cam: (f64, f64),
    ) -> Result<()> {
        let current_version = self.host.get_tilemap_version(id);
        let needs_bake = self
            .tilemap_cache
            .get(id)
            .is_none_or(|b| b.version != current_version);

        if needs_bake {
            self.ensure_baked_tilemap(id, current_version);
        }

        let Some(baked) = self.tilemap_cache.get(id) else {
            return Ok(());
        };
        if baked.tile_size[0] == 0 || baked.tile_size[1] == 0 {
            return Ok(());
        }
        let normal_texture =
            super::render::resolve_normal_for_path(Path::new(&baked.sheet_str), use_texture_normal);

        let tile_w = baked.tile_size[0] as f64;
        let tile_h = baked.tile_size[1] as f64;
        let chunk_w = tile_w * CHUNK_SIZE as f64;
        let chunk_h = tile_h * CHUNK_SIZE as f64;
        let zoom = self.effective_zoom();
        let half_w = (self.viewport.0 as f64 / 2.0) / zoom;
        let half_h = (self.viewport.1 as f64 / 2.0) / zoom;

        let min_chunk_col = (((cam.0 - half_w) - pos.0) / chunk_w).floor() as i32 - 1;
        let max_chunk_col = (((cam.0 + half_w) - pos.0) / chunk_w).ceil() as i32 + 1;
        let min_chunk_row = (((cam.1 - half_h) - pos.1) / chunk_h).floor() as i32 - 1;
        let max_chunk_row = (((cam.1 + half_h) - pos.1) / chunk_h).ceil() as i32 + 1;

        let view_chunk_count = (max_chunk_col - min_chunk_col + 1).max(0) as usize
            * (max_chunk_row - min_chunk_row + 1).max(0) as usize;

        for (layer_idx, layer) in baked.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let layer_z = z_index + layer_idx as i32;
            if view_chunk_count < layer.chunks.len() {
                for chunk_row in min_chunk_row..=max_chunk_row {
                    for chunk_col in min_chunk_col..=max_chunk_col {
                        if let Some(chunk) = layer.chunks.get(&(chunk_col, chunk_row)) {
                            draw_chunk_tiles(
                                r,
                                &baked.sheet_str,
                                normal_texture.as_deref(),
                                chunk,
                                (tile_w, tile_h),
                                pos,
                                layer_z,
                                y_sort,
                            )?;
                        }
                    }
                }
            } else {
                for (&(chunk_col, chunk_row), chunk) in &layer.chunks {
                    if chunk_col >= min_chunk_col
                        && chunk_col <= max_chunk_col
                        && chunk_row >= min_chunk_row
                        && chunk_row <= max_chunk_row
                    {
                        draw_chunk_tiles(
                            r,
                            &baked.sheet_str,
                            normal_texture.as_deref(),
                            chunk,
                            (tile_w, tile_h),
                            pos,
                            layer_z,
                            y_sort,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn ensure_baked_tilemap(&mut self, id: &str, current_version: u64) {
        let Some(doc) = self.host.get_tilemap_doc(id) else {
            self.tilemap_cache.remove(id);
            return;
        };
        let sidecar = self.resolve_path(&doc.atlas);
        let sheet_str = pite_render::atlas::sheet_for_sidecar(&sidecar)
            .to_string_lossy()
            .into_owned();

        // Populate atlas_cache before taking a mutable borrow on tilemap_cache.
        let has_atlas = self.cached_atlas(id, &sidecar).is_some();
        let atlas_obj = has_atlas.then(|| &self.atlas_cache[&sidecar]);

        let dirty_chunks = self.host.take_dirty_tile_chunks(id);
        if let (Some(b), Some(dirty)) = (self.tilemap_cache.get_mut(id), dirty_chunks) {
            if b.atlas_path == doc.atlas
                && b.tile_size == doc.tile_size
                && b.layers.len() == doc.layers.len()
            {
                for (layer_idx, chunk_col, chunk_row) in dirty {
                    b.rebake_chunk(&doc, layer_idx, chunk_col, chunk_row, atlas_obj);
                }
                b.version = current_version;
                return;
            }
        }
        let baked = BakedTileMap::bake(&doc, sheet_str, current_version, atlas_obj);
        self.tilemap_cache.insert(id.to_string(), baked);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chunk_tiles(
    r: &mut dyn Renderer2D,
    sheet_str: &str,
    normal_texture: Option<&str>,
    chunk: &BakedChunk,
    (tile_w, tile_h): (f64, f64),
    pos: (f64, f64),
    layer_z: i32,
    y_sort: bool,
) -> Result<()> {
    for tile in &chunk.tiles {
        let mut cmd = pite_render::DrawSpriteCmd::new(
            sheet_str,
            (pos.0 + tile.local_x, pos.1 + tile.local_y),
        );
        cmd.uv = Some(tile.uv);
        cmd.size_px = Some((tile_w as f32, tile_h as f32));
        cmd.z_index = layer_z;
        cmd.y_sort = y_sort;
        cmd.normal_texture = normal_texture;
        r.submit_sprite(cmd)?;
    }
    Ok(())
}
