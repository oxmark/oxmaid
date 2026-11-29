use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::Write;

use super::{theme, Pie};
use crate::config::Value;
use crate::dom::{escape_text, js_num, normalize_color};
use crate::source::decode_entity_markers;
use crate::svg::{esc, safe_css_value};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::RenderOptions;

const SIZE: f64 = 450.0;
const CENTER: f64 = SIZE / 2.0;
const MARGIN: f64 = 40.0;
const RADIUS: f64 = CENTER - MARGIN;
const LEGEND_ROW: f64 = 22.0;

/// Renders a pie chart to a standalone SVG.
pub fn render(pie: &Pie, options: &RenderOptions) -> String {
    let settings = |name| pie.config.lookup("pie", name);
    let variables = settings("themeVariables");
    let variable = |name: &str| variables.and_then(|vars| vars.get(name));
    let builtin = theme::builtin(pie.config.theme.as_deref());
    let color = |name, fallback| {
        variable(name)
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(fallback)
    };
    let theme_size = |name, fallback| {
        variable(name)
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=1_000_000.0).contains(n))
            .unwrap_or(fallback)
    };
    let font = variable("fontFamily")
        .or_else(|| settings("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or(builtin.font);
    let outer_stroke = theme_size("pieOuterStrokeWidth", 2.0);
    let title_size = theme_size("pieTitleTextSize", 25.0);
    let legend_size = theme_size("pieLegendTextSize", 17.0);
    let label_radius = RADIUS
        * settings("textPosition")
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=1.0).contains(n))
            .unwrap_or(0.75);
    let hole = RADIUS
        * settings("donutHole")
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=0.9).contains(n))
            .unwrap_or(0.0);
    let palette: [Option<&str>; 12] = std::array::from_fn(|i| {
        let key = format!("pie{}", i + 1);
        variable(&key)
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .or_else(|| Some(builtin.colors[i]).filter(|s| !s.is_empty()))
    });
    let title = pie.title.as_deref().unwrap_or_default();
    let legend: Vec<_> = pie
        .sections
        .iter()
        .map(|section| {
            if pie.show_data {
                format!("{} [{}]", section.label, js_num(section.value))
            } else {
                section.label.clone()
            }
        })
        .collect();
    let legend_width = legend
        .iter()
        .map(|s| text_width(s, legend_size))
        .reduce(f64::max);
    let longest = legend_width.unwrap_or(0.0);
    let rows = LEGEND_ROW * legend.len() as f64;
    let mut width = SIZE + MARGIN;
    let mut height = SIZE;
    let (legend_x, legend_y, pie_x, pie_y) =
        match settings("legendPosition").and_then(Value::as_str) {
            Some("center") => (-longest / 2.0 - LEGEND_ROW, -rows / 2.0, 0.0, 0.0),
            Some("top") => {
                height += rows;
                (-longest / 2.0 - LEGEND_ROW, -RADIUS, 0.0, rows + LEGEND_ROW)
            }
            Some("bottom") => {
                height += rows;
                (-longest / 2.0 - LEGEND_ROW, RADIUS + LEGEND_ROW, 0.0, 0.0)
            }
            Some("left") => {
                width += legend_width.map_or(f64::NEG_INFINITY, |w| LEGEND_ROW + w);
                (-RADIUS - LEGEND_ROW, -rows / 2.0, longest + LEGEND_ROW, 0.0)
            }
            _ => {
                width += legend_width.map_or(f64::NEG_INFINITY, |w| LEGEND_ROW + w);
                (216.0, -rows / 2.0, 0.0, 0.0)
            }
        };
    let half_title = text_width(title, title_size) / 2.0;
    let min_x = (CENTER - half_title).min(0.0);
    let width = width.max(CENTER + half_title) - min_x;
    let max_width = settings("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let id = esc(&options.id_prefix);
    let title_id = format!("chart-title-{id}");
    let descr_id = format!("chart-desc-{id}");
    let mut svg = format!(
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" viewBox="{min_x} 0 {width} {height}" role="graphics-document document" aria-roledescription="pie""#
    );
    if max_width {
        let _ = write!(svg, r#" width="100%" style="max-width: {width}px;""#);
    } else {
        let _ = write!(svg, r#" width="{width}" height="{height}""#);
    }
    if pie.acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="{descr_id}""#);
    }
    if pie.acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="{title_id}""#);
    }
    svg.push('>');
    if let Some(title) = &pie.acc_title {
        let _ = write!(svg, r#"<title id="{title_id}">"#);
        svg_text(&mut svg, title);
        svg.push_str("</title>");
    }
    if let Some(descr) = &pie.acc_descr {
        let _ = write!(svg, r#"<desc id="{descr_id}">"#);
        svg_text(&mut svg, descr);
        svg.push_str("</desc>");
    }
    let selector = css_id(&options.id_prefix);
    let _ = write!(svg,
        "<style>\
         {selector} .pieCircle{{stroke:{};stroke-width:{}px;opacity:{};}}\
         {selector} .pieCircle.highlighted{{scale:1.05;opacity:1;}}\
         {selector} .pieCircle.highlightedOnHover:hover{{transition-duration:250ms;scale:1.05;opacity:1;}}\
         {selector} .pieOuterCircle{{stroke:{};stroke-width:{outer_stroke}px;fill:none;}}\
         {selector} .pieTitleText{{text-anchor:middle;font-size:{title_size}px;fill:{};}}\
         {selector} .slice{{font-size:{}px;fill:{};}}\
         {selector} .legend text{{font-size:{legend_size}px;fill:{};}}\
         </style>",
        color("pieStrokeColor", "black"),
        theme_size("pieStrokeWidth", 2.0),
        theme_size("pieOpacity", 0.7).min(1.0),
        color("pieOuterStrokeColor", "black"),
        color("pieTitleTextColor", builtin.title),
        theme_size("pieSectionTextSize", 17.0),
        color("pieSectionTextColor", builtin.section),
        color("pieLegendTextColor", builtin.legend),
    );
    let _ = write!(
        svg,
        r#"<g transform="translate(225,225)" font-family="{}"><g"#,
        esc(font)
    );
    if pie_x != 0.0 || pie_y != 0.0 {
        let _ = write!(svg, r#" transform="translate({pie_x},{pie_y})""#);
    }
    let _ = write!(
        svg,
        r#"><circle cx="0" cy="0" r="{}" class="pieOuterCircle"></circle>"#,
        RADIUS + outer_stroke / 2.0
    );

    // Angles use the visible sum; displayed percentages still use all sections.
    let sum: f64 = pie.sections.iter().map(|s| s.value).sum();
    let visible: Vec<_> = pie
        .sections
        .iter()
        .enumerate()
        .filter(|(_, s)| s.value / sum * 100.0 >= 1.0)
        .collect();
    let visible_sum: f64 = visible.iter().map(|(_, s)| s.value).sum();
    let scale = TAU / visible_sum;
    let mut angle = 0.0;
    let mut labels = String::new();
    let highlight = settings("highlightSlice")
        .and_then(Value::as_str)
        .unwrap_or("");
    for (i, section) in visible {
        let start = angle;
        angle += if scale.is_finite() {
            section.value * scale
        } else {
            section.value / visible_sum * TAU
        };
        let class = match highlight {
            "hover" => "pieCircle highlightedOnHover",
            label if label == section.label => "pieCircle highlighted",
            _ => "pieCircle",
        };
        let _ = write!(svg, r#"<path d="{}""#, arc(start, angle, hole));
        if let Some(fill) = palette[i % palette.len()] {
            let _ = write!(svg, r#" fill="{fill}""#);
        }
        let _ = write!(svg, r#" class="{class}"></path>"#);
        let (x, y) = position(label_radius, (start + angle) / 2.0);
        let percent = (section.value / sum * 100.0).round() as u8;
        let _ = write!(
            labels,
            r#"<text transform="translate({},{})" class="slice" style="text-anchor: middle;">{percent}%</text>"#,
            js_num(x),
            js_num(y)
        );
    }
    svg.push_str(&labels);
    svg.push_str(r#"</g><text x="0" y="-200" class="pieTitleText">"#);
    svg_text(&mut svg, title);
    svg.push_str("</text>");
    for (i, label) in legend.iter().enumerate() {
        let y = legend_y + i as f64 * LEGEND_ROW;
        let _ = write!(
            svg,
            r#"<g class="legend" transform="translate({legend_x},{y})"><rect width="18" height="18""#
        );
        if let Some(fill) = palette[i % palette.len()] {
            let fill = normalize_color(fill).unwrap_or_else(|| fill.to_owned());
            let _ = write!(svg, r#" style="fill: {fill}; stroke: {fill};""#);
        }
        svg.push_str(r#"></rect><text x="22" y="14">"#);
        svg_text(&mut svg, label);
        svg.push_str("</text></g>");
    }
    svg.push_str("</g></svg>");
    svg
}

fn text_width(text: &str, size: f64) -> f64 {
    let text = decode_entity_markers(text);
    let collapsed = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    layout_units(arial_width(&collapsed, size, FontStyle::Regular))
}

fn svg_text(out: &mut String, text: &str) {
    escape_text(&decode_entity_markers(text), out);
}

fn css_id(id: &str) -> String {
    if id.is_empty() {
        return r#"svg[id=""]"#.into();
    }
    let mut out = String::from("#");
    for (i, c) in id.chars().enumerate() {
        if c.is_ascii_alphabetic() || c == '_' || (i > 0 && (c.is_ascii_digit() || c == '-')) {
            out.push(c);
        } else {
            let _ = write!(out, "\\{:x} ", c as u32);
        }
    }
    out
}

fn position(r: f64, theta: f64) -> (f64, f64) {
    let angle = theta - FRAC_PI_2;
    (r * angle.cos(), r * angle.sin())
}

fn arc(start: f64, end: f64, hole: f64) -> String {
    use crate::svg::Decimal;
    let round = |n: f64| Decimal((n * 1000.0 + 0.5).floor() / 1000.0);
    let point = |r, a| {
        let (x, y) = position(r, a);
        format!("{},{}", round(x), round(y))
    };
    let outer_start = point(RADIUS, start);
    let mut path = format!("M{outer_start}");
    if end - start > TAU - 1e-12 {
        let opposite = point(RADIUS, start + PI);
        let _ = write!(
            path,
            "A185,185,0,1,1,{opposite}A185,185,0,1,1,{outer_start}"
        );
        if hole > 0.0 {
            let r = round(hole);
            let inner_start = point(hole, end);
            let opposite = point(hole, end - PI);
            let _ = write!(
                path,
                "M{inner_start}A{r},{r},0,1,0,{opposite}A{r},{r},0,1,0,{inner_start}"
            );
        }
    } else {
        let large = u8::from(end - start >= PI);
        let outer_end = point(RADIUS, end);
        let _ = write!(path, "A185,185,0,{large},1,{outer_end}");
        if hole > 0.0 {
            let r = round(hole);
            let inner_start = point(hole, start);
            let inner_end = point(hole, end);
            let _ = write!(path, "L{inner_end}A{r},{r},0,{large},0,{inner_start}");
        } else {
            path.push_str("L0,0");
        }
    }
    path.push('Z');
    path
}
