//! Draws a laid-out treeView.
//!
//! Ports `src/render/{render,paint,glyphs,assets}.ts` of `@mermaid-js/diagram-treeview` and
//! `packages/shared/src/svg/unknown-icon.ts` (v12's `?` square, drawn for an icon no
//! extension draws: no icons extension is ported).

use super::layout::{self, Layout, Line, Row, Text, HIGHLIGHT_RADIUS, HIGHLIGHT_STROKE};
use super::{use_max_width, TreeViewModel, BUILTIN_ICON_PACK};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{scale, translate, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::text::style;
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};

/// For a paint nothing in this layout draws with.
const UNUSED: &str = "currentColor";

struct Paints {
    label: String,
    dir_label: String,
    line: String,
    icon: String,
    description: String,
    highlight_bg: String,
    highlight_stroke: String,
}

fn paints(ctx: &RenderContext<'_>, l: &Layout) -> Paints {
    let t = &ctx.theme;
    let has = |f: &dyn Fn(&Row) -> bool| l.rows.iter().any(f);
    let highlight = has(&|r| r.highlight.is_some());
    let unused = || UNUSED.to_string();
    let label = t.color("treeViewLabelColor");
    let line = if l.lines.is_empty() {
        unused()
    } else {
        t.color("treeViewLineColor")
    };
    let icon = if has(&|r| r.icon.is_some()) {
        t.color("treeViewIconColor")
    } else {
        unused()
    };
    let description = if has(&|r| r.description.is_some()) {
        t.color("treeViewDescriptionColor")
    } else {
        unused()
    };
    let (highlight_bg, highlight_stroke) = if highlight {
        (
            t.color("treeViewHighlightBg"),
            t.color("treeViewHighlightStroke"),
        )
    } else {
        (unused(), unused())
    };
    let own =
        has(&|r| r.directory) && t.value("treeViewDirLabelColor") != t.value("treeViewLabelColor");
    Paints {
        dir_label: if own {
            t.color("treeViewDirLabelColor")
        } else {
            label.clone()
        },
        label,
        line,
        icon,
        description,
        highlight_bg,
        highlight_stroke,
    }
}

/// An absolute glyph command: move, line, arc, close.
enum Cmd {
    M(f64, f64),
    L(f64, f64),
    A(f64, f64, f64, bool, bool, f64, f64),
    Z,
}

const FOLDER: &[Cmd] = &[
    Cmd::M(10.59, 4.59),
    Cmd::A(2.0, 2.0, 0.0, false, false, 9.17, 4.0),
    Cmd::L(4.0, 4.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 2.0, 6.0),
    Cmd::L(2.0, 18.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 4.0, 20.0),
    Cmd::L(20.0, 20.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 22.0, 18.0),
    Cmd::L(22.0, 8.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 20.0, 6.0),
    Cmd::L(12.83, 6.0),
    Cmd::Z,
];

const FILE: &[Cmd] = &[
    Cmd::M(6.0, 2.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 4.0, 4.0),
    Cmd::L(4.0, 20.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 6.0, 22.0),
    Cmd::L(18.0, 22.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 20.0, 20.0),
    Cmd::L(20.0, 8.83),
    Cmd::A(2.0, 2.0, 0.0, false, false, 19.41, 7.41),
    Cmd::L(14.59, 2.59),
    Cmd::A(2.0, 2.0, 0.0, false, false, 13.17, 2.0),
    Cmd::L(6.0, 2.0),
    Cmd::Z,
    Cmd::M(13.5, 3.9),
    Cmd::L(18.1, 8.5),
    Cmd::L(14.5, 8.5),
    Cmd::A(1.0, 1.0, 0.0, false, true, 13.5, 7.5),
    Cmd::L(13.5, 3.9),
    Cmd::Z,
];

/// `commands` scaled from v12's 24-unit box into a `size` square at the origin.
fn scaled(commands: &[Cmd], size: f64) -> String {
    let s = size / 24.0;
    let mut p = PathBuilder::new();
    for c in commands {
        match *c {
            Cmd::Z => {
                p.close();
            }
            Cmd::A(rx, ry, rot, large, sweep, x, y) => {
                p.arc_to(rx * s, ry * s, rot, large, sweep, x * s, y * s);
            }
            Cmd::M(x, y) => {
                p.move_to(x * s, y * s);
            }
            Cmd::L(x, y) => {
                p.line_to(x * s, y * s);
            }
        }
    }
    p.done()
}

/// Writes the whole `<svg>` document.
pub(crate) fn render(model: &TreeViewModel, ctx: &RenderContext<'_>) -> String {
    let l = layout::layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "treeView",
            role_description: None,
            view_box: [b.x, b.y, b.width, b.height],
            max_width: use_max_width(ctx.config),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open("g", &[("class", "tree-view".into())]);
    let mut next = 0;
    for (i, row) in l.rows.iter().enumerate() {
        draw_row(&mut w, model, row, &paint);
        while next < l.lines.len() && (l.lines[next].stem || l.lines[next].row < i + 1) {
            draw_line(&mut w, model, &l, &l.lines[next], &paint);
            next += 1;
        }
    }
    w.close();
    w.close();
    w.finish()
}

fn draw_row(w: &mut SvgWriter, model: &TreeViewModel, row: &Row, paint: &Paints) {
    let node = row.node.map(|i| &model.nodes[i]);
    let id = node.map(|n| n.ast_id.as_str());
    w.open("g", &[("data-id", id.into()), ("data-ast", id.into())]);
    if let Some(h) = &row.highlight {
        w.leaf(
            "rect",
            &[
                ("class", "treeView-highlight-bg".into()),
                ("data-id", id.into()),
                ("x", h.x.into()),
                ("y", h.y.into()),
                ("width", h.width.into()),
                ("height", h.height.into()),
                ("rx", HIGHLIGHT_RADIUS.into()),
                ("fill", paint.highlight_bg.as_str().into()),
                ("stroke", paint.highlight_stroke.as_str().into()),
                ("stroke-width", HIGHLIGHT_STROKE.into()),
            ],
        );
    }
    if let Some((name, b)) = &row.icon {
        w.open(
            "g",
            &[
                ("class", "treeView-node-icon".into()),
                ("data-id", id.into()),
                ("transform", translate(b.x, b.y).into()),
                ("color", paint.icon.as_str().into()),
            ],
        );
        if *name == format!("{BUILTIN_ICON_PACK}:folder") {
            w.leaf(
                "path",
                &[
                    ("d", scaled(FOLDER, b.width).into()),
                    ("fill", "currentColor".into()),
                ],
            );
        } else if *name == format!("{BUILTIN_ICON_PACK}:file") {
            w.leaf(
                "path",
                &[
                    ("d", scaled(FILE, b.width).into()),
                    ("fill", "currentColor".into()),
                    ("fill-rule", "evenodd".into()),
                    ("clip-rule", "evenodd".into()),
                ],
            );
        } else {
            let k = b.width / 80.0;
            w.open("g", &[("transform", scale(k, k).into())]);
            w.leaf(
                "rect",
                &[
                    ("width", 80.0.into()),
                    ("height", 80.0.into()),
                    ("fill", "#087ebf".into()),
                    ("stroke-width", 0.0.into()),
                ],
            );
            w.open(
                "text",
                &[
                    ("x", 21.16.into()),
                    ("y", 64.67.into()),
                    ("fill", "#fff".into()),
                    ("font-family", "ArialMT, Arial".into()),
                    ("font-size", "67.75px".into()),
                ],
            );
            w.text("?");
            w.close();
            w.close();
        }
        w.close();
    }
    let class = format!(
        "treeView-node-label{}{}",
        if row.directory {
            " treeView-node-dir"
        } else {
            ""
        },
        node.and_then(|n| n.css_class.as_deref())
            .map(|c| format!(" {c}"))
            .unwrap_or_default()
    );
    let fill = if row.directory {
        &paint.dir_label
    } else {
        &paint.label
    };
    text(
        w,
        &row.label,
        &[
            ("class", class.as_str().into()),
            ("data-id", id.into()),
            ("fill", fill.as_str().into()),
        ],
    );
    if let Some(d) = &row.description {
        text(
            w,
            d,
            &[
                ("class", "treeView-node-description".into()),
                ("data-id", id.into()),
                ("fill", paint.description.as_str().into()),
            ],
        );
    }
    w.close();
}

fn text(w: &mut SvgWriter, t: &Text, attrs: &[(&str, Attr<'_>)]) {
    let bold = t.style & style::BOLD != 0;
    if let Some(runs) = &t.runs {
        let mut label = runs.clone();
        label.height = t.height;
        let mut a: Attrs<'_> = attrs.to_vec();
        a.push(("font-size", t.size.into()));
        a.push(("font-weight", if bold { "bold".into() } else { Attr::None }));
        w.label_with(&label, true, t.x + t.width / 2.0, t.y, &a);
        return;
    }
    let mut a: Attrs<'_> = attrs.to_vec();
    a.extend([
        ("x", t.x.into()),
        ("y", t.y.into()),
        ("dominant-baseline", "middle".into()),
        ("font-size", t.size.into()),
        ("font-weight", if bold { "bold".into() } else { Attr::None }),
        (
            "font-style",
            if t.style & style::ITALIC != 0 {
                "italic".into()
            } else {
                Attr::None
            },
        ),
        ("xml:space", "preserve".into()),
    ]);
    w.open("text", &a);
    w.text(&t.text);
    w.close();
}

fn draw_line(w: &mut SvgWriter, model: &TreeViewModel, l: &Layout, line: &Line, paint: &Paints) {
    let id = l.rows[line.row]
        .node
        .map(|i| model.nodes[i].ast_id.as_str());
    w.leaf(
        "line",
        &[
            ("class", "treeView-node-line".into()),
            ("data-id", id.into()),
            ("x1", line.x1.into()),
            ("y1", line.y1.into()),
            ("x2", line.x2.into()),
            ("y2", line.y2.into()),
            ("stroke", paint.line.as_str().into()),
            ("stroke-width", l.line_thickness.into()),
        ],
    );
}
