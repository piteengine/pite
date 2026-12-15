// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shared fixtures and test helpers for editor application unit tests.
mod assets_playtest;
mod code_pane;
mod code_plugins;
mod undo_dock;
use std::path::{Path, PathBuf};

use eframe::egui;

use super::viewport::{
    apply_gizmo_drag, apply_resize_drag, apply_rotate_drag, fit_view, snap_value, viewport_cursor,
    viewport_frame_rect, zoom_viewport_at, GizmoAxis, ResizeHandle, VIEWPORT_MAX_ZOOM,
    VIEWPORT_MIN_ZOOM,
};
use super::*;

#[test]
fn menu_separator_tracker_avoids_double_and_trailing_separators() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut tracker = MenuSeparatorTracker::new(ui);
        tracker.start_section();
        assert!(!tracker.needs_separator);
        assert!(!tracker.has_previous_items);

        tracker.button("Item 1");
        assert!(tracker.has_previous_items);
        assert!(!tracker.needs_separator);

        tracker.start_section();
        assert!(tracker.needs_separator);
        tracker.start_section();
        assert!(tracker.needs_separator);

        tracker.button("Item 2");
        assert!(!tracker.needs_separator);

        tracker.start_section();
        assert!(tracker.needs_separator);
    });
    output.textures_delta.clear();
}

#[test]
fn cursor_maps_viewport_corners() {
    let rect =
        egui::Rect::from_min_size(egui::Pos2::new(10.0, 20.0), egui::Vec2::new(400.0, 300.0));
    assert_eq!(
        viewport_cursor(rect, (800, 600), egui::Pos2::new(10.0, 20.0)),
        Some((0.0, 0.0))
    );
    assert_eq!(
        viewport_cursor(rect, (800, 600), egui::Pos2::new(410.0, 320.0)),
        Some((800.0, 600.0))
    );
    assert_eq!(
        viewport_cursor(rect, (800, 600), egui::Pos2::new(210.0, 170.0)),
        Some((400.0, 300.0))
    );
}

#[test]
fn cursor_rejects_degenerate_viewport() {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(400.0, 300.0));
    assert_eq!(
        viewport_cursor(rect, (0, 600), egui::Pos2::new(10.0, 10.0)),
        None
    );
    let flat = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(0.0, 300.0));
    assert_eq!(
        viewport_cursor(flat, (800, 600), egui::Pos2::new(10.0, 10.0)),
        None
    );
}

#[test]
fn viewport_fits_available_space_on_both_axes() {
    let view = (800, 600);
    // Wide panel: height binds, width shrinks to match.
    let wide = fit_view(egui::Vec2::new(2000.0, 400.0), view);
    assert!((wide.y - 400.0).abs() < 0.01, "got {wide:?}");
    assert!((wide.x - 400.0 * 4.0 / 3.0).abs() < 0.01, "got {wide:?}");
    // Tall panel: width binds, height shrinks to match.
    let tall = fit_view(egui::Vec2::new(400.0, 2000.0), view);
    assert!((tall.x - 400.0).abs() < 0.01, "got {tall:?}");
    assert!((tall.y - 300.0).abs() < 0.01, "got {tall:?}");
    // Never exceeds the panel on either axis, at any panel shape.
    for (ax, ay) in [(2000.0, 400.0), (400.0, 2000.0), (800.0, 600.0), (1.0, 1.0)] {
        let f = fit_view(egui::Vec2::new(ax, ay), view);
        assert!(
            f.x <= ax + 0.01 && f.y <= ay + 0.01,
            "{f:?} exceeds {ax}x{ay}"
        );
    }
    // Degenerate input stays positive.
    let tiny = fit_view(egui::Vec2::ZERO, view);
    assert!(tiny.x > 0.0 && tiny.y > 0.0);
}

#[test]
fn viewport_is_centered_in_its_panel() {
    // 4:3 scene, panel wider than tall: fitted box is height-bound and must
    // sit centered horizontally, with equal margins on both sides.
    let avail = egui::Vec2::new(1000.0, 300.0);
    let fitted = fit_view(avail, (800, 600));
    let outer = egui::Rect::from_min_size(egui::Pos2::ZERO, avail);
    let view = egui::Rect::from_center_size(outer.center(), fitted);
    assert!((view.left() - (outer.right() - view.right())).abs() < 0.01);
    assert!(view.width() <= outer.width() + 0.01);
    assert!(view.height() <= outer.height() + 0.01);
}

#[test]
fn viewport_pan_and_zoom_transform_frame_and_pin_anchor() {
    let outer = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 600.0));
    let view = (800, 600);

    // Identity pan/zoom matches fit_view centered in outer.
    let base = viewport_frame_rect(outer, view, egui::Vec2::ZERO, 1.0);
    assert!((base.width() - 800.0).abs() < 0.01);
    assert!((base.height() - 600.0).abs() < 0.01);
    assert!((base.center().x - 500.0).abs() < 0.01);

    // Zooming at an off-center anchor keeps the anchor's normalized UV fixed.
    let anchor = egui::pos2(650.0, 220.0);
    let u_before = (anchor.x - base.min.x) / base.width();
    let v_before = (anchor.y - base.min.y) / base.height();

    let (pan2, zoom2) = zoom_viewport_at(outer.center(), egui::Vec2::ZERO, 1.0, 2.0, anchor);
    assert!((zoom2 - 2.0).abs() < 0.001);
    let zoomed = viewport_frame_rect(outer, view, pan2, zoom2);
    let u_after = (anchor.x - zoomed.min.x) / zoomed.width();
    let v_after = (anchor.y - zoomed.min.y) / zoomed.height();
    assert!(
        (u_before - u_after).abs() < 0.001,
        "{u_before} != {u_after}"
    );
    assert!(
        (v_before - v_after).abs() < 0.001,
        "{v_before} != {v_after}"
    );

    // Zoom clamps cleanly to [VIEWPORT_MIN_ZOOM, VIEWPORT_MAX_ZOOM].
    let (_, min_z) = zoom_viewport_at(outer.center(), pan2, zoom2, 0.01, anchor);
    let (_, max_z) = zoom_viewport_at(outer.center(), pan2, zoom2, 99.0, anchor);
    assert!((min_z - VIEWPORT_MIN_ZOOM).abs() < 0.001);
    assert!((max_z - VIEWPORT_MAX_ZOOM).abs() < 0.001);
}

#[test]
fn gizmo_drag_constraints_and_grid_snap_work() {
    assert_eq!(snap_value(23.0, 16.0), 16.0);
    assert_eq!(snap_value(25.0, 16.0), 32.0);
    assert_eq!(snap_value(-9.0, 16.0), -16.0);

    // Free drag without snap
    assert_eq!(
        apply_gizmo_drag(
            (10.0, 20.0),
            (0.0, 0.0),
            (15.5, -5.0),
            GizmoAxis::Free,
            None
        ),
        (25.5, 15.0)
    );
    // Axis-constrained X drag with 16px snap only moves & snaps X
    assert_eq!(
        apply_gizmo_drag(
            (10.0, 21.0),
            (0.0, 0.0),
            (15.0, 99.0),
            GizmoAxis::X,
            Some(16.0)
        ),
        (32.0, 21.0)
    );
    // Axis-constrained Y drag with 16px snap only moves & snaps Y
    assert_eq!(
        apply_gizmo_drag(
            (13.0, 20.0),
            (0.0, 0.0),
            (99.0, 22.0),
            GizmoAxis::Y,
            Some(16.0)
        ),
        (13.0, 48.0)
    );
}

#[test]
fn rotate_and_resize_drag_helpers_snap_and_keep_aspect() {
    // 10° drag snaps to 15° when snap_15_deg is true
    let r = apply_rotate_drag(
        0.0,
        (0.0, 0.0),
        (10.0, 0.0),
        (
            10.0 * 10.0_f64.to_radians().cos(),
            10.0 * 10.0_f64.to_radians().sin(),
        ),
        true,
    );
    assert!((r - 15.0_f64.to_radians()).abs() < 1e-6);

    // BottomRight resize keeping 2:1 aspect ratio
    let (pos, sz) = apply_resize_drag(
        (10.0, 20.0),
        (100.0, 50.0),
        (110.0, 70.0),
        (160.0, 120.0),
        ResizeHandle::BottomRight,
        true,
        None,
    );
    assert_eq!(pos, (10.0, 20.0));
    assert_eq!(sz, (150.0, 75.0));

    // TopLeft resize shifts position and shrinks size
    let (pos, sz) = apply_resize_drag(
        (10.0, 20.0),
        (100.0, 50.0),
        (10.0, 20.0),
        (30.0, 30.0),
        ResizeHandle::TopLeft,
        false,
        None,
    );
    assert_eq!(pos, (30.0, 30.0));
    assert_eq!(sz, (80.0, 40.0));
}

#[test]
fn editor_opens_gear_group_as_text() {
    for name in [
        "a.py", "p.toml", "c.cfg", "c.ini", "d.json", "e.yaml", "f.yml", "G.TOML",
    ] {
        assert!(EditorApp::editor_text_file(Path::new(name)), "{name}");
    }
    for name in ["a.png", "b.wav", "c.ptscn", "noext", "a.pyx"] {
        assert!(!EditorApp::editor_text_file(Path::new(name)), "{name}");
    }
}

#[test]
fn recent_list_round_trips_and_drops_missing() {
    let dir = std::env::temp_dir().join(format!("pite-recent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let present = dir.join("a.ptscn");
    std::fs::write(&present, "x").unwrap();
    let file = dir.join("recent.json");
    let recent = vec![present.clone(), dir.join("gone.ptscn")];
    EditorApp::write_recent_file(&file, &recent).unwrap();
    assert_eq!(EditorApp::read_recent_file(&file), vec![present]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_dialog_path_keeps_scene_extension() {
    assert_eq!(
        EditorApp::with_scene_extension(PathBuf::from("s/main")),
        PathBuf::from("s/main.ptscn")
    );
    assert_eq!(
        EditorApp::with_scene_extension(PathBuf::from("s/main.ptscn")),
        PathBuf::from("s/main.ptscn")
    );
}

#[test]
fn blank_scene_tracks_format_version() {
    let text = EditorApp::blank_scene_text();
    assert!(
        text.starts_with(&format!(
            "format_version = {}\n",
            pite_scene::FORMAT_VERSION
        )),
        "{text}"
    );
    assert!(text.contains("id = \"root\""));
}
