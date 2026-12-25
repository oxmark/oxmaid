//! Node shapes: `packages/shared/src/shapes` (`kit`, `basic`, `extended`, `outline`).
//!
//! A diagram keeps its own table of the shapes it draws (`&'static Shape`s from `basic` and
//! `extended`); see `src/v13/README.md` for how to size and draw one.

pub(crate) mod basic;
pub(crate) mod extended;
pub(crate) mod kit;
pub(crate) mod outline;

#[cfg(test)]
pub(crate) mod tests;

pub(crate) use kit::{theme_pads, Pads, Shape, ShapeSize};

/// Every shape by its TypeScript export name (`basic.ts`, `extended.ts`).
#[cfg(test)]
pub(crate) static ALL: &[(&str, &kit::Shape)] = &[
    ("rect", &basic::RECT),
    ("rounded", &basic::ROUNDED),
    ("stadium", &basic::STADIUM),
    ("framedRect", &basic::FRAMED_RECT),
    ("cylinder", &basic::CYLINDER),
    ("circle", &basic::CIRCLE),
    ("doubleCircle", &basic::DOUBLE_CIRCLE),
    ("diamond", &basic::DIAMOND),
    ("hexagon", &basic::HEXAGON),
    ("odd", &basic::ODD),
    ("leanRight", &basic::LEAN_RIGHT),
    ("leanLeft", &basic::LEAN_LEFT),
    ("trapezoidBottom", &basic::TRAPEZOID_BOTTOM),
    ("trapezoidTop", &basic::TRAPEZOID_TOP),
    ("linedDocument", &basic::LINED_DOCUMENT),
    ("collapsedGroup", &basic::COLLAPSED_GROUP),
    ("linedCylinder", &extended::LINED_CYLINDER),
    ("ellipse", &extended::ELLIPSE),
    ("text", &extended::TEXT),
    ("smallCircle", &extended::SMALL_CIRCLE),
    ("filledCircle", &extended::FILLED_CIRCLE),
    ("framedCircle", &extended::FRAMED_CIRCLE),
    ("fork", &extended::FORK),
    ("hourglass", &extended::HOURGLASS),
    ("bolt", &extended::BOLT),
    ("crossedCircle", &extended::CROSSED_CIRCLE),
    ("choice", &extended::CHOICE),
    ("anchor", &extended::ANCHOR),
    ("notchedRect", &extended::NOTCHED_RECT),
    ("notchedPentagon", &extended::NOTCHED_PENTAGON),
    ("linedRect", &extended::LINED_RECT),
    ("dividedRect", &extended::DIVIDED_RECT),
    ("windowPane", &extended::WINDOW_PANE),
    ("taggedRect", &extended::TAGGED_RECT),
    ("stackedRect", &extended::STACKED_RECT),
    ("triangle", &extended::TRIANGLE),
    ("flippedTriangle", &extended::FLIPPED_TRIANGLE),
    ("slopedRect", &extended::SLOPED_RECT),
    ("delay", &extended::DELAY),
    ("horizontalCylinder", &extended::HORIZONTAL_CYLINDER),
    ("curvedTrapezoid", &extended::CURVED_TRAPEZOID),
    ("bowRect", &extended::BOW_RECT),
    ("doc", &extended::DOC),
    ("taggedDocument", &extended::TAGGED_DOCUMENT),
    ("stackedDocument", &extended::STACKED_DOCUMENT),
    ("flag", &extended::FLAG),
    ("braceLeft", &extended::BRACE_LEFT),
    ("braceRight", &extended::BRACE_RIGHT),
    ("braces", &extended::BRACES),
    ("datastore", &extended::DATASTORE),
    ("folder", &extended::FOLDER),
    ("bucket", &extended::BUCKET),
    ("terminal", &extended::TERMINAL),
    ("browser", &extended::BROWSER),
    ("person", &extended::PERSON),
    ("bang", &extended::BANG),
    ("cloud", &extended::CLOUD),
];

/// A shape by its TypeScript export name.
#[cfg(test)]
pub(crate) fn by_name(name: &str) -> Option<&'static kit::Shape> {
    ALL.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}
