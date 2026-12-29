//! A folded embedded diagram, the same in every host and for every inner type
//! (`core/src/svg/folded.ts`): a frame with four corner brackets, the title, a divider, then a
//! diagram icon and the inner type in small capitals.

use crate::v13::core::layout::types::Size;
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::path::{translate, PathBuilder};
use crate::v13::core::svg::writer::{set_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::core::text::MeasuredLabel;

/// Space left and right of the widest row.
const PAD_X: f64 = 16.0;
/// Space above and below the title.
const TITLE_PAD: f64 = 6.0;
/// Space above and below the icon row.
const ROW_PAD: f64 = 8.0;
/// The icon, drawn at 0.8 × its 18 × 16 design size.
const ICON: f64 = 0.8;
const ICON_W: f64 = 18.0 * ICON;
const ICON_H: f64 = 16.0 * ICON;
/// Between the icon and the type.
const ICON_GAP: f64 = 6.0;
/// The corner brackets: inset from the border, arm length.
const INSET: f64 = 4.0;
const ARM: f64 = 9.0;

/// The type's font size (`FOLDED_TYPE_SIZE`).
pub(crate) const FOLDED_TYPE_SIZE: f64 = 10.0;
/// The type's letter spacing.
const FOLDED_TYPE_SPACING: f64 = 0.65;

/// A folded block's inner type, and that type's label.
#[derive(Debug, Clone)]
pub(crate) struct Fold {
    pub label: MeasuredLabel,
    /// The type's letters (`type.length`).
    pub chars: f64,
}

impl Fold {
    /// The type `name`, its label measured by `measure` from the text as written in the box
    /// (`foldedTypeText`) at [`FOLDED_TYPE_SIZE`].
    pub(crate) fn new(name: &str, measure: impl FnOnce(&str) -> MeasuredLabel) -> Fold {
        Fold {
            label: measure(&name.to_uppercase()),
            chars: name.encode_utf16().count() as f64,
        }
    }

    /// `rowWidth`: the icon, the gap and the type.
    fn row_width(&self) -> f64 {
        ICON_W + ICON_GAP + self.label.width + self.chars * FOLDED_TYPE_SPACING
    }

    /// `foldedSize`: the folded box for `title`.
    pub(crate) fn size(&self, title: &MeasuredLabel) -> Size {
        Size {
            width: js_max(title.width, self.row_width()) + 2.0 * PAD_X,
            height: title.height
                + 2.0 * TITLE_PAD
                + 2.0 * ROW_PAD
                + js_max(ICON_H, self.label.height),
        }
    }
}

/// `foldedCells`: the folded box in cells: the title rows, a divider and the type row, as wide as
/// the wider label, with `pad` cells and a border cell round them.
pub(crate) fn folded_cells(title: &MeasuredLabel, fold: &Fold, pad: (f64, f64)) -> Size {
    Size {
        width: js_max(title.width, fold.label.width) + 2.0 * (pad.0 + 1.0),
        height: title.lines.len() as f64 + 2.0 + 2.0 * (pad.1 + 1.0),
    }
}

/// `FoldedPaint`, its marks taking the frame's stroke.
pub(crate) struct FoldedPaint<'a> {
    /// The frame: fill none, the host's border and width, the author's style.
    pub frame: Attrs<'a>,
    /// The marks: the brackets, the divider and the icon.
    pub mark: Attr<'a>,
    /// The icon's filled nodes.
    pub ink: &'a str,
    /// The title's text attributes.
    pub title: Attrs<'a>,
    /// The type's colour.
    pub muted: &'a str,
}

/// `drawFolded`: draws the folded box `size` centred on (0, 0).
pub(crate) fn draw_folded(
    w: &mut SvgWriter,
    size: Size,
    title: &MeasuredLabel,
    fold: &Fold,
    paint: &FoldedPaint<'_>,
) {
    let Size { width, height } = size;
    let left = -width / 2.0;
    let top = -height / 2.0;
    let mark = &paint.mark;
    let mut frame: Attrs<'_> = vec![
        ("x", left.into()),
        ("y", top.into()),
        ("width", width.into()),
        ("height", height.into()),
        ("rx", 2.0.into()),
    ];
    for (name, value) in &paint.frame {
        set_attr(&mut frame, name, value.clone());
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &frame);
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        // (sx, sy) points into the box from its corner.
        let x = -sx * (width / 2.0 - INSET);
        let y = -sy * (height / 2.0 - INSET);
        let mut d = PathBuilder::new();
        d.move_to(x, y + sy * ARM)
            .line_to(x, y)
            .line_to(x + sx * ARM, y);
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Path,
            &[
                ("class", "corner".into()),
                ("d", d.done().into()),
                ("fill", "none".into()),
                ("stroke", mark.clone()),
                ("stroke-width", 1.6.into()),
            ],
        );
    }
    let divider = top + title.height + 2.0 * TITLE_PAD;
    w.label(
        title,
        0.0,
        top + TITLE_PAD + title.height / 2.0,
        &paint.title,
    );
    w.outline(
        OutlineRole::Divider,
        OutlineTag::Line,
        &[
            ("class", "divider".into()),
            ("x1", (left + PAD_X).into()),
            ("y1", divider.into()),
            ("x2", (-left - PAD_X).into()),
            ("y2", divider.into()),
            ("stroke", mark.clone()),
            ("stroke-width", 1.0.into()),
            ("stroke-opacity", 0.55.into()),
        ],
    );
    let row = js_max(ICON_H, fold.label.height);
    let cy = divider + ROW_PAD + row / 2.0;
    let x0 = -fold.row_width() / 2.0;
    draw_icon(w, x0, cy - ICON_H / 2.0, paint);
    w.label(
        &fold.label,
        x0 + ICON_W + ICON_GAP + (fold.label.width + fold.chars * FOLDED_TYPE_SPACING) / 2.0,
        cy,
        &[
            ("fill", Attr::Str(paint.muted)),
            ("font-size", FOLDED_TYPE_SIZE.into()),
            ("letter-spacing", FOLDED_TYPE_SPACING.into()),
        ],
    );
}

/// `drawIcon`: a framed picture of a diagram, two nodes joined by an elbow, top-left at x, y.
fn draw_icon(w: &mut SvgWriter, x: f64, y: f64, paint: &FoldedPaint<'_>) {
    let s = ICON;
    let line = || -> Attrs<'_> {
        vec![
            ("fill", "none".into()),
            ("stroke", paint.mark.clone()),
            ("stroke-width", (1.1 * s).into()),
        ]
    };
    w.open(
        "g",
        &[
            ("class", "diagram-icon".into()),
            ("transform", translate(x, y).into()),
        ],
    );
    let mut rect: Attrs<'_> = vec![
        ("x", (0.5 * s).into()),
        ("y", (0.5 * s).into()),
        ("width", (17.0 * s).into()),
        ("height", (15.0 * s).into()),
        ("rx", s.into()),
    ];
    rect.extend(line());
    w.outline(OutlineRole::Mark, OutlineTag::Rect, &rect);
    for (nx, ny) in [(3.0, 4.0), (10.5, 8.8)] {
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Rect,
            &[
                ("x", (nx * s).into()),
                ("y", (ny * s).into()),
                ("width", (4.5 * s).into()),
                ("height", (3.2 * s).into()),
                ("fill", Attr::Str(paint.ink)),
                ("stroke", "none".into()),
            ],
        );
    }
    let mut d = PathBuilder::new();
    d.move_to(7.5 * s, 5.6 * s)
        .line_to(12.75 * s, 5.6 * s)
        .line_to(12.75 * s, 8.8 * s);
    let mut path: Attrs<'_> = vec![("d", d.done().into())];
    path.extend(line());
    w.outline(OutlineRole::Mark, OutlineTag::Path, &path);
    w.close();
}
