use std::{collections::BTreeMap, fmt::Write};

use crate::config::Value;
use crate::source::decode_entity_markers;
use crate::svg::{esc, num};
use crate::text::{arial_width, svg_text_height, FontStyle, SvgFont};
use crate::RenderOptions;

use super::style::Style;
use super::{Direction, Period, Timeline};
use crate::text::trebuchet_width;

type Point = (f64, f64);

const HORIZONTAL_WIDTH: f64 = 150.0;
const VERTICAL_WIDTH: f64 = 200.0;
const VERTICAL_EVENT_WIDTH: f64 = 300.0;
const VERTICAL_SECTION_WIDTH: f64 = 580.0;
const EVENT_SPACING: f64 = 10.0;

#[derive(Clone, Copy)]
enum NodeKind {
    Section,
    Task,
    Event,
}

impl NodeKind {
    fn wrapper(self) -> &'static str {
        match self {
            Self::Section => "",
            Self::Task => r#" class="taskWrapper""#,
            Self::Event => r#" class="eventWrapper" style="filter: brightness(120%);""#,
        }
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn point((x, y): Point) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x,
            y1: y,
        }
    }

    fn include(&mut self, (x, y): Point) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }

    fn width(self) -> f64 {
        self.x1 - self.x0
    }
}

struct Scene<'a> {
    style: Style<'a>,
    id: &'a str,
    content: String,
    bounds: Option<Bounds>,
    node_count: usize,
    node_padding: f64,
}

impl Scene<'_> {
    fn include(&mut self, point: Point) {
        self.bounds
            .get_or_insert_with(|| Bounds::point(point))
            .include(point);
    }

    fn bounds(&self) -> Bounds {
        self.bounds.unwrap_or_else(|| Bounds::point((0.0, 0.0)))
    }

    fn text(&self, label: &str, width: f64, measured: bool) -> Wrapped {
        let style = if !measured && self.style.bold {
            FontStyle::Bold
        } else {
            FontStyle::Regular
        };
        let trebuchet = self
            .style
            .font
            .to_ascii_lowercase()
            .contains("trebuchet ms");
        wrap(label, width, self.style.font_size, style, trebuchet)
    }

    fn virtual_height(&self, label: &str, width: f64) -> f64 {
        self.text(label, width, true).height + self.padding_height()
    }

    fn padding_height(&self) -> f64 {
        self.style.layout_font_size * 0.55 + self.node_padding
    }

    fn block(
        &mut self,
        kind: NodeKind,
        label: &str,
        color_index: usize,
        (x, y): Point,
        wrap_width: f64,
        min_height: f64,
    ) -> f64 {
        let width = wrap_width + 2.0 * self.node_padding;
        let label = self.text(label, wrap_width, false);
        let height = (label.height + self.padding_height()).max(min_height);
        let slot = color_index % self.style.section_count;
        let class = slot as i32 - 1;
        let colors = self.style.colors(slot);
        let id = self.id;
        let count = self.node_count;
        self.node_count += 1;
        let look = if self.style.neo {
            r#" data-look="neo""#
        } else {
            ""
        };
        let shadow = if self.style.neo && self.style.redux {
            format!(r#" filter="url(#{id}-drop-shadow)""#)
        } else {
            String::new()
        };
        let path = if self.style.redux {
            format!(
                "M0 {} V0 H{} V{} H0 Z",
                num(height - 5.0),
                num(width),
                num(height)
            )
        } else {
            format!(
                "M0 {} v{} q0,-5,5,-5 h{} q5,0,5,5 v{} H0 Z",
                num(height - 5.0),
                num(10.0 - height),
                num(width - 10.0),
                num(height - 5.0)
            )
        };
        let stroke = if self.style.gradient.is_some() {
            format!("url(#{id}-gradient)")
        } else {
            colors.stroke.to_string()
        };
        let stroke_width = if self.style.gradient.is_some() {
            2.0
        } else {
            self.style.stroke_width
        };
        let _ = write!(
            self.content,
            r#"<g{} transform="translate({}, {})"><g class="timeline-node section-{class}"{look}><g><path id="{id}-node-{count}" class="node-bkg node-undefined" d="{path}" fill="{}" stroke="{stroke}" stroke-width="{}"{shadow}/>"#,
            kind.wrapper(),
            num(x),
            num(y),
            colors.fill,
            num(stroke_width)
        );
        if !self.style.redux {
            let (underline, thickness) = if self.style.gradient.is_some() {
                (stroke.as_str(), 2)
            } else {
                (colors.underline, 3)
            };
            let _ = write!(
                self.content,
                r#"<line class="node-line-{class}" x1="0" y1="{}" x2="{}" y2="{}" stroke="{underline}" stroke-width="{thickness}"/>"#,
                num(height),
                num(width),
                num(height)
            );
        }
        let text_y = if self.style.redux {
            if matches!(kind, NodeKind::Event) && self.node_padding == 20.0 {
                self.node_padding / 2.0 + 3.0
            } else {
                self.node_padding
            }
        } else {
            self.node_padding / 2.0
        };
        let text_weight = if self.style.bold { "600" } else { "400" };
        let center = width / 2.0;
        let _ = write!(
            self.content,
            r#"</g><g transform="translate({}, {})"><text dy="1em" alignment-baseline="middle" dominant-baseline="middle" text-anchor="middle" fill="{}" font-weight="{text_weight}">"#,
            num(center),
            num(text_y),
            colors.text
        );
        for (index, line) in label.lines.iter().enumerate() {
            let dy = if index == 0 { "1em" } else { "1.1em" };
            let _ = write!(
                self.content,
                r#"<tspan x="0" dy="{dy}">{}</tspan>"#,
                esc(&decode_entity_markers(line))
            );
        }
        self.content.push_str("</text></g></g></g>");
        self.include((x.min(x + center - label.width / 2.0), y));
        self.include(((x + width).max(x + center + label.width / 2.0), y + height));
        height
    }

    fn line(&mut self, a: Point, b: Point, dashed: bool) {
        let dash = if dashed {
            r#" stroke-dasharray="5,5""#
        } else {
            ""
        };
        let width = if self.style.redux {
            self.style.stroke_width
        } else if dashed {
            2.0
        } else {
            4.0
        };
        let _ = write!(
            self.content,
            r#"<g class="lineWrapper"><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" marker-end="url(#{}-arrowhead)"{dash}/></g>"#,
            num(a.0),
            num(a.1),
            num(b.0),
            num(b.1),
            self.style.line_color(),
            num(width),
            self.id
        );
        self.include(a);
        self.include(b);
    }

    fn title(&mut self, title: &str, x: f64) {
        let title = decode_entity_markers(title);
        let _ = write!(
            self.content,
            r#"<text x="{}" y="20" font-size="4ex" font-weight="bold" fill="{}">{}</text>"#,
            num(x),
            self.style.title_color,
            esc(&title)
        );
        let font_size = self.style.font_size * 2.1;
        let width = arial_width(&collapsed(&title), font_size, FontStyle::Bold);
        let ascent = if self.style.font_size == 14.0 {
            26.0
        } else {
            (font_size * 0.92).round()
        };
        self.include((x, 20.0 - ascent));
        self.include((x + width, 20.0 + (font_size * 0.2).round()));
    }
}

struct Wrapped {
    lines: Vec<String>,
    width: f64,
    height: f64,
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wrap(mut text: &str, width: f64, size: f64, style: FontStyle, trebuchet: bool) -> Wrapped {
    let measure = |line: &str| {
        let line = collapsed(line);
        if trebuchet {
            trebuchet_width(&line, size)
        } else {
            arial_width(&line, size, style)
        }
    };
    let mut lines = Vec::new();
    let mut line = String::new();
    while !text.is_empty() {
        if let Some(rest) = text.strip_prefix("<br>") {
            lines.push(line.trim().to_owned());
            line.clear();
            text = rest;
            continue;
        }
        let leading_space = text.starts_with(char::is_whitespace);
        let end = text
            .char_indices()
            .find(|(offset, c)| {
                c.is_whitespace() != leading_space || text[*offset..].starts_with("<br>")
            })
            .map_or(text.len(), |(offset, _)| offset);
        let (token, rest) = text.split_at(end);
        let old = line.len();
        if old > 0 {
            line.push(' ');
        }
        line.push_str(token);
        if measure(&line) > width {
            lines.push(line[..old].trim().to_owned());
            line.clear();
            line.push_str(token);
        }
        text = rest;
    }
    lines.push(line.trim().to_owned());
    let longest = lines.iter().map(|text| measure(text)).fold(0.0, f64::max);
    let height = lines
        .iter()
        .position(|line| !line.is_empty())
        .zip(lines.iter().rposition(|line| !line.is_empty()))
        .map_or(0.0, |(first, last)| {
            let text_height = if trebuchet {
                (size * 19.0 / 16.0).round()
            } else {
                svg_text_height(&lines[first], size, SvgFont::Arial)
            };
            (last - first) as f64 * size * 1.1 + text_height
        });
    Wrapped {
        lines,
        width: longest,
        height,
    }
}

type Groups<'a> = Vec<(Option<&'a str>, Vec<&'a Period>)>;

fn groups(timeline: &Timeline) -> Groups<'_> {
    if timeline.sections.is_empty() {
        return vec![(None, timeline.periods.iter().collect())];
    }
    let mut periods: BTreeMap<&str, Vec<&Period>> = BTreeMap::new();
    for period in &timeline.periods {
        if let Some(section) = period.section.as_deref() {
            periods.entry(section).or_default().push(period);
        }
    }
    timeline
        .sections
        .iter()
        .map(|name| {
            (
                Some(name.as_str()),
                periods.get(name.as_str()).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

fn max_event_height(scene: &Scene<'_>, timeline: &Timeline, width: f64) -> f64 {
    timeline
        .periods
        .iter()
        .map(|period| {
            period
                .events
                .iter()
                .map(|event| scene.virtual_height(event, width))
                .sum::<f64>()
                + EVENT_SPACING * period.events.len().saturating_sub(1) as f64
        })
        .fold(0.0, f64::max)
}

fn horizontal(scene: &mut Scene<'_>, timeline: &Timeline, margin: f64, multicolor: bool) {
    let mut x = 50.0 + margin;
    let sections = !timeline.sections.is_empty();
    let section_height = timeline
        .sections
        .iter()
        .map(|section| scene.virtual_height(section, HORIZONTAL_WIDTH) + 20.0)
        .fold(0.0, f64::max);
    // Mermaid's sizing pass measures the task object before the visible task label.
    let task_height = if timeline.periods.is_empty() {
        0.0
    } else {
        scene.virtual_height("[object Object]", HORIZONTAL_WIDTH) + 20.0
    };
    let max_events = max_event_height(scene, timeline, HORIZONTAL_WIDTH);
    let depth = if sections {
        section_height + task_height + 150.0
    } else {
        task_height + 100.0
    };
    for (group_index, (section, periods)) in groups(timeline).into_iter().enumerate() {
        let task_y = if let Some(section) = section {
            let width = periods.len().max(1) as f64 * 200.0 - 50.0;
            scene.block(
                NodeKind::Section,
                section,
                group_index,
                (x, 50.0),
                width,
                section_height,
            );
            100.0 + section_height
        } else {
            50.0
        };
        let empty = periods.is_empty();
        let mut row_height = task_height;
        for (period_index, period) in periods.into_iter().enumerate() {
            let color = if sections || !multicolor {
                group_index
            } else {
                period_index
            };
            row_height = scene.block(
                NodeKind::Task,
                &period.label,
                color,
                (x, task_y),
                HORIZONTAL_WIDTH,
                row_height,
            );
            scene.line(
                (x + 95.0, task_y + row_height),
                (x + 95.0, task_y + row_height + max_events + 200.0),
                true,
            );
            let mut event_y = task_y + 200.0;
            for event in &period.events {
                event_y += scene.block(
                    NodeKind::Event,
                    event,
                    color,
                    (x, event_y),
                    HORIZONTAL_WIDTH,
                    50.0,
                ) + EVENT_SPACING;
            }
            x += 200.0;
        }
        if empty {
            x += 200.0;
        }
    }
    let b = scene.bounds();
    if let Some(title) = timeline.title.as_deref().filter(|s| !s.is_empty()) {
        let x = if scene.style.neo {
            b.x0 * 2.0 + margin
        } else {
            b.width() / 2.0 - margin
        };
        scene.title(title, x);
    }
    scene.line((margin, depth), (b.width() + 3.0 * margin, depth), false);
}

fn vertical(scene: &mut Scene<'_>, timeline: &Timeline, margin: f64, multicolor: bool) -> String {
    let x = 50.0 + margin;
    let axis_x = x + 230.0;
    let event_x = axis_x + 50.0;
    let mut y = 50.0;
    let sections = !timeline.sections.is_empty();
    let section_height = timeline
        .sections
        .iter()
        .map(|section| scene.virtual_height(section, VERTICAL_SECTION_WIDTH))
        .fold(0.0, f64::max);
    let task_height = if timeline.periods.is_empty() {
        0.0
    } else {
        scene.virtual_height("[object Object]", VERTICAL_WIDTH)
    };
    let spacing = task_height.max(max_event_height(scene, timeline, VERTICAL_EVENT_WIDTH)) + 30.0;
    for (group_index, (section, periods)) in groups(timeline).into_iter().enumerate() {
        let mut task_height = task_height;
        let next_section_y = section.map(|section| {
            let h = scene.block(
                NodeKind::Section,
                section,
                group_index,
                (x, y),
                VERTICAL_SECTION_WIDTH,
                section_height,
            );
            y += h + 20.0;
            y + spacing * periods.len().max(1) as f64 - if periods.is_empty() { 0.0 } else { 60.0 }
        });
        for (period_index, period) in periods.into_iter().enumerate() {
            let color = if sections || !multicolor {
                group_index
            } else {
                period_index
            };
            task_height = scene.block(
                NodeKind::Task,
                &period.label,
                color,
                (x, y),
                VERTICAL_WIDTH,
                task_height,
            );
            let mut event_y = y;
            for event in &period.events {
                let h = scene.block(
                    NodeKind::Event,
                    event,
                    color,
                    (event_x, event_y),
                    VERTICAL_EVENT_WIDTH,
                    0.0,
                );
                let middle = event_y + h / 2.0;
                scene.line((axis_x, middle), (event_x, middle), true);
                event_y += h + EVENT_SPACING;
            }
            y += spacing;
        }
        if let Some(next_y) = next_section_y {
            y = next_y;
        }
    }
    if let Some(title) = timeline.title.as_deref().filter(|s| !s.is_empty()) {
        scene.title(title, scene.bounds().width() / 2.0 - margin);
    }
    let offset = scene.style.layout_font_size;
    let before = scene.content.len();
    scene.line(
        (axis_x, 50.0 - offset * 2.0),
        (axis_x, scene.bounds().y1 + offset * 0.5 + 20.0),
        false,
    );
    scene.content.split_off(before)
}

/// Renders the chronology to a standalone SVG.
pub fn render(timeline: &Timeline, options: &RenderOptions) -> String {
    let lookup = |key| timeline.config.lookup("timeline", key);
    let dimension = |key, default| {
        lookup(key)
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=1_000_000.0).contains(n))
            .unwrap_or(default)
    };
    let id = esc(&options.id_prefix);
    let top_down = timeline.direction == Direction::TopDown;
    let mut scene = Scene {
        id: &id,
        style: Style::new(&timeline.config),
        content: String::new(),
        bounds: None,
        node_count: 0,
        node_padding: if top_down { 5.0 } else { 20.0 },
    };
    let margin = dimension("leftMargin", 150.0);
    let padding = dimension("padding", 50.0);
    let multicolor = !lookup("disableMulticolor")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let axis = if top_down {
        vertical(&mut scene, timeline, margin, multicolor)
    } else {
        horizontal(&mut scene, timeline, margin, multicolor);
        String::new()
    };
    let bounds = scene.bounds();
    let width = bounds.width() + 2.0 * padding;
    let height = bounds.y1 - bounds.y0 + 2.0 * padding;
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" role="graphics-document document" aria-roledescription="timeline" viewBox="{} {} {} {}" font-family="{}" font-size="{}px""#,
        num(bounds.x0 - padding),
        num(bounds.y0 - padding),
        num(width),
        num(height),
        esc(scene.style.font),
        num(scene.style.font_size)
    );
    if lookup("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        let _ = write!(svg, r#" width="100%" style="max-width: {}px;""#, num(width));
    } else {
        let _ = write!(svg, r#" width="{}" height="{}""#, num(width), num(height));
    }
    let acc_title = timeline.acc_title.as_deref().filter(|s| !s.is_empty());
    let acc_descr = timeline.acc_descr.as_deref().filter(|s| !s.is_empty());
    if acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    if acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(title) = acc_title {
        let _ = write!(
            svg,
            r#"<title id="chart-title-{id}">{}</title>"#,
            esc(&decode_entity_markers(title))
        );
    }
    if let Some(desc) = acc_descr {
        let _ = write!(
            svg,
            r#"<desc id="chart-desc-{id}">{}</desc>"#,
            esc(&decode_entity_markers(desc))
        );
    }
    svg.push_str(&axis);
    let _ = write!(
        svg,
        r#"<g></g><g></g><defs><marker id="{id}-arrowhead" refX="5" refY="2" markerWidth="6" markerHeight="4" orient="auto"><path d="M 0,0 V 4 L6,2 Z" fill="{}"/></marker>"#,
        scene.style.title_color
    );
    if let Some([start, stop]) = scene.style.gradient {
        let _ = write!(
            svg,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{start}" stop-opacity="1"/><stop offset="100%" stop-color="{stop}" stop-opacity="1"/></linearGradient>"#
        );
    }
    if scene.style.neo && scene.style.redux {
        let dark = timeline
            .config
            .theme
            .as_deref()
            .is_some_and(|theme| theme.contains("dark"));
        let (color, opacity) = if dark {
            ("#fff", "0.2")
        } else {
            ("#000", "0.06")
        };
        let _ = write!(
            svg,
            r#"<filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="{opacity}" flood-color="{color}"/></filter>"#
        );
    }
    svg.push_str("</defs>");
    svg.push_str(&scene.content);
    svg.push_str("</svg>");
    svg
}
