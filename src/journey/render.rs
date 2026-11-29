use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::{metrics, Journey};
use crate::config::{DiagramConfig, Value};
use crate::svg::{esc, num, safe_css_value, Decimal};
use crate::RenderOptions;

const DEFAULT_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const REDUX_FONT: &str = "\"Recursive Variable\", arial, sans-serif";
const ACTORS: &[&str] = &[
    "#8FBC8F", "#7CFC00", "#00FFFF", "#20B2AA", "#B0E0E6", "#FFFFE0",
];
const SECTIONS: &[&str] = &[
    "#191970", "#8B008B", "#4B0082", "#2F4F4F", "#800000", "#8B4513", "#00008B",
];

const DEFAULT_FILLS: [&str; 8] = [
    "#ECECFF",
    "#ffffde",
    "hsl(304,100%,96.27%)",
    "hsl(124,100%,93.53%)",
    "hsl(176,100%,96.27%)",
    "hsl(-4,100%,93.53%)",
    "hsl(8,100%,96.27%)",
    "hsl(188,100%,93.53%)",
];
const NEO_FILLS: [&str; 8] = [
    "#ECECFE",
    "#E9E9F1",
    "hsl(304,90%,96.08%)",
    "hsl(304,22.22%,92.94%)",
    "hsl(176,90%,96.08%)",
    "hsl(176,22.22%,92.94%)",
    "hsl(8,90%,96.08%)",
    "hsl(8,22.22%,92.94%)",
];
const DARK_FILLS: [&str; 8] = [
    "#1f2020",
    "hsl(180,1.59%,28.35%)",
    "hsl(244,1.59%,12.35%)",
    "hsl(244,1.59%,28.35%)",
    "hsl(116,1.59%,12.35%)",
    "hsl(116,1.59%,28.35%)",
    "hsl(308,1.59%,12.35%)",
    "hsl(308,1.59%,28.35%)",
];

struct Theme {
    font: &'static str,
    font_size: f64,
    text: &'static str,
    fills: [&'static str; 8],
}

impl Theme {
    fn from_name(name: Option<&str>) -> Self {
        let mut theme = Self {
            font: DEFAULT_FONT,
            font_size: 16.0,
            text: "#333",
            fills: DEFAULT_FILLS,
        };
        match name {
            Some("base") => {
                theme.fills = [
                    "#fff4dd",
                    "hsl(-79.41,100%,93.33%)",
                    "hsl(104.59,100%,93.33%)",
                    "hsl(-15.41,100%,93.33%)",
                    "hsl(-23.41,100%,93.33%)",
                    "hsl(-143.41,100%,93.33%)",
                    "hsl(168.59,100%,93.33%)",
                    "hsl(48.59,100%,93.33%)",
                ];
            }
            Some("dark") => {
                theme.text = "#ccc";
                theme.fills = DARK_FILLS;
            }
            Some("forest") => {
                theme.text = "#000000";
                theme.fills = [
                    "#cde498",
                    "#cdffb2",
                    "hsl(142.16,58.46%,74.51%)",
                    "hsl(162.96,100%,84.90%)",
                    "hsl(14.16,58.46%,74.51%)",
                    "hsl(34.96,100%,84.90%)",
                    "hsl(206.16,58.46%,74.51%)",
                    "hsl(226.96,100%,84.90%)",
                ];
            }
            Some("neutral") => {
                theme.text = "#000000";
                theme.fills = [
                    "#eee", "#fcfcfc", "#eee", "#fcfcfc", "#eee", "#fcfcfc", "#eee", "#fcfcfc",
                ];
            }
            Some(
                "neo" | "neo-dark" | "redux" | "redux-dark" | "redux-color" | "redux-dark-color",
            ) => {
                theme.font = if matches!(name, Some("neo" | "neo-dark")) {
                    "arial, sans-serif"
                } else {
                    REDUX_FONT
                };
                theme.font_size = 14.0;
                (theme.text, theme.fills) = match name {
                    Some("neo") => ("#333", NEO_FILLS),
                    Some("neo-dark" | "redux-dark") => ("#ccc", DARK_FILLS),
                    Some("redux-color") => (
                        "#28253D",
                        [
                            "#FDF4FF", "#F0FDFA", "#FFF7ED", "#ECFEFF", "#F0FDF4", "#F5F3FF",
                            "#FEF2F2", "#FEFCE8",
                        ],
                    ),
                    Some("redux-dark-color") => (
                        "#ccc",
                        [
                            "#701a75", "#134e4a", "#7c2d12", "#581c87", "#14532d", "#4c1d95",
                            "#7f1d1d", "#713f12",
                        ],
                    ),
                    _ => ("#28253D", NEO_FILLS),
                };
            }
            _ => {}
        }
        theme
    }
}

struct Settings<'a> {
    height: f64,
    width: f64,
    margin_x: f64,
    margin_y: f64,
    left_margin: f64,
    task_margin: f64,
    label_width: f64,
    text_margin: f64,
    responsive: bool,
    actor_colors: Vec<&'a str>,
    section_colors: Vec<&'a str>,
    section_text: Vec<&'a str>,
    actor_overrides: [Option<&'a str>; 6],
    themed_fills: [&'a str; 8],
    face: &'a str,
    text: &'a str,
    font: &'a str,
    font_size: f64,
    title_color: &'a str,
    title_font: &'a str,
    title_size: &'a str,
    task_font: &'a str,
    task_size: f64,
    placement: &'a str,
}

impl<'a> Settings<'a> {
    fn new(config: &'a DiagramConfig) -> Self {
        let theme = Theme::from_name(config.theme.as_deref());
        let setting = |name| config.lookup("journey", name);
        let vars = config.raw.as_ref().and_then(|v| v.get("themeVariables"));
        let theme_get = |name: &str| -> Option<&'a Value> { vars.and_then(|v| v.get(name)) };
        let n = |name, default| number(setting(name), default);
        let s = |name, default| setting(name).and_then(Value::as_str).unwrap_or(default);
        let color = |name: &str| -> Option<&'a str> {
            theme_get(name)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
        };
        Self {
            height: n("height", 50.0),
            width: n("width", 150.0),
            margin_x: n("diagramMarginX", 50.0),
            margin_y: n("diagramMarginY", 10.0),
            left_margin: n("leftMargin", 150.0),
            task_margin: n("taskMargin", 50.0),
            label_width: n("maxLabelWidth", 360.0),
            text_margin: n("boxTextMargin", 5.0),
            responsive: setting("useMaxWidth")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            actor_colors: colors(setting("actorColours"), ACTORS),
            section_colors: colors(setting("sectionFills"), SECTIONS),
            section_text: colors(setting("sectionColours"), &["#fff"]),
            actor_overrides: std::array::from_fn(|i| color(&format!("actor{i}"))),
            themed_fills: std::array::from_fn(|i| {
                color(&format!("fillType{i}")).unwrap_or(theme.fills[i])
            }),
            face: color("faceColor").unwrap_or("#FFF8DC"),
            text: color("textColor").unwrap_or(theme.text),
            font: theme_get("fontFamily")
                .or_else(|| setting("fontFamily"))
                .and_then(Value::as_str)
                .unwrap_or(theme.font),
            font_size: number(theme_get("fontSize"), theme.font_size),
            title_color: safe_css_value(s("titleColor", "")).unwrap_or(""),
            title_font: s("titleFontFamily", DEFAULT_FONT),
            title_size: safe_css_value(s("titleFontSize", "4ex")).unwrap_or("4ex"),
            task_font: s("taskFontFamily", "\"Open Sans\", sans-serif"),
            task_size: n("taskFontSize", 14.0),
            placement: s("textPlacement", "fo"),
        }
    }
}

fn number(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(default)
}

fn colors<'a>(value: Option<&'a Value>, defaults: &[&'a str]) -> Vec<&'a str> {
    if let Some(Value::List(list)) = value {
        let chosen: Vec<_> = list
            .iter()
            .filter_map(Value::as_str)
            .filter_map(safe_css_value)
            .collect();
        if !chosen.is_empty() {
            return chosen;
        }
    }
    defaults.to_vec()
}

/// Renders a User Journey chart to SVG.
pub fn render(chart: &Journey, options: &RenderOptions) -> String {
    let cfg = Settings::new(&chart.config);
    let mut actors: Vec<_> = chart
        .tasks
        .iter()
        .flat_map(|task| task.actors.iter().map(String::as_str))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    actors.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let index: BTreeMap<_, _> = actors
        .iter()
        .enumerate()
        .map(|(i, &actor)| (actor, i))
        .collect();

    let mut legend = String::new();
    let mut legend_y = 60.0;
    let mut legend_width: f64 = 0.0;
    let measure = |s: &str| metrics::width(s, cfg.font_size, cfg.font);
    for (i, actor) in actors.iter().enumerate() {
        actor_dot(&mut legend, &cfg, 20.0, legend_y, i, None);
        let lines = wrap(actor, cfg.label_width, measure);
        for (line, text) in lines.iter().enumerate() {
            let text = split_at_breaks(text, true).join(" ");
            let w = measure(&text);
            if w > cfg.left_margin - w {
                legend_width = legend_width.max(w);
            }
            let _ = write!(
                legend,
                r#"<text x="40" y="{}" class="legend"><tspan x="{}">{}</tspan></text>"#,
                Decimal(legend_y + 7.0 + line as f64 * 20.0),
                Decimal(40.0 + cfg.text_margin * 2.0),
                esc(&text),
            );
        }
        legend_y += lines.len().max(1) as f64 * 20.0;
    }

    let left = cfg.left_margin + legend_width;
    let stride = cfg.width + cfg.task_margin;
    let task_y = cfg.height * 2.0 + cfg.margin_y;
    let count = chart.tasks.len();
    let extent_x = if count == 0 {
        left
    } else {
        left + (count - 1) as f64 * stride + cfg.margin_x + cfg.task_margin
    };
    let extent_y = if count == 0 {
        0.0
    } else {
        450.0_f64.max(task_y)
    };
    let title = chart.title.as_deref().filter(|t| !t.is_empty());
    let width = left + extent_x + 2.0 * cfg.margin_x;
    let height = extent_y.max(actors.len() as f64 * 50.0)
        + 2.0 * cfg.margin_y
        + if title.is_some() { 70.0 } else { 0.0 };
    let id = esc(&options.id_prefix);
    let marker_id = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') {
                c
            } else {
                '-'
            }
        })
        .collect::<String>();

    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" height="{}" viewBox="0 -25 {} {}" preserveAspectRatio="xMinYMin meet" font-family="{}" font-size="{}px" fill="{}" role="graphics-document document" aria-roledescription="journey""#,
        Decimal(height + 25.0),
        Decimal(width),
        Decimal(height),
        esc(cfg.font),
        num(cfg.font_size),
        cfg.text,
    );
    if cfg.responsive {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            Decimal(width)
        );
    } else {
        let _ = write!(svg, r#" width="{}""#, Decimal(width));
    }
    let acc_title = chart.acc_title.as_deref().filter(|t| !t.is_empty());
    let acc_descr = chart.acc_descr.as_deref().filter(|d| !d.is_empty());
    if acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    if acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(t) = acc_title {
        let _ = write!(svg, r#"<title id="chart-title-{id}">{}</title>"#, esc(t));
    }
    if let Some(d) = acc_descr {
        let _ = write!(svg, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(d));
    }
    let _ = write!(
        svg,
        r#"<defs><marker id="{marker_id}-arrowhead" refX="5" refY="2" markerWidth="6" markerHeight="4" orient="auto"><path d="M 0,0 V 4 L6,2 Z"/></marker></defs>"#
    );
    svg.push_str(&legend);

    let section = |i: Option<usize>| {
        i.and_then(|i| chart.sections.get(i))
            .map(String::as_str)
            .unwrap_or_default()
    };
    let mut previous = "";
    let mut number = 0;
    let mut paint = 0;
    let mut active_section = false;
    for (i, task) in chart.tasks.iter().enumerate() {
        let section_title = section(task.section);
        let x = left + i as f64 * stride;
        if section_title != previous {
            previous = section_title;
            active_section = true;
            paint = number % cfg.section_colors.len();
            let nested = chart.tasks[i..]
                .iter()
                .take_while(|t| section(t.section) == section_title)
                .count();
            let box_width = cfg.width * nested as f64 + cfg.margin_x * (nested - 1) as f64;
            let class = format!("journey-section section-type-{paint}");
            let fill = cfg
                .themed_fills
                .get(paint)
                .copied()
                .unwrap_or(cfg.section_colors[paint]);
            let color = cfg.section_text[number % cfg.section_text.len()];
            svg.push_str("<g>");
            rect(&mut svg, x, 50.0, box_width, cfg.height, fill, &class);
            label(
                &mut svg,
                &cfg,
                section_title,
                (x, 50.0, box_width),
                &class,
                color,
            );
            svg.push_str("</g>");
            number += 1;
        }
        let center = x + cfg.width / 2.0;
        let _ = write!(
            svg,
            r#"<g><line id="{id}-task{i}" x1="{}" y1="{}" x2="{}" y2="450" class="task-line" stroke-width="1px" stroke-dasharray="4 2" stroke="{}"/>"#,
            Decimal(center),
            Decimal(task_y),
            Decimal(center),
            cfg.text,
        );
        if let Some(score) = task.score {
            face(&mut svg, &cfg, center, score);
        }
        let fill = cfg
            .themed_fills
            .get(paint)
            .copied()
            .unwrap_or(cfg.section_colors[paint]);
        let color = if active_section {
            cfg.section_text[(number - 1) % cfg.section_text.len()]
        } else {
            "black"
        };
        rect(
            &mut svg,
            x,
            task_y,
            cfg.width,
            cfg.height,
            fill,
            &format!("task task-type-{paint}"),
        );
        for (j, actor) in task.actors.iter().enumerate() {
            actor_dot(
                &mut svg,
                &cfg,
                x + 14.0 + j as f64 * 10.0,
                task_y,
                index[actor.as_str()],
                Some(actor),
            );
        }
        label(
            &mut svg,
            &cfg,
            &task.label,
            (x, task_y, cfg.width),
            "task",
            color,
        );
        svg.push_str("</g>");
    }

    if let Some(title) = title {
        let _ = write!(
            svg,
            r#"<text x="{}" font-size="{}" font-weight="bold" y="25" fill="{}" font-family="{}">{}</text>"#,
            Decimal(left),
            cfg.title_size,
            cfg.title_color,
            esc(cfg.title_font),
            esc(title),
        );
    }
    let _ = write!(
        svg,
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke-width="4" stroke="{}" marker-end="url(#{marker_id}-arrowhead)"/></svg>"#,
        Decimal(left),
        Decimal(cfg.height * 4.0),
        Decimal(width - left - 4.0),
        Decimal(cfg.height * 4.0),
        cfg.text,
    );
    svg
}

fn wrap(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> Vec<String> {
    if measure(text) <= width {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure(&candidate) <= width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if measure(word) <= width {
            current.push_str(word);
            continue;
        }
        for c in word.chars() {
            let limit = current.len();
            current.push(c);
            current.push('-');
            if limit > 0 && measure(&current) > width {
                current.truncate(limit);
                current.push('-');
                lines.push(std::mem::take(&mut current));
                current.push(c);
            } else {
                current.pop();
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn actor_dot(out: &mut String, cfg: &Settings<'_>, x: f64, y: f64, i: usize, title: Option<&str>) {
    let color = cfg
        .actor_overrides
        .get(i)
        .copied()
        .flatten()
        .unwrap_or(cfg.actor_colors[i % cfg.actor_colors.len()]);
    let _ = write!(
        out,
        r##"<circle cx="{}" cy="{}" class="actor-{i}" fill="{color}" stroke="#000" r="7""##,
        Decimal(x),
        Decimal(y)
    );
    if let Some(title) = title {
        let _ = write!(out, "><title>{}</title></circle>", esc(title));
    } else {
        out.push_str("/>");
    }
}

fn rect(out: &mut String, x: f64, y: f64, width: f64, height: f64, fill: &str, class: &str) {
    let _ = write!(
        out,
        r##"<rect x="{}" y="{}" fill="{fill}" stroke="#666" width="{}" height="{}" rx="3" ry="3" class="{class}"/>"##,
        Decimal(x),
        Decimal(y),
        Decimal(width),
        Decimal(height)
    );
}

fn face(out: &mut String, cfg: &Settings<'_>, x: f64, score: f64) {
    let y = 300.0 + (5.0 - score) * 30.0;
    if !y.is_finite() {
        return;
    }
    let _ = write!(
        out,
        r##"<circle cx="{}" cy="{}" class="face" r="15" fill="{}" stroke="#999" stroke-width="2" overflow="visible"/><g>"##,
        Decimal(x),
        Decimal(y),
        cfg.face
    );
    for eye in [x - 5.0, x + 5.0] {
        let _ = write!(
            out,
            r##"<circle cx="{}" cy="{}" r="1.5" stroke-width="2" fill="#666" stroke="#666"/>"##,
            Decimal(eye),
            Decimal(y - 5.0)
        );
    }
    const SMILE: &str = "M7.5,0A7.5,7.5,0,1,1,-7.5,0L-6.818,0A6.818,6.818,0,1,0,6.818,0Z";
    const FROWN: &str = "M-7.5,0A7.5,7.5,0,1,1,7.5,0L6.818,0A6.818,6.818,0,1,0,-6.818,0Z";
    if score == 3.0 {
        let _ = write!(
            out,
            r##"<line class="mouth" stroke="#666" x1="{}" y1="{}" x2="{}" y2="{}" stroke-width="1px"/>"##,
            Decimal(x - 5.0),
            Decimal(y + 7.0),
            Decimal(x + 5.0),
            Decimal(y + 7.0)
        );
    } else {
        let path = if score > 3.0 { SMILE } else { FROWN };
        let _ = write!(
            out,
            r##"<path class="mouth" d="{path}" transform="translate({},{})" stroke="#666"/>"##,
            Decimal(x),
            Decimal(y + if score > 3.0 { 2.0 } else { 7.0 })
        );
    }
    out.push_str("</g>");
}

fn label(
    out: &mut String,
    cfg: &Settings<'_>,
    text: &str,
    (x, y, w): (f64, f64, f64),
    class: &str,
    color: &str,
) {
    let center = Decimal(x + w / 2.0);
    let baseline = y + cfg.height / 2.0;
    if cfg.placement == "old" {
        let _ = write!(
            out,
            r#"<text x="{center}" y="{}" text-anchor="middle" class="{class}">{}</text>"#,
            Decimal(baseline + 5.0),
            esc(text)
        );
        return;
    }

    let foreign = cfg.placement == "fo";
    if foreign {
        let _ = write!(
            out,
            r#"<switch><foreignObject x="{}" y="{}" width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="{class}" style="display:table;height:100%;width:100%"><div class="label" style="display:table-cell;text-align:center;vertical-align:middle;color:{}">{}</div></div></foreignObject>"#,
            Decimal(x),
            Decimal(y),
            Decimal(w),
            Decimal(cfg.height),
            cfg.text,
            esc(text),
        );
    }
    let color = if foreign { cfg.text } else { color };
    let lines = split_at_breaks(text, false);
    for (i, line) in lines.iter().enumerate() {
        let dy = cfg.task_size * (i as f64 - (lines.len() - 1) as f64 / 2.0);
        let _ = write!(
            out,
            r#"<text x="{center}" y="{}" dominant-baseline="central" alignment-baseline="central" text-anchor="middle" font-family="{}" font-size="{}px" fill="{color}" class="{class}"><tspan x="{center}" dy="{}">{}</tspan></text>"#,
            Decimal(baseline),
            esc(cfg.task_font),
            num(cfg.task_size),
            Decimal(dy),
            esc(line),
        );
    }
    if foreign {
        out.push_str("</switch>");
    }
}

fn split_at_breaks(mut text: &str, closing: bool) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut offset = 0;
    while let Some((begin, tag)) = text[offset..].split_once('<') {
        let start = offset + begin.len();
        let tag = if closing {
            tag.strip_prefix('/').unwrap_or(tag)
        } else {
            tag
        };
        if let Some(tail) = tag.get(..2).filter(|s| s.eq_ignore_ascii_case("br")) {
            let after = &tag[tail.len()..];
            let after = after.trim_start_matches(char::is_whitespace);
            let after = after.strip_prefix('/').unwrap_or(after);
            if let Some(rest) = after.strip_prefix('>') {
                lines.push(&text[..start]);
                text = rest;
                offset = 0;
                continue;
            }
        }
        offset = start + 1;
    }
    lines.push(text);
    lines
}
