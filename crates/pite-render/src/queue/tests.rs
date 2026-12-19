// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for sprite batching, texture eviction, and clip-rect rendering.

use std::collections::HashMap;

use super::*;
use crate::atlas::{self, Atlas, AtlasFrame};

fn sheet_frame(name: &str) -> (Atlas, AtlasFrame) {
    let atlas = atlas::parse_atlas(
        r#"format_version = 1
texture = "sheet.png"
size = [64, 32]

[frames.player]
x = 0
y = 0
w = 32
h = 32

[frames.enemy]
x = 32
y = 0
w = 32
h = 32
"#,
    )
    .unwrap();
    let frame = atlas.frame(name).unwrap();
    (atlas, frame)
}

fn queued(atlas: &Atlas, frame: AtlasFrame, world: (f64, f64)) -> QueuedSprite {
    QueuedSprite {
        texture_id: 0,
        world,
        size_world: None,
        size_px: Some((frame.w, frame.h)),
        uv: frame.uv(atlas.size),
        rotation: 0.0,
        color: [255, 255, 255, 255],
        z_index: 0,
        order: 0,
        clip_rect: None,
        blend_mode: crate::BlendMode::Normal,
        layer: crate::RenderLayer::World,
        depth_offset: 0.0,
        y_sort: false,
        alpha_cutoff: 0.01,
        shader: None,
        normal_texture_id: None,
    }
}

#[test]
fn atlas_frames_from_one_sheet_batch_into_one_group() {
    let (atlas, player) = sheet_frame("player");
    let (_, enemy) = sheet_frame("enemy");
    let sprites = vec![
        queued(&atlas, player, (0.0, 0.0)),
        queued(&atlas, enemy, (40.0, 0.0)),
    ];
    let sizes = [atlas.size];
    let (batches, instances) = build_groups(sprites, &sizes, (0.0, 0.0), 1.0, (200, 100));

    assert_eq!(batches.len(), 1, "one sheet, one draw");
    assert_eq!(batches[0].texture_id, 0);
    assert_eq!(batches[0].instance_range, 0..2);
    assert_eq!(instances.len(), 2, "two instances share the group");

    assert_eq!(instances[0].uv_rect, [0.0, 0.0, 0.5, 1.0]);
    assert_eq!(instances[1].uv_rect, [0.5, 0.0, 1.0, 1.0]);
}

#[test]
fn frame_quad_uses_frame_size_not_sheet_size() {
    let (atlas, player) = sheet_frame("player");
    let sprites = vec![queued(&atlas, player, (0.0, 0.0))];
    let sizes = [atlas.size];
    let (batches, instances) = build_groups(sprites, &sizes, (0.0, 0.0), 1.0, (200, 100));
    assert_eq!(batches.len(), 1);
    assert_eq!(instances[0].size_px, [32.0, 32.0]);
}

#[test]
fn z_index_and_consecutive_batching_preserves_draw_order() {
    let sprites = vec![
        QueuedSprite::plain(0, (0.0, 0.0), 0, 0),
        QueuedSprite::plain(1, (10.0, 0.0), 0, 1),
        QueuedSprite::plain(0, (20.0, 0.0), 0, 2),
        QueuedSprite::plain(1, (-10.0, 0.0), -1, 3),
    ];
    let sizes = [(16, 16), (16, 16)];

    let (batches, instances) = build_groups(sprites, &sizes, (0.0, 0.0), 1.0, (200, 100));

    assert_eq!(batches.len(), 3);
    assert_eq!(batches[0].texture_id, 1);
    assert_eq!(batches[0].instance_range, 0..1);
    assert_eq!(batches[1].texture_id, 0);
    assert_eq!(batches[1].instance_range, 1..3);
    assert_eq!(batches[2].texture_id, 1);
    assert_eq!(batches[2].instance_range, 3..4);
    assert_eq!(instances.len(), 4);
}

#[test]
fn missing_sidecar_and_frame_are_loud() {
    let mut cache: HashMap<String, Atlas> = HashMap::new();
    let err = frame_uv(&mut cache, "/nowhere/sheet.png", "player").unwrap_err();
    assert!(
        format!("{err:#}").contains("cannot read atlas"),
        "got {err:#}"
    );
}

#[test]
fn collect_expired_texture_keys_respects_ttl_and_sentinels() {
    let mut last_used = HashMap::new();
    last_used.insert("__white__".to_string(), 0);
    last_used.insert(text::glyph_cache_key("hello", 16, [255, 255, 255, 255]), 0);
    last_used.insert("old.png".to_string(), 10);
    last_used.insert("recent.png".to_string(), 250);

    let expired = collect_expired_texture_keys(&last_used, 310, 300);
    assert_eq!(expired, vec!["old.png".to_string()]);
}

#[test]
fn unused_textures_evict_after_idle_ttl() {
    let Ok(mut r) = crate::OffscreenRenderer::new_offscreen(32, 32) else {
        return;
    };
    r.shared.begin_frame();
    let _ = r.shared.texture_id_for("__white__");
    let _ = r.shared.texture_id_for("/nonexistent/ephemeral.png");
    assert!(r.shared.texture_lookup.contains_key("__white__"));
    assert!(r
        .shared
        .texture_lookup
        .contains_key("/nonexistent/ephemeral.png"));

    for _ in 0..=300 {
        r.shared.begin_frame();
        let _ = r.shared.texture_id_for("__white__");
        let _ = r.shared.build((32, 32));
    }

    assert!(
        r.shared.texture_lookup.contains_key("__white__"),
        "sentinel __white__ must never be evicted"
    );
    assert!(
        !r.shared
            .texture_lookup
            .contains_key("/nonexistent/ephemeral.png"),
        "unused texture must be evicted after 300 idle frames"
    );
    assert!(!r.shared.free_slots.is_empty(), "slot must be recycled");
}

#[test]
fn queue_rect_line_text_uv_and_cache_methods_work() {
    let Ok(mut r) = crate::OffscreenRenderer::new_offscreen(64, 64) else {
        return;
    };
    r.shared.begin_frame();
    r.shared.set_camera((10.0, 20.0), 2.0);
    r.shared.set_default_font(None);
    r.shared
        .queue_rect((0.0, 0.0), (16.0, 8.0), [255, 0, 0, 255]);
    r.shared
        .queue_rect_layered((4.0, 4.0), (10.0, 10.0), [0, 255, 0, 128], 2);
    r.shared
        .queue_line_layered((0.0, 0.0), (20.0, 0.0), [0, 0, 255, 255], 2.0, 3);
    let mut sprite_cmd = crate::DrawSpriteCmd::new("__white__", (8.0, 8.0));
    sprite_cmd.uv = Some([0.0, 0.0, 1.0, 1.0]);
    sprite_cmd.size_px = Some((16.0, 16.0));
    sprite_cmd.z_index = 1;
    r.shared.queue_sprite_uv(sprite_cmd).unwrap();
    r.shared
        .draw_text_queued_layered("hi", (12.0, 12.0), 14.0, [255, 255, 255, 255], 4);
    let batches = r.shared.build((64, 64));
    assert!(!batches.is_empty());

    r.shared.reload_asset("/nonexistent/tex.png");
    r.shared.clear_asset_cache();
    assert!(!r.shared.texture_lookup.contains_key("__white__"));
}

#[test]
fn push_clip_rect_splits_batches_and_clips_offscreen_pixels() {
    use crate::Renderer2D;
    let Ok(mut r) = crate::OffscreenRenderer::new_offscreen(64, 64) else {
        return;
    };
    r.begin_frame().unwrap();
    r.push_clip_rect([-16.0, -16.0, 32.0, 32.0]);
    r.draw_rect((0.0, 0.0), (64.0, 64.0), [0, 255, 0, 255])
        .unwrap();
    r.pop_clip_rect();
    let px = r.render_to_rgba().unwrap();
    assert!(
        px[1] < 100,
        "corner pixel should be clipped, got {:?}",
        &px[..4]
    );
    let mid = (32 * 64 + 32) * 4;
    assert!(
        px[mid + 1] > 200,
        "center pixel should be green, got {:?}",
        &px[mid..mid + 4]
    );
}
