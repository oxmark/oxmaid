//! Draws a laid-out ishikawa diagram.
//!
//! Ports `src/render/render.ts` and `src/labels.ts` of `@mermaid-js/diagram-ishikawa`.

use super::layout::{self, Bone, Placed, HEAD_FONT_SIZE, HEAD_WEIGHT, OUTLINE_STROKE};
use super::IshikawaModel;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::preprocess::is_space;
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, PathBuilder, SvgWriter};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

struct Paints {
    line: String,
    fill: String,
    text: String,
}

/// Blanks collapsed to one space, then trimmed.
pub(super) fn collapse(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for c in text.chars() {
        if is_space(c) {
            blank = true;
            continue;
        }
        if blank && !out.is_empty() {
            out.push(' ');
        }
        blank = false;
        out.push(c);
    }
    out
}

/// `plainLabel`: a laid-out label as one line of plain text.
pub(super) fn plain_label(label: &MeasuredLabel) -> String {
    let lines: Vec<String> = label
        .lines
        .iter()
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect())
        .collect();
    collapse(&lines.join(" "))
}

/// Each cause's AST id (`cause:<i>.<j>…`), by arena index.
fn ast_ids(model: &IshikawaModel) -> Vec<String> {
    let mut ids = vec![String::new(); model.arena.len()];
    let mut stack: Vec<(usize, String)> = model
        .causes
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, format!("cause:{}", i + 1)))
        .collect();
    while let Some((c, id)) = stack.pop() {
        for (j, &child) in model.arena[c].causes.iter().enumerate() {
            stack.push((child, format!("{id}.{}", j + 1)));
        }
        ids[c] = id;
    }
    ids
}

/// Writes the whole `<svg>` document.
pub(crate) fn render(model: &IshikawaModel, ctx: &RenderContext<'_>) -> String {
    let l = layout::layout(model, ctx);
    let paint = Paints {
        line: ctx.theme.color("lineColor"),
        fill: ctx.theme.color("mainBkg"),
        text: ctx.theme.color("textColor"),
    };
    let mut w = ctx.writer("ishikawa");
    let title = model
        .title
        .as_deref()
        .map(collapse)
        .filter(|t| !t.is_empty())
        .or_else(|| l.head.as_ref().map(|h| plain_label(&h.label.text)))
        .unwrap_or_default();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "ishikawa",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: layout::use_max_width(ctx),
            title: &title,
            desc: "",
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    if let Some(head) = &l.head {
        let ids = ast_ids(model);
        w.open("g", &[("class", "ishikawa".into())]);
        if let Some(spine) = &l.spine {
            draw_line(
                &mut w,
                &paint,
                spine,
                layout::BONE_STROKE,
                "ishikawa-spine",
                "effect",
            );
        }
        w.open(
            "g",
            &[
                ("class", "ishikawa-head-group".into()),
                ("data-ast", "effect".into()),
            ],
        );
        let d = PathBuilder::new()
            .move_to(head.top.x, head.top.y)
            .line_to(head.bottom.x, head.bottom.y)
            .quad_to(head.control.x, head.control.y, head.top.x, head.top.y)
            .close()
            .done();
        w.outline(
            OutlineRole::Node,
            OutlineTag::Path,
            &[
                ("class", "ishikawa-head".into()),
                ("d", d.into()),
                ("fill", paint.fill.as_str().into()),
                ("stroke", paint.line.as_str().into()),
                ("stroke-width", OUTLINE_STROKE.into()),
            ],
        );
        let weight = HEAD_WEIGHT.to_string();
        label(
            &mut w,
            &head.label,
            &head.label.text,
            &[
                ("class", "ishikawa-head-label".into()),
                ("data-id", "effect".into()),
                ("fill", paint.text.as_str().into()),
                ("font-size", HEAD_FONT_SIZE.into()),
                ("font-weight", weight.as_str().into()),
            ],
        );
        w.close();
        for pair in &l.pairs {
            w.open("g", &[("class", "ishikawa-pair".into())]);
            for cause in pair {
                let id = ids[cause.cause].as_str();
                draw_bone(&mut w, &paint, &cause.bone, "ishikawa-branch", id);
                w.open(
                    "g",
                    &[
                        ("class", "ishikawa-label-group".into()),
                        ("data-ast", id.into()),
                    ],
                );
                let f = cause.frame;
                w.outline(
                    OutlineRole::Node,
                    OutlineTag::Rect,
                    &[
                        ("class", "ishikawa-label-box".into()),
                        ("x", f.x.into()),
                        ("y", f.y.into()),
                        ("width", f.width.into()),
                        ("height", f.height.into()),
                        ("fill", paint.fill.as_str().into()),
                        ("stroke", paint.line.as_str().into()),
                        ("stroke-width", OUTLINE_STROKE.into()),
                    ],
                );
                label(
                    &mut w,
                    &cause.label,
                    &cause.label.text,
                    &[
                        ("class", "ishikawa-label cause".into()),
                        ("data-id", id.into()),
                        ("fill", paint.text.as_str().into()),
                        ("font-size", l.label_size.into()),
                    ],
                );
                w.close();
                for sub in &cause.subs {
                    let id = ids[sub.cause].as_str();
                    w.open(
                        "g",
                        &[
                            ("class", "ishikawa-sub-group".into()),
                            ("data-ast", id.into()),
                        ],
                    );
                    draw_bone(&mut w, &paint, &sub.bone, "ishikawa-sub-branch", id);
                    let class = format!("ishikawa-label {}", sub.kind);
                    let text = &sub.label.text;
                    let mut aligned = text.clone();
                    aligned.left = true;
                    aligned.indents = text
                        .widths
                        .iter()
                        .enumerate()
                        .map(|(i, width)| {
                            text.indents.get(i).copied().unwrap_or(0.0) + text.width - width
                        })
                        .collect();
                    label(
                        &mut w,
                        &sub.label,
                        &aligned,
                        &[
                            ("class", class.as_str().into()),
                            ("data-id", id.into()),
                            ("fill", paint.text.as_str().into()),
                            ("font-size", l.label_size.into()),
                        ],
                    );
                    w.close();
                }
            }
            w.close();
        }
        w.close();
    }
    w.close();
    w.finish()
}

fn draw_line(
    w: &mut SvgWriter,
    paint: &Paints,
    s: &layout::Segment,
    stroke: f64,
    class: &str,
    id: &str,
) {
    w.outline(
        OutlineRole::Edge,
        OutlineTag::Line,
        &[
            ("class", class.into()),
            ("data-id", id.into()),
            ("x1", s.x1.into()),
            ("y1", s.y1.into()),
            ("x2", s.x2.into()),
            ("y2", s.y2.into()),
            ("fill", "none".into()),
            ("stroke", paint.line.as_str().into()),
            ("stroke-width", stroke.into()),
        ],
    );
}

fn draw_bone(w: &mut SvgWriter, paint: &Paints, bone: &Bone, class: &str, id: &str) {
    draw_line(w, paint, &bone.seg, bone.stroke, class, id);
    let a = bone.arrow;
    if a.tip.x == a.left.x && a.tip.y == a.left.y {
        return;
    }
    let d = PathBuilder::new()
        .move_to(a.tip.x, a.tip.y)
        .line_to(a.left.x, a.left.y)
        .line_to(a.right.x, a.right.y)
        .close()
        .done();
    w.leaf(
        "path",
        &[
            ("class", "ishikawa-arrow".into()),
            ("data-id", id.into()),
            ("d", d.into()),
            ("fill", paint.line.as_str().into()),
        ],
    );
}

/// A placed label, centred in its box, its lines laid out as `text`.
fn label(w: &mut SvgWriter, p: &Placed, text: &MeasuredLabel, attrs: &[(&str, Attr<'_>)]) {
    w.label(text, p.x + p.width / 2.0, p.y + p.height / 2.0, attrs);
}
