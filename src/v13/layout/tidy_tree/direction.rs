//! Ports `packages/layout-tidy-tree/src/direction.ts` (Mermaid 13.0.0): the flow directions and
//! the transforms from the canonical top-down frame.

use crate::v13::core::layout::types::{Dir, Point, RoutePoint, Side};

/// `Rect`: an axis-aligned box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// `DirectionSpec`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DirectionSpec {
    pub horizontal: bool,
    pub sign: f64,
    pub fx: f64,
    pub fy: f64,
    pub exit_port: Side,
    pub entry_port: Side,
}

/// `directionSpec`.
pub(crate) fn direction_spec(direction: Dir) -> DirectionSpec {
    let (horizontal, sign, fx, fy, exit_port, entry_port) = match direction {
        Dir::TB => (false, 1.0, 0.0, 1.0, Side::Bottom, Side::Top),
        Dir::BT => (false, -1.0, 0.0, -1.0, Side::Top, Side::Bottom),
        Dir::LR => (true, 1.0, 1.0, 0.0, Side::Right, Side::Left),
        Dir::RL => (true, -1.0, -1.0, 0.0, Side::Left, Side::Right),
    };
    DirectionSpec {
        horizontal,
        sign,
        fx,
        fy,
        exit_port,
        entry_port,
    }
}

/// `toDiagramCoords`: canonical `(breadth, depth)` centres to diagram `(x, y)`.
pub(crate) fn to_diagram_coords(direction: Dir, breadth: f64, depth: f64) -> Point {
    let s = direction_spec(direction);
    if s.horizontal {
        Point {
            x: s.sign * depth,
            y: breadth,
        }
    } else {
        Point {
            x: breadth,
            y: s.sign * depth,
        }
    }
}

/// `portPointOnBox`: the middle of a box's exit (`exit`) or entry face.
pub(crate) fn port_point_on_box(b: Rect, direction: Dir, exit: bool) -> RoutePoint {
    let s = direction_spec(direction);
    let use_max = if exit { s.sign > 0.0 } else { s.sign < 0.0 };
    if s.horizontal {
        RoutePoint {
            x: if use_max { b.x1 } else { b.x0 },
            y: (b.y0 + b.y1) / 2.0,
            h: true,
        }
    } else {
        RoutePoint {
            x: (b.x0 + b.x1) / 2.0,
            y: if use_max { b.y1 } else { b.y0 },
            h: false,
        }
    }
}
