//! Paints a laid-out cynefin diagram. Ports `src/render/{render,paint,path}.ts` of
//! `@mermaid-js/diagram-cynefin`.

use super::layout::{
    layout, Badge, Curve, Font, BADGE_RADIUS, BOLD, ELLIPSE_STROKE_WIDTH, ITEM_STROKE,
};
use super::{CynefinModel, Domain, DOMAIN_NAMES};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::shared::layout::PlacedLabel;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

/// `paints`: (backgrounds by domain, boundary, cliff, arrow, text, label).
struct Paints {
    background: [String; 5],
    boundary: String,
    cliff: String,
    arrow: String,
    text: String,
    label: String,
}

fn curve_data(c: &Curve) -> String {
    let mut b = PathBuilder::new();
    b.move_to(c.from.x, c.from.y);
    for s in &c.segments {
        b.curve_to(s[0].x, s[0].y, s[1].x, s[1].y, s[2].x, s[2].y);
    }
    b.done()
}

fn font_attrs(f: &Font) -> [(&'static str, Attr<'static>); 3] {
    [
        ("font-size", f.key.size.into()),
        (
            "font-weight",
            if f.key.weight >= BOLD {
                "bold".into()
            } else {
                Attr::None
            },
        ),
        (
            "font-style",
            if f.italic {
                "italic".into()
            } else {
                Attr::None
            },
        ),
    ]
}

fn label(w: &mut SvgWriter, p: &PlacedLabel, font: &Font, attrs: &[(&str, Attr<'_>)]) {
    let mut a = attrs.to_vec();
    a.extend(font_attrs(font));
    w.label(&p.text, p.x + p.width / 2.0, p.y + p.height / 2.0, &a);
}

/// `renderCynefin`.
pub(crate) fn render(model: &CynefinModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let th = &ctx.theme;
    let bg = |n: &str| th.color(n);
    let complex = bg("cynefinComplexBg");
    let complicated = bg("cynefinComplicatedBg");
    let chaotic = bg("cynefinChaoticBg");
    let clear = bg("cynefinClearBg");
    let confusion = bg("cynefinConfusionBg");
    let paint = Paints {
        background: [complex, complicated, clear, chaotic, confusion],
        boundary: th.color("cynefinBoundaryColor"),
        cliff: th.color("cynefinCliffColor"),
        arrow: th.color("cynefinArrowColor"),
        text: th.color("cynefinTextColor"),
        label: th.color("cynefinLabelColor"),
    };
    let bgd = |d: Domain| paint.background[d].as_str();
    let font = th.font("fontFamily");
    let mut w = SvgWriter::new();
    let v = l.view_box;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "cynefin",
            role_description: None,
            view_box: bounds_view_box(v.x, v.y, v.width, v.height),
            max_width: ctx.config.flag("cynefin.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open(
        "g",
        &[("transform", translate(l.offset.x, l.offset.y).into())],
    );

    // `drawCanvas`.
    w.open("g", &[("class", "cynefin-backgrounds".into())]);
    for q in &l.quadrants {
        w.leaf(
            "rect",
            &[
                ("class", "cynefinDomain".into()),
                ("data-id", DOMAIN_NAMES[q.name].into()),
                ("data-ast", q.ast.as_deref().into()),
                ("x", q.rect.x.into()),
                ("y", q.rect.y.into()),
                ("width", q.rect.width.into()),
                ("height", q.rect.height.into()),
                ("fill", bgd(q.name).into()),
                ("fill-opacity", 0.4.into()),
                ("stroke", "none".into()),
            ],
        );
    }
    w.close();
    w.open("g", &[("class", "cynefin-boundaries".into())]);
    for c in [&l.fold, &l.horizon] {
        w.leaf(
            "path",
            &[
                ("class", "cynefinBoundary".into()),
                ("fill", "none".into()),
                ("stroke", paint.boundary.as_str().into()),
                ("stroke-width", l.strokes.boundary.into()),
                ("stroke-dasharray", "6 3".into()),
                ("d", curve_data(c).into()),
            ],
        );
    }
    w.leaf(
        "path",
        &[
            ("class", "cynefinCliff".into()),
            ("d", curve_data(&l.cliff).into()),
            ("fill", "none".into()),
            ("stroke", paint.cliff.as_str().into()),
            ("stroke-width", l.strokes.cliff.into()),
        ],
    );
    w.close();
    let e = &l.confusion;
    let (x, y) = (e.center.x, e.center.y);
    let d = PathBuilder::new()
        .move_to(x - e.rx, y)
        .arc_to(e.rx, e.ry, 0.0, true, true, x + e.rx, y)
        .arc_to(e.rx, e.ry, 0.0, true, true, x - e.rx, y)
        .close()
        .done();
    w.leaf(
        "path",
        &[
            ("class", "cynefinConfusion".into()),
            ("data-id", "confusion".into()),
            ("data-ast", e.ast.as_deref().into()),
            ("d", d.into()),
            ("fill", bgd(super::CONFUSION).into()),
            ("fill-opacity", 0.5.into()),
            ("stroke", paint.boundary.as_str().into()),
            ("stroke-width", ELLIPSE_STROKE_WIDTH.into()),
            ("stroke-dasharray", "4 2".into()),
        ],
    );

    // `drawTexts`.
    w.open("g", &[("class", "cynefin-labels".into())]);
    for t in &l.labels {
        label(
            &mut w,
            &t.label,
            &l.fonts.label,
            &[
                ("class", "cynefinDomainLabel".into()),
                ("data-id", DOMAIN_NAMES[t.domain].into()),
                ("fill", paint.label.as_str().into()),
            ],
        );
    }
    w.close();
    if l.show_descriptions {
        w.open("g", &[("class", "cynefin-subtitles".into())]);
        for t in &l.subtitles {
            label(
                &mut w,
                &t.label,
                &l.fonts.subtitle,
                &[
                    ("class", "cynefinSubtitle".into()),
                    ("data-id", DOMAIN_NAMES[t.domain].into()),
                    ("fill", paint.text.as_str().into()),
                ],
            );
        }
        w.close();
    }

    // `drawItems`.
    w.open("g", &[("class", "cynefin-items".into())]);
    let badge = |w: &mut SvgWriter, b: &Badge, attrs: &[(&str, Attr<'_>)]| {
        let mut a = attrs.to_vec();
        a.extend([
            ("x", 0.0.into()),
            ("y", 0.0.into()),
            ("width", b.rect.width.into()),
            ("height", b.rect.height.into()),
            ("rx", BADGE_RADIUS.into()),
            ("ry", BADGE_RADIUS.into()),
            ("fill", bgd(b.domain).into()),
            ("stroke", paint.boundary.as_str().into()),
            ("stroke-width", ITEM_STROKE.into()),
        ]);
        w.leaf("rect", &a);
        let p = &b.label;
        let mut la: Vec<(&str, Attr<'_>)> = vec![("class", "cynefinItemText".into())];
        la.extend(font_attrs(&l.fonts.item));
        la.push(("fill", paint.text.as_str().into()));
        w.label(
            &p.text,
            p.x + p.width / 2.0 - b.rect.x,
            p.y + p.height / 2.0 - b.rect.y,
            &la,
        );
    };
    for item in &l.items {
        let (ast, id) = item.item.as_ref().map_or(("", ""), |(a, i)| (a, i));
        w.open(
            "g",
            &[
                ("data-id", id.into()),
                ("data-ast", ast.into()),
                ("transform", translate(item.rect.x, item.rect.y).into()),
            ],
        );
        badge(
            &mut w,
            item,
            &[
                ("class", "cynefinItem".into()),
                ("fill-opacity", 0.95.into()),
            ],
        );
        w.close();
    }
    if let Some(more) = &l.overflow {
        w.open(
            "g",
            &[("transform", translate(more.rect.x, more.rect.y).into())],
        );
        badge(
            &mut w,
            more,
            &[
                ("class", "cynefinItemOverflow".into()),
                ("fill-opacity", 0.6.into()),
                ("stroke-dasharray", "3 2".into()),
            ],
        );
        w.close();
    }
    w.close();

    // `drawTransitions`.
    if !l.transitions.is_empty() {
        w.open("g", &[("class", "cynefin-arrows".into())]);
        for t in &l.transitions {
            let id = format!("{}-{}", DOMAIN_NAMES[t.from], DOMAIN_NAMES[t.to]);
            let line = PathBuilder::new()
                .move_to(t.start.x, t.start.y)
                .quad_to(t.control.x, t.control.y, t.end.x, t.end.y)
                .done();
            w.leaf(
                "path",
                &[
                    ("class", "cynefinArrowLine".into()),
                    ("data-id", id.as_str().into()),
                    ("data-ast", t.ast.as_str().into()),
                    ("d", line.into()),
                    ("fill", "none".into()),
                    ("stroke", paint.arrow.as_str().into()),
                    ("stroke-width", l.strokes.arrow.into()),
                ],
            );
            let [a, tip, b] = t.head;
            let head = PathBuilder::new()
                .move_to(a.x, a.y)
                .line_to(tip.x, tip.y)
                .line_to(b.x, b.y)
                .close()
                .done();
            w.leaf(
                "path",
                &[
                    ("class", "cynefinArrowHead".into()),
                    ("data-id", id.as_str().into()),
                    ("d", head.into()),
                    ("fill", paint.arrow.as_str().into()),
                    ("stroke", "none".into()),
                ],
            );
            if let Some(p) = &t.label {
                label(
                    &mut w,
                    p,
                    &l.fonts.transition,
                    &[
                        ("class", "cynefinArrowLabel".into()),
                        ("data-id", id.as_str().into()),
                        ("fill", paint.text.as_str().into()),
                    ],
                );
            }
        }
        w.close();
    }
    if let Some(t) = &l.title {
        label(
            &mut w,
            t,
            &l.fonts.title,
            &[
                ("class", "cynefinTitle".into()),
                ("data-id", "title".into()),
                ("fill", paint.label.as_str().into()),
            ],
        );
    }
    w.close();
    w.close();
    w.finish()
}
