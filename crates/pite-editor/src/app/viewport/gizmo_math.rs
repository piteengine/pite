// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-math types and drag calculations for viewport transform gizmos.

/// Active viewport edit mode (Godot-style).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ViewportTool {
    #[default]
    Select,
    Move,
    Rotate,
    Resize,
}

/// Active drag axis for the viewport transform gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GizmoAxis {
    Free,
    X,
    Y,
}

/// Which of the 8 bounding-box handles (or axis resize) is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Active transform gizmo drag payload.
#[derive(Clone, Debug)]
pub(crate) enum GizmoKind {
    Move {
        axis: GizmoAxis,
        start_world: (f64, f64),
        start_local_pos: (f64, f64),
    },
    Rotate {
        center_world: (f64, f64),
        start_world: (f64, f64),
        start_rotation: f64,
    },
    Resize {
        handle: ResizeHandle,
        start_world: (f64, f64),
        start_local_pos: (f64, f64),
        start_size: (f64, f64),
    },
}

/// Active transform gizmo drag state.
#[derive(Clone, Debug)]
pub(crate) struct GizmoDragState {
    pub(crate) node_id: pite_core::NodeId,
    pub(crate) kind: GizmoKind,
}

/// Snap `value` to the nearest multiple of `step` when `step > 0.0`.
pub(crate) fn snap_value(value: f64, step: f64) -> f64 {
    if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    }
}

/// Compute the new local `(x, y)` position for a transform gizmo drag.
pub(crate) fn apply_gizmo_drag(
    start_local: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    axis: GizmoAxis,
    snap: Option<f64>,
) -> (f64, f64) {
    let dx = match axis {
        GizmoAxis::Free | GizmoAxis::X => cur_world.0 - start_world.0,
        GizmoAxis::Y => 0.0,
    };
    let dy = match axis {
        GizmoAxis::Free | GizmoAxis::Y => cur_world.1 - start_world.1,
        GizmoAxis::X => 0.0,
    };
    let mut nx = start_local.0 + dx;
    let mut ny = start_local.1 + dy;
    if let Some(step) = snap {
        if matches!(axis, GizmoAxis::Free | GizmoAxis::X) {
            nx = snap_value(nx, step);
        }
        if matches!(axis, GizmoAxis::Free | GizmoAxis::Y) {
            ny = snap_value(ny, step);
        }
    }
    (nx, ny)
}

/// Compute the new `rotation` (radians) for a rotate drag.
pub(crate) fn apply_rotate_drag(
    start_rotation: f64,
    center_world: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    snap_15_deg: bool,
) -> f64 {
    let a0 = (start_world.1 - center_world.1).atan2(start_world.0 - center_world.0);
    let a1 = (cur_world.1 - center_world.1).atan2(cur_world.0 - center_world.0);
    let mut rot = start_rotation + (a1 - a0);
    if snap_15_deg {
        rot = snap_value(rot, 15.0_f64.to_radians());
    }
    rot
}

/// Compute `(new_pos, new_size)` for a bounding-box handle or resize drag.
pub(crate) fn apply_resize_drag(
    start_pos: (f64, f64),
    start_size: (f64, f64),
    start_world: (f64, f64),
    cur_world: (f64, f64),
    handle: ResizeHandle,
    keep_aspect: bool,
    snap: Option<f64>,
) -> ((f64, f64), (f64, f64)) {
    let mut dx = cur_world.0 - start_world.0;
    let mut dy = cur_world.1 - start_world.1;
    if let Some(step) = snap {
        dx = snap_value(dx, step);
        dy = snap_value(dy, step);
    }

    let (moves_left, moves_right) = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::BottomLeft => (true, false),
        ResizeHandle::TopRight | ResizeHandle::Right | ResizeHandle::BottomRight => (false, true),
        ResizeHandle::Top | ResizeHandle::Bottom => (false, false),
    };
    let (moves_top, moves_bottom) = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Top | ResizeHandle::TopRight => (true, false),
        ResizeHandle::BottomLeft | ResizeHandle::Bottom | ResizeHandle::BottomRight => {
            (false, true)
        }
        ResizeHandle::Left | ResizeHandle::Right => (false, false),
    };

    let mut nx = start_pos.0;
    let mut ny = start_pos.1;
    let mut nw = start_size.0;
    let mut nh = start_size.1;

    if moves_left {
        let clamped_dx = dx.min(start_size.0 - 1.0);
        nx += clamped_dx;
        nw -= clamped_dx;
    } else if moves_right {
        nw = (start_size.0 + dx).max(1.0);
    }

    if moves_top {
        let clamped_dy = dy.min(start_size.1 - 1.0);
        ny += clamped_dy;
        nh -= clamped_dy;
    } else if moves_bottom {
        nh = (start_size.1 + dy).max(1.0);
    }

    if keep_aspect && start_size.0 > 0.0 && start_size.1 > 0.0 {
        let aspect = start_size.0 / start_size.1;
        if moves_left || moves_right {
            let target_h = (nw / aspect).max(1.0);
            if moves_top {
                ny += nh - target_h;
            }
            nh = target_h;
        } else if moves_top || moves_bottom {
            let target_w = (nh * aspect).max(1.0);
            nw = target_w;
        }
    }

    ((nx, ny), (nw.max(1.0), nh.max(1.0)))
}
