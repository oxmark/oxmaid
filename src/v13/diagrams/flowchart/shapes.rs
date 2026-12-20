//! The shapes a flowchart draws, by v12 name: `render/shapes.ts`.
//!
//! The table from a shape's name to its definition, the lookups the builder and the renderer
//! ask it, and v12's aliases. The shapes themselves are [`crate::v13::shared::shapes`].

use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::shared::parser::flow::kinds::shape_group_head;
use crate::v13::shared::shapes::kit::{outline_inset, Shape};
use crate::v13::shared::shapes::{basic as b, extended as x, Pads, ShapeSize};

/// `S`: flowchart's shape names and their definitions.
static S: &[(&str, &Shape)] = &[
    ("rect", &b::RECT),
    ("rounded", &b::ROUNDED),
    ("stadium", &b::STADIUM),
    ("fr-rect", &b::FRAMED_RECT),
    ("cyl", &b::CYLINDER),
    ("lin-cyl", &x::LINED_CYLINDER),
    ("circle", &b::CIRCLE),
    ("dbl-circ", &b::DOUBLE_CIRCLE),
    ("ellipse", &x::ELLIPSE),
    ("diam", &b::DIAMOND),
    ("hex", &b::HEXAGON),
    ("odd", &b::ODD),
    ("text", &x::TEXT),
    ("sm-circ", &x::SMALL_CIRCLE),
    ("f-circ", &x::FILLED_CIRCLE),
    ("fr-circ", &x::FRAMED_CIRCLE),
    ("fork", &x::FORK),
    ("hourglass", &x::HOURGLASS),
    ("bolt", &x::BOLT),
    ("cross-circ", &x::CROSSED_CIRCLE),
    ("choice", &x::CHOICE),
    ("anchor", &x::ANCHOR),
    ("lean-r", &b::LEAN_RIGHT),
    ("lean-l", &b::LEAN_LEFT),
    ("trap-b", &b::TRAPEZOID_BOTTOM),
    ("trap-t", &b::TRAPEZOID_TOP),
    ("notch-rect", &x::NOTCHED_RECT),
    ("notch-pent", &x::NOTCHED_PENTAGON),
    ("lin-rect", &x::LINED_RECT),
    ("div-rect", &x::DIVIDED_RECT),
    ("win-pane", &x::WINDOW_PANE),
    ("tag-rect", &x::TAGGED_RECT),
    ("st-rect", &x::STACKED_RECT),
    ("tri", &x::TRIANGLE),
    ("flip-tri", &x::FLIPPED_TRIANGLE),
    ("sl-rect", &x::SLOPED_RECT),
    ("delay", &x::DELAY),
    ("h-cyl", &x::HORIZONTAL_CYLINDER),
    ("curv-trap", &x::CURVED_TRAPEZOID),
    ("bow-rect", &x::BOW_RECT),
    ("doc", &x::DOC),
    ("tag-doc", &x::TAGGED_DOCUMENT),
    ("lin-doc", &b::LINED_DOCUMENT),
    ("docs", &x::STACKED_DOCUMENT),
    ("flag", &x::FLAG),
    ("brace", &x::BRACE_LEFT),
    ("brace-r", &x::BRACE_RIGHT),
    ("braces", &x::BRACES),
    ("datastore", &x::DATASTORE),
    ("folder", &x::FOLDER),
    ("bucket", &x::BUCKET),
    ("console", &x::TERMINAL),
    ("browser", &x::BROWSER),
    ("person", &x::PERSON),
    ("bang", &x::BANG),
    ("cloud", &x::CLOUD),
    ("collapsedGroup", &b::COLLAPSED_GROUP),
];

fn by_name(shape: &str) -> Option<&'static Shape> {
    S.iter().find(|(n, _)| *n == shape).map(|(_, s)| *s)
}

/// `def`: the shape, a rectangle for an unknown name.
fn def(shape: &str) -> &'static Shape {
    by_name(shape).unwrap_or(&b::RECT)
}

pub(crate) fn shape_size(shape: &str, tw: f64, th: f64, p: &Pads) -> ShapeSize {
    (def(shape).size)(tw, th, p)
}

/// `drawShape`: the shape `kind` at `width` × `height` (`pads` carries a cloud's frame).
pub(crate) fn draw_shape(
    w: &mut SvgWriter,
    kind: &str,
    width: f64,
    height: f64,
    attrs: &[(&str, Attr<'_>)],
    lines: &[(&str, Attr<'_>)],
    pads: &Pads,
) {
    (def(kind).draw)(w, width, height, attrs, lines, pads);
}

/// `shapeOutline`: the drawn outline as closed polygons, where the shape gives it.
pub(crate) fn shape_outline(shape: &str, w: f64, h: f64, p: &Pads) -> Option<Vec<Vec<f64>>> {
    def(shape).polygons(w, h, p)
}

/// `shapeInset`: from the box to the outline on `side` at `t`.
pub(crate) fn shape_inset(shape: &str, w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    let d = def(shape);
    let own = d.inset.map_or(0.0, |f| f(w, h, side, t, p));
    let half =
        crate::v13::core::svg::escape::js_max(0.0, d.span.map_or(0.0, |f| f(w, h, side & 1 == 1)))
            / 2.0;
    if t.abs() <= half {
        return own;
    }
    match shape_outline(shape, w, h, p) {
        Some(polygons) => outline_inset(&polygons, w, h, side, t),
        None => own,
    }
}

/// `isSymbol`.
pub(crate) fn is_symbol(shape: &str) -> bool {
    by_name(shape).is_some_and(|s| s.symbol)
}

/// `shapeSpan`.
pub(crate) fn shape_span(shape: &str, w: f64, h: f64, sideways: bool) -> f64 {
    crate::v13::core::svg::escape::js_max(0.0, def(shape).span.map_or(0.0, |f| f(w, h, sideways)))
}

/// `usesPlain`.
pub(crate) fn uses_plain(shape: &str) -> bool {
    by_name(shape).is_some_and(|s| s.plain)
}

/// `isSolid`.
pub(crate) fn is_solid(shape: &str) -> bool {
    by_name(shape).is_some_and(|s| s.solid)
}

/// `shapeHasLabel`.
pub(crate) fn shape_has_label(shape: &str) -> bool {
    !def(shape).no_label
}

/// `shapeFilled`.
pub(crate) fn shape_filled(shape: &str) -> bool {
    !def(shape).bare
}

/// `canonicalShape`: the shape drawn for a v12 vertex type or `@{ shape }` name.
pub(crate) fn canonical_shape(name: Option<&str>) -> &'static str {
    let Some(name) = name else { return "rect" };
    if let Some(head) = shape_group_head(name) {
        return head;
    }
    match name {
        "square" => "rect",
        "round" => "rounded",
        _ => S
            .iter()
            .find(|(n, _)| *n == name)
            .map_or("rect", |(n, _)| n),
    }
}
