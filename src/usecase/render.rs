//! Use case diagram rendering, after Mermaid 12.3's `usecaseRenderer.ts`:
//! the unified renderer with the use case shapes
//! (`rendering-elements/shapes/usecase*.ts`, `note.ts`, `squareRect.ts`),
//! the `usecaseSystemBoundary` cluster, `insertEdge` in the `neo` look, and
//! ELK's layout as the crate's `elk` module approximates it.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::config::Value;
use crate::doc;
use crate::dom::{escape_attr, escape_text, js_num, Dom};
use crate::elk::{self, base64, points_json, End, GCluster, GEdge, GNode, Graph, Rect, Spacing};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layout::Point;
use crate::text::{arial_width, layout_units, split_breaks, FontStyle};
use crate::theme::Theme;
use crate::RenderOptions;

use super::style;
use super::{
    ActorKind, Animation, ElementStyle, Label, Marker, NodeKind, RelationshipKind, UseCase,
};

const MARKERS: &str = include_str!("markers.svg");
const DEFAULT_FONT: &str = "\"Open Sans\", sans-serif";

/// Unknown icon, as `getIconSVG` draws it when no icon pack is registered.
const UNKNOWN_ICON: &str = r##"<g><svg xmlns="http://www.w3.org/2000/svg" width="42" height="42" viewBox="0 0 80 80"><g><rect width="80" height="80" style="fill: #087ebf; stroke-width: 0px;"></rect><text transform="translate(21.16 64.67)" style="fill: #fff; font-family: ArialMT, Arial; font-size: 67.75px;"><tspan x="0" y="0">?</tspan></text></g></svg></g>"##;

const STICK_FIGURE_PATH: &str = "M 0 -12 C 6.627 -12 12 -17.373 12 -24 C 12 -30.627 6.627 -36 0 -36 C -6.627 -36 -12 -30.627 -12 -24 C -12 -17.373 -6.627 -12 0 -12 Z M 0 -12 V 8 M -17 -5 H 17 M 0 8 L -15 28 M 0 8 L 15 28";
const HOLLOW_BODY_PATH: &str =
    "M -22 -10 H 22 V 0 H 6 L 22 17 L 13 28 L 0 13 L -13 28 L -22 17 L -6 0 H -22 Z";
const AWESOME_SILHOUETTE_PATH: &str = "M 0 -34 C 7.18 -34 13 -28.18 13 -21 C 13 -13.82 7.18 -8 0 -8 C -7.18 -8 -13 -13.82 -13 -21 C -13 -28.18 -7.18 -34 0 -34 Z M -24 25 C -24 7 -14 -3 0 -3 C 14 -3 24 7 24 25 C 24 28 21 30 18 30 H -18 C -21 30 -24 28 -24 25 Z";

const ACTOR_FIGURE_WIDTH: f64 = 56.0;
const ACTOR_FIGURE_HEIGHT: f64 = 72.0;
const ACTOR_LABEL_GAP: f64 = 8.0;

fn n(v: f64) -> String {
    js_num(v)
}

fn attr(s: &str) -> String {
    let mut out = String::new();
    escape_attr(s, &mut out);
    out
}

fn text(s: &str) -> String {
    let mut out = String::new();
    escape_text(s, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Labels

/// The font a label is measured in.
#[derive(Clone, Copy)]
struct Font {
    size: f64,
    bold: bool,
    serif: bool,
}

impl Font {
    fn plain(size: f64) -> Self {
        Font {
            size,
            bold: false,
            serif: false,
        }
    }

    fn width(self, s: &str, style: FontStyle) -> f64 {
        let style = if self.bold && style == FontStyle::Regular {
            FontStyle::Bold
        } else {
            style
        };
        if self.serif {
            if let Some(w) = times_width(s, self.size) {
                return w;
            }
        }
        arial_width(s, self.size, style)
    }
}

/// Advance width in Times New Roman (Liberation Serif), the browser's
/// default font, for regular text.
fn times_width(s: &str, size: f64) -> Option<f64> {
    use crate::font_metrics as m;
    use crate::font_metrics_svg as t;
    let mut units = 0.0;
    let mut prev: Option<char> = None;
    for c in s.chars() {
        let i = (c as u32).checked_sub(m::FIRST)? as usize;
        units += f64::from(*t::TIMES_ADVANCE.get(i)?);
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(c as u32)) {
                if let Ok(k) = t::TIMES_KERN.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(t::TIMES_KERN[k].2);
                }
            }
        }
        prev = Some(c);
    }
    Some(units / 2048.0 * size)
}

/// Whether a CSS font family list falls back to the browser's default
/// (serif) font: no family of it is installed in the oracle's browser.
fn falls_back_to_serif(family: &str) -> bool {
    !family.split(',').any(|f| {
        let f = f.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
        matches!(
            f.as_str(),
            "sans-serif" | "arial" | "helvetica" | "liberation sans" | "monospace" | "cursive"
        )
    })
}

/// A measured HTML label (`createText` with `useHtmlLabels`).
#[derive(Debug, Clone, Default)]
struct Lbl {
    html: String,
    width: f64,
    height: f64,
    wrapped: bool,
    markdown: bool,
    empty: bool,
}

fn measure(label: &Label, font: Font, wrap: f64, min_width: f64) -> Lbl {
    let line_height = font.size * 1.5;
    let segs = if label.markdown {
        parse_markdown(&split_breaks(&label.text).join("\n"))
    } else {
        let mut segs = Vec::new();
        for (i, line) in split_breaks(&label.text).into_iter().enumerate() {
            if i > 0 {
                segs.push(Seg::Break);
            }
            segs.push(Seg::Text(line.to_string(), FontStyle::Regular));
        }
        segs
    };
    let mut html = String::new();
    let mut lines: Vec<Vec<(String, FontStyle)>> = vec![Vec::new()];
    for seg in &segs {
        match seg {
            Seg::Text(t, style) => {
                html.push_str(&text(t));
                lines
                    .last_mut()
                    .expect("at least one line")
                    .push((t.clone(), *style));
            }
            Seg::Tag(t) => html.push_str(t),
            Seg::Break => {
                html.push_str("<br>");
                lines.push(Vec::new());
            }
        }
    }
    let markdown = label.markdown;
    if label.text.is_empty() {
        return Lbl {
            markdown,
            empty: true,
            ..Lbl::default()
        };
    }
    let run_width =
        |runs: &[(String, FontStyle)]| -> f64 { runs.iter().map(|(t, s)| font.width(t, *s)).sum() };
    let natural = layout_units(lines.iter().map(|l| run_width(l)).fold(0.0, f64::max));
    if natural <= wrap {
        return Lbl {
            html,
            width: natural.max(min_width),
            height: lines.len() as f64 * line_height,
            wrapped: false,
            markdown,
            empty: false,
        };
    }
    let space = font.width(" ", FontStyle::Regular);
    let mut count = 0usize;
    let mut widest: f64 = wrap;
    for line in &lines {
        let mut words: Vec<f64> = Vec::new();
        let mut current = 0.0;
        let mut in_word = false;
        for (t, s) in line {
            for (k, piece) in t.split(' ').enumerate() {
                if k > 0 {
                    if in_word {
                        words.push(current);
                    }
                    current = 0.0;
                    in_word = false;
                }
                if !piece.is_empty() {
                    current += font.width(piece, *s);
                    in_word = true;
                }
            }
        }
        if in_word {
            words.push(current);
        }
        let mut used = 0.0;
        let mut rows = 1;
        for (k, w) in words.iter().enumerate() {
            widest = widest.max(layout_units(*w));
            if k == 0 {
                used = *w;
            } else if used + space + w <= wrap + 1e-9 {
                used += space + w;
            } else {
                rows += 1;
                used = *w;
            }
        }
        count += rows;
    }
    Lbl {
        html,
        width: widest.max(min_width),
        height: count as f64 * line_height,
        wrapped: true,
        markdown,
        empty: false,
    }
}

/// The `<foreignObject>` of a label, sized like `labelHelper` does.
fn foreign_object(l: &Lbl, wrap: f64, min_width: f64, div_class: &str, span_class: &str) -> String {
    let display = if l.wrapped || min_width > 0.0 {
        "table"
    } else {
        "table-cell"
    };
    let space = if l.wrapped { "break-spaces" } else { "nowrap" };
    let mut style = format!(
        "display: {display}; white-space: {space}; line-height: 1.5; max-width: {}px; text-align: center;",
        n(wrap)
    );
    if l.wrapped {
        let _ = write!(style, " width: {}px;", n(wrap));
    } else if min_width > 0.0 {
        let _ = write!(style, " width: {}px;", n(min_width));
    }
    let class = if div_class.is_empty() {
        String::new()
    } else {
        format!(r#" class="{div_class}""#)
    };
    let span = if l.markdown {
        format!("{span_class} markdown-node-label")
    } else {
        span_class.to_string()
    };
    let inner = if l.empty {
        String::new()
    } else {
        format!("<p>{}</p>", l.html)
    };
    format!(
        r#"<foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml"{class} style="{style}"><span class="{span}">{inner}</span></div></foreignObject>"#,
        n(l.width),
        n(l.height)
    )
}

/// The accessible text of a label (`getAccessibleLabel`).
fn accessible(label: &Label) -> String {
    if !label.markdown {
        return label.text.clone();
    }
    let mut lines = vec![Vec::new()];
    for seg in parse_markdown(&split_breaks(&label.text).join("\n")) {
        match seg {
            Seg::Text(t, _) => lines
                .last_mut()
                .expect("a line")
                .extend(t.split_whitespace().map(str::to_string)),
            Seg::Break => lines.push(Vec::new()),
            Seg::Tag(_) => {}
        }
    }
    lines
        .iter()
        .map(|l| l.join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `usecaseNodeDomId`'s sanitizing: runs of other characters become `_`,
/// outer underscores go.
fn safe_id(id: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            if gap {
                out.push('_');
            }
            out.push(c);
            gap = false;
        } else {
            gap = true;
        }
    }
    if gap {
        out.push('_');
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        "element".into()
    } else {
        out.into()
    }
}

// ---------------------------------------------------------------------------
// Styles

/// `compileStyles`: class styles (`getCompiledStyles`) then the element's
/// own, by property, keeping the first position of each.
fn compile_styles(
    style: &ElementStyle,
    defs: &BTreeMap<String, Vec<String>>,
) -> Vec<(String, String)> {
    let mut compiled: Vec<(String, String)> = Vec::new();
    let set = |list: &mut Vec<(String, String)>, k: String, v: String| match list
        .iter_mut()
        .find(|(x, _)| *x == k)
    {
        Some(slot) => slot.1 = v,
        None => list.push((k, v)),
    };
    // `getCompiledStyles`: the latest definition of a property wins.
    let mut class_styles: Vec<(String, String)> = Vec::new();
    for name in std::iter::once("default").chain(style.classes.iter().map(String::as_str)) {
        for raw in defs.get(name).into_iter().flatten() {
            let s = raw.trim();
            let prop = s.split(':').next().unwrap_or("").trim();
            if !prop.is_empty() {
                set(&mut class_styles, prop.to_string(), s.to_string());
            }
        }
    }
    for s in class_styles
        .iter()
        .map(|(_, s)| s.as_str())
        .chain(style.declarations.iter().map(String::as_str))
    {
        let mut parts = s.split(':');
        let k = parts.next().unwrap_or("").trim().to_string();
        let v = parts
            .next()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        set(&mut compiled, k, v);
    }
    compiled
}

/// The class styles of an element (`getCompiledStyles`).
fn class_styles(style: &ElementStyle, defs: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for name in std::iter::once("default").chain(style.classes.iter().map(String::as_str)) {
        for raw in defs.get(name).into_iter().flatten() {
            let s = raw.trim();
            let prop = s.split(':').next().unwrap_or("").trim().to_string();
            if prop.is_empty() {
                continue;
            }
            match out.iter_mut().find(|(k, _)| *k == prop) {
                Some(slot) => slot.1 = s.to_string(),
                None => out.push((prop, s.to_string())),
            }
        }
    }
    out.into_iter().map(|(_, s)| s).collect()
}

fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
    )
}

/// `styles2String`: (label styles, node styles).
fn styles2string(map: &[(String, String)]) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in map {
        let decl = format!("{k}:{v} !important");
        if is_label_style(k) {
            label.push(decl);
        } else {
            node.push(decl);
        }
    }
    (label.join(";"), node.join(";"))
}

fn style_attr(name: &str, value: &str) -> String {
    format!(r#" {name}="{}""#, attr(value))
}

fn optional_style(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        style_attr("style", value)
    }
}

// ---------------------------------------------------------------------------
// Nodes

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Actor(&'static str),
    Ellipse,
    Business,
    Rect,
    Note,
    Json,
}

/// A node drawn around its center: size and markup.
struct Drawn {
    w: f64,
    h: f64,
    body: String,
}

struct Ctx<'a> {
    actor_font: Font,
    usecase_font: Font,
    wrap: f64,
    min_width: f64,
    look: &'a str,
}

fn label_group(class: &str, style: &str, transform: &str, fo: &str) -> String {
    format!(
        r#"<g class="{class}" style="{}" transform="{transform}"><rect></rect>{fo}</g>"#,
        attr(style)
    )
}

fn draw_actor(
    ctx: &Ctx,
    variant: &'static str,
    label: &Lbl,
    business: bool,
    styles: &(String, String),
) -> Drawn {
    let (label_style, node_style) = styles;
    let padding = 10.0;
    let content_height = ACTOR_FIGURE_HEIGHT + ACTOR_LABEL_GAP + label.height;
    let total_w = ACTOR_FIGURE_WIDTH.max(label.width) + padding * 2.0;
    let total_h = content_height + padding * 2.0;
    let content_top = -content_height / 2.0;
    let mut body = format!(
        r#"<rect class="usecase-actor-outline" x="{}" y="{}" width="{}" height="{}" opacity="0" aria-hidden="true"></rect>"#,
        n(-total_w / 2.0),
        n(-total_h / 2.0),
        n(total_w),
        n(total_h)
    );
    let center = content_top + ACTOR_FIGURE_HEIGHT + ACTOR_LABEL_GAP + label.height / 2.0;
    body.push_str(&label_group(
        "label actor-label usecase-actor-label",
        label_style,
        &format!(
            "translate({},{})",
            n(-label.width / 2.0),
            n(center - label.height / 2.0)
        ),
        &foreign_object(label, ctx.wrap, 0.0, "", "nodeLabel"),
    ));
    let variant_class = match variant {
        "normal" => "usecase-actor-shape usecase-actor-normal",
        "hollow" => "usecase-actor-hollow",
        "awesome" => "usecase-actor-awesome",
        _ => "usecase-actor-icon",
    };
    let _ = write!(
        body,
        r#"<g class="usecase-actor-glyph {variant_class}"{} transform="translate(0,{})">"#,
        optional_style(node_style),
        n(content_top + ACTOR_FIGURE_HEIGHT / 2.0)
    );
    match variant {
        "normal" => {
            let _ = write!(
                body,
                r#"<path class="usecase-actor-stick" d="{STICK_FIGURE_PATH}"></path>"#
            );
        }
        "hollow" => {
            let _ = write!(
                body,
                r#"<circle class="usecase-actor-hollow-head" cx="0" cy="-23" r="9" fill="none"></circle><path class="usecase-actor-hollow-body" d="{HOLLOW_BODY_PATH}" fill="none"></path>"#
            );
        }
        "awesome" => {
            let _ = write!(
                body,
                r#"<path class="usecase-actor-awesome-silhouette" d="{AWESOME_SILHOUETTE_PATH}"></path>"#
            );
        }
        _ => {
            let _ = write!(
                body,
                r#"<rect class="usecase-actor-icon-frame" x="-26" y="-28" width="52" height="52" rx="4" ry="4"></rect><g class="usecase-actor-icon-symbol usecase-actor-icon-fallback" aria-hidden="true" transform="translate(-21,-23)">{UNKNOWN_ICON}</g>"#
            );
        }
    }
    if business {
        let d = match variant {
            "normal" => business_marker(-24.0, 12.0),
            "hollow" => business_marker(-23.0, 9.0),
            "awesome" => business_marker(-21.0, 13.0),
            _ => "M 12 -8 L 26 -26".to_string(),
        };
        let _ = write!(
            body,
            r#"<path class="usecase-business-marker usecase-actor-business-marker" d="{d}" fill="none" style="stroke: inherit !important; stroke-width: inherit !important"></path>"#
        );
    }
    body.push_str("</g>");
    Drawn {
        w: total_w,
        h: total_h,
        body,
    }
}

fn business_marker(center_y: f64, radius: f64) -> String {
    let angle = std::f64::consts::PI / 3.0;
    let ratio: f64 = 0.6;
    let center_offset = radius * ratio;
    let half_chord = radius * (1.0 - ratio.powi(2)).sqrt();
    let dx = angle.cos();
    let dy = -angle.sin();
    let cx = center_offset * -dy;
    let my = center_y + center_offset * dx;
    let (ddx, ddy) = (half_chord * dx, half_chord * dy);
    format!(
        "M {} {} L {} {}",
        n(cx - ddx),
        n(my - ddy),
        n(cx + ddx),
        n(my + ddy)
    )
}

fn draw_ellipse(ctx: &Ctx, label: &Lbl, styles: &(String, String)) -> Drawn {
    let (label_style, node_style) = styles;
    let padding = 10.0;
    let rx = label.width / 2.0 + padding * 2.0;
    let ry = label.height / 2.0 + padding * 2.0;
    let mut body = format!(
        r#"<ellipse class="basic label-container" style="{}" rx="{}" ry="{}" cx="0" cy="0"></ellipse>"#,
        attr(node_style),
        n(rx),
        n(ry)
    );
    body.push_str(&label_group(
        "label",
        label_style,
        &format!(
            "translate({}, {})",
            n(-label.width / 2.0),
            n(-label.height / 2.0)
        ),
        &foreign_object(label, ctx.wrap, ctx.min_width, "", "nodeLabel"),
    ));
    Drawn {
        w: rx * 2.0,
        h: ry * 2.0,
        body,
    }
}

fn draw_business(ctx: &Ctx, label: &Lbl, styles: &(String, String)) -> Drawn {
    let (label_style, node_style) = styles;
    let padding = 10.0;
    let label_height = label.height;
    let label_width = label.width;
    let rx = label_width / 2.0 + padding * 2.0;
    let ry = label_height / 2.0 + padding * 2.0;
    let inset = (padding / 5.0).max(1.0).min(padding / 2.0);
    let start_x = label_width / 2.0 + inset;
    let end_x = rx - inset;
    let (ns, ne) = (start_x / rx, end_x / rx);
    let start_y = ry * (1.0 - ns * ns).max(0.0).sqrt();
    let end_y = -ry * (1.0 - ne * ne).max(0.0).sqrt();
    let mut body = format!(
        r#"<ellipse class="basic label-container usecase-business-ellipse" style="{}" rx="{}" ry="{}" cx="0" cy="0"></ellipse>"#,
        attr(node_style),
        n(rx),
        n(ry)
    );
    body.push_str(&label_group(
        "label usecase-label",
        label_style,
        &format!(
            "translate({},{})",
            n(-label.width / 2.0),
            n(label_height / 2.0 - label.height / 2.0 - label.height / 2.0)
        ),
        &foreign_object(label, ctx.wrap, ctx.min_width, "", "nodeLabel"),
    ));
    let _ = write!(
        body,
        r#"<path class="usecase-business-marker" d="M {} {} L {} {}" fill="none"{}></path>"#,
        n(start_x),
        n(start_y),
        n(end_x),
        n(end_y),
        optional_style(node_style)
    );
    Drawn {
        w: rx * 2.0,
        h: ry * 2.0,
        body,
    }
}

fn draw_rect(ctx: &Ctx, label: &Lbl, styles: &(String, String)) -> Drawn {
    let (label_style, node_style) = styles;
    let (px, py) = if ctx.look == "neo" {
        (16.0, 12.0)
    } else {
        (20.0, 10.0)
    };
    let w = label.width + px * 2.0;
    let h = label.height + py * 2.0;
    let mut body = format!(
        r#"<rect class="basic label-container" style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
        attr(node_style),
        n(-w / 2.0),
        n(-h / 2.0),
        n(w),
        n(h)
    );
    body.push_str(&label_group(
        "label",
        label_style,
        &format!(
            "translate({}, {})",
            n(-label.width / 2.0),
            n(-label.height / 2.0)
        ),
        &foreign_object(label, ctx.wrap, ctx.min_width, "", "nodeLabel"),
    ));
    Drawn { w, h, body }
}

/// A rough.js rectangle drawn with `roughness: 0`: a filled outline and two
/// strokes per side. Rough.js bows each stroke at random points along the
/// side, so Mermaid's own output changes between runs; these are fixed.
fn rough_rect(x: f64, y: f64, w: f64, h: f64, fill: &str, stroke: &str, style: &str) -> String {
    let (x1, y1) = (x + w, y + h);
    let side = |ax: f64, ay: f64, bx: f64, by: f64| {
        let mut s = String::new();
        for (t1, t2) in [(0.3, 0.6), (0.4, 0.7)] {
            let _ = write!(
                s,
                "M{} {} C{} {}, {} {}, {} {} ",
                n(ax),
                n(ay),
                n(ax + (bx - ax) * t1),
                n(ay + (by - ay) * t1),
                n(ax + (bx - ax) * t2),
                n(ay + (by - ay) * t2),
                n(bx),
                n(by)
            );
        }
        s
    };
    let mut d = String::new();
    d.push_str(&side(x, y, x1, y));
    d.push_str(&side(x1, y, x1, y1));
    d.push_str(&side(x1, y1, x, y1));
    d.push_str(&side(x, y1, x, y));
    format!(
        r#"<path d="M{} {} L{} {} L{} {} L{} {}" stroke="none" stroke-width="0" fill="{fill}" style="{}"></path><path d="{}" stroke="{stroke}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style="{}"></path>"#,
        n(x),
        n(y),
        n(x1),
        n(y),
        n(x1),
        n(y1),
        n(x),
        n(y1),
        attr(style),
        d.trim_end(),
        attr(style)
    )
}

fn draw_note(ctx: &Ctx, theme: &Theme, label: &Lbl, styles: &(String, String)) -> Drawn {
    let (label_style, node_style) = styles;
    let padding = 10.0;
    let w = label.width + padding * 2.0;
    let h = label.height + padding * 2.0;
    let mut body = format!(
        r#"<g class="basic label-container outer-path">{}</g>"#,
        rough_rect(
            -w / 2.0,
            -h / 2.0,
            w,
            h,
            &theme.s("noteBkgColor"),
            &theme.s("noteBorderColor"),
            node_style
        )
    );
    body.push_str(&label_group(
        "label noteLabel",
        label_style,
        &format!(
            "translate({}, {})",
            n(-label.width / 2.0),
            n(-(label.height / 2.0))
        ),
        &foreign_object(label, ctx.wrap, ctx.min_width, "", "nodeLabel"),
    ));
    Drawn { w, h, body }
}

fn draw_json(
    ctx: &Ctx,
    title: &Lbl,
    rows: &[(Lbl, Lbl)],
    styles: &(String, String),
    stroke_width: f64,
) -> Drawn {
    let (label_style, node_style) = styles;
    let (cpx, cpy) = (8.0, 4.0);
    let key_width = rows.iter().map(|r| r.0.width).fold(0.0, f64::max) + cpx * 2.0;
    let measured_value = rows.iter().map(|r| r.1.width).fold(0.0, f64::max) + cpx * 2.0;
    let title_width = title.width + cpx * 2.0;
    let inner_width = title_width.max(key_width + measured_value);
    let value_width = measured_value + (inner_width - key_width - measured_value).max(0.0);
    let title_height = title.height + cpy * 2.0;
    let row_heights: Vec<f64> = rows
        .iter()
        .map(|(k, v)| k.height.max(v.height) + cpy * 2.0)
        .collect();
    let inner_height = title_height + row_heights.iter().sum::<f64>();
    let total_w = inner_width + stroke_width * 2.0;
    let total_h = inner_height + stroke_width * 2.0;
    let left = -inner_width / 2.0;
    let top = -inner_height / 2.0;
    let cell = |class: &str, x: f64, y: f64, w: f64, h: f64| {
        format!(
            r#"<rect class="{class}" x="{}" y="{}" width="{}" height="{}" style="{}"></rect>"#,
            n(x),
            n(y),
            n(w),
            n(h),
            attr(node_style)
        )
    };
    let place = |l: &Lbl, cx: f64, cy: f64| {
        format!(
            "translate({},{})",
            n(cx - l.width / 2.0),
            n(cy - l.height / 2.0)
        )
    };
    let fo = |l: &Lbl, min: f64| foreign_object(l, ctx.wrap, min, "", "nodeLabel");
    let mut body = cell(
        "label-container usecase-json-border",
        -total_w / 2.0,
        -total_h / 2.0,
        total_w,
        total_h,
    );
    body.push_str(r#"<g class="usecase-json-table-grid">"#);
    body.push_str(&cell(
        "usecase-json-cell usecase-json-title-cell",
        left,
        top,
        inner_width,
        title_height,
    ));
    body.push_str(&label_group(
        "label usecase-json-title",
        label_style,
        &place(title, 0.0, top + title_height / 2.0),
        &fo(title, ctx.min_width),
    ));
    let mut row_top = top + title_height;
    for (i, ((key, value), h)) in rows.iter().zip(&row_heights).enumerate() {
        let _ = write!(
            body,
            r#"<g class="usecase-json-row" data-row-index="{i}" transform="translate(0,{})">"#,
            n(row_top)
        );
        body.push_str(&cell(
            "usecase-json-cell usecase-json-value-cell",
            left + key_width,
            0.0,
            value_width,
            *h,
        ));
        body.push_str(&cell(
            "usecase-json-cell usecase-json-key-cell",
            left,
            0.0,
            key_width,
            *h,
        ));
        body.push_str(&label_group(
            "label usecase-json-key",
            label_style,
            &place(key, left + key_width / 2.0, h / 2.0),
            &fo(key, 0.0),
        ));
        body.push_str(&label_group(
            "label usecase-json-value",
            label_style,
            &place(value, left + key_width + value_width / 2.0, h / 2.0),
            &fo(value, 0.0),
        ));
        body.push_str("</g>");
        row_top += h;
    }
    body.push_str("</g>");
    Drawn {
        w: total_w,
        h: total_h,
        body,
    }
}

// ---------------------------------------------------------------------------
// Edges

/// `generateRoundedPath` with a radius of 5.
fn rounded_path(points: &[Point]) -> String {
    let mut path = String::new();
    let size = points.len();
    for i in 0..size {
        let p = points[i];
        if i == 0 {
            let _ = write!(path, "M{},{}", n(p.x), n(p.y));
        } else if i == size - 1 {
            let _ = write!(path, "L{},{}", n(p.x), n(p.y));
        } else {
            let (a, b) = (points[i - 1], points[i + 1]);
            let (dx1, dy1) = (p.x - a.x, p.y - a.y);
            let (dx2, dy2) = (b.x - p.x, b.y - p.y);
            let len1 = dx1.hypot(dy1);
            let len2 = dx2.hypot(dy2);
            if len1 < 1e-5 || len2 < 1e-5 {
                let _ = write!(path, "L{},{}", n(p.x), n(p.y));
                continue;
            }
            let (nx1, ny1) = (dx1 / len1, dy1 / len1);
            let (nx2, ny2) = (dx2 / len2, dy2 / len2);
            let dot = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0);
            let angle = dot.acos();
            if angle < 1e-5 || (std::f64::consts::PI - angle).abs() < 1e-5 {
                let _ = write!(path, "L{},{}", n(p.x), n(p.y));
                continue;
            }
            let cut = (5.0 / (angle / 2.0).sin()).min(len1 / 2.0).min(len2 / 2.0);
            let _ = write!(
                path,
                "L{},{}Q{},{} {},{}",
                n(p.x - nx1 * cut),
                n(p.y - ny1 * cut),
                n(p.x),
                n(p.y),
                n(p.x + nx2 * cut),
                n(p.y + ny2 * cut)
            );
        }
    }
    path
}

/// `markerOffsets` of `lineWithOffset.ts`.
fn marker_offset(arrow: &str) -> f64 {
    match arrow {
        "aggregation" | "extension" | "composition" => 17.25,
        "dependency" => 6.0,
        "lollipop" => 13.5,
        "arrow_point" => 4.0,
        "arrow_barb_neo" => 5.5,
        _ => 0.0,
    }
}

/// `markerOffsets2`.
fn marker_offset2(arrow: &str) -> f64 {
    match arrow {
        "arrow_point" | "arrow_open_head" => 4.0,
        "arrow_cross" | "arrow_circle" => 12.5,
        "arrow_hollow_circle" => 8.0,
        _ => 0.0,
    }
}

/// `applyMarkerOffsetsToPoints`.
fn apply_marker_offsets(points: &[Point], start: &str, end: &str) -> Vec<Point> {
    let mut out = points.to_vec();
    let len = points.len();
    if len >= 2 {
        let o = marker_offset(start);
        if o != 0.0 {
            let angle = (points[1].y - points[0].y).atan2(points[1].x - points[0].x);
            out[0].x = points[0].x + o * angle.cos();
            out[0].y = points[0].y + o * angle.sin();
        }
        let o = marker_offset(end);
        if o != 0.0 {
            let (p1, p2) = (points[len - 1], points[len - 2]);
            let angle = (p1.y - p2.y).atan2(p1.x - p2.x);
            out[len - 1].x = p1.x - o * angle.cos();
            out[len - 1].y = p1.y - o * angle.sin();
        }
    }
    out
}

/// The length of a path made of `M`, `L` and `Q` commands, as Chromium's
/// `getTotalLength` measures it in single precision.
fn path_length(d: &str) -> Option<f64> {
    let mut cmds: Vec<(char, Vec<f32>)> = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, cmds: &mut Vec<(char, Vec<f32>)>| -> Option<()> {
        if !num.is_empty() {
            let v: f64 = num.parse().ok()?;
            cmds.last_mut()?.1.push(v as f32);
            num.clear();
        }
        Some(())
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' => {
                flush(&mut num, &mut cmds)?;
                cmds.push((c, Vec::new()));
            }
            ',' | ' ' => flush(&mut num, &mut cmds)?,
            '-' if !num.is_empty() && !num.ends_with('e') => {
                flush(&mut num, &mut cmds)?;
                num.push(c);
            }
            '0'..='9' | '.' | '-' | 'e' | '+' => num.push(c),
            _ => return None,
        }
    }
    flush(&mut num, &mut cmds)?;
    let mut total = 0f32;
    let mut at = (0f32, 0f32);
    for (c, v) in cmds {
        match (c, v.as_slice()) {
            ('M', [x, y]) => at = (*x, *y),
            ('L', [x, y]) => {
                let (dx, dy) = (*x - at.0, *y - at.1);
                total += (dx * dx + dy * dy).sqrt();
                at = (*x, *y);
            }
            ('Q', [cx, cy, x, y]) => {
                total = quad_len(total, [at, (*cx, *cy), (*x, *y)]);
                at = (*x, *y);
            }
            _ => return None,
        }
    }
    Some(f64::from(total))
}

/// Length of a quadratic curve as Blink measures it: the path normalizer
/// turns it into a cubic (`BlendPoints`), and `PathTraversalState` sums
/// control polygons, halved while longer than their chord beyond a
/// tolerance relative to the curve's size, at most 20 times; in single
/// precision.
fn quad_len(distance: f32, p: [(f32, f32); 3]) -> f32 {
    type P = (f32, f32);
    fn d(a: P, b: P) -> f32 {
        let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
        (dx * dx + dy * dy).sqrt() as f32
    }
    fn mid(a: P, b: P) -> P {
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    }
    let third = 1.0f32 / 3.0;
    let blend = |a: P, b: P| ((a.0 + 2.0 * b.0) * third, (a.1 + 2.0 * b.1) * third);
    let cubic = [p[0], blend(p[0], p[1]), blend(p[2], p[1]), p[2]];
    let scale: f64 = cubic
        .iter()
        .map(|&(x, y)| f64::from(x) * f64::from(x) + f64::from(y) * f64::from(y))
        .sum::<f64>()
        / 16.0;
    if scale < 1e-16 {
        return distance;
    }
    let mut stack: Vec<([P; 4], u32)> = vec![(cubic, 0)];
    let mut total = 0f32;
    while let Some(&(c, depth)) = stack.last() {
        let len = d(c[0], c[1]) + d(c[1], c[2]) + d(c[2], c[3]);
        let gap = f64::from(len - d(c[0], c[3]));
        if gap * gap / scale > 1e-16 && depth < 20 {
            let l1 = mid(c[0], c[1]);
            let m = mid(c[1], c[2]);
            let r2 = mid(c[2], c[3]);
            let l2 = mid(l1, m);
            let r1 = mid(m, r2);
            let lm = mid(l2, r1);
            let last = stack.len() - 1;
            stack[last] = ([lm, r1, r2, c[3]], depth + 1);
            stack.push(([c[0], l1, l2, lm], depth + 1));
            continue;
        }
        total += len;
        stack.pop();
    }
    distance + total
}

/// `ensureStartMarkerSegmentLength` and `ensureEndMarkerSegmentLength`: a
/// stub on the node's box shorter than twice the marker's pull-back is
/// dropped, so that the marker does not flip.
fn trim_marker_stubs(
    points: &[Point],
    from: &Rect,
    to: &Rect,
    start: &str,
    end: &str,
) -> Vec<Point> {
    fn on_border(r: &Rect, p: &Point) -> bool {
        let tol = 1.0;
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (hw, hh) = (r.w / 2.0, r.h / 2.0);
        let (left, right, top, bottom) = (cx - hw, cx + hw, cy - hh, cy + hh);
        let within_y = p.y >= top - tol && p.y <= bottom + tol;
        let within_x = p.x >= left - tol && p.x <= right + tol;
        ((p.x - left).abs() <= tol && within_y)
            || ((p.x - right).abs() <= tol && within_y)
            || ((p.y - top).abs() <= tol && within_x)
            || ((p.y - bottom).abs() <= tol && within_x)
    }
    let offset = |a: &str| marker_offset(a).max(marker_offset2(a));
    let mut pts = points.to_vec();
    let m = offset(end);
    if m > 0.0 && pts.len() >= 3 {
        let (e, entry) = (pts[pts.len() - 1], pts[pts.len() - 2]);
        if (e.x - entry.x).hypot(e.y - entry.y) < m.max(4.0) * 2.0 && on_border(to, &entry) {
            pts.remove(pts.len() - 2);
        }
    }
    let m = offset(start);
    if m > 0.0 && pts.len() >= 3 {
        let (s, exit) = (pts[0], pts[1]);
        if (exit.x - s.x).hypot(exit.y - s.y) < m.max(4.0) * 2.0 && on_border(from, &exit) {
            pts.remove(1);
        }
    }
    pts
}

/// `generateDashArray`.
fn dash_array(len: f64, os: f64, oe: f64) -> String {
    let pairs = ((len - os - oe) / 4.0).floor();
    let pairs = if pairs.is_finite() {
        pairs.max(0.0) as usize
    } else {
        0
    };
    format!("0 {} {} {}", n(os), vec!["2 2"; pairs].join(" "), n(oe))
}

fn arrow_name(m: Option<Marker>) -> &'static str {
    match m {
        None => "none",
        Some(Marker::Point) => "arrow_point",
        Some(Marker::Circle) => "arrow_circle",
        Some(Marker::Cross) => "arrow_cross",
        Some(Marker::Extension) => "extension",
    }
}

fn marker_type(arrow: &str) -> Option<(&'static str, bool)> {
    Some(match arrow {
        "arrow_point" => ("point", true),
        "arrow_circle" => ("circle", false),
        "arrow_cross" => ("cross", false),
        "extension" => ("extension", false),
        _ => return None,
    })
}

/// Markers of the diagram, and the colored copies `addEdgeMarker` makes.
struct Markers {
    svg: String,
    colored: Vec<String>,
}

impl Markers {
    /// `addEdgeMarker`: the marker reference, cloning a colored marker the
    /// first time a stroke color asks for one.
    fn reference(
        &mut self,
        id: &str,
        arrow: &str,
        start: bool,
        margin: bool,
        color: Option<&str>,
    ) -> Option<String> {
        let (kind, fill) = marker_type(arrow)?;
        let suffix = if start { "Start" } else { "End" };
        let offset = if margin { "-margin" } else { "" };
        let original = format!("{id}_usecase-{kind}{suffix}{offset}");
        let Some(color) = color.filter(|c| !c.trim().is_empty()) else {
            return Some(original);
        };
        let color_id: String = color
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let colored = format!("{original}_{color_id}");
        if !self.colored.contains(&colored) {
            self.clone_marker(&original, &colored, color, fill);
            self.colored.push(colored.clone());
        }
        Some(colored)
    }

    fn clone_marker(&mut self, original: &str, colored: &str, color: &str, fill: bool) {
        let open = format!(r#"<marker id="{original}""#);
        let Some(start) = self.svg.find(&open) else {
            return;
        };
        let end = start + self.svg[start..].find("</marker>").unwrap_or(0) + "</marker>".len();
        let mut clone = self.svg[start..end].replacen(original, colored, 1);
        let paint = if fill {
            format!(r#" stroke="{0}" fill="{0}""#, attr(color))
        } else {
            format!(r#" stroke="{}""#, attr(color))
        };
        for tag in ["<path ", "<circle ", "<line "] {
            let mut out = String::new();
            let mut rest = clone.as_str();
            while let Some(i) = rest.find(tag) {
                let close = i + rest[i..].find('>').unwrap_or(0);
                out.push_str(&rest[..close]);
                out.push_str(&paint);
                rest = &rest[close..];
            }
            out.push_str(rest);
            clone = out;
        }
        // Appended to the original's parent: a `<defs>` wrapper or the
        // markers group, after the root group.
        let in_defs = self.svg[..start].ends_with("<defs>");
        if in_defs {
            let close = end + self.svg[end..].find("</defs>").unwrap_or(0);
            self.svg.insert_str(close, &clone);
        } else {
            self.svg.push('\u{0}');
            self.svg.push_str(&clone);
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering

/// A node in Mermaid's order, with what drawing it takes.
struct Item<'a> {
    node: &'a super::Node,
    shape: Shape,
    classes: String,
    color: Option<usize>,
    drawn: Drawn,
    name: String,
    cluster: Option<usize>,
}

/// Renders the diagram to standalone SVG.
pub fn render(model: &UseCase, options: &RenderOptions) -> String {
    let config = &model.config;
    let theme = Theme::resolve(config, "usecase");
    let look = match config.look.as_deref() {
        Some("classic") => "classic",
        Some("handDrawn") => "handDrawn",
        _ => "neo",
    };
    let id_raw = options.id_prefix.as_str();
    let id = attr(id_raw);
    let option = |name: &str| config.lookup("usecase", name);
    let number = |name: &str, default: f64| option(name).and_then(Value::as_f64).unwrap_or(default);
    let string = |name: &str, default: &str| {
        option(name)
            .map(|v| match v {
                Value::Num(x) => js_num(*x),
                v => v.as_str().unwrap_or(default).to_string(),
            })
            .unwrap_or_else(|| default.to_string())
    };
    let actor_size = number("actorFontSize", 14.0);
    let usecase_size = number("usecaseFontSize", 12.0);
    let actor_family = string("actorFontFamily", DEFAULT_FONT);
    let usecase_family = string("usecaseFontFamily", DEFAULT_FONT);
    let actor_weight = string("actorFontWeight", "normal");
    let usecase_weight = string("usecaseFontWeight", "normal");
    let padding = number("diagramPadding", 20.0);
    let use_max_width = option("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let bold = |w: &str| w == "bold" || w == "bolder" || w.parse::<f64>().is_ok_and(|v| v >= 600.0);
    let ctx = Ctx {
        actor_font: Font {
            size: actor_size,
            bold: bold(&actor_weight),
            serif: falls_back_to_serif(&actor_family),
        },
        usecase_font: Font {
            size: usecase_size,
            bold: bold(&usecase_weight),
            serif: falls_back_to_serif(&usecase_family),
        },
        wrap: number("wrappingWidth", 120.0),
        min_width: number("minNodeWidth", 120.0),
        look,
    };
    let palette = style::palette(&theme);
    let defs = &model.class_defs;

    // Nodes in `getData`'s order: actors, use cases, notes, JSON tables.
    let rank = |k: &NodeKind| match k {
        NodeKind::Actor(_) => 0,
        NodeKind::Ellipse | NodeKind::Rectangle => 1,
        NodeKind::Note { .. } => 2,
        NodeKind::Json { .. } => 3,
    };
    let mut order: Vec<usize> = (0..model.nodes.len()).collect();
    order.sort_by_key(|&i| rank(&model.nodes[i].kind));
    let labels: BTreeMap<&str, String> = model
        .nodes
        .iter()
        .map(|nd| {
            let l = match nd.kind {
                NodeKind::Json { .. } => nd.id.clone(),
                _ => accessible(&nd.label),
            };
            (nd.id.as_str(), l)
        })
        .collect();
    let boundary_index: BTreeMap<&str, usize> = model
        .boundaries
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let mut color_index = 0usize;
    let mut items: Vec<Item> = Vec::with_capacity(order.len());
    for &i in &order {
        let nd = &model.nodes[i];
        let compiled = compile_styles(&nd.style, defs);
        let styles = styles2string(&compiled);
        let user: Vec<&str> = nd.style.classes.iter().map(String::as_str).collect();
        let join = |parts: &[&str]| {
            parts
                .iter()
                .copied()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (shape, classes, color, drawn, name) = match &nd.kind {
            NodeKind::Actor(kind) => {
                let variant = match kind {
                    ActorKind::Normal => "normal",
                    ActorKind::Hollow => "hollow",
                    ActorKind::Awesome => "awesome",
                    ActorKind::Icon(_) => "icon",
                };
                let mut parts = vec![
                    "default",
                    "usecase-actor",
                    match variant {
                        "normal" => "usecase-actor-normal",
                        "hollow" => "usecase-actor-hollow",
                        "awesome" => "usecase-actor-awesome",
                        _ => "usecase-actor-icon",
                    },
                ];
                if nd.business {
                    parts.push("usecase-business");
                }
                parts.extend(&user);
                let label = measure(&nd.label, ctx.actor_font, ctx.wrap, 0.0);
                let drawn = draw_actor(&ctx, variant, &label, nd.business, &styles);
                let v = if variant == "normal" {
                    String::new()
                } else {
                    format!("{variant} ")
                };
                let mut name = format!(
                    "{}{v}actor {}",
                    if nd.business { "business " } else { "" },
                    accessible(&nd.label)
                );
                if let Some(s) = &nd.stereotype {
                    let _ = write!(name, ", stereotype {s}");
                }
                let c = color_index;
                color_index += 1;
                (Shape::Actor(variant), join(&parts), Some(c), drawn, name)
            }
            NodeKind::Ellipse | NodeKind::Rectangle => {
                let rect = nd.kind == NodeKind::Rectangle;
                let mut parts = vec![
                    "default",
                    "usecase-element",
                    if rect {
                        "usecase-rect"
                    } else {
                        "usecase-ellipse"
                    },
                ];
                if nd.business {
                    parts.push("usecase-business");
                }
                parts.extend(&user);
                let mut label = nd.label.clone();
                if let Some(s) = &nd.stereotype {
                    let esc = |t: &str| {
                        t.chars()
                            .flat_map(|c| {
                                if "*[\\]_`".contains(c) {
                                    vec!['\\', c]
                                } else {
                                    vec![c]
                                }
                            })
                            .collect::<String>()
                    };
                    label = Label {
                        text: format!(
                            "«{}»<br/>{}",
                            esc(s),
                            if label.markdown {
                                label.text.clone()
                            } else {
                                esc(&label.text)
                            }
                        ),
                        markdown: true,
                    };
                }
                let measured = measure(&label, ctx.usecase_font, ctx.wrap, ctx.min_width);
                let shape = if rect {
                    Shape::Rect
                } else if nd.business {
                    Shape::Business
                } else {
                    Shape::Ellipse
                };
                let drawn = match shape {
                    Shape::Rect => draw_rect(&ctx, &measured, &styles),
                    Shape::Business => draw_business(&ctx, &measured, &styles),
                    _ => draw_ellipse(&ctx, &measured, &styles),
                };
                let mut name = format!(
                    "{}use case {}",
                    if nd.business { "business " } else { "" },
                    accessible(&nd.label)
                );
                if let Some(s) = &nd.stereotype {
                    let _ = write!(name, ", stereotype {s}");
                }
                let c = color_index;
                color_index += 1;
                (shape, join(&parts), Some(c), drawn, name)
            }
            NodeKind::Note { target } => {
                let label = measure(
                    &nd.label,
                    Font::plain(14.0),
                    ctx.wrap,
                    if nd.label.text.is_empty() {
                        0.0
                    } else {
                        ctx.min_width
                    },
                );
                let drawn = draw_note(&ctx, &theme, &label, &styles);
                let name = format!(
                    "Note for {}: {}",
                    labels.get(target.as_str()).unwrap_or(target),
                    accessible(&nd.label)
                );
                (
                    Shape::Note,
                    "default usecase-note".to_string(),
                    None,
                    drawn,
                    name,
                )
            }
            NodeKind::Json { rows } => {
                let mut parts = vec!["default", "usecase-json-table"];
                parts.extend(&user);
                let plain = |t: &str| Label {
                    text: t.to_string(),
                    markdown: false,
                };
                let title = measure(
                    &plain(&nd.id),
                    Font::plain(14.0),
                    ctx.wrap,
                    if nd.id.is_empty() { 0.0 } else { ctx.min_width },
                );
                let cells: Vec<(Lbl, Lbl)> = rows
                    .iter()
                    .map(|r| {
                        (
                            measure(&plain(&r.key), Font::plain(14.0), ctx.wrap, 0.0),
                            measure(&plain(&r.value), Font::plain(14.0), ctx.wrap, 0.0),
                        )
                    })
                    .collect();
                let stroke_width = compiled
                    .iter()
                    .find(|(k, _)| k == "stroke-width")
                    .and_then(|(_, v)| parse_float(v))
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(1.0);
                let drawn = draw_json(&ctx, &title, &cells, &styles, stroke_width);
                let body = rows
                    .iter()
                    .map(|r| format!("{}: {}", r.accessible_key, r.value))
                    .collect::<Vec<_>>()
                    .join("; ");
                let name = if body.is_empty() {
                    nd.id.clone()
                } else {
                    format!("{}: {body}", nd.id)
                };
                (Shape::Json, join(&parts), None, drawn, name)
            }
        };
        items.push(Item {
            node: nd,
            shape,
            classes,
            color: color.filter(|_| !palette.is_empty()),
            drawn,
            name,
            cluster: nd
                .boundary
                .as_deref()
                .and_then(|b| boundary_index.get(b).copied()),
        });
    }
    let index: BTreeMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(i, it)| (it.node.id.as_str(), i))
        .collect();

    // Boundaries.
    let boundary_titles: Vec<Lbl> = model
        .boundaries
        .iter()
        .map(|b| measure(&b.label, Font::plain(14.0), 200.0, 0.0))
        .collect();

    // Edges: relationships, then note connectors.
    struct Link<'a> {
        id: String,
        from: usize,
        to: usize,
        kind: &'static str,
        start: &'static str,
        end: &'static str,
        min_len: usize,
        animation: Option<Animation>,
        label: Option<(Label, Lbl)>,
        style: Option<&'a ElementStyle>,
    }
    let mut links: Vec<Link> = Vec::new();
    for r in &model.relationships {
        let (Some(&from), Some(&to)) = (index.get(r.source.as_str()), index.get(r.target.as_str()))
        else {
            continue;
        };
        let (kind, start, end, label) = match r.kind {
            RelationshipKind::Include | RelationshipKind::Extend => {
                let k = if r.kind == RelationshipKind::Include {
                    "include"
                } else {
                    "extend"
                };
                (
                    k,
                    "none",
                    "arrow_point",
                    Some(Label {
                        text: format!("«{k}»"),
                        markdown: false,
                    }),
                )
            }
            RelationshipKind::Generalization => ("generalization", "none", "extension", None),
            RelationshipKind::Association => (
                "association",
                arrow_name(r.start_marker),
                arrow_name(r.end_marker),
                r.label.clone(),
            ),
        };
        let label = label.map(|l| {
            let m = measure(&l, Font::plain(10.0), 200.0, 0.0);
            (l, m)
        });
        links.push(Link {
            id: r.id.clone(),
            from,
            to,
            kind,
            start,
            end,
            min_len: r.min_len,
            animation: r.animation,
            label,
            style: Some(&r.style),
        });
    }
    for (i, it) in items.iter().enumerate() {
        if let NodeKind::Note { target } = &it.node.kind {
            if let Some(&to) = index.get(target.as_str()) {
                links.push(Link {
                    id: format!("{}-edge", it.node.id),
                    from: i,
                    to,
                    kind: "note",
                    start: "none",
                    end: "none",
                    min_len: 1,
                    animation: None,
                    label: None,
                    style: None,
                });
            }
        }
    }

    // Layout.
    let gnodes: Vec<GNode> = items
        .iter()
        .map(|it| GNode {
            w: it.drawn.w,
            h: it.drawn.h,
            cluster: it.cluster,
        })
        .collect();
    let gclusters: Vec<GCluster> = boundary_titles
        .iter()
        .map(|t| GCluster {
            parent: None,
            title: (t.width + 16.0, t.height),
        })
        .collect();
    let gedges: Vec<GEdge> = links
        .iter()
        .map(|l| GEdge {
            from: End::Node(l.from),
            to: End::Node(l.to),
            min_len: l.min_len.clamp(1, 1),
            label: l.label.as_ref().map(|(_, m)| (m.width, m.height)),
        })
        .collect();
    let shapes: Vec<Shape> = items.iter().map(|it| it.shape).collect();
    let extent = |i: usize, w: f64, h: f64, vertical: bool, offset: f64, _: bool| {
        let (with, across) = if vertical {
            (h / 2.0, w / 2.0)
        } else {
            (w / 2.0, h / 2.0)
        };
        if matches!(shapes[i], Shape::Ellipse | Shape::Business) {
            with * (1.0 - (offset / across).powi(2)).max(0.0).sqrt()
        } else {
            with
        }
    };
    let geometry = elk::geometry(&Graph {
        dir: model.direction,
        nodes: &gnodes,
        edges: &gedges,
        clusters: &gclusters,
        spacing: Spacing {
            node: 40.0,
            rank: 40.0,
            edge: 20.0,
            cluster_padding: 24.0,
            title_gap: 5.0,
            margin: 12.0,
        },
        extent: &extent,
    });

    let geometry = align_in_layers(geometry, model.direction, &gedges);
    let geometry = ports_and_cuts(geometry, model.direction, &gedges, &|i| {
        matches!(shapes[i], Shape::Ellipse | Shape::Business)
    });
    let geometry = if gclusters.is_empty() {
        route_slots(geometry, model.direction, &gedges)
    } else {
        geometry
    };

    // Bounds of everything drawn (`getBBox` of the SVG).
    // Chromium computes it in single precision.
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    let mut grow = |r: Rect| {
        let (x0, y0) = (r.x as f32, r.y as f32);
        let (x1, y1) = ((r.x + r.w) as f32, (r.y + r.h) as f32);
        let b = bounds.get_or_insert((x0, y0, x1, y1));
        b.0 = b.0.min(x0);
        b.1 = b.1.min(y0);
        b.2 = b.2.max(x1);
        b.3 = b.3.max(y1);
    };

    // Clusters.
    let mut clusters_svg = String::new();
    for (s, b) in model.boundaries.iter().enumerate() {
        let Some(r) = geometry.cluster_rects[s] else {
            continue;
        };
        let compiled = compile_styles(&b.style, defs);
        let (label_style, node_style) = styles2string(&compiled);
        let l = &boundary_titles[s];
        let kind = if b.package { "package" } else { "rect" };
        let node_padding = 20.0;
        let label_pad = if b.package { 20.0 } else { node_padding };
        let tab_h = if b.package { l.height + 10.0 } else { 0.0 };
        let cx = r.x + r.w / 2.0;
        let cy = r.y + r.h / 2.0;
        let width = r.w.max(l.width + label_pad);
        let height = if b.package {
            r.h.max(tab_h + node_padding * 2.0)
        } else {
            r.h
        };
        let x = cx - width / 2.0;
        let y = cy - height / 2.0;
        let tab_w = if b.package {
            width.min(80f64.max(l.width + 20.0))
        } else {
            0.0
        };
        grow(Rect {
            x,
            y,
            w: width,
            h: height,
        });
        let mut classes = format!("default system-boundary system-boundary-{kind}");
        for c in &b.style.classes {
            classes.push(' ');
            classes.push_str(c);
        }
        let _ = write!(
            clusters_svg,
            r#"<g class="cluster usecase-system-boundary usecase-system-boundary-{kind} {}" id="{id}-usecase-{}" data-boundary-type="{kind}" data-look="{look}""#,
            attr(&classes),
            attr(&safe_id(&b.id))
        );
        if !palette.is_empty() {
            let _ = write!(
                clusters_svg,
                r#" data-color-id="color-{}""#,
                s % palette.len()
            );
        }
        let _ = write!(
            clusters_svg,
            r#" data-usecase-id="{}" data-usecase-kind="boundary" role="img" aria-label="{}">"#,
            attr(&b.id),
            attr(&format!("{kind} system boundary {}", accessible(&b.label)))
        );
        if b.package {
            let _ = write!(
                clusters_svg,
                r#"<rect class="boundary-tab system-boundary-package-tab label-container" style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                attr(&node_style),
                n(x),
                n(y),
                n(tab_w),
                n(tab_h)
            );
        }
        let _ = write!(
            clusters_svg,
            r#"<rect class="boundary-body label-container" style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
            attr(&node_style),
            n(x),
            n(y + tab_h),
            n(width),
            n(height - tab_h)
        );
        let transform = if b.package {
            format!(
                "translate({}, {})",
                n(x + (tab_w - l.width) / 2.0),
                n(y + (tab_h - l.height) / 2.0)
            )
        } else {
            format!("translate({}, {})", n(cx - l.width / 2.0), n(y))
        };
        let mut fo = foreign_object(l, 200.0, 0.0, "", "nodeLabel");
        if !label_style.is_empty() {
            fo = fo.replacen(
                r#"<span class="nodeLabel">"#,
                &format!(r#"<span class="nodeLabel" style="{}">"#, attr(&label_style)),
                1,
            );
        }
        let _ = write!(
            clusters_svg,
            r#"<g class="cluster-label system-boundary-title" transform="{transform}"{}>{fo}</g></g>"#,
            optional_style(&label_style)
        );
    }

    // Edges.
    let mut markers = Markers {
        svg: MARKERS.replace("id=\"ID_", &format!("id=\"{id}_")),
        colored: Vec::new(),
    };
    let mut edges_svg = String::new();
    let mut labels_svg = String::new();
    for (k, l) in links.iter().enumerate() {
        let Some(line) = geometry.polylines[k].as_ref().filter(|p| p.len() >= 2) else {
            continue;
        };
        let line = &trim_marker_stubs(
            line,
            &geometry.node_rects[l.from],
            &geometry.node_rects[l.to],
            l.start,
            l.end,
        );
        for p in line {
            grow(Rect {
                x: p.x,
                y: p.y,
                w: 0.0,
                h: 0.0,
            });
        }
        let d = rounded_path(&apply_marker_offsets(line, l.start, l.end));
        let len = path_length(&d).unwrap_or(0.0);
        let animated = l.animation.is_some();
        let animation_class = match l.animation {
            Some(Animation::Fast) => "edge-animation-fast",
            Some(Animation::Slow) => "edge-animation-slow",
            None => "",
        };
        let pattern = if matches!(l.kind, "include" | "extend" | "note") {
            "dotted"
        } else {
            "solid"
        };
        let mut classes = format!(
            "edge-thickness-normal edge-pattern-{pattern} default relationship relationship-{}",
            l.kind
        );
        if let Some(s) = l.style {
            for c in &s.classes {
                classes.push(' ');
                classes.push_str(c);
            }
        }
        if animated {
            classes.push(' ');
            classes.push_str(animation_class);
            classes.push(' ');
            classes.push_str(animation_class);
        }
        // `insertEdge`'s inline style.
        let class_styles: Vec<String> = l
            .style
            .map(|s| class_styles(s, defs))
            .unwrap_or_default()
            .into_iter()
            .filter(|s| !is_label_style(s.split(':').next().unwrap_or("").trim()))
            .collect();
        let own: Vec<&str> = l
            .style
            .map(|s| s.declarations.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let from_classes = class_styles.join(";");
        let styles: String = own.iter().map(|s| format!("{s};")).collect();
        let mut path_style = if from_classes.is_empty() {
            styles
        } else {
            format!("{from_classes};{styles};")
        };
        path_style.push(';');
        for s in &own {
            path_style.push(';');
            path_style.push_str(s);
        }
        let stroke_color = path_style
            .find("stroke:")
            .map(|i| {
                let rest = &path_style[i + 7..];
                rest[..rest.find(';').unwrap_or(rest.len())].to_string()
            })
            .filter(|s| !s.is_empty());
        let animated_edge = animated || from_classes.contains("animation");
        if look == "neo" && !animated_edge {
            let (os, oe) = (marker_offset2(l.start), marker_offset2(l.end));
            let dash = if pattern == "dotted" {
                dash_array(len, os, oe)
            } else {
                format!("0 {} {} {}", n(os), n(len - os - oe), n(oe))
            };
            path_style = format!("stroke-dasharray: {dash}; stroke-dashoffset: 0;{path_style}");
        }
        let dom_id = format!("usecase-{}-{}", safe_id(id_raw), safe_id(&l.id));
        let _ = write!(
            edges_svg,
            r#"<path d="{d}" id="{}" class="{}" style="{}" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{look}""#,
            attr(&dom_id),
            attr(&classes),
            attr(&path_style),
            attr(&l.id),
            base64(points_json(line).as_bytes())
        );
        let margin = !animated_edge && look == "neo";
        if let Some(m) = markers.reference(&id, l.start, true, margin, stroke_color.as_deref()) {
            let _ = write!(edges_svg, r#" marker-start="url(#{m})""#);
        }
        if let Some(m) = markers.reference(&id, l.end, false, margin, stroke_color.as_deref()) {
            let _ = write!(edges_svg, r#" marker-end="url(#{m})""#);
        }
        let _ = write!(
            edges_svg,
            r#" data-usecase-id="{}" data-usecase-kind="{}""#,
            attr(&l.id),
            if l.kind == "note" {
                "note-connector"
            } else {
                "relationship"
            }
        );
        if l.kind == "note" {
            edges_svg.push_str(r#" aria-hidden="true""#);
        } else {
            let relation = match (&l.label, l.kind) {
                (Some((label, _)), "association") => {
                    format!("association {}", accessible(label))
                }
                _ => l.kind.to_string(),
            };
            let name = |i: usize| {
                labels
                    .get(items[i].node.id.as_str())
                    .cloned()
                    .unwrap_or_default()
            };
            let _ = write!(
                edges_svg,
                r#" role="img" aria-label="{}""#,
                attr(&format!(
                    "{relation} from {} to {}",
                    name(l.from),
                    name(l.to)
                ))
            );
        }
        edges_svg.push_str("></path>");

        if let (Some((_, m)), Some(r)) = (&l.label, geometry.label_rects[k]) {
            let cx = r.x + m.width / 2.0;
            let cy = r.y + m.height / 2.0;
            grow(Rect::around(Point { x: cx, y: cy }, m.width, m.height));
            let _ = write!(
                labels_svg,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})">{}</g></g>"#,
                n(cx),
                n(cy),
                attr(&l.id),
                n(-m.width / 2.0),
                n(-m.height / 2.0),
                foreign_object(m, 200.0, 0.0, "labelBkg", "edgeLabel")
            );
        }
    }

    // Nodes.
    let mut nodes_svg = String::new();
    for (i, it) in items.iter().enumerate() {
        let r = geometry.node_rects[i];
        grow(r);
        let c = r.center();
        let nd = it.node;
        let class = format!("node {}", it.classes);
        let extra = match it.shape {
            Shape::Actor(v) => format!(" usecase-actor-variant usecase-actor-{v}"),
            Shape::Business => " usecase-business-shape".to_string(),
            Shape::Json => " usecase-json-table".to_string(),
            _ => String::new(),
        };
        let class = attr(&format!("{class}{extra}"));
        let dom = format!("{id}-usecase-{}", attr(&safe_id(&nd.id)));
        let color = it
            .color
            .map(|c| format!(r#" data-color-id="color-{}""#, c % palette.len().max(1)))
            .unwrap_or_default();
        let place = format!(
            r#" data-look="{look}" transform="translate({}, {})""#,
            n(c.x),
            n(c.y)
        );
        let kind = match it.shape {
            Shape::Actor(_) => "actor",
            Shape::Note => "note",
            Shape::Json => "json",
            _ => "usecase",
        };
        let data = format!(
            r#" data-usecase-id="{}" data-usecase-kind="{kind}""#,
            attr(&nd.id)
        );
        let aria = format!(r#" aria-label="{}""#, attr(&it.name));
        let open = match it.shape {
            Shape::Actor(_) => {
                format!(r#"<g class="{class}" id="{dom}" role="img"{aria}{color}{place}{data}>"#)
            }
            Shape::Business => {
                format!(r#"<g class="{class}" id="{dom}"{color} role="img"{aria}{place}{data}>"#)
            }
            Shape::Json => {
                format!(r#"<g class="{class}" id="{dom}" role="img"{place}{data}{aria}>"#)
            }
            _ => format!(r#"<g class="{class}" id="{dom}"{color}{place}{data} role="img"{aria}>"#),
        };
        nodes_svg.push_str(&open);
        nodes_svg.push_str(&it.drawn.body);
        nodes_svg.push_str("</g>");
    }

    // The document.
    let (x0, y0, x1, y1) = bounds.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let (bw, bh) = (f64::from(x1 - x0), f64::from(y1 - y0));
    let (x0, y0) = (f64::from(x0), f64::from(y0));
    let width = bw + padding * 2.0;
    let height = bh + padding * 2.0;
    let mut dom = doc::root(&id);
    let fonts = format!(
        "--mermaid-usecase-actor-font-size: {}px; --mermaid-usecase-actor-font-family: {}; --mermaid-usecase-actor-font-weight: {}; --mermaid-usecase-font-size: {}px; --mermaid-usecase-font-family: {}; --mermaid-usecase-font-weight: {};",
        js_num(actor_size),
        actor_family.trim(),
        actor_weight.trim(),
        js_num(usecase_size),
        usecase_family.trim(),
        usecase_weight.trim()
    );
    dom.attr(Dom::ROOT, "style", fonts.clone());
    dom.attr(Dom::ROOT, "class", "usecaseDiagram");
    if use_max_width {
        dom.attr(Dom::ROOT, "width", "100%");
        dom.attr(
            Dom::ROOT,
            "style",
            format!("max-width: {}px; {fonts}", css_num(width)),
        );
    } else {
        dom.attr(Dom::ROOT, "height", js_num(height));
        dom.attr(Dom::ROOT, "width", js_num(width));
    }
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(x0 - padding),
            js_num(y0 - padding),
            js_num(width),
            js_num(height)
        ),
    );
    let mut body = String::new();
    let mut marker_parts = markers.svg.splitn(2, '\u{0}');
    let marker_svg = marker_parts.next().unwrap_or_default();
    let colored_tail = marker_parts.next().unwrap_or_default();
    body.push_str(marker_svg);
    let _ = write!(
        body,
        r#"<g class="root"><g class="clusters">{clusters_svg}</g><g class="edges edgePaths">{edges_svg}</g><g class="edgeLabels">{labels_svg}</g><g class="nodes">{nodes_svg}</g></g>"#
    );
    body.push_str(&colored_tail.replace('\u{0}', ""));
    // The placeholder `<g>` of `doc::root` holds the markers and the root.
    let out_dom = dom;
    // `insertLookDefs`.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let mut tail = format!(
        r##"<defs><filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs><defs><filter id="{id}-drop-shadow-small" height="150%" width="150%"><feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"##
    );
    if theme.get("useGradient").truthy() {
        let _ = write!(
            tail,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            attr(&theme.get("gradientStart").to_js_string()),
            attr(&theme.get("gradientStop").to_js_string())
        );
    }
    let css = style::css(&theme, look, config, &format!("#{id_raw}"));
    let svg = doc::finish(
        out_dom,
        &id,
        "usecase",
        model.acc_title.as_deref(),
        model.acc_descr.as_deref(),
        css,
    );
    // Fill the placeholder group and add the look's filters after it.
    svg.replacen("<g></g>", &format!("<g>{body}</g>{tail}"), 1)
}

/// ELK's `placeNodesHorizontally`: within its layer, a node sits at the
/// ratio of its outgoing ports to all its ports, from the side of the
/// previous layer. The crate's layout centers nodes in their layer; this
/// moves them, and the ends of their links with them.
fn align_in_layers(
    mut g: elk::Geometry,
    dir: crate::flowchart::Direction,
    edges: &[GEdge],
) -> elk::Geometry {
    use crate::flowchart::Direction;
    let horizontal = dir.is_horizontal();
    let sign = if matches!(dir, Direction::RightLeft | Direction::BottomTop) {
        -1.0
    } else {
        1.0
    };
    let along = |r: &Rect| if horizontal { r.w } else { r.h };
    let center = |r: &Rect| {
        if horizontal {
            r.x + r.w / 2.0
        } else {
            r.y + r.h / 2.0
        }
    };
    let count = g.node_rects.len();
    let (mut ins, mut outs) = (vec![0usize; count], vec![0usize; count]);
    for e in edges {
        if let (End::Node(a), End::Node(b)) = (e.from, e.to) {
            if a == b {
                continue;
            }
            // Links run from one layer to a later one.
            let forward = (center(&g.node_rects[b]) - center(&g.node_rects[a])) * sign >= 0.0;
            let (src, dst) = if forward { (a, b) } else { (b, a) };
            outs[src] += 1;
            ins[dst] += 1;
        }
    }
    let mut delta = vec![0.0; count];
    for i in 0..count {
        let c = center(&g.node_rects[i]);
        let layer = g
            .node_rects
            .iter()
            .filter(|r| (center(r) - c).abs() < 1e-6)
            .map(along)
            .fold(0.0, f64::max);
        let total = ins[i] + outs[i];
        let ratio = if total == 0 {
            0.5
        } else {
            outs[i] as f64 / total as f64
        };
        delta[i] = (layer - along(&g.node_rects[i])) * (ratio - 0.5) * sign;
    }
    for (i, r) in g.node_rects.iter_mut().enumerate() {
        if horizontal {
            r.x += delta[i];
        } else {
            r.y += delta[i];
        }
    }
    for (e, line) in edges.iter().zip(g.polylines.iter_mut()) {
        let (End::Node(a), End::Node(b), Some(line)) = (e.from, e.to, line.as_mut()) else {
            continue;
        };
        let last = line.len() - 1;
        for (k, d) in [(0, delta[a]), (last, delta[b])] {
            if horizontal {
                line[k].x += d;
            } else {
                line[k].y += d;
            }
        }
    }
    g
}

fn parse_float(s: &str) -> Option<f64> {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .take_while(|(i, c)| c.is_ascii_digit() || *c == '.' || (*i == 0 && matches!(c, '-' | '+')))
        .count();
    s[..end].parse().ok()
}

/// A length as the CSS object model serializes it: six significant digits.
fn css_num(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let digits = v.abs().log10().floor() as i32 + 1;
    let decimals = (6 - digits).max(0) as usize;
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    s
}

/// ELK's orthogonal router between two layers: each link's vertical part
/// gets a routing slot so that links cross as little as possible, and the
/// layer gap widens by one edge spacing per extra slot
/// (`OrthogonalRoutingGenerator`, `OrthogonalEdgeRouter`). Only gaps crossed
/// by plain links between neighboring layers are rerouted.
fn route_slots(
    mut g: elk::Geometry,
    dir: crate::flowchart::Direction,
    edges: &[GEdge],
) -> elk::Geometry {
    use crate::flowchart::Direction;
    const EDGE_NODE: f64 = 20.0;
    const EDGE_EDGE: f64 = 20.0;
    const NODE_NODE: f64 = 40.0;
    const TOLERANCE: f64 = 1e-3;
    let horizontal = match dir {
        Direction::LeftRight => true,
        Direction::TopBottom => false,
        _ => return g,
    };
    let along = |p: &crate::layout::Point| if horizontal { p.x } else { p.y };
    let across = |p: &crate::layout::Point| if horizontal { p.y } else { p.x };
    let span = |r: &Rect| {
        if horizontal {
            (r.x, r.x + r.w)
        } else {
            (r.y, r.y + r.h)
        }
    };
    // Layers: nodes whose extents overlap along the layout direction.
    let mut order: Vec<usize> = (0..g.node_rects.len()).collect();
    order.sort_by(|&a, &b| {
        span(&g.node_rects[a])
            .0
            .total_cmp(&span(&g.node_rects[b]).0)
    });
    let mut layers: Vec<(f64, f64, Vec<usize>)> = Vec::new();
    for i in order {
        let (lo, hi) = span(&g.node_rects[i]);
        match layers.last_mut() {
            Some(l) if lo < l.1 - 1e-9 => {
                l.1 = l.1.max(hi);
                l.2.push(i);
            }
            _ => layers.push((lo, hi, vec![i])),
        }
    }
    let layer_of =
        |i: usize, layers: &[(f64, f64, Vec<usize>)]| layers.iter().position(|l| l.2.contains(&i));
    let mut k = 0;
    while k + 1 < layers.len() {
        let (gap_lo, gap_hi) = (layers[k].1, layers[k + 1].0);
        // Links crossing this gap, as (link, incoming coordinate, outgoing coordinate).
        let mut segs: Vec<(usize, f64, f64)> = Vec::new();
        let mut plain = !g.label_rects.iter().flatten().any(|r| {
            let (lo, hi) = span(r);
            hi > gap_lo + 1e-9 && lo < gap_hi - 1e-9
        });
        for (idx, (e, line)) in edges.iter().zip(&g.polylines).enumerate() {
            if !plain {
                break;
            }
            let Some(line) = line else { continue };
            let lo = line.iter().map(along).fold(f64::INFINITY, f64::min);
            let hi = line.iter().map(along).fold(f64::NEG_INFINITY, f64::max);
            if !(lo < gap_lo + 1e-9 && hi > gap_hi - 1e-9) {
                continue;
            }
            let (End::Node(a), End::Node(b)) = (e.from, e.to) else {
                plain = false;
                break;
            };
            let (la, lb) = (layer_of(a, &layers), layer_of(b, &layers));
            let forward = la == Some(k) && lb == Some(k + 1);
            let backward = la == Some(k + 1) && lb == Some(k);
            let bends = line
                .iter()
                .filter(|p| along(p) > gap_lo + 1e-9 && along(p) < gap_hi - 1e-9)
                .count();
            if !(forward || backward) || !(bends == 0 || bends == 2) {
                plain = false;
                break;
            }
            let (first, last) = (&line[0], &line[line.len() - 1]);
            let (inc, out) = if forward {
                (across(first), across(last))
            } else {
                (across(last), across(first))
            };
            segs.push((idx, inc, out));
        }
        if !plain || segs.is_empty() {
            k += 1;
            continue;
        }
        // Dependencies: `a` before `b` (a left of b).
        let n = segs.len();
        let range = |s: &(usize, f64, f64)| (s.1.min(s.2), s.1.max(s.2));
        let crossings = |pos: f64, (lo, hi): (f64, f64)| usize::from(pos > lo && pos < hi);
        let conflicts = |p1: f64, p2: f64| {
            if p1 > p2 - 0.2 * EDGE_EDGE && p1 < p2 + 0.2 * EDGE_EDGE {
                None
            } else {
                Some(usize::from(
                    p1 > p2 - 0.5 * EDGE_EDGE && p1 < p2 + 0.5 * EDGE_EDGE,
                ))
            }
        };
        let mut deps: Vec<(usize, usize)> = Vec::new();
        for a in 0..n {
            for b in a + 1..n {
                let (s1, s2) = (segs[a], segs[b]);
                if (s1.1 - s1.2).abs() < TOLERANCE || (s2.1 - s2.2).abs() < TOLERANCE {
                    continue;
                }
                let (c1, c2) = (conflicts(s1.2, s2.1), conflicts(s2.2, s1.1));
                if c1.is_none() || c2.is_none() {
                    if c1.is_none() {
                        deps.push((b, a));
                    }
                    if c2.is_none() {
                        deps.push((a, b));
                    }
                    continue;
                }
                let x1 = crossings(s1.2, range(&s2)) + crossings(s2.1, range(&s1));
                let x2 = crossings(s2.2, range(&s1)) + crossings(s1.1, range(&s2));
                let v1 = c1.unwrap_or(0) + 16 * x1;
                let v2 = c2.unwrap_or(0) + 16 * x2;
                match v1.cmp(&v2) {
                    std::cmp::Ordering::Less => deps.push((a, b)),
                    std::cmp::Ordering::Greater => deps.push((b, a)),
                    // Two-way dependencies need ELK's randomized cycle
                    // breaking: leave such gaps as they are.
                    std::cmp::Ordering::Equal if v1 > 0 => {
                        plain = false;
                    }
                    std::cmp::Ordering::Equal => {}
                }
            }
        }
        if !plain {
            k += 1;
            continue;
        }
        // Topological numbering.
        let mut slot = vec![0usize; n];
        let mut indeg = vec![0usize; n];
        for &(_, b) in &deps {
            indeg[b] += 1;
        }
        let mut queue: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
        let mut seen = 0;
        while !queue.is_empty() {
            let a = queue.remove(0);
            seen += 1;
            for &(x, b) in &deps {
                if x == a {
                    slot[b] = slot[b].max(slot[a] + 1);
                    indeg[b] -= 1;
                    if indeg[b] == 0 {
                        queue.push(b);
                    }
                }
            }
        }
        if seen < n {
            k += 1;
            continue;
        }
        let slots = slot.iter().max().map_or(0, |m| m + 1);
        let increment = (EDGE_NODE + (slots as f64 - 1.0) * EDGE_EDGE + EDGE_NODE).max(NODE_NODE);
        let shift = gap_lo + increment - gap_hi;
        if shift < -1e-9 {
            k += 1;
            continue;
        }
        // Everything past the gap moves along.
        if shift > 1e-9 {
            let mv = |v: &mut f64| {
                if *v >= gap_hi - 1e-9 {
                    *v += shift;
                }
            };
            for r in &mut g.node_rects {
                if horizontal {
                    mv(&mut r.x);
                } else {
                    mv(&mut r.y);
                }
            }
            for r in g
                .cluster_rects
                .iter_mut()
                .chain(g.label_rects.iter_mut())
                .flatten()
            {
                if horizontal {
                    mv(&mut r.x);
                } else {
                    mv(&mut r.y);
                }
            }
            for p in g.polylines.iter_mut().flatten().flatten() {
                if horizontal {
                    mv(&mut p.x);
                } else {
                    mv(&mut p.y);
                }
            }
            for l in &mut layers[k + 1..] {
                l.0 += shift;
                l.1 += shift;
            }
            if horizontal {
                g.bounds.2 += shift;
            } else {
                g.bounds.3 += shift;
            }
        }
        let start = gap_lo + EDGE_NODE;
        for (j, s) in segs.iter().enumerate() {
            let Some(line) = g.polylines[s.0].as_mut() else {
                continue;
            };
            let v = start + slot[j] as f64 * EDGE_EDGE;
            for p in line.iter_mut() {
                let a = if horizontal { p.x } else { p.y };
                if a > gap_lo + 1e-9 && a < gap_lo + increment - 1e-9 {
                    if horizontal {
                        p.x = v;
                    } else {
                        p.y = v;
                    }
                }
            }
        }
        k += 1;
    }
    g
}

/// ELK spreads the ports of one node side evenly, keeping 10px from the
/// corners; when they would sit closer than the port spacing it justifies
/// them instead. Links then meet a round outline where it is, in Chromium's
/// single precision.
fn ports_and_cuts(
    mut g: elk::Geometry,
    dir: crate::flowchart::Direction,
    edges: &[GEdge],
    round: &dyn Fn(usize) -> bool,
) -> elk::Geometry {
    use crate::flowchart::Direction;
    use crate::layout::Point;
    const MARGIN: f64 = 10.0;
    const PORT_PORT: f64 = 10.0;
    let horizontal = match dir {
        Direction::LeftRight | Direction::RightLeft => true,
        Direction::TopBottom | Direction::BottomTop => false,
    };
    let along = move |p: &Point| if horizontal { p.x } else { p.y };
    let across = move |p: &Point| if horizontal { p.y } else { p.x };
    let set_along = move |p: &mut Point, v: f64| {
        if horizontal {
            p.x = v;
        } else {
            p.y = v;
        }
    };
    let set_across = move |p: &mut Point, v: f64| {
        if horizontal {
            p.y = v;
        } else {
            p.x = v;
        }
    };
    // (along start, along size, across start, across size, center along, center across)
    let frame = |r: &Rect| {
        if horizontal {
            (r.x, r.w, r.y, r.h)
        } else {
            (r.y, r.h, r.x, r.w)
        }
    };
    // Ends: (node, positive side) -> [(link, at start, across)]
    type Ends = Vec<(usize, bool, f64)>;
    let mut sides: Vec<((usize, bool), Ends)> = Vec::new();
    for (k, (e, line)) in edges.iter().zip(g.polylines.iter_mut()).enumerate() {
        let Some(line) = line else { continue };
        if e.from == e.to || line.len() < 2 {
            continue;
        }
        for (at_start, end) in [(true, e.from), (false, e.to)] {
            let End::Node(i) = end else { continue };
            let (a0, al, _, _) = frame(&g.node_rects[i]);
            if at_start {
                line.reverse();
            }
            // Drop a cut into the outline; put the end on the box.
            while line.len() > 2 {
                let v = along(&line[line.len() - 1]);
                if v > a0 + 1e-6 && v < a0 + al - 1e-6 {
                    line.pop();
                } else {
                    break;
                }
            }
            let last = line.len() - 1;
            let positive = along(&line[last - 1]) > a0 + al / 2.0;
            set_along(&mut line[last], if positive { a0 + al } else { a0 });
            let pos = across(&line[last]);
            if at_start {
                line.reverse();
            }
            match sides.iter_mut().find(|(key, _)| *key == (i, positive)) {
                Some((_, list)) => list.push((k, at_start, pos)),
                None => sides.push(((i, positive), vec![(k, at_start, pos)])),
            }
        }
    }
    for ((i, _), list) in &mut sides {
        let count = list.len();
        if count < 2 {
            continue;
        }
        let (_, _, c0, cl) = frame(&g.node_rects[*i]);
        let usable = (cl - 2.0 * MARGIN).max(0.0);
        if usable / (count as f64 + 1.0) >= PORT_PORT {
            continue;
        }
        list.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
        let targets: Vec<f64> = (0..count)
            .map(|j| c0 + MARGIN + usable * j as f64 / (count as f64 - 1.0))
            .collect();
        // A straight link cannot move one end alone.
        let movable = list.iter().zip(&targets).all(|(&(k, _, pos), &t)| {
            (pos - t).abs() < 1e-9 || g.polylines[k].as_ref().is_some_and(|l| l.len() > 2)
        });
        if !movable {
            continue;
        }
        for (&(k, at_start, pos), &t) in list.iter().zip(&targets) {
            let Some(line) = g.polylines[k].as_mut() else {
                continue;
            };
            let n = line.len();
            let (a, b) = if at_start { (0, 1) } else { (n - 1, n - 2) };
            set_across(&mut line[a], t);
            if (across(&line[b]) - pos).abs() < 1e-9 {
                set_across(&mut line[b], t);
            }
        }
    }
    // Cuts into round outlines (`outlineAttachPoint`): a bisection along the
    // link's own axis, from the centre line to the port.
    for (e, line) in edges.iter().zip(g.polylines.iter_mut()) {
        let Some(line) = line else { continue };
        if e.from == e.to || line.len() < 2 {
            continue;
        }
        for (at_start, end) in [(true, e.from), (false, e.to)] {
            let End::Node(i) = end else { continue };
            if !round(i) {
                continue;
            }
            let r = g.node_rects[i];
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let (rx, ry) = (r.w / 2.0, r.h / 2.0);
            let inside = |p: Point| {
                let (px, py) = (cx - p.x, cy - p.y);
                let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
                let mut dx = (rx * ry * px / det).abs();
                if p.x < cx {
                    dx = -dx;
                }
                let mut dy = (rx * ry * py / det).abs();
                if p.y < cy {
                    dy = -dy;
                }
                let probe = (p.x - cx).hypot(p.y - cy);
                let outline = dx.hypot(dy);
                probe <= outline + 1e-9
            };
            let port = if at_start {
                line[0]
            } else {
                line[line.len() - 1]
            };
            let at = |t: f64| {
                let mut q = port;
                set_along(&mut q, t);
                q
            };
            let mut inner = if horizontal { cx } else { cy };
            let mut outer = along(&port);
            if !inside(at(inner)) || inside(at(outer)) {
                continue;
            }
            for _ in 0..20 {
                let mid = (inner + outer) / 2.0;
                if inside(at(mid)) {
                    inner = mid;
                } else {
                    outer = mid;
                }
            }
            let o = at(inner);
            if at_start {
                line.insert(0, o);
            } else {
                line.push(o);
            }
        }
    }
    g
}
