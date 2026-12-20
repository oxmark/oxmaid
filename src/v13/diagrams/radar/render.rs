//! Draws a laid-out radar chart. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-radar`.

use super::layout::{layout, Point};
use super::RadarModel;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{Attr, PathBuilder, SvgWriter};
use crate::v13::diagrams::chart_kit::points_value;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const CURRENT_COLOR: &str = "currentColor";

fn flat(points: &[Point]) -> Attr<'static> {
    Attr::Owned(points_value(points.iter().map(|p| (p.x, p.y))))
}

/// `layoutRadar`, then `renderRadar`.
pub(crate) fn render(model: &RadarModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let theme = &ctx.theme;
    // `paints`
    let scale = theme.palette("cScale");
    let any_text = l.title.is_some() || !l.spokes.is_empty() || !l.legend.is_empty();
    let slot = |s: usize| scale.get(s).map_or(CURRENT_COLOR, String::as_str);
    let axis = if l.spokes.is_empty() {
        CURRENT_COLOR.to_string()
    } else {
        theme.color("radarAxisColor")
    };
    let graticule = if l.rings.is_empty() {
        CURRENT_COLOR.to_string()
    } else {
        theme.color("radarGraticuleColor")
    };
    let curve_opacity = theme.number("radarCurveOpacity");
    let graticule_opacity = theme.number("radarGraticuleOpacity");
    let text = if any_text {
        theme.color("textColor")
    } else {
        CURRENT_COLOR.to_string()
    };

    let mut w = SvgWriter::new();
    let font = theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "radar",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("radar.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    let c = l.center;
    for ring in &l.rings {
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![
            ("class", "radarGraticule".into()),
            ("fill", graticule.as_str().into()),
            ("fill-opacity", graticule_opacity.into()),
            ("stroke", graticule.as_str().into()),
            ("stroke-width", l.stroke_graticule.into()),
        ];
        if ring.points.is_empty() {
            attrs.push(("cx", c.x.into()));
            attrs.push(("cy", c.y.into()));
            attrs.push(("r", ring.radius.into()));
            w.leaf("circle", &attrs);
        } else {
            attrs.push(("points", flat(&ring.points)));
            w.leaf("polygon", &attrs);
        }
    }
    for s in &l.spokes {
        let ast = model.axes[s.ast].ast_id.as_str();
        w.open("g", &[("data-id", ast.into()), ("data-ast", ast.into())]);
        w.leaf(
            "line",
            &[
                ("class", "radarAxisLine".into()),
                ("x1", c.x.into()),
                ("y1", c.y.into()),
                ("x2", s.end.x.into()),
                ("y2", s.end.y.into()),
                ("stroke", axis.as_str().into()),
                ("stroke-width", l.stroke_axis.into()),
            ],
        );
        w.label(
            &s.label.text,
            s.label.centre_x(),
            s.label.centre_y(),
            &[
                ("class", "radarAxisLabel".into()),
                ("fill", text.as_str().into()),
                ("font-size", l.font_axis.into()),
            ],
        );
        w.close();
    }
    for curve in &l.curves {
        let fill = slot(curve.slot);
        let class = format!("radarCurve-{}", curve.slot);
        let ast = model.curves[curve.index].head.ast_id.as_str();
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![
            ("class", class.as_str().into()),
            ("data-id", ast.into()),
            ("data-ast", ast.into()),
            ("fill", fill.into()),
            ("fill-opacity", curve_opacity.into()),
            ("stroke", fill.into()),
            ("stroke-width", l.stroke_curve.into()),
        ];
        if l.polygon {
            attrs.push(("points", flat(&curve.points)));
            w.leaf("polygon", &attrs);
        } else {
            let mut p = PathBuilder::new();
            if let Some(first) = curve.points.first() {
                p.move_to(first.x, first.y);
            }
            for s in &curve.segments {
                p.curve_to(s.c1.x, s.c1.y, s.c2.x, s.c2.y, s.to.x, s.to.y);
            }
            let d = p.close().done();
            attrs.push(("d", d.into()));
            w.leaf("path", &attrs);
        }
    }
    for row in &l.legend {
        let fill = slot(row.slot);
        let ast = model.curves[row.index].head.ast_id.as_str();
        let class = format!("radarLegendBox-{}", row.slot);
        w.open("g", &[("data-id", ast.into())]);
        w.leaf(
            "rect",
            &[
                ("class", class.as_str().into()),
                ("data-id", ast.into()),
                ("x", row.swatch.x.into()),
                ("y", row.swatch.y.into()),
                ("width", row.swatch.width.into()),
                ("height", row.swatch.height.into()),
                ("fill", fill.into()),
                ("fill-opacity", curve_opacity.into()),
                ("stroke", fill.into()),
            ],
        );
        w.label_with(
            &row.label.text,
            true,
            row.label.centre_x(),
            row.label.centre_y(),
            &[
                ("class", "radarLegendText".into()),
                ("fill", text.as_str().into()),
                ("font-size", l.font_legend.into()),
            ],
        );
        w.close();
    }
    if let Some(t) = &l.title {
        let ast = model.title_ast_id.as_deref();
        w.label(
            &t.text,
            t.centre_x(),
            t.centre_y(),
            &[
                ("class", "radarTitle".into()),
                ("data-id", ast.into()),
                ("data-ast", ast.into()),
                ("fill", text.as_str().into()),
                ("font-size", l.font_title.into()),
            ],
        );
    }
    w.close();
    w.finish()
}
