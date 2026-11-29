use super::Ishikawa;
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, split_breaks, trebuchet_width, FontStyle};
use crate::RenderOptions;
use std::fmt::Write;

const SPINE: f64 = 250.0;
const COS: f64 = 0.13917310096006547;
const SIN: f64 = 0.9902680687415704;

#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy, Default)]
struct Bone {
    start: Point,
    end: Point,
    drawn: usize,
    children: usize,
}

#[derive(Clone, Copy)]
struct TextBox {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}
impl TextBox {
    fn w(self) -> f64 {
        self.right - self.left
    }
    fn h(self) -> f64 {
        self.bottom - self.top
    }
}

struct Canvas<'a> {
    markup: String,
    bounds: Option<TextBox>,
    font_size: f64,
    line_color: &'a str,
    fill: &'a str,
    text_color: &'a str,
    marker: &'a str,
    hatch: &'a str,
    sketch: bool,
}

/// Renders the effect, spine, causes, and their branches as SVG.
pub fn render(diagram: &Ishikawa, options: &RenderOptions) -> String {
    let cfg = &diagram.config;
    let value = |key| cfg.lookup("ishikawa", key);
    let vars = cfg.raw.as_ref().and_then(|raw| raw.get("themeVariables"));
    let color = |key, default| {
        vars.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let theme = cfg.theme.as_deref().unwrap_or("default");
    let (background, ink, edge) = match theme {
        "forest" => ("#cde498", "#000", "#008000"),
        "dark" | "neo-dark" | "redux-dark" | "redux-dark-color" => ("#1f2020", "#eee", "#ccc"),
        "neutral" => ("#eee", "#333", "#666"),
        _ => ("#ececff", "#333", "#333"),
    };
    let font_size = value("fontSize")
        .and_then(Value::as_f64)
        .filter(|n| (1.0..=200.0).contains(n))
        .unwrap_or(16.0);
    let padding = value("diagramPadding")
        .and_then(Value::as_f64)
        .filter(|n| (0.0..=10000.0).contains(n))
        .unwrap_or(20.0);
    let use_max_width = value("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let font = vars
        .and_then(|vars| vars.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let id: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let arrow = format!("ishikawa-arrow-{id}");
    let hatch = format!("ishikawa-hatch-{id}");
    let mut canvas = Canvas {
        markup: String::new(),
        bounds: None,
        font_size,
        line_color: color("lineColor", edge),
        fill: color("mainBkg", background),
        text_color: color("textColor", ink),
        marker: &arrow,
        hatch: &hatch,
        sketch: cfg.look.as_deref() == Some("handDrawn"),
    };
    let _ = write!(
        canvas.markup,
        r#"<g class="ishikawa"><defs><marker id="{arrow}" viewBox="0 0 10 10" refX="0" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path class="ishikawa-arrow" d="M 10 0 L 0 5 L 10 10 Z" fill="{}"/></marker>"#,
        esc(canvas.line_color)
    );
    if canvas.sketch {
        let _ = write!(
            canvas.markup,
            r#"<pattern id="{hatch}" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><path d="M0 0 H5" stroke="{}" stroke-width="1.5"/></pattern>"#,
            esc(canvas.fill)
        );
    }
    canvas.markup.push_str("</defs>");
    if let Some(effect) = diagram.nodes.first() {
        let mut children = vec![Vec::new(); diagram.nodes.len()];
        let mut descendants = vec![0usize; diagram.nodes.len()];
        for (index, node) in diagram.nodes.iter().enumerate().skip(1) {
            let parent = node.parent.filter(|&p| p < index).unwrap_or(0);
            children[parent].push(index);
        }
        for index in (0..children.len()).rev() {
            descendants[index] = children[index].iter().map(|&n| descendants[n] + 1).sum();
        }
        let causes = &children[0];
        let mut side_total = [0, 0];
        let mut side_max = [0, 0];
        for (i, &cause) in causes.iter().enumerate() {
            side_total[i % 2] += descendants[cause];
            side_max[i % 2] = side_max[i % 2].max(descendants[cause]);
        }
        let total = side_total.iter().sum::<usize>();
        let mut lengths = [SPINE; 2];
        for i in 0..2 {
            if total > 0 {
                lengths[i] = (2.0 * SPINE * side_total[i] as f64 / total as f64).max(0.3 * SPINE);
            }
            lengths[i] = lengths[i].max(side_max[i] as f64 * font_size * 2.0);
        }
        let y = lengths[0].max(SPINE);
        canvas.head(&effect.text, y);
        let mut x = if causes.is_empty() { 0.0 } else { -20.0 };
        for pair in causes.chunks(2) {
            canvas.markup.push_str(r#"<g class="ishikawa-pair">"#);
            let mut left = f64::INFINITY;
            for (i, &node) in pair.iter().enumerate() {
                let direction = if i == 0 { -1.0 } else { 1.0 };
                left = left.min(branch(
                    &mut canvas,
                    diagram,
                    &children,
                    node,
                    Point { x, y },
                    direction,
                    lengths[i],
                ));
            }
            x = left;
            canvas.markup.push_str("</g>");
        }
        canvas.line(
            "ishikawa-spine",
            Point { x, y },
            Point { x: 0.0, y },
            2.0,
            false,
        );
    }
    canvas.markup.push_str("</g>");
    let bbox = canvas.bounds.unwrap_or(TextBox {
        left: 0.0,
        right: 1.0,
        top: 0.0,
        bottom: 1.0,
    });
    let width = (bbox.w() + 2.0 * padding).max(1.0);
    let height = (bbox.h() + 2.0 * padding).max(1.0);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" role="graphics-document document" aria-roledescription="ishikawa" viewBox="{} {} {} {}" font-family="{}""#,
        esc(&options.id_prefix),
        num(bbox.left - padding),
        num(bbox.top - padding),
        num(width),
        num(height),
        esc(font)
    );
    if use_max_width {
        let _ = write!(svg, r#" width="100%" style="max-width: {}px;""#, num(width));
    } else {
        let _ = write!(svg, r#" width="{}" height="{}""#, num(width), num(height));
    }
    svg.push('>');
    svg.push_str(&canvas.markup);
    svg.push_str("</svg>");
    svg
}

fn branch(
    canvas: &mut Canvas<'_>,
    diagram: &Ishikawa,
    children: &[Vec<usize>],
    node: usize,
    start: Point,
    direction: f64,
    length: f64,
) -> f64 {
    let line_len = if children[node].is_empty() {
        length * 0.2
    } else {
        length
    };
    let dy = SIN * line_len * direction;
    let end = Point {
        x: start.x - COS * line_len,
        y: start.y + dy,
    };
    canvas.line("ishikawa-branch", start, end, 2.0, true);
    let mut left = canvas
        .cause_label(
            &diagram.nodes[node].text,
            Point {
                x: end.x,
                y: end.y + 11.0 * direction,
            },
        )
        .left;
    if children[node].is_empty() {
        return left;
    }
    let ordered = |node: usize| {
        let mut list = children[node].clone();
        if direction < 0.0 {
            list.reverse();
        }
        list
    };
    let mut entries = Vec::new();
    let mut y_order = Vec::new();
    let mut stack = Vec::new();
    for child in ordered(node).into_iter().rev() {
        stack.push((child, 0, 2, false));
    }
    while let Some((child, parent, depth, exit)) = stack.pop() {
        if exit {
            y_order.push(child);
            continue;
        }
        let entry = entries.len() + 1;
        entries.push((child, parent, depth));
        if depth % 2 == 0 {
            y_order.push(entry);
        } else {
            stack.push((entry, 0, depth, true));
        }
        for grandchild in ordered(child).into_iter().rev() {
            stack.push((grandchild, entry, depth + 1, false));
        }
    }
    let mut ys = vec![0.0; entries.len() + 1];
    let denom = entries.len() as f64 + 1.0;
    for (slot, entry) in y_order.into_iter().enumerate() {
        ys[entry] = start.y + dy * (slot + 1) as f64 / denom;
    }
    let mut bones = vec![Bone {
        start,
        end,
        drawn: 0,
        children: children[node].len(),
    }];
    for (i, (child, parent, depth)) in entries.into_iter().enumerate() {
        let y = ys[i + 1];
        let parent_bone = &mut bones[parent];
        let (from, to, class) = if depth % 2 == 0 {
            let h = parent_bone.end.y - parent_bone.start.y;
            let progress = if h == 0.0 {
                0.5
            } else {
                (y - parent_bone.start.y) / h
            };
            let x = lerp(parent_bone.start.x, parent_bone.end.x, progress);
            let len = if children[child].is_empty() {
                30.0
            } else {
                60.0 + children[child].len() as f64 * 5.0
            };
            (
                Point { x, y },
                Point { x: x - len, y },
                "ishikawa-label align",
            )
        } else {
            let count = parent_bone.children;
            let x = lerp(
                parent_bone.start.x,
                parent_bone.end.x,
                (count.saturating_sub(parent_bone.drawn)) as f64 / (count + 1) as f64,
            );
            let start_y = parent_bone.start.y;
            parent_bone.drawn += 1;
            let to = Point {
                x: x - COS * ((y - start_y) / (SIN * direction)),
                y,
            };
            let label = if direction < 0.0 {
                "ishikawa-label up"
            } else {
                "ishikawa-label down"
            };
            (Point { x, y: start_y }, to, label)
        };
        canvas.markup.push_str(r#"<g class="ishikawa-sub-group">"#);
        canvas.line("ishikawa-sub-branch", from, to, 1.0, true);
        let label = wrap(&diagram.nodes[child].text, 15);
        let bounds = canvas.text(&label, to, class, "end", canvas.font_size);
        left = left.min(bounds.left);
        canvas.markup.push_str("</g>");
        bones.push(Bone {
            start: from,
            end: to,
            drawn: 0,
            children: children[child].len(),
        });
    }
    left
}

impl Canvas<'_> {
    fn include(&mut self, bounds: TextBox) {
        self.bounds = Some(match self.bounds {
            Some(old) => TextBox {
                left: old.left.min(bounds.left),
                right: old.right.max(bounds.right),
                top: old.top.min(bounds.top),
                bottom: old.bottom.max(bounds.bottom),
            },
            None => bounds,
        });
    }
    fn head(&mut self, label: &str, y: f64) {
        let max = (110.0 / (self.font_size * 0.6)).floor().max(6.0) as usize;
        let text = wrap(label, max);
        let dims = self.measure(&text, Point { x: 0.0, y }, "start", 14.0, true);
        let w = (dims.w() + 6.0).max(60.0);
        let h = (dims.h() * 2.0 + 40.0).max(40.0);
        let fill = self.fill_value();
        let _ = write!(
            self.markup,
            r#"<g class="ishikawa-head-group"><path class="ishikawa-head" d="M 0 {} L 0 {} Q {} {} 0 {} Z" fill="{}" stroke="{}" stroke-width="2"/>"#,
            num(y - h / 2.0),
            num(y + h / 2.0),
            num(w * 2.4),
            num(y),
            num(y - h / 2.0),
            esc(&fill),
            esc(self.line_color)
        );
        self.include(TextBox {
            left: 0.0,
            right: w * 1.2,
            top: y - h / 2.0,
            bottom: y + h / 2.0,
        });
        self.text(
            &text,
            Point {
                x: (w - dims.w()) / 2.0 + 3.0,
                y,
            },
            "ishikawa-head-label",
            "start",
            14.0,
        );
        self.markup.push_str("</g>");
    }
    fn cause_label(&mut self, label: &str, at: Point) -> TextBox {
        let bounds = self.measure(label, at, "middle", self.font_size, false);
        let fill = self.fill_value();
        let _ = write!(
            self.markup,
            r#"<g class="ishikawa-label-group"><rect class="ishikawa-label-box" x="{}" y="{}" width="{}" height="{}" fill="{}" stroke="{}" stroke-width="2"/>"#,
            num(bounds.left - 20.0),
            num(bounds.top - 2.0),
            num(bounds.w() + 40.0),
            num(bounds.h() + 4.0),
            esc(&fill),
            esc(self.line_color)
        );
        self.include(TextBox {
            left: bounds.left - 20.0,
            right: bounds.right + 20.0,
            top: bounds.top - 2.0,
            bottom: bounds.bottom + 2.0,
        });
        self.text(label, at, "ishikawa-label cause", "middle", self.font_size);
        self.markup.push_str("</g>");
        bounds
    }
    fn fill_value(&self) -> String {
        if self.sketch {
            format!("url(#{})", self.hatch)
        } else {
            self.fill.to_owned()
        }
    }
    fn line(&mut self, class: &str, from: Point, to: Point, width: f64, marker: bool) {
        let arrow = if marker {
            format!(r#" marker-start="url(#{})""#, self.marker)
        } else {
            String::new()
        };
        let _ = write!(
            self.markup,
            r#"<line class="{class}" x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}"{arrow}/>"#,
            num(from.x),
            num(from.y),
            num(to.x),
            num(to.y),
            esc(self.line_color),
            num(width)
        );
        self.include(TextBox {
            left: from.x.min(to.x),
            right: from.x.max(to.x),
            top: from.y.min(to.y),
            bottom: from.y.max(to.y),
        });
    }
    fn measure(&self, label: &str, at: Point, anchor: &str, size: f64, bold: bool) -> TextBox {
        let lines = multiline(label);
        let width = lines
            .iter()
            .map(|line| {
                if bold {
                    arial_width(line, size, FontStyle::Bold)
                } else {
                    trebuchet_width(line, size)
                }
            })
            .fold(0.0, f64::max);
        let height = size * 1.1875 + (lines.len().saturating_sub(1) as f64) * self.font_size * 1.05;
        let left = match anchor {
            "middle" => at.x - width / 2.0,
            "end" => at.x - width,
            _ => at.x,
        };
        TextBox {
            left,
            right: left + width,
            top: at.y - height / 2.0,
            bottom: at.y + height / 2.0,
        }
    }
    fn text(&mut self, label: &str, at: Point, class: &str, anchor: &str, size: f64) -> TextBox {
        let lines = multiline(label);
        let line_height = self.font_size * 1.05;
        let first_y = at.y - lines.len().saturating_sub(1) as f64 * line_height / 2.0;
        let baseline = if class.ends_with(" up") {
            "baseline"
        } else if class.ends_with(" down") {
            "hanging"
        } else {
            "middle"
        };
        let bold = class == "ishikawa-head-label";
        let weight = if bold { "600" } else { "400" };
        let _ = write!(
            self.markup,
            r#"<text class="{class}" x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="{baseline}" font-size="{}" font-weight="{weight}" fill="{}">"#,
            num(at.x),
            num(first_y),
            num(size),
            esc(self.text_color)
        );
        for (i, line) in lines.into_iter().enumerate() {
            let _ = write!(
                self.markup,
                r#"<tspan x="{}" dy="{}">{}</tspan>"#,
                num(at.x),
                num(if i == 0 { 0.0 } else { line_height }),
                esc(line)
            );
        }
        self.markup.push_str("</text>");
        let bbox = self.measure(label, at, anchor, size, bold);
        self.include(bbox);
        bbox
    }
}

fn wrap(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut lines = Vec::<String>::new();
    for word in text.split_whitespace() {
        if let Some(last) = lines
            .last_mut()
            .filter(|line| line.chars().count() + 1 + word.chars().count() <= limit)
        {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(word.into());
        }
    }
    lines.join("\n")
}

fn multiline(text: &str) -> Vec<&str> {
    split_breaks(text)
        .into_iter()
        .flat_map(|line| line.split('\n'))
        .collect()
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
