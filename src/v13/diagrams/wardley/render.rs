//! Paints a laid-out Wardley map. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-wardley`.

use super::layout::{
    layout, AcceleratorLayout, Anchor, Baseline, Glyph, PlacedText, Point, Segment, WardleyLayout,
    ACC_STROKE, ANNOTATION_BOX_STROKE, ANNOTATION_STROKE, AXIS_STROKE, BOLD, DOT_STROKE,
    GRID_STROKE, LINK_STROKE, NODE_STROKE, PIPE_JOIN_STROKE, PIPE_STROKE, STAGE_STROKE,
    TREND_STROKE,
};
use super::{NodeClass, Strategy, WardleyModel};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{rotate, set_attr, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::text::Markup;
use crate::v13::diagrams::charts_common::truthy;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const UNUSED: &str = "currentColor";
const WHITE: &str = "white";

/// `Paints`.
struct Paints {
    background: String,
    axis: String,
    axis_text: String,
    grid: String,
    component_fill: String,
    component_stroke: String,
    component_label: String,
    link: String,
    evolution: String,
    annotation_stroke: String,
    annotation_text: String,
    annotation_fill: String,
}

fn paints(ctx: &RenderContext<'_>, l: &WardleyLayout) -> Paints {
    let th = &ctx.theme;
    let read = |name: &str, used: bool| {
        if used {
            th.color(name)
        } else {
            UNUSED.to_string()
        }
    };
    let arrows = !l.accelerators.is_empty() || !l.deaccelerators.is_empty();
    let annotated = !l.annotations.is_empty() || l.annotations_box.is_some();
    let background = th.color("wardleyBackgroundColor");
    let axis = th.color("wardleyAxisColor");
    let axis_text = th.color("wardleyAxisTextColor");
    let grid = read("wardleyGridColor", !l.grid.is_empty());
    let component_fill = read(
        "wardleyComponentFill",
        l.nodes.iter().any(|n| n.glyph != Glyph::None),
    );
    let component_stroke = read("wardleyComponentStroke", !l.nodes.is_empty() || arrows);
    let component_label = read(
        "wardleyComponentLabelColor",
        l.nodes.iter().any(|n| n.class != NodeClass::Anchor),
    );
    let link = read(
        "wardleyLinkStroke",
        !l.links.is_empty() || l.pipelines.iter().any(|p| !p.joins.is_empty()),
    );
    let evolution = read("wardleyEvolutionStroke", !l.trends.is_empty());
    let annotation_stroke = read("wardleyAnnotationStroke", annotated);
    let annotation_text = read("wardleyAnnotationTextColor", annotated);
    let annotation_fill = read("wardleyAnnotationFill", annotated);
    Paints {
        background,
        axis,
        axis_text,
        grid,
        component_fill,
        component_stroke,
        component_label,
        link,
        evolution,
        annotation_stroke,
        annotation_text,
        annotation_fill,
    }
}

/// `plain`: one plain run, drawn as a `<text>` at the text's point.
fn plain(t: &PlacedText) -> bool {
    let lines = &t.label.lines;
    if t.markup != Markup::Plain || lines.len() > 1 {
        return false;
    }
    match lines.first() {
        None => true,
        Some(line) => line.len() <= 1 && line.first().is_none_or(|r| r.is_plain()),
    }
}

/// `text`.
fn text(w: &mut SvgWriter, t: &PlacedText, attrs: &[(&str, Attr<'_>)]) {
    let transform = (t.rotate != 0.0).then(|| rotate(t.rotate, Some((t.at.x, t.at.y))));
    let weight = if t.font.weight == BOLD {
        Attr::Str("bold")
    } else {
        Attr::None
    };
    let mut a: Attrs<'_> = attrs.to_vec();
    set_attr(&mut a, "x", t.at.x.into());
    set_attr(&mut a, "y", t.at.y.into());
    set_attr(&mut a, "font-size", t.font.size.into());
    set_attr(&mut a, "font-weight", weight);
    if !plain(t) {
        set_attr(&mut a, "transform", transform.as_deref().into());
        w.label_with(
            &t.label,
            t.anchor == Anchor::Start || t.label.left,
            t.x + t.width / 2.0,
            t.y + t.height / 2.0,
            &a,
        );
        return;
    }
    set_attr(
        &mut a,
        "text-anchor",
        match t.anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
        }
        .into(),
    );
    set_attr(
        &mut a,
        "dominant-baseline",
        match t.baseline {
            Baseline::Auto => Attr::None,
            Baseline::Middle => "middle".into(),
            Baseline::Central => "central".into(),
        },
    );
    set_attr(&mut a, "transform", transform.as_deref().into());
    w.open("text", &a);
    w.text(&t.text);
    w.close();
}

fn ends<'a>(s: &Segment) -> [(&'a str, Attr<'a>); 4] {
    [
        ("x1", s.0.x.into()),
        ("y1", s.0.y.into()),
        ("x2", s.1.x.into()),
        ("y2", s.1.y.into()),
    ]
}

fn closed(points: &[Point]) -> String {
    let mut b = PathBuilder::new();
    b.move_to(points[0].x, points[0].y);
    for p in &points[1..] {
        b.line_to(p.x, p.y);
    }
    b.close().done()
}

fn head(w: &mut SvgWriter, triangle: &[Point; 3], cls: &str, ast: &str, fill: &str) {
    w.leaf(
        "path",
        &[
            ("class", cls.into()),
            ("data-id", ast.into()),
            ("d", closed(triangle).into()),
            ("fill", fill.into()),
            ("stroke", "none".into()),
        ],
    );
}

/// `renderWardley`.
pub(crate) fn render(model: &WardleyModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    let max_width = match ctx.config.at("wardley-beta.useMaxWidth") {
        None => true,
        Some(v) => truthy(v),
    };
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "wardley",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open("g", &[("class", "wardley-map".into())]);

    // `drawFrame`.
    w.leaf(
        "rect",
        &[
            ("class", "wardley-background".into()),
            ("x", b.x.into()),
            ("y", b.y.into()),
            ("width", b.width.into()),
            ("height", b.height.into()),
            ("fill", paint.background.as_str().into()),
        ],
    );
    if let Some(t) = &l.title {
        let ast = model.title_ast.as_deref();
        text(
            &mut w,
            t,
            &[
                ("class", "wardley-title".into()),
                ("data-id", ast.into()),
                ("data-ast", ast.into()),
                ("fill", paint.axis_text.as_str().into()),
            ],
        );
    }
    w.open("g", &[("class", "wardley-axes".into())]);
    for s in [&l.axis_x, &l.axis_y] {
        let mut a: Attrs<'_> = ends(s).to_vec();
        a.push(("stroke", paint.axis.as_str().into()));
        a.push(("stroke-width", AXIS_STROKE.into()));
        w.leaf("line", &a);
    }
    text(
        &mut w,
        &l.x_label,
        &[
            ("class", "wardley-axis-label wardley-axis-label-x".into()),
            ("fill", paint.axis_text.as_str().into()),
        ],
    );
    text(
        &mut w,
        &l.y_label,
        &[
            ("class", "wardley-axis-label wardley-axis-label-y".into()),
            ("fill", paint.axis_text.as_str().into()),
        ],
    );
    w.close();

    // `drawStages`.
    let evolution = model.evolution.as_ref().map(|e| e.ast.as_str());
    w.open(
        "g",
        &[
            ("class", "wardley-stages".into()),
            ("data-id", evolution.into()),
            ("data-ast", evolution.into()),
        ],
    );
    for s in &l.stages {
        if let Some(d) = &s.divider {
            let mut a: Attrs<'_> = ends(d).to_vec();
            a.extend([
                ("stroke", paint.axis.as_str().into()),
                ("stroke-width", STAGE_STROKE.into()),
                ("stroke-dasharray", "5 5".into()),
                ("opacity", 0.8.into()),
            ]);
            w.leaf("line", &a);
        }
        text(
            &mut w,
            &s.label,
            &[
                ("class", "wardley-stage-label".into()),
                ("fill", paint.axis_text.as_str().into()),
            ],
        );
    }
    w.close();

    // `drawGrid`.
    if !l.grid.is_empty() {
        w.open("g", &[("class", "wardley-grid".into())]);
        for g in &l.grid {
            let mut a: Attrs<'_> = ends(g).to_vec();
            a.extend([
                ("stroke", paint.grid.as_str().into()),
                ("stroke-width", GRID_STROKE.into()),
                ("stroke-dasharray", "2 6".into()),
            ]);
            w.leaf("line", &a);
        }
        w.close();
    }

    // `drawPipelines`.
    if !l.pipelines.is_empty() {
        w.open("g", &[("class", "wardley-pipelines".into())]);
        for p in &l.pipelines {
            w.leaf(
                "rect",
                &[
                    ("class", "wardley-pipeline-box".into()),
                    ("data-id", p.ast.as_str().into()),
                    ("data-ast", p.ast.as_str().into()),
                    ("x", p.bx.x.into()),
                    ("y", p.bx.y.into()),
                    ("width", p.bx.width.into()),
                    ("height", p.bx.height.into()),
                    ("fill", "none".into()),
                    ("stroke", paint.axis.as_str().into()),
                    ("stroke-width", PIPE_STROKE.into()),
                    ("rx", 4.0.into()),
                    ("ry", 4.0.into()),
                ],
            );
        }
        w.close();
        if l.pipelines.iter().any(|p| !p.joins.is_empty()) {
            w.open("g", &[("class", "wardley-pipeline-links".into())]);
            for p in &l.pipelines {
                for j in &p.joins {
                    let mut a: Attrs<'_> = vec![
                        ("class", "wardley-pipeline-evolution-link".into()),
                        ("data-id", p.ast.as_str().into()),
                    ];
                    a.extend(ends(j));
                    a.extend([
                        ("stroke", paint.link.as_str().into()),
                        ("stroke-width", PIPE_JOIN_STROKE.into()),
                        ("stroke-dasharray", "4 4".into()),
                    ]);
                    w.leaf("line", &a);
                }
            }
            w.close();
        }
    }

    // `drawLinks`.
    if !l.links.is_empty() {
        w.open("g", &[("class", "wardley-links".into())]);
        for link in &l.links {
            let mut a: Attrs<'_> = vec![
                (
                    "class",
                    if link.dashed {
                        "wardley-link wardley-link--dashed"
                    } else {
                        "wardley-link"
                    }
                    .into(),
                ),
                ("data-id", link.ast.as_str().into()),
                ("data-ast", link.ast.as_str().into()),
            ];
            a.extend(ends(&(link.from, link.to)));
            a.push(("stroke", paint.link.as_str().into()));
            a.push(("stroke-width", LINK_STROKE.into()));
            if link.dashed {
                a.push(("stroke-dasharray", "6 6".into()));
            }
            w.leaf("line", &a);
            for t in link.heads.iter().flatten() {
                head(&mut w, t, "wardley-link-head", &link.ast, &paint.link);
            }
        }
        for link in &l.links {
            if let Some(t) = &link.label {
                text(
                    &mut w,
                    t,
                    &[
                        ("class", "wardley-link-label".into()),
                        ("data-id", link.ast.as_str().into()),
                        ("fill", paint.axis_text.as_str().into()),
                    ],
                );
            }
        }
        w.close();
    }

    // `drawTrends`.
    if !l.trends.is_empty() {
        w.open("g", &[("class", "wardley-trends".into())]);
        for t in &l.trends {
            let mut a: Attrs<'_> = vec![
                ("class", "wardley-trend".into()),
                ("data-id", t.ast.as_str().into()),
                ("data-ast", t.ast.as_str().into()),
            ];
            a.extend(ends(&(t.from, t.to)));
            a.extend([
                ("stroke", paint.evolution.as_str().into()),
                ("stroke-width", TREND_STROKE.into()),
                ("stroke-dasharray", "4 4".into()),
            ]);
            w.leaf("line", &a);
            head(
                &mut w,
                &t.head,
                "wardley-trend-head",
                &t.ast,
                &paint.evolution,
            );
        }
        w.close();
    }

    // `drawNodes`.
    if !l.nodes.is_empty() {
        w.open("g", &[("class", "wardley-nodes".into())]);
        for n in &l.nodes {
            let p = n.point;
            let cls = format!("wardley-node wardley-node--{}", n.class.name());
            w.open(
                "g",
                &[
                    ("class", cls.into()),
                    ("data-id", n.ast.as_str().into()),
                    ("data-ast", n.ast.as_str().into()),
                ],
            );
            if let Some((strategy, r)) = n.overlay {
                let (cls, fill, stroke) = match strategy {
                    Strategy::Outsource => ("wardley-outsource-overlay", "#666", None),
                    Strategy::Buy => ("wardley-buy-overlay", "#ccc", None),
                    Strategy::Build => ("wardley-build-overlay", "#eee", Some("#000")),
                    Strategy::Market => ("wardley-market-overlay", WHITE, None),
                };
                w.leaf(
                    "circle",
                    &[
                        ("class", cls.into()),
                        ("cx", p.x.into()),
                        ("cy", p.y.into()),
                        ("r", r.into()),
                        ("fill", fill.into()),
                        (
                            "stroke",
                            stroke.unwrap_or(paint.component_stroke.as_str()).into(),
                        ),
                        ("stroke-width", NODE_STROKE.into()),
                    ],
                );
            }
            let stroke = [
                ("stroke", Attr::from(paint.component_stroke.as_str())),
                ("stroke-width", NODE_STROKE.into()),
            ];
            if n.glyph == Glyph::Circle {
                let mut a: Attrs<'_> = vec![
                    ("cx", p.x.into()),
                    ("cy", p.y.into()),
                    ("r", n.radius.into()),
                    ("fill", paint.component_fill.as_str().into()),
                ];
                a.extend(stroke.clone());
                w.leaf("circle", &a);
            }
            if let Some((dots, r)) = &n.market {
                let [a0, b0, c0] = *dots;
                for (from, to) in [(a0, b0), (b0, c0), (c0, a0)] {
                    let mut a: Attrs<'_> = vec![("class", "wardley-market-line".into())];
                    a.extend(ends(&(from, to)));
                    a.extend(stroke.clone());
                    w.leaf("line", &a);
                }
                for d in dots {
                    w.leaf(
                        "circle",
                        &[
                            ("class", "wardley-market-dot".into()),
                            ("cx", d.x.into()),
                            ("cy", d.y.into()),
                            ("r", (*r).into()),
                            ("fill", WHITE.into()),
                            ("stroke", paint.component_stroke.as_str().into()),
                            ("stroke-width", DOT_STROKE.into()),
                        ],
                    );
                }
            }
            if n.glyph == Glyph::Square {
                let mut a: Attrs<'_> = vec![
                    ("x", (p.x - n.radius).into()),
                    ("y", (p.y - n.radius).into()),
                    ("width", (n.radius * 2.0).into()),
                    ("height", (n.radius * 2.0).into()),
                    ("fill", paint.component_fill.as_str().into()),
                ];
                a.extend(stroke.clone());
                w.leaf("rect", &a);
            }
            if let Some((line, width)) = &n.inertia {
                let mut a: Attrs<'_> = vec![("class", "wardley-inertia".into())];
                a.extend(ends(line));
                a.push(("stroke", paint.component_stroke.as_str().into()));
                a.push(("stroke-width", (*width).into()));
                w.leaf("line", &a);
            }
            text(
                &mut w,
                &n.label,
                &[
                    ("class", "wardley-node-label".into()),
                    ("data-id", n.ast.as_str().into()),
                    (
                        "fill",
                        if n.class == NodeClass::Anchor {
                            paint.axis_text.as_str()
                        } else {
                            paint.component_label.as_str()
                        }
                        .into(),
                    ),
                ],
            );
            w.close();
        }
        w.close();
    }

    // `drawAnnotations`.
    if !l.annotations.is_empty() || l.annotations_box.is_some() {
        w.open("g", &[("class", "wardley-annotations".into())]);
        for a in &l.annotations {
            w.open(
                "g",
                &[
                    ("class", "wardley-annotation".into()),
                    ("data-id", a.ast.as_str().into()),
                    ("data-ast", a.ast.as_str().into()),
                ],
            );
            w.leaf(
                "circle",
                &[
                    ("cx", a.point.x.into()),
                    ("cy", a.point.y.into()),
                    ("r", a.radius.into()),
                    ("fill", paint.annotation_fill.as_str().into()),
                    ("stroke", paint.annotation_stroke.as_str().into()),
                    ("stroke-width", ANNOTATION_STROKE.into()),
                ],
            );
            text(
                &mut w,
                &a.label,
                &[
                    ("data-id", a.ast.as_str().into()),
                    ("fill", paint.annotation_text.as_str().into()),
                ],
            );
            w.close();
        }
        if let Some(bx) = &l.annotations_box {
            w.open(
                "g",
                &[
                    ("class", "wardley-annotations-box".into()),
                    ("data-id", bx.ast.as_str().into()),
                    ("data-ast", bx.ast.as_str().into()),
                ],
            );
            w.leaf(
                "rect",
                &[
                    ("x", bx.bx.x.into()),
                    ("y", bx.bx.y.into()),
                    ("width", bx.bx.width.into()),
                    ("height", bx.bx.height.into()),
                    ("fill", paint.annotation_fill.as_str().into()),
                    ("stroke", paint.annotation_stroke.as_str().into()),
                    ("stroke-width", ANNOTATION_BOX_STROKE.into()),
                    ("rx", 4.0.into()),
                    ("ry", 4.0.into()),
                ],
            );
            for t in &bx.lines {
                text(
                    &mut w,
                    t,
                    &[("fill", paint.annotation_text.as_str().into())],
                );
            }
            w.close();
        }
        w.close();
    }

    // `drawNotes`.
    if !l.notes.is_empty() {
        w.open("g", &[("class", "wardley-notes".into())]);
        for n in &l.notes {
            text(
                &mut w,
                &n.label,
                &[
                    ("data-id", n.ast.as_str().into()),
                    ("data-ast", n.ast.as_str().into()),
                    ("fill", paint.axis_text.as_str().into()),
                ],
            );
        }
        w.close();
    }
    accelerators(&mut w, &paint, "wardley-accelerators", &l.accelerators);
    accelerators(&mut w, &paint, "wardley-deaccelerators", &l.deaccelerators);
    w.close();
    w.close();
    w.finish()
}

fn accelerators(w: &mut SvgWriter, paint: &Paints, cls: &str, arrows: &[AcceleratorLayout]) {
    if arrows.is_empty() {
        return;
    }
    w.open("g", &[("class", cls.into())]);
    for a in arrows {
        w.leaf(
            "path",
            &[
                ("data-id", a.ast.as_str().into()),
                ("data-ast", a.ast.as_str().into()),
                ("d", closed(&a.outline).into()),
                ("fill", WHITE.into()),
                ("stroke", paint.component_stroke.as_str().into()),
                ("stroke-width", ACC_STROKE.into()),
            ],
        );
        text(
            w,
            &a.label,
            &[
                ("data-id", a.ast.as_str().into()),
                ("fill", paint.axis_text.as_str().into()),
            ],
        );
    }
    w.close();
}
