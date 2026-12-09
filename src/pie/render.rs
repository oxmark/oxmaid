use crate::browser_math::BrowserMath;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::Write;

use super::Pie;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::source::decode_entity_markers;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::arial_bbox_width;
use crate::theme::{Theme, V};
use crate::RenderOptions;

const SIZE: f64 = 450.0;
const CENTER: f64 = SIZE / 2.0;
const MARGIN: f64 = 40.0;
const RADIUS: f64 = CENTER - MARGIN;

const STYLES: &str = r#"
  .pieCircle{
    stroke: ${options.pieStrokeColor};
    stroke-width : ${options.pieStrokeWidth};
    opacity : ${options.pieOpacity};
  }
  .pieCircle.highlighted{
    scale: 1.05;
    opacity: 1;
  }
  .pieCircle.highlightedOnHover:hover{
    transition-duration: 250ms;
    scale: 1.05;
    opacity: 1;
  }
  .pieOuterCircle{
    stroke: ${options.pieOuterStrokeColor};
    stroke-width: ${options.pieOuterStrokeWidth};
    fill: none;
  }
  .pieTitleText {
    text-anchor: middle;
    font-size: ${options.pieTitleTextSize};
    fill: ${options.pieTitleTextColor};
    font-family: ${options.fontFamily};
  }
  .slice {
    font-family: ${options.fontFamily};
    fill: ${options.pieSectionTextColor};
    font-size:${options.pieSectionTextSize};
    // fill: white;
  }
  .legend text {
    fill: ${options.pieLegendTextColor};
    font-family: ${options.fontFamily};
    font-size: ${options.pieLegendTextSize};
  }
"#;

/// Mermaid's `parseFontSize(...)[0]`: a number, or the leading integer of a
/// string.
fn parse_font_size(v: &V) -> Option<f64> {
    match v {
        V::Num(n) => Some(*n),
        V::Str(s) => {
            let t = s.trim_start();
            let (sign, digits) = match t.strip_prefix('-') {
                Some(r) => (-1.0, r),
                None => (1.0, t.strip_prefix('+').unwrap_or(t)),
            };
            let end = digits
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(digits.len());
            digits[..end].parse::<f64>().ok().map(|n| sign * n)
        }
        _ => None,
    }
}

/// Renders a pie chart to a standalone SVG, as Mermaid 12.3's `pieRenderer`.
pub fn render(pie: &Pie, options: &RenderOptions) -> String {
    let raw = pie.config.raw.as_ref();
    let setting = |name: &str| raw.and_then(|r| r.path(&format!("pie.{name}")));
    let theme = Theme::resolve(&pie.config, "pie");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: pie.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let diagram_css = fill(STYLES, &style_options, &mut |e| panic!("pie style {e}"));
    let css = stylesheet(&style_options, &diagram_css, &user_styles(&pie.config));

    const MARGIN: f64 = 40.0;
    const RECT: f64 = 18.0;
    const SPACING: f64 = 4.0;
    const HEIGHT: f64 = 450.0;
    let mut dom = doc::root(id);
    let group = dom.append(Dom::ROOT, "g");
    dom.attr(group, "transform", "translate(225,225)");
    let outer_stroke = parse_font_size(&theme.get("pieOuterStrokeWidth")).unwrap_or(2.0);
    let legend_position = setting("legendPosition")
        .and_then(Value::as_str)
        .unwrap_or("right");
    let text_position = setting("textPosition")
        .and_then(Value::as_f64)
        .unwrap_or(0.75);
    let hole = setting("donutHole")
        .and_then(Value::as_f64)
        .filter(|&h| h > 0.0 && h <= 0.9)
        .unwrap_or(0.0);
    let radius = HEIGHT / 2.0 - MARGIN;
    let pie_g = dom.append(group, "g");
    let circle = dom.append(pie_g, "circle");
    dom.attr(circle, "cx", "0")
        .attr(circle, "cy", "0")
        .num(circle, "r", radius + outer_stroke / 2.0)
        .attr(circle, "class", "pieOuterCircle");

    let palette: Vec<V> = (1..=12).map(|i| theme.get(&format!("pie{i}"))).collect();
    let color = |i: usize| palette[i % palette.len()].clone();
    let sum: f64 = pie.sections.iter().map(|s| s.value).sum();
    // `createPieArcs`: slices under 1% are dropped before the angles are laid out.
    let visible: Vec<_> = pie
        .sections
        .iter()
        .enumerate()
        .filter(|(_, s)| s.value / sum * 100.0 >= 1.0)
        .collect();
    let visible_sum: f64 = visible.iter().map(|(_, s)| s.value).sum();
    let k = if visible_sum != 0.0 {
        TAU / visible_sum
    } else {
        0.0
    };
    let mut angle = 0.0;
    let highlight = setting("highlightSlice")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut arcs = Vec::new();
    for (i, section) in visible {
        let start = angle;
        angle += if section.value > 0.0 {
            section.value * k
        } else {
            0.0
        };
        if (section.value / sum * 100.0).round() == 0.0 {
            continue;
        }
        arcs.push((i, section, start, angle));
    }
    for &(i, section, start, end) in &arcs {
        let path = dom.append(pie_g, "path");
        dom.attr(path, "d", arc(start, end, hole * radius));
        match color(i) {
            v if v.is_nullish() => {}
            v => {
                dom.attr(path, "fill", v.to_js_string());
            }
        }
        let mut class = String::from("pieCircle");
        if highlight == "hover" {
            class.push_str(" highlightedOnHover");
        } else if highlight == section.label {
            class.push_str(" highlighted");
        }
        dom.attr(path, "class", class);
    }
    for &(_, section, start, end) in &arcs {
        let text = dom.append(pie_g, "text");
        let (x, y) = position(radius * text_position, (start + end) / 2.0);
        dom.text(
            text,
            format!("{}%", js_num((section.value / sum * 100.0).round())),
        );
        dom.attr(
            text,
            "transform",
            format!("translate({},{})", js_num(x), js_num(y)),
        );
        dom.style(text, "text-anchor", "middle");
        dom.attr(text, "class", "slice");
    }
    let title = pie
        .title
        .clone()
        .or_else(|| pie.config.title.clone())
        .unwrap_or_default();
    let title_text = dom.append(group, "text");
    dom.text(title_text, title.clone());
    dom.attr(title_text, "x", "0")
        .num(title_text, "y", -(HEIGHT - 50.0) / 2.0)
        .attr(title_text, "class", "pieTitleText");

    let legend_size = parse_font_size(&theme.get("pieLegendTextSize")).unwrap_or(16.0);
    let mut legends = Vec::new();
    let mut longest = f64::NEG_INFINITY;
    for (i, section) in pie.sections.iter().enumerate() {
        let g = dom.append(group, "g");
        dom.attr(g, "class", "legend");
        let rect = dom.append(g, "rect");
        dom.num(rect, "width", RECT).num(rect, "height", RECT);
        if let V::Str(c) = color(i) {
            dom.style(rect, "fill", &c).style(rect, "stroke", &c);
        }
        let label = if pie.show_data {
            format!("{} [{}]", section.label, js_num(section.value))
        } else {
            section.label.clone()
        };
        let text = dom.append(g, "text");
        dom.num(text, "x", RECT + SPACING)
            .num(text, "y", RECT - SPACING);
        longest = longest.max(text_width(&label, legend_size));
        dom.text(text, label);
        legends.push(g);
    }
    let mut height = HEIGHT;
    let mut width = HEIGHT + MARGIN;
    let row = RECT + SPACING;
    let n = pie.sections.len() as f64;
    let total = n * row;
    let translate = |x: f64, y: f64, spaced: bool| {
        if spaced {
            format!("translate({}, {})", js_num(x), js_num(y))
        } else {
            format!("translate({},{})", js_num(x), js_num(y))
        }
    };
    for (i, &g) in legends.iter().enumerate() {
        let i = i as f64;
        let t = match legend_position {
            "center" => translate(-longest / 2.0 - row, i * row - row * n / 2.0, false),
            "top" => translate(-longest / 2.0 - row, i * row - radius, true),
            "bottom" => translate(-longest / 2.0 - row, i * row + radius + row, false),
            "left" => translate(-radius - row, i * row - row * n / 2.0, false),
            _ => translate(12.0 * RECT, i * row - row * n / 2.0, false),
        };
        dom.attr(g, "transform", t);
    }
    match legend_position {
        "center" => {}
        "top" => {
            height += total;
            dom.attr(
                pie_g,
                "transform",
                format!("translate(0, {})", js_num(total + row)),
            );
        }
        "bottom" => height += total,
        "left" => {
            width += row + longest;
            dom.attr(
                pie_g,
                "transform",
                format!("translate({}, 0)", js_num(longest + row)),
            );
        }
        _ => width += row + longest,
    }
    let title_size = parse_font_size(&theme.get("pieTitleTextSize")).unwrap_or(16.0);
    let title_width = text_width(&title, title_size);
    let left = HEIGHT / 2.0 - title_width / 2.0;
    let right = HEIGHT / 2.0 + title_width / 2.0;
    let x = left.min(0.0);
    let total_width = width.max(right) - x;
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("{} 0 {} {}", js_num(x), js_num(total_width), js_num(height)),
    );
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    doc::configure_size(&mut dom, js_num(height), js_num(total_width), use_max_width);
    doc::finish(
        dom,
        id,
        "pie",
        pie.acc_title.as_deref(),
        pie.acc_descr.as_deref(),
        css,
    )
}

fn text_width(text: &str, size: f64) -> f64 {
    let text = decode_entity_markers(text);
    arial_bbox_width(&text, size)
}

fn position(r: f64, theta: f64) -> (f64, f64) {
    let angle = theta - FRAC_PI_2;
    (r * angle.browser_cos(), r * angle.browser_sin())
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
