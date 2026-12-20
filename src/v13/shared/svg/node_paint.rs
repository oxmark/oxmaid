//! The node paint of the flow family (flowchart and agentflow): every vertex outline, its
//! inner lines, and the edges' lines and heads, read from the theme in the TypeScript's order:
//! `packages/shared/src/svg/node-paint.ts`.

use crate::v13::core::svg::{set_attr, Attr, Attrs};
use crate::v13::core::theme::Theme;

/// `NodePaint`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodePaint {
    pub font: String,
    pub font_size: String,
    pub fill: String,
    /// The outline: the theme's gradient when `useGradient` is on, else nodeBorder.
    pub stroke: String,
    /// nodeBorder as a colour where the outline is the gradient and a `plain` shape is drawn.
    pub plain_stroke: Option<String>,
    pub text: String,
    pub stroke_width: String,
    pub line: String,
    pub arrow: String,
    /// The theme's drop shadow; `None` where the theme has `none`.
    pub shadow: Option<String>,
}

/// `nodePaint(theme, plainShapes)`: `plain_shapes` is asked only when the theme has a gradient.
pub(crate) fn node_paint(theme: &Theme, plain_shapes: impl FnOnce() -> bool) -> NodePaint {
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let fill = theme.color("mainBkg");
    let stroke = theme.outline("nodeBorder");
    let plain_stroke =
        (theme.gradient().is_some() && plain_shapes()).then(|| theme.color("nodeBorder"));
    let text = theme.color("nodeTextColor");
    let stroke_width = theme.length("strokeWidth");
    let line = theme.color("lineColor");
    let arrow = theme.color("arrowheadColor");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    NodePaint {
        font,
        font_size,
        fill,
        stroke,
        plain_stroke,
        text,
        stroke_width,
        line,
        arrow,
        shadow,
    }
}

/// `plainLine`: an inner line's paint with the gradient stroke swapped for `plain_stroke` on
/// a `plain` shape.
pub(crate) fn plain_line<'a>(
    node: &'a NodePaint,
    line: &[(&'a str, Attr<'a>)],
    plain: bool,
) -> Attrs<'a> {
    let mut out = line.to_vec();
    if let Some(ps) = &node.plain_stroke {
        let is_outline = line
            .iter()
            .any(|(n, v)| *n == "stroke" && v.as_str() == Some(node.stroke.as_str()));
        if is_outline && plain {
            set_attr(&mut out, "stroke", Attr::Str(ps));
        }
    }
    out
}
