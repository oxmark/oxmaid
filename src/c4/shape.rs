use std::fmt::Write;

use super::{Element, ElementKind, Shape};
use crate::config::{DiagramConfig, Value};
use crate::elk::Rect;
use crate::layout::Point;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, FontStyle};

const OPEN_SANS: &str = "\"Open Sans\", sans-serif";

pub(super) struct Text {
    pub lines: Vec<String>,
    size: f64,
    style: FontStyle,
}

impl Text {
    pub fn new(text: &str, size: f64, style: FontStyle, wrap_at: f64) -> Self {
        let mut formatted = String::new();
        let mut tail = text;
        while let Some((before, after)) = tail.split_once('<') {
            formatted.push_str(before);
            if let Some(index) = after.find('>') {
                let tag = after[..index].trim().trim_matches('/').trim();
                if tag.eq_ignore_ascii_case("br") {
                    formatted.push('\n');
                    tail = &after[index + 1..];
                    continue;
                }
            }
            formatted.push('<');
            tail = after;
        }
        formatted.push_str(tail);
        let mut lines = Vec::new();
        for segment in formatted.split('\n') {
            if wrap_at.is_infinite() {
                lines.push(segment.split_whitespace().collect::<Vec<_>>().join(" "));
                continue;
            }
            let mut line = String::new();
            for word in segment.split_whitespace() {
                if line.is_empty() {
                    line.push_str(word);
                    continue;
                }
                let candidate = format!("{line} {word}");
                if arial_width(&candidate, size, style) > wrap_at {
                    lines.push(std::mem::take(&mut line));
                    line.push_str(word);
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
        Self { lines, size, style }
    }

    pub fn width(&self) -> f64 {
        self.lines
            .iter()
            .map(|l| arial_width(l, self.size, self.style))
            .fold(0.0, f64::max)
    }

    pub fn height(&self) -> f64 {
        (self.size * 1.35).round() + self.size * 1.1 * self.lines.len().saturating_sub(1) as f64
    }

    pub fn draw(&self, svg: &mut String, origin: Point, class: &str, family: &str, color: &str) {
        let weight = if self.style == FontStyle::Bold {
            "bold"
        } else {
            "normal"
        };
        let italic = if self.style == FontStyle::Italic {
            "italic"
        } else {
            "normal"
        };
        let _ = write!(
            svg,
            r#"<text class="{class}" x="{}" y="{}" dominant-baseline="middle" text-anchor="middle" font-family="{}" font-size="{}" font-weight="{weight}" font-style="{italic}" fill="{color}">"#,
            num(origin.x),
            num(origin.y),
            esc(family),
            num(self.size)
        );
        for (i, line) in self.lines.iter().enumerate() {
            let offset =
                self.size * 1.1 * (i as f64 - self.lines.len().saturating_sub(1) as f64 / 2.0);
            let _ = write!(
                svg,
                r#"<tspan x="{}" dy="{}">{}</tspan>"#,
                num(origin.x),
                num(if i == 0 { offset } else { self.size * 1.1 }),
                esc(line)
            );
        }
        svg.push_str("</text>");
    }
}

pub(super) struct ShapeBox<'a> {
    pub width: f64,
    pub height: f64,
    pub shape: Shape,
    element: &'a Element,
    classes: String,
    font: &'a str,
    fill: &'a str,
    border: &'a str,
    color: &'a str,
    labels: Vec<(&'static str, Text)>,
    text_height: f64,
    head: f64,
    cap: f64,
    database_text_offset: f64,
}

impl<'a> ShapeBox<'a> {
    pub fn new(
        element: &'a Element,
        config: &'a DiagramConfig,
        width: f64,
        padding: f64,
        wrap: bool,
    ) -> Self {
        let get = |key: &str| element.attributes.get(key).map(String::as_str);
        let lookup_color =
            |name: &str, base: &'a str| get(name).and_then(safe_css_value).unwrap_or(base);
        let shape = get("shape")
            .and_then(keyword_shape)
            .or_else(|| get("sprite").and_then(keyword_shape))
            .or_else(|| get("tags").and_then(|tags| tags.split(',').find_map(keyword_shape)))
            .unwrap_or(element.shape);
        let (kind, stereotype, fill, border) = match (element.kind, element.external) {
            (ElementKind::Person, false) => ("person", "Person", "#08427B", "#073B6F"),
            (ElementKind::Person, true) => ("person", "Person", "#686868", "#8A8A8A"),
            (ElementKind::System, false) => ("system", "Software System", "#1168BD", "#3C7FC0"),
            (ElementKind::System, true) => ("system", "Software System", "#999999", "#8A8A8A"),
            (ElementKind::Container, false) => ("container", "Container", "#438DD5", "#3C7FC0"),
            (ElementKind::Container, true) => ("container", "Container", "#B3B3B3", "#A6A6A6"),
            (ElementKind::Component, false) => ("component", "Component", "#85BBF0", "#78A8D8"),
            (ElementKind::Component, true) => ("component", "Component", "#CCCCCC", "#BFBFBF"),
        };
        let type_name = format!(
            "{}{}{}",
            if element.external { "external_" } else { "" },
            kind,
            match element.shape {
                Shape::Database => "_db",
                Shape::Queue => "_queue",
                _ => "",
            }
        );
        let classes = format!(
            "node c4-shape c4-{type_name}{}",
            if element.external { " c4-external" } else { "" }
        );
        let config_value = |suffix: &str| config.lookup("c4", &format!("{type_name}{suffix}"));
        let font = config_value("FontFamily")
            .and_then(Value::as_str)
            .unwrap_or(OPEN_SANS);
        let size = size_setting(config_value("FontSize"), 14.0);
        let regular = if config_value("FontWeight").and_then(Value::as_str) == Some("bold") {
            FontStyle::Bold
        } else {
            FontStyle::Regular
        };
        let fill = lookup_color(
            "bgColor",
            config_value("_bg_color")
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fill),
        );
        let border = lookup_color(
            "borderColor",
            config_value("_border_color")
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(border),
        );
        let color = lookup_color("fontColor", "#FFFFFF");
        let tech = get("techn").filter(|s| !s.is_empty());
        let type_text = tech.map_or_else(
            || format!("[{stereotype}]"),
            |t| format!("[{stereotype}: {t}]"),
        );
        let neo = config.look.as_deref() == Some("neo");
        let pad = if neo { 24.0 } else { padding };
        let horizontal_padding = match shape {
            Shape::Database => pad,
            Shape::Queue => pad / 2.0,
            _ => 0.0,
        };
        let wrap_at = if wrap {
            (width - 2.0 * padding - horizontal_padding).max(32.0)
        } else {
            f64::INFINITY
        };
        let mut labels = Vec::new();
        if !element.label.is_empty() {
            labels.push((
                "c4-name",
                Text::new(&element.label, size, FontStyle::Bold, wrap_at),
            ));
        }
        labels.push((
            "c4-type",
            Text::new(&type_text, size * 0.75, regular, wrap_at),
        ));
        if let Some(description) = get("descr").filter(|s| !s.is_empty()) {
            labels.push((
                "c4-descr",
                Text::new(description, size * 0.82, regular, wrap_at),
            ));
        }
        let text_width = labels.iter().map(|(_, t)| t.width()).fold(0.0, f64::max);
        let text_height = labels.iter().map(|(_, t)| t.height()).sum::<f64>()
            + 3.0 * labels.len().saturating_sub(1) as f64;
        let (width, height, head, cap) = match shape {
            Shape::Person => {
                let width = width.max(text_width + padding * 2.0).max(100.0);
                let head = (width * 0.23).clamp(16.0, 56.0);
                (width, text_height + padding * 2.0 + head * 1.73, head, 0.0)
            }
            Shape::Database => {
                let width = width.max(text_width + pad);
                let cap = (width / 2.0) / (2.5 + width / 50.0);
                (width, text_height + pad + cap * 3.0, 0.0, cap)
            }
            Shape::Queue => {
                let height = text_height + pad / 2.0;
                let cap = height / 2.0 / (2.5 + height / 50.0);
                (
                    width.max(text_width + pad / 2.0) + 3.0 * cap,
                    height,
                    0.0,
                    cap,
                )
            }
            Shape::Rounded | Shape::Component => (
                width.max(text_width + padding * 2.0),
                text_height + padding * 2.0,
                0.0,
                0.0,
            ),
        };
        Self {
            width,
            height,
            shape,
            element,
            classes,
            font,
            fill,
            border,
            color,
            labels,
            text_height,
            head,
            cap,
            database_text_offset: padding / 1.5,
        }
    }

    pub fn draw(&self, svg: &mut String, rect: Rect, id: &str) {
        let center = rect.center();
        let _ = write!(
            svg,
            r#"<g transform="translate({}, {})"><g class="{}" id="{id}-{}" data-shape="{}">"#,
            num(center.x),
            num(center.y),
            self.classes,
            esc(&self.element.alias),
            shape_id(self.shape)
        );
        let (w, h) = (rect.w, rect.h);
        let (x, y) = (-w / 2.0, -h / 2.0);
        let colors = format!(
            r#"fill="{}" stroke="{}" stroke-width="2""#,
            self.fill, self.border
        );
        let label_y = match self.shape {
            Shape::Person => {
                let body_y = y + self.head * 1.73;
                let body_h = h - self.head * 1.73;
                let r = (w * 0.177).min(body_h * 0.45);
                svg.push_str(r#"<g class="basic label-container">"#);
                rect_element(svg, x, body_y, w, body_h, r, &colors);
                let _ = write!(
                    svg,
                    r#"<circle cx="0" cy="{}" r="{}" {colors}/></g>"#,
                    num(y + self.head),
                    num(self.head)
                );
                body_y + body_h / 2.0
            }
            Shape::Database => {
                let c = self.cap;
                let top = y + c;
                let bottom = -y - c;
                let _ = write!(
                    svg,
                    r#"<path class="basic label-container outer-path" d="M{},{} A{},{} 0 0 1 {},{} V{} A{},{} 0 0 1 {},{} Z M{},{} A{},{} 0 0 0 {},{}" {colors}/>"#,
                    num(x),
                    num(top),
                    num(w / 2.0),
                    num(c),
                    num(-x),
                    num(top),
                    num(bottom),
                    num(w / 2.0),
                    num(c),
                    num(x),
                    num(bottom),
                    num(x),
                    num(top),
                    num(w / 2.0),
                    num(c),
                    num(-x),
                    num(top)
                );
                self.database_text_offset
            }
            Shape::Queue => {
                let c = self.cap;
                let left = x + c;
                let right = -x - c;
                let _ = write!(
                    svg,
                    r#"<path class="basic label-container outer-path" d="M{},{} H{} A{},{} 0 0 1 {},{} H{} A{},{} 0 0 1 {},{} Z M{},{} A{},{} 0 0 1 {},{}" {colors}/>"#,
                    num(left),
                    num(y),
                    num(right),
                    num(c),
                    num(h / 2.0),
                    num(right),
                    num(-y),
                    num(left),
                    num(c),
                    num(h / 2.0),
                    num(left),
                    num(y),
                    num(right),
                    num(-y),
                    num(c),
                    num(h / 2.0),
                    num(right),
                    num(y)
                );
                -c
            }
            Shape::Rounded | Shape::Component => {
                rect_element(svg, x, y, w, h, 12.0, &colors);
                if self.shape == Shape::Component {
                    rect_element(svg, x - 5.0, y + 10.0, 14.0, 8.0, 0.0, &colors);
                    rect_element(svg, x - 5.0, y + 26.0, 14.0, 8.0, 0.0, &colors);
                }
                0.0
            }
        };
        svg.push_str(r#"<g class="label">"#);
        let mut top = label_y - self.text_height / 2.0;
        for (class, text) in &self.labels {
            text.draw(
                svg,
                Point {
                    x: 0.0,
                    y: top + text.height() / 2.0,
                },
                class,
                self.font,
                self.color,
            );
            top += text.height() + 3.0;
        }
        svg.push_str("</g></g></g>");
    }

    pub fn intersect(&self, rect: Rect, target: Point) -> Point {
        let mut point = rect_intersect(rect, target);
        if self.shape == Shape::Database {
            let center = rect.center();
            if point.y != center.y && (point.y - center.y).abs() >= rect.h / 2.0 - self.cap {
                let x = ((point.x - center.x) / (rect.w / 2.0)).clamp(-1.0, 1.0);
                point.y -= (point.y - center.y).signum() * self.cap * (1.0 - (1.0 - x * x).sqrt());
            }
        }
        if self.shape == Shape::Person && point.y < rect.y + self.head * 1.73 {
            let center = rect.center();
            let dy = target.y - center.y;
            let dx = target.x - center.x;
            if dy < 0.0 {
                let top = rect.y + self.head * 1.73;
                let body_x = center.x + (top - center.y) * dx / dy;
                let circle_y = rect.y + self.head;
                let size = dx * dx + dy * dy;
                let offset = center.y - circle_y;
                let b = 2.0 * dy * offset;
                let discriminant = b * b - 4.0 * size * (offset * offset - self.head * self.head);
                let t = if discriminant >= 0.0 && size > 0.0 {
                    (-b + discriminant.sqrt()) / (2.0 * size)
                } else {
                    -1.0
                };
                if t > 0.0 && center.y + dy * t < top {
                    point = Point {
                        x: center.x + dx * t,
                        y: center.y + dy * t,
                    };
                } else {
                    point = Point {
                        x: body_x.clamp(rect.x, rect.x + rect.w),
                        y: top,
                    };
                }
            }
        }
        point
    }
}

fn rect_element(svg: &mut String, x: f64, y: f64, w: f64, h: f64, r: f64, colors: &str) {
    let _ = write!(
        svg,
        r#"<rect class="basic label-container" x="{}" y="{}" width="{}" height="{}" rx="{}" ry="{}" {colors}/>"#,
        num(x),
        num(y),
        num(w),
        num(h),
        num(r),
        num(r)
    );
}

pub(super) fn rect_intersect(rect: Rect, target: Point) -> Point {
    let center = rect.center();
    let dx = target.x - center.x;
    let dy = target.y - center.y;
    if dx == 0.0 && dy == 0.0 {
        return center;
    }
    let f = (rect.w / 2.0 / dx.abs()).min(rect.h / 2.0 / dy.abs());
    Point {
        x: center.x + dx * f,
        y: center.y + dy * f,
    }
}

fn keyword_shape(word: &str) -> Option<Shape> {
    Some(match word.trim().to_ascii_lowercase().as_str() {
        "person" => Shape::Person,
        "box" | "rounded" => Shape::Rounded,
        "cylinder" | "database" | "db" => Shape::Database,
        "queue" | "pipe" => Shape::Queue,
        "component" => Shape::Component,
        _ => return None,
    })
}

fn shape_id(shape: Shape) -> &'static str {
    match shape {
        Shape::Person => "person",
        Shape::Rounded => "rounded",
        Shape::Database => "cylinder",
        Shape::Queue => "h-cyl",
        Shape::Component => "fr-rect",
    }
}

pub(super) fn size_setting(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|f| f.is_finite() && *f >= 0.0)
        .unwrap_or(default)
}
