//! Radar chart rendering, after Mermaid 12.3's radar `renderer.ts` and
//! `styles.ts`.

use crate::browser_math::BrowserMath;
use std::f64::consts::PI;

use super::{Graticule, Radar};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};
use crate::RenderOptions;

const STYLES: &str = r#"
	.radarTitle {
		font-size: ${themeVariables.fontSize};
		color: ${themeVariables.titleColor};
		dominant-baseline: hanging;
		text-anchor: middle;
	}
	.radarAxisLine {
		stroke: ${radarOptions.axisColor};
		stroke-width: ${radarOptions.axisStrokeWidth};
	}
	.radarAxisLabel {
		font-size: ${radarOptions.axisLabelFontSize}px;
		color: ${radarOptions.axisColor};
	}
	.radarGraticule {
		fill: ${radarOptions.graticuleColor};
		fill-opacity: ${radarOptions.graticuleOpacity};
		stroke: ${radarOptions.graticuleColor};
		stroke-width: ${radarOptions.graticuleStrokeWidth};
	}
	.radarLegendText {
		text-anchor: start;
		font-size: ${radarOptions.legendFontSize}px;
		dominant-baseline: hanging;
	}
	${genIndexStyles(themeVariables, radarOptions)}
	"#;

const INDEX_STYLES: &str = r#"
		.radarCurve-${i} {
			color: ${indexColor};
			fill: ${indexColor};
			fill-opacity: ${radarOptions.curveOpacity};
			stroke: ${indexColor};
			stroke-width: ${radarOptions.curveStrokeWidth};
		}
		.radarLegendBox-${i} {
			fill: ${indexColor};
			fill-opacity: ${radarOptions.curveOpacity};
			stroke: ${indexColor};
		}
		"#;

/// `cleanAndMerge(a, b)`: `b` deep-merged over `a`, undefined values skipped.
fn merge(a: V, b: V) -> V {
    match (a, b) {
        (V::Obj(a), V::Obj(b)) => {
            let mut out: Vec<(String, V)> = (*a).clone();
            for (k, v) in b.iter() {
                if matches!(v, V::Undef) {
                    continue;
                }
                match out.iter_mut().find(|(x, _)| x == k) {
                    Some(slot) => slot.1 = merge(slot.1.clone(), v.clone()),
                    None => out.push((k.clone(), v.clone())),
                }
            }
            V::Obj(out.into())
        }
        (a, V::Undef) => a,
        (_, b) => b,
    }
}

/// The radar stylesheet. Mermaid reads the default theme's variables with the
/// current ones merged over them (`buildRadarStyleOptions`).
fn diagram_styles(theme: &Theme) -> String {
    let defaults = Theme::compute("default", None).expect("default theme");
    let var = |name: &str| merge(defaults.get(name), theme.get(name));
    let radar = var("radar");
    let mut resolve = |expr: &str| -> String {
        if let Some(name) = expr.strip_prefix("themeVariables.") {
            return var(name).to_js_string();
        }
        if let Some(name) = expr.strip_prefix("radarOptions.") {
            return radar.get(name).to_js_string();
        }
        if expr == "genIndexStyles(themeVariables, radarOptions)" {
            let limit = var("THEME_COLOR_LIMIT").to_num();
            let mut out = String::new();
            let mut i = 0.0;
            while i < limit {
                let color = var(&format!("cScale{}", js_num(i))).to_js_string();
                out.push_str(&fill_with(INDEX_STYLES, &mut |e| match e {
                    "i" => js_num(i),
                    "indexColor" => color.clone(),
                    _ => radar
                        .get(e.trim_start_matches("radarOptions."))
                        .to_js_string(),
                }));
                i += 1.0;
            }
            return out;
        }
        panic!("radar style {expr}")
    };
    fill_with(STYLES, &mut resolve)
}

/// Renders a Radar chart to SVG, as Mermaid 12.3's radar renderer.
pub fn render(chart: &Radar, options: &RenderOptions) -> String {
    let config = &chart.config;
    let raw = config.raw.as_ref();
    let setting = |key: &str| raw.and_then(|r| r.path(&format!("radar.{key}")));
    let number = |key: &str, default: f64| setting(key).and_then(Value::as_f64).unwrap_or(default);
    let width = number("width", 600.0);
    let height = number("height", 600.0);
    let margin_top = number("marginTop", 50.0);
    let margin_bottom = number("marginBottom", 50.0);
    let margin_left = number("marginLeft", 50.0);
    let margin_right = number("marginRight", 50.0);
    let axis_scale = number("axisScaleFactor", 1.0);
    let label_factor = number("axisLabelFactor", 1.05);
    let tension = number("curveTension", 0.17);
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let theme = Theme::resolve(config, "radar");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &diagram_styles(&theme),
        &user_styles(config),
    );

    let mut dom = doc::root(id);
    // drawFrame
    let total_width = width + margin_left + margin_right;
    let total_height = height + margin_top + margin_bottom;
    doc::configure_size(
        &mut dom,
        js_num(total_height),
        js_num(total_width),
        use_max_width,
    );
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(total_width), js_num(total_height)),
    )
    .attr(Dom::ROOT, "overflow", "visible");
    let g = dom.append(Dom::ROOT, "g");
    dom.attr(
        g,
        "transform",
        format!(
            "translate({}, {})",
            js_num(margin_left + width / 2.0),
            js_num(margin_top + height / 2.0)
        ),
    );

    let opts = &chart.options;
    let max = opts.max.unwrap_or_else(|| {
        chart
            .curves
            .iter()
            .map(|c| c.entries.iter().copied().fold(f64::NEG_INFINITY, f64::max))
            .fold(f64::NEG_INFINITY, f64::max)
    });
    let min = opts.min;
    let radius = width.min(height) / 2.0;
    let n = chart.axes.len() as f64;
    let point = |x: f64, y: f64| format!("{},{}", js_num(x), js_num(y));

    // drawGraticule
    let mut i = 0.0;
    while i < opts.ticks {
        let r = radius * (i + 1.0) / opts.ticks;
        match opts.graticule {
            Graticule::Circle => {
                let c = dom.append(g, "circle");
                dom.attr(c, "r", js_num(r))
                    .attr(c, "class", "radarGraticule");
            }
            Graticule::Polygon => {
                let points: Vec<String> = (0..chart.axes.len())
                    .map(|j| {
                        let angle = 2.0 * j as f64 * PI / n - PI / 2.0;
                        point(r * angle.browser_cos(), r * angle.browser_sin())
                    })
                    .collect();
                let p = dom.append(g, "polygon");
                dom.attr(p, "points", points.join(" "))
                    .attr(p, "class", "radarGraticule");
            }
        }
        i += 1.0;
    }

    // drawAxes
    for (i, axis) in chart.axes.iter().enumerate() {
        let angle = 2.0 * i as f64 * PI / n - PI / 2.0;
        let (cos, sin) = (angle.browser_cos(), angle.browser_sin());
        let line = dom.append(g, "line");
        dom.attr(line, "x1", "0")
            .attr(line, "y1", "0")
            .attr(line, "x2", js_num(radius * axis_scale * cos))
            .attr(line, "y2", js_num(radius * axis_scale * sin))
            .attr(line, "class", "radarAxisLine");
        let anchor = if cos > 0.01 {
            "start"
        } else if cos < -0.01 {
            "end"
        } else {
            "middle"
        };
        let baseline = if sin > 0.01 {
            "hanging"
        } else if sin < -0.01 {
            "auto"
        } else {
            "central"
        };
        const LABEL_PAD: f64 = 4.0;
        let text = dom.append(g, "text");
        dom.text(text, axis.label.clone());
        dom.attr(
            text,
            "x",
            js_num(radius * label_factor * cos + LABEL_PAD * cos),
        )
        .attr(
            text,
            "y",
            js_num(radius * label_factor * sin + LABEL_PAD * sin),
        )
        .attr(text, "text-anchor", anchor)
        .attr(text, "dominant-baseline", baseline)
        .attr(text, "class", "radarAxisLabel");
    }

    // drawCurves
    for (index, curve) in chart.curves.iter().enumerate() {
        if curve.entries.len() != chart.axes.len() {
            continue;
        }
        let points: Vec<(f64, f64)> = curve
            .entries
            .iter()
            .enumerate()
            .map(|(i, &entry)| {
                let angle = 2.0 * PI * i as f64 / n - PI / 2.0;
                let clipped = entry.max(min).min(max);
                let r = radius * (clipped - min) / (max - min);
                (r * angle.browser_cos(), r * angle.browser_sin())
            })
            .collect();
        let class = format!("radarCurve-{index}");
        match opts.graticule {
            Graticule::Circle => {
                let p = dom.append(g, "path");
                dom.attr(p, "d", closed_round_curve(&points, tension))
                    .attr(p, "class", class);
            }
            Graticule::Polygon => {
                let p = dom.append(g, "polygon");
                let points: Vec<String> = points.iter().map(|&(x, y)| point(x, y)).collect();
                dom.attr(p, "points", points.join(" "))
                    .attr(p, "class", class);
            }
        }
    }

    // drawLegend
    if opts.show_legend {
        let legend_x = (width / 2.0 + margin_right) * 3.0 / 4.0;
        let legend_y = -(height / 2.0 + margin_top) * 3.0 / 4.0;
        for (index, curve) in chart.curves.iter().enumerate() {
            let item = dom.append(g, "g");
            dom.attr(
                item,
                "transform",
                format!(
                    "translate({}, {})",
                    js_num(legend_x),
                    js_num(legend_y + index as f64 * 20.0)
                ),
            );
            let rect = dom.append(item, "rect");
            dom.attr(rect, "width", "12")
                .attr(rect, "height", "12")
                .attr(rect, "class", format!("radarLegendBox-{index}"));
            let text = dom.append(item, "text");
            dom.attr(text, "x", "16")
                .attr(text, "y", "0")
                .attr(text, "class", "radarLegendText");
            dom.text(text, curve.label.clone());
        }
    }

    let title = chart
        .title
        .clone()
        .or_else(|| config.title.clone())
        .unwrap_or_default();
    let text = dom.append(g, "text");
    dom.attr(text, "class", "radarTitle");
    dom.text(text, title);
    dom.attr(text, "x", "0")
        .attr(text, "y", js_num(-height / 2.0 - margin_top));

    doc::finish(
        dom,
        id,
        "radar",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// Mermaid's `closedRoundCurve`: a closed Catmull-Rom spline.
fn closed_round_curve(points: &[(f64, f64)], tension: f64) -> String {
    let n = points.len();
    if n == 0 {
        return "MNaN,NaN Z".into();
    }
    let mut d = format!("M{},{}", js_num(points[0].0), js_num(points[0].1));
    for i in 0..n {
        let p0 = points[(i + n - 1) % n];
        let p1 = points[i];
        let p2 = points[(i + 1) % n];
        let p3 = points[(i + 2) % n];
        let cp1 = (
            p1.0 + (p2.0 - p0.0) * tension,
            p1.1 + (p2.1 - p0.1) * tension,
        );
        let cp2 = (
            p2.0 - (p3.0 - p1.0) * tension,
            p2.1 - (p3.1 - p1.1) * tension,
        );
        d.push_str(&format!(
            " C{},{} {},{} {},{}",
            js_num(cp1.0),
            js_num(cp1.1),
            js_num(cp2.0),
            js_num(cp2.1),
            js_num(p2.0),
            js_num(p2.1)
        ));
    }
    d + " Z"
}
