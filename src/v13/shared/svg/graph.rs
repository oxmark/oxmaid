//! Drawing glue the graph diagrams share (the edge label as a tag, and the text style a label
//! is measured with): `packages/shared/src/svg/graph.ts`.

use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::core::text::font_size::font_size_px;
use crate::v13::core::text::{style, FontKey, MeasuredLabel};

/// An edge label's corner radius (D626).
const TAG_RADIUS: f64 = 6.0;

/// What an edge label is painted with (`EdgeLabelPaint`, D626–D628).
#[derive(Debug, Clone)]
pub(crate) struct EdgeLabelPaint<'a> {
    /// The box's fill.
    pub fill: Attr<'a>,
    /// The edge's resolved stroke colour.
    pub stroke: Attr<'a>,
    /// The text's attributes.
    pub text: &'a [(&'a str, Attr<'a>)],
    /// The room around the text (`labelPatch`).
    pub patch_x: f64,
    pub patch_y: f64,
}

/// Whether a label has nothing to show: only whitespace (`blank`).
fn blank(label: &MeasuredLabel) -> bool {
    label.lines.iter().all(|line| {
        line.iter()
            .all(|s| !s.is_box() && crate::v13::core::svg::style::js_trim(&s.text).is_empty())
    })
}

/// `edgeLabel`: an edge label as a tag centred on (`x`, `y`): a `g.edgeLabel` holding a
/// rounded box of role `label` and the label. A blank label draws nothing.
pub(crate) fn edge_label(
    w: &mut SvgWriter,
    label: &MeasuredLabel,
    x: f64,
    y: f64,
    id: &str,
    paint: &EdgeLabelPaint<'_>,
) {
    if blank(label) {
        return;
    }
    let width = label.width + paint.patch_x;
    let height = label.height + paint.patch_y;
    w.open(
        "g",
        &[
            ("class", Attr::Str("edgeLabel")),
            ("data-id", Attr::Str(id)),
        ],
    );
    w.outline(
        OutlineRole::Label,
        OutlineTag::Rect,
        &[
            ("x", Attr::Num(x - width / 2.0)),
            ("y", Attr::Num(y - height / 2.0)),
            ("width", Attr::Num(width)),
            ("height", Attr::Num(height)),
            ("rx", Attr::Num(TAG_RADIUS)),
            ("fill", paint.fill.clone()),
            ("stroke", paint.stroke.clone()),
            ("stroke-width", Attr::Num(1.0)),
        ],
    );
    w.label(label, x, y, paint.text);
    w.close();
}

/// `emphasisBits`: the bold and italic `Style` bits a checked style's text asks for.
pub(crate) fn emphasis_bits(s: &CheckedStyle) -> u32 {
    let bold = match s.text_get("font-weight") {
        Some("bold" | "bolder") => true,
        Some(w) => crate::v13::plugins::jsnum::string_to_number(w) >= 600.0,
        None => false,
    };
    (if bold { style::BOLD } else { 0 })
        | (if s.text_get("font-style") == Some("italic") {
            style::ITALIC
        } else {
            0
        })
}

/// `addsEmphasis`: whether `label` has bold or italic text beyond what `s` asks for.
pub(crate) fn adds_emphasis(label: &MeasuredLabel, s: &CheckedStyle) -> bool {
    let mask = (style::BOLD | style::ITALIC) & !emphasis_bits(s);
    label
        .lines
        .iter()
        .any(|line| line.iter().any(|run| run.style & mask != 0))
}

/// `textStyle`: the font and `Style` bits a label is measured with under a checked style.
pub(crate) fn text_style(s: &CheckedStyle, font: &FontKey) -> (FontKey, u32) {
    let size = s
        .text_get("font-size")
        .and_then(|v| font_size_px(v, font.size));
    let key = match size {
        Some(size) if size > 0.0 && size < 1000.0 => FontKey {
            size,
            ..font.clone()
        },
        _ => font.clone(),
    };
    (key, emphasis_bits(s))
}
