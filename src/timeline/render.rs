//! Timeline rendering, after Mermaid 12.3's `timelineRenderer.ts` (left to
//! right), `timelineRendererVertical.ts` (`timeline TD`), `svgDraw.js` and
//! `styles.js`.
//!
//! Mermaid sizes nodes and the view box with `getBBox()`; the boxes are
//! reproduced here for Arial (Liberation Sans), the font Chromium falls back
//! to, with the float32 precision Chromium reports them in.

use super::style::diagram_styles;
use super::{Direction, Timeline};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::theme::Theme;
use crate::RenderOptions;

/// SVG white space handling: runs collapse to one space, the ends go.
fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut ws = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            ws = true;
        } else {
            if ws && !out.is_empty() {
                out.push(' ');
            }
            ws = false;
            out.push(c);
        }
    }
    out
}

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `text.split(/(\s+|<br>)/)`, separators included.
fn split_words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut last = 0;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let len = if rest.starts_with(js_space) {
            rest.find(|c| !js_space(c)).unwrap_or(rest.len())
        } else if rest.starts_with("<br>") {
            4
        } else {
            0
        };
        if len > 0 {
            out.push(&text[last..i]);
            out.push(&rest[..len]);
            i += len;
            last = i;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(&text[last..]);
    out
}

/// Text measurement in the diagram's CSS font size.
#[derive(Clone, Copy)]
struct Font {
    size: f64,
    style: FontStyle,
}

impl Font {
    /// `getComputedTextLength()`.
    fn length(self, s: &str) -> f64 {
        layout_units(arial_width(&collapse(s), self.size, self.style))
    }

    /// `(shift, ascent, descent)` of a line set with
    /// `dominant-baseline: middle`: the baseline offset and the box above and
    /// below it, as Chromium reports them.
    fn metrics(self) -> (f64, f64, f64) {
        use crate::font_metrics_svg as m;
        let s = self.size / 2048.0;
        if self.size == 16.0 {
            (4.21875, 14.0, 3.015625)
        } else if self.size == 14.0 {
            (3.703125, 13.0, 3.0)
        } else {
            (
                (1082.0 * s / 2.0 * 64.0).round() / 64.0,
                (m::ARIAL_ASCENT * s).round(),
                (m::ARIAL_DESCENT * s).round(),
            )
        }
    }

    /// Glyph ink above and below the baseline, rounded out to pixels.
    fn ink(self, line: &str) -> (f64, f64) {
        use crate::font_metrics_svg as m;
        let s = self.size / 2048.0;
        let (mut up, mut down) = (0.0_f64, 0.0_f64);
        for c in line.chars() {
            if let Some(&(y0, y1)) = (c as u32)
                .checked_sub(32)
                .and_then(|i| m::ARIAL_EXTENT.get(i as usize))
            {
                if y0 != 0 || y1 != 0 {
                    up = up.max((f64::from(y1) * s).ceil());
                    down = down.max((-f64::from(y0) * s).ceil());
                }
            }
        }
        (up, down)
    }
}

/// Mermaid's `wrap(text, width)`: the texts of the `<tspan>`s.
fn wrap(text: &str, width: f64, font: Font) -> Vec<String> {
    let mut tspans = vec![String::new()];
    let mut line: Vec<&str> = Vec::new();
    let join = |line: &[&str]| line.join(" ").trim_matches(js_space).to_string();
    for word in split_words(text) {
        line.push(word);
        let cur = join(&line);
        if font.length(&cur) > width || word == "<br>" {
            line.pop();
            *tspans.last_mut().unwrap() = join(&line);
            line = vec![if word == "<br>" { "" } else { word }];
            tspans.push(word.to_string());
        } else {
            *tspans.last_mut().unwrap() = cur;
        }
    }
    tspans
}

/// A box in user space.
#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn union(a: Option<Rect>, b: Rect) -> Option<Rect> {
        Some(match a {
            None => b,
            Some(a) => Rect {
                x0: a.x0.min(b.x0),
                y0: a.y0.min(b.y0),
                x1: a.x1.max(b.x1),
                y1: a.y1.max(b.y1),
            },
        })
    }
}

/// A `getBBox()` rectangle: single precision, united and translated the way
/// Chromium's `gfx::RectF` does it.
#[derive(Clone, Copy, Debug)]
struct BBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl BBox {
    fn edges(x0: f64, y0: f64, x1: f64, y1: f64) -> BBox {
        BBox {
            x: x0 as f32,
            y: y0 as f32,
            w: (x1 - x0) as f32,
            h: (y1 - y0) as f32,
        }
    }

    fn translate(self, dx: f64, dy: f64) -> BBox {
        BBox {
            x: self.x + dx as f32,
            y: self.y + dy as f32,
            ..self
        }
    }

    fn union(a: Option<BBox>, b: BBox) -> BBox {
        let Some(a) = a else { return b };
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let r = (a.x + a.w).max(b.x + b.w);
        let bottom = (a.y + a.h).max(b.y + b.h);
        BBox {
            x,
            y,
            w: r - x,
            h: bottom - y,
        }
    }
}

/// The bounding box of the wrapped `<text>`, in its own coordinates.
/// Chromium lays the lines out in single precision.
fn text_box(tspans: &[String], font: Font) -> Option<Rect> {
    let (shift, asc, desc) = font.metrics();
    let size = font.size as f32;
    let dy = 1.1_f32 * size;
    let mut baseline: Option<f32> = None;
    let mut first: Option<f32> = None;
    let mut out: Option<Rect> = None;
    for (i, t) in tspans.iter().enumerate() {
        let line = collapse(t);
        if line.is_empty() {
            continue;
        }
        let b = match baseline {
            None if i == 0 => size,
            None => dy,
            Some(b) => b + dy,
        };
        baseline = Some(b);
        let (up, down) = font.ink(&line);
        let top = (b - asc.max(up) as f32) + shift as f32;
        let bottom = (b + desc.max(down) as f32) + shift as f32;
        first.get_or_insert(top);
        let half = font.length(&line) / 2.0;
        let w = layout_units(arial_width(&line, font.size, font.style));
        out = Rect::union(
            out,
            Rect {
                x0: -half,
                y0: f64::from(top),
                x1: -half + w.max(crate::text::arial_bbox_width(&line, font.size)),
                y1: f64::from(bottom),
            },
        );
    }
    out
}

/// The height of a text box, as `getBBox()` reports it.
fn box_height(r: Option<Rect>) -> f64 {
    r.map_or(0.0, |r| f64::from(r.y1 as f32 - r.y0 as f32))
}

struct Node<'a> {
    descr: &'a str,
    width: f64,
    padding: f64,
    max_height: f64,
}

struct Ctx<'a> {
    dom: Dom,
    svg_id: &'a str,
    theme_name: String,
    look: String,
    /// `THEME_COLOR_LIMIT ?? 12`.
    max_sections: f64,
    /// `conf.fontSize`.
    conf_font_size: f64,
    font: Font,
    defs: NodeId,
    node_count: usize,
    has_shadow: bool,
    /// Everything drawn so far, for `getBBox()`.
    bounds: Option<BBox>,
}

impl Ctx<'_> {
    fn redux(&self) -> bool {
        self.theme_name.contains("redux")
    }

    fn add(&mut self, b: BBox) {
        self.bounds = Some(BBox::union(self.bounds, b));
    }

    /// `getVirtualNodeHeight`.
    fn virtual_height(&self, node: &Node) -> f64 {
        let lines = wrap(node.descr, node.width, self.font);
        let h = box_height(text_box(&lines, self.font));
        h + self.conf_font_size * 1.1 * 0.5 + node.padding
    }

    /// `drawNode`: appends the node to `parent` at `(x, y)` (the parent's
    /// translation) and returns its height and width.
    #[allow(clippy::too_many_arguments)]
    fn draw_node(
        &mut self,
        parent: NodeId,
        node: &Node,
        full_section: f64,
        diagram_id: &str,
        is_event: bool,
        x: f64,
        y: f64,
    ) -> (f64, f64) {
        let redux = self.redux();
        let section = (full_section % self.max_sections) - 1.0;
        let dom = &mut self.dom;
        let node_elem = dom.append(parent, "g");
        dom.attr(
            node_elem,
            "class",
            format!("timeline-node section-{}", js_num(section)),
        );
        let bkg = dom.append(node_elem, "g");
        let text_g = dom.append(node_elem, "g");
        let text = dom.append(text_g, "text");
        dom.attr(text, "dy", "1em")
            .attr(text, "alignment-baseline", "middle")
            .attr(text, "dominant-baseline", "middle")
            .attr(text, "text-anchor", "middle");
        // The drawn text takes the section's `font-weight` (600 in redux
        // themes, which Liberation Sans renders bold).
        let font = Font {
            style: if redux {
                FontStyle::Bold
            } else {
                FontStyle::Regular
            },
            ..self.font
        };
        let lines = wrap(node.descr, node.width, font);
        for (i, l) in lines.iter().enumerate() {
            let t = dom.append(text, "tspan");
            dom.attr(t, "x", "0")
                .attr(t, "dy", if i == 0 { "1em" } else { "1.1em" });
            dom.text(t, l.clone());
        }
        let tbox = text_box(&lines, font);
        let bh = box_height(tbox);
        let height = (bh + self.conf_font_size * 1.1 * 0.5 + node.padding).max(node.max_height);
        let width = node.width + 2.0 * node.padding;
        let (tx, ty) = if redux {
            (
                width / 2.0,
                if is_event {
                    node.padding / 2.0 + 3.0
                } else {
                    node.padding
                },
            )
        } else {
            (width / 2.0, node.padding / 2.0)
        };
        dom.attr(
            text_g,
            "transform",
            format!("translate({}, {})", js_num(tx), js_num(ty)),
        );

        // defaultBkg
        let rd = 5.0;
        let d = if !redux {
            let r = 5.0;
            format!(
                "M0 {} v{} q0,-{r},{r},-{r} h{} q{r},0,{r},{r} v{} H0 Z",
                js_num(height - rd),
                js_num(-height + 2.0 * rd),
                js_num(width - 2.0 * rd),
                js_num(height - rd),
            )
        } else {
            format!(
                "M0 {} v{} h{} v{} H0 Z",
                js_num(height - rd),
                js_num(-(height - rd)),
                js_num(width),
                js_num(height)
            )
        };
        let path = dom.append(bkg, "path");
        dom.attr(path, "id", format!("{diagram_id}-node-{}", self.node_count))
            .attr(path, "class", "node-bkg node-undefined")
            .attr(path, "d", d);
        self.node_count += 1;
        if !redux {
            let line = dom.append(bkg, "line");
            dom.attr(line, "class", format!("node-line-{}", js_num(section)))
                .attr(line, "x1", "0")
                .attr(line, "y1", js_num(height))
                .attr(line, "x2", js_num(width))
                .attr(line, "y2", js_num(height));
        }
        if self.look == "neo" {
            dom.attr(node_elem, "data-look", "neo");
            if redux && !self.has_shadow {
                self.has_shadow = true;
                let dark = self.theme_name.contains("dark");
                let f = dom.append(self.defs, "filter");
                dom.attr(f, "id", format!("{}-drop-shadow", self.svg_id))
                    .attr(f, "height", "130%")
                    .attr(f, "width", "130%");
                let s = dom.append(f, "feDropShadow");
                dom.attr(s, "dx", "4")
                    .attr(s, "dy", "4")
                    .attr(s, "stdDeviation", "0")
                    .attr(s, "flood-opacity", if dark { "0.2" } else { "0.06" })
                    .attr(s, "flood-color", if dark { "#FFFFFF" } else { "#000000" });
            }
        }
        // The path's box, from the points Skia parses (single precision).
        let f = |v: f64| v as f32;
        let (right, bottom) = if redux {
            (f(width), f(height))
        } else {
            let start = f(height - rd);
            (
                (5.0 + f(width - 2.0 * rd)) + 5.0,
                start.max(5.0 + f(height - rd)),
            )
        };
        let mut b = BBox {
            x: 0.0,
            y: 0.0,
            w: right,
            h: bottom,
        };
        if !redux {
            b = BBox::union(Some(b), BBox::edges(0.0, height, width, height));
        }
        if let Some(r) = tbox {
            let t = BBox::edges(r.x0, r.y0, r.x1, r.y1).translate(tx, ty);
            b = BBox::union(Some(b), t);
        }
        self.add(b.translate(x, y));
        (height, width)
    }

    /// A `<g class="lineWrapper">` with a `<line>`.
    #[allow(clippy::too_many_arguments)]
    fn line(
        &mut self,
        wrapper: NodeId,
        (x1, y1, x2, y2): (f64, f64, f64, f64),
        width: &str,
        marker: &str,
        dashed: bool,
    ) {
        let dom = &mut self.dom;
        let l = dom.append(wrapper, "line");
        dom.attr(l, "x1", js_num(x1))
            .attr(l, "y1", js_num(y1))
            .attr(l, "x2", js_num(x2))
            .attr(l, "y2", js_num(y2))
            .attr(l, "stroke-width", width.to_string())
            .attr(l, "stroke", "black")
            .attr(l, "marker-end", marker.to_string());
        if dashed {
            dom.attr(l, "stroke-dasharray", "5,5");
        }
        self.add(BBox::edges(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)));
    }

    fn wrapper(&mut self, class: Option<&'static str>) -> NodeId {
        let g = self.dom.append(Dom::ROOT, "g");
        if let Some(c) = class {
            self.dom.attr(g, "class", c);
        }
        g
    }

    fn translate(&mut self, g: NodeId, x: f64, y: f64) {
        self.dom.attr(
            g,
            "transform",
            format!("translate({}, {})", js_num(x), js_num(y)),
        );
    }

    /// `getBBox()` of the whole SVG.
    /// `getBBox()` of the whole SVG: `(x, y, width, height)`.
    fn bbox(&self) -> (f64, f64, f64, f64) {
        let b = self.bounds.unwrap_or(BBox {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
        (
            f64::from(b.x),
            f64::from(b.y),
            f64::from(b.w),
            f64::from(b.h),
        )
    }

    /// Appends the title and adds its box.
    fn title(&mut self, title: &str, x: f64) {
        let t = self.dom.append(Dom::ROOT, "text");
        self.dom.text(t, title.to_string());
        self.dom
            .attr(t, "x", js_num(x))
            .attr(t, "font-size", "4ex")
            .attr(t, "font-weight", "bold")
            .attr(t, "y", "20");
        use crate::font_metrics_svg as m;
        // 4ex of the inherited font: Liberation Sans' x-height is 1082 units.
        let size = 4.0 * self.font.size * 1082.0 / 2048.0;
        let w = layout_units(arial_width(&collapse(title), size, FontStyle::Bold));
        let s = size / 2048.0;
        if !collapse(title).is_empty() {
            self.add(BBox::edges(
                x,
                20.0 - (m::ARIAL_ASCENT * s).round(),
                x + w,
                20.0 + (m::ARIAL_DESCENT * s).round(),
            ));
        }
    }
}

/// Renders a timeline to SVG, as Mermaid 12.3 does.
pub fn render(t: &Timeline, options: &RenderOptions) -> String {
    let config = &t.config;
    let raw = config.raw.as_ref();
    let setting = |key: &str| raw.and_then(|r| r.path(&format!("timeline.{key}")));
    let left_margin = setting("leftMargin")
        .and_then(Value::as_f64)
        .unwrap_or(150.0);
    let padding = setting("padding").and_then(Value::as_f64).unwrap_or(50.0);
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let multicolor = !setting("disableMulticolor")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let conf_font_size = raw
        .and_then(|r| r.get("fontSize"))
        .and_then(Value::as_f64)
        .unwrap_or(16.0);

    let theme = Theme::resolve(config, "timeline");
    let look = config.look.clone().unwrap_or_else(|| "classic".into());
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: &look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &diagram_styles(&style_options),
        &user_styles(config),
    );
    let css_size = theme
        .s("fontSize")
        .trim_end_matches("px")
        .trim()
        .parse::<f64>()
        .unwrap_or(16.0);
    let limit = theme.get("THEME_COLOR_LIMIT");
    let max_sections = if limit.is_nullish() {
        12.0
    } else {
        limit.to_num()
    };

    let mut dom = doc::root(id);
    dom.append(Dom::ROOT, "g");
    let vertical = t.direction == Direction::TopDown;
    // initGraphics
    let defs = dom.append(Dom::ROOT, "defs");
    let marker = dom.append(defs, "marker");
    let marker_owner = if vertical { "undefined" } else { id };
    dom.attr(marker, "id", format!("{marker_owner}-arrowhead"))
        .attr(marker, "refX", "5")
        .attr(marker, "refY", "2")
        .attr(marker, "markerWidth", "6")
        .attr(marker, "markerHeight", "4")
        .attr(marker, "orient", "auto");
    let p = dom.append(marker, "path");
    dom.attr(p, "d", "M 0,0 V 4 L6,2 Z");

    let mut cx = Ctx {
        dom,
        svg_id: id,
        theme_name: theme.name.clone(),
        look: look.clone(),
        max_sections,
        conf_font_size,
        font: Font {
            size: css_size,
            style: FontStyle::Regular,
        },
        defs,
        node_count: 0,
        has_shadow: false,
        bounds: None,
    };
    let title = t.title.as_deref().filter(|s| !s.is_empty());

    let tasks: Vec<Task> = t
        .periods
        .iter()
        .map(|p| Task {
            task: &p.label,
            section: p.section.as_deref().unwrap_or(""),
            events: p.events.iter().map(String::as_str).collect(),
        })
        .collect();

    let mut lowered_markup = String::new();
    if vertical {
        lowered_markup = draw_vertical(
            &mut cx,
            &tasks,
            &t.sections,
            title,
            left_margin,
            multicolor,
            conf_font_size,
        );
    } else {
        draw_horizontal(&mut cx, &tasks, &t.sections, title, left_margin, multicolor);
        if look == "neo" && theme.get("useGradient").truthy() && theme.name != "neutral" {
            let dom = &mut cx.dom;
            let g = dom.append(defs, "linearGradient");
            dom.attr(g, "id", format!("{id}-gradient"))
                .attr(g, "gradientUnits", "objectBoundingBox")
                .attr(g, "x1", "0%")
                .attr(g, "y1", "0%")
                .attr(g, "x2", "100%")
                .attr(g, "y2", "0%");
            for (offset, color) in [("0%", "gradientStart"), ("100%", "gradientStop")] {
                let s = dom.append(g, "stop");
                dom.attr(s, "offset", offset)
                    .attr(s, "stop-color", theme.s(color))
                    .attr(s, "stop-opacity", "1");
            }
        }
    }

    // setupGraphViewbox
    let (bx, by, bw, bh) = cx.bbox();
    let mut dom = cx.dom;
    let width = bw + padding * 2.0;
    let height = bh + padding * 2.0;
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(bx - padding),
            js_num(by - padding),
            js_num(bw + 2.0 * padding),
            js_num(bh + 2.0 * padding)
        ),
    );
    let svg = doc::finish(
        dom, id, "timeline",
        // The timeline database only exposes them through `getCommonDb()`,
        // which Mermaid's accessibility pass does not look at.
        None, None, css,
    );
    if lowered_markup.is_empty() {
        return svg;
    }
    // `lineWrapper.lower()` moved the axis before everything Mermaid had
    // inserted by then: the stylesheet, but not the accessibility elements.
    match svg.find("<style>") {
        Some(i) => format!("{}{}{}", &svg[..i], lowered_markup, &svg[i..]),
        None => svg,
    }
}

struct Task<'a> {
    task: &'a str,
    section: &'a str,
    events: Vec<&'a str>,
}

fn draw_horizontal(
    cx: &mut Ctx,
    tasks: &[Task],
    sections: &[String],
    title: Option<&str>,
    left_margin: f64,
    multicolor: bool,
) {
    let mut max_section_height: f64 = 0.0;
    let mut max_task_height: f64 = 0.0;
    let mut master_x = 50.0 + left_margin;
    let section_begin_y = 50.0;
    let mut master_y = 50.0;

    for s in sections {
        let h = cx.virtual_height(&Node {
            descr: s,
            width: 150.0,
            padding: 20.0,
            max_height: max_section_height,
        });
        max_section_height = max_section_height.max(h + 20.0);
    }
    let mut max_event_line_length: f64 = 0.0;
    for task in tasks {
        // Mermaid measures the task object itself here.
        let h = cx.virtual_height(&Node {
            descr: "[object Object]",
            width: 150.0,
            padding: 20.0,
            max_height: max_task_height,
        });
        max_task_height = max_task_height.max(h + 20.0);
        let mut len = 0.0;
        for e in &task.events {
            len += cx.virtual_height(&Node {
                descr: e,
                width: 150.0,
                padding: 20.0,
                max_height: 50.0,
            });
        }
        if !task.events.is_empty() {
            len += (task.events.len() as f64 - 1.0) * 10.0;
        }
        max_event_line_length = max_event_line_length.max(len);
    }

    let has_sections = !sections.is_empty();
    if has_sections {
        for (number, section) in sections.iter().enumerate() {
            let number = number as f64;
            let for_section: Vec<&Task> = tasks.iter().filter(|t| t.section == section).collect();
            let n = (for_section.len() as f64).max(1.0);
            let wrapper = cx.wrapper(None);
            let id = cx.svg_id;
            cx.draw_node(
                wrapper,
                &Node {
                    descr: section,
                    width: 200.0 * n - 50.0,
                    padding: 20.0,
                    max_height: max_section_height,
                },
                number,
                id,
                false,
                master_x,
                section_begin_y,
            );
            cx.translate(wrapper, master_x, section_begin_y);
            master_y += max_section_height + 50.0;
            if !for_section.is_empty() {
                draw_tasks_h(
                    cx,
                    &for_section,
                    number,
                    master_x,
                    master_y,
                    max_task_height,
                    max_event_line_length,
                    false,
                    multicolor,
                );
            }
            master_x += 200.0 * n;
            master_y = section_begin_y;
        }
    } else {
        let all: Vec<&Task> = tasks.iter().collect();
        draw_tasks_h(
            cx,
            &all,
            0.0,
            master_x,
            master_y,
            max_task_height,
            max_event_line_length,
            true,
            multicolor,
        );
    }

    let (bx, _, bw, _) = cx.bbox();
    if let Some(title) = title {
        let x = if cx.look == "neo" {
            bx * 2.0 + left_margin
        } else {
            bw / 2.0 - left_margin
        };
        cx.title(title, x);
    }
    let depth_y = if has_sections {
        max_section_height + max_task_height + 150.0
    } else {
        max_task_height + 100.0
    };
    let wrapper = cx.wrapper(Some("lineWrapper"));
    let marker = format!("url(#{}-arrowhead)", cx.svg_id);
    cx.line(
        wrapper,
        (left_margin, depth_y, bw + 3.0 * left_margin, depth_y),
        "4",
        &marker,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_tasks_h(
    cx: &mut Ctx,
    tasks: &[&Task],
    mut section_color: f64,
    mut master_x: f64,
    mut master_y: f64,
    mut max_task_height: f64,
    max_event_line_length: f64,
    without_sections: bool,
    multicolor: bool,
) {
    let id = cx.svg_id.to_string();
    let marker = format!("url(#{id}-arrowhead)");
    for task in tasks {
        let wrapper = cx.wrapper(Some("taskWrapper"));
        let (h, _) = cx.draw_node(
            wrapper,
            &Node {
                descr: task.task,
                width: 150.0,
                padding: 20.0,
                max_height: max_task_height,
            },
            section_color,
            &id,
            false,
            master_x,
            master_y,
        );
        cx.translate(wrapper, master_x, master_y);
        max_task_height = max_task_height.max(h);
        let line_wrapper = cx.wrapper(Some("lineWrapper"));
        master_y += 100.0;
        // drawEvents
        let mut y = master_y + 100.0;
        for e in &task.events {
            let w = cx.wrapper(Some("eventWrapper"));
            let (eh, _) = cx.draw_node(
                w,
                &Node {
                    descr: e,
                    width: 150.0,
                    padding: 20.0,
                    max_height: 50.0,
                },
                section_color,
                &id,
                true,
                master_x,
                y,
            );
            cx.translate(w, master_x, y);
            y = y + 10.0 + eh;
        }
        master_y -= 100.0;
        let x = master_x + 190.0 / 2.0;
        cx.line(
            line_wrapper,
            (
                x,
                master_y + max_task_height,
                x,
                master_y + max_task_height + 100.0 + max_event_line_length + 100.0,
            ),
            "2",
            &marker,
            true,
        );
        master_x += 200.0;
        if without_sections && multicolor {
            section_color += 1.0;
        }
    }
}

const NODE_WIDTH: f64 = 200.0;
const NODE_PADDING: f64 = 5.0;
const NODE_TOTAL_WIDTH: f64 = NODE_WIDTH + NODE_PADDING * 2.0;
const EVENT_WIDTH: f64 = NODE_WIDTH + 100.0;
const EVENT_TOTAL_WIDTH: f64 = EVENT_WIDTH + NODE_PADDING * 2.0;
const EVENT_SPACING: f64 = 10.0;
const SECTION_TASK_GAP: f64 = 20.0;
const TASK_AXIS_GAP: f64 = 20.0;
const TASK_VERTICAL_GAP: f64 = 30.0;
const EVENT_AXIS_GAP: f64 = 50.0;

/// The vertical renderer; returns the markup of the axis, which Mermaid
/// lowers to the front of the SVG.
fn draw_vertical(
    cx: &mut Ctx,
    tasks: &[Task],
    sections: &[String],
    title: Option<&str>,
    left_margin: f64,
    multicolor: bool,
    conf_font_size: f64,
) -> String {
    let mut max_section_height: f64 = 0.0;
    let mut max_task_height: f64 = 0.0;
    let master_x = 50.0 + left_margin;
    let mut master_y = 50.0;
    let content_top_y = master_y;
    let left_width = NODE_TOTAL_WIDTH + TASK_AXIS_GAP;
    let right_width = EVENT_TOTAL_WIDTH + EVENT_AXIS_GAP;
    let axis_x = master_x + left_width;
    let has_sections = !sections.is_empty();
    let timeline_x = if has_sections {
        axis_x
    } else {
        master_x + left_width
    };
    let section_width = (left_width + right_width - NODE_PADDING * 2.0).max(50.0);

    for s in sections {
        let h = cx.virtual_height(&Node {
            descr: s,
            width: section_width,
            padding: NODE_PADDING,
            max_height: max_section_height,
        });
        max_section_height = max_section_height.max(h);
    }
    let mut max_event_stack: f64 = 0.0;
    for task in tasks {
        let h = cx.virtual_height(&Node {
            descr: "[object Object]",
            width: NODE_WIDTH,
            padding: NODE_PADDING,
            max_height: max_task_height,
        });
        max_task_height = max_task_height.max(h);
        let mut len = 0.0;
        for e in &task.events {
            len += cx.virtual_height(&Node {
                descr: e,
                width: EVENT_WIDTH,
                padding: NODE_PADDING,
                max_height: 50.0,
            });
        }
        if !task.events.is_empty() {
            len += (task.events.len() as f64 - 1.0) * EVENT_SPACING;
        }
        max_event_stack = max_event_stack.max(len) + 0.0;
    }
    let task_spacing = max_task_height.max(max_event_stack) + TASK_VERTICAL_GAP;

    if has_sections {
        for (number, section) in sections.iter().enumerate() {
            let number = number as f64;
            let for_section: Vec<&Task> = tasks.iter().filter(|t| t.section == section).collect();
            let wrapper = cx.wrapper(None);
            let section_x = timeline_x - left_width;
            let (h, _) = cx.draw_node(
                wrapper,
                &Node {
                    descr: section,
                    width: section_width,
                    padding: NODE_PADDING,
                    max_height: max_section_height,
                },
                number,
                "undefined",
                false,
                section_x,
                master_y,
            );
            cx.translate(wrapper, section_x, master_y);
            let task_start_y = master_y + h + SECTION_TASK_GAP;
            if !for_section.is_empty() {
                draw_tasks_v(
                    cx,
                    &for_section,
                    number,
                    timeline_x,
                    task_start_y,
                    max_task_height,
                    task_spacing,
                    false,
                    multicolor,
                );
            }
            let count = for_section.len() as f64;
            let section_height = h + SECTION_TASK_GAP + task_spacing * count.max(1.0)
                - if count > 0.0 {
                    TASK_VERTICAL_GAP * 2.0
                } else {
                    0.0
                };
            master_y += section_height;
        }
    } else {
        let all: Vec<&Task> = tasks.iter().collect();
        draw_tasks_v(
            cx,
            &all,
            0.0,
            timeline_x,
            master_y,
            max_task_height,
            task_spacing,
            true,
            multicolor,
        );
    }

    let mut b = cx.bbox();
    if let Some(title) = title {
        cx.title(title, b.2 / 2.0 - left_margin);
        b = cx.bbox();
    }
    let arrow_top = conf_font_size * 2.0;
    let arrow_bottom = conf_font_size * 0.5 + 20.0;
    // The axis goes in a document of its own: `lineWrapper.lower()` puts it
    // in front of the stylesheet, which `render` inserts it before.
    let main = std::mem::replace(&mut cx.dom, Dom::new("g"));
    cx.dom.attr(Dom::ROOT, "class", "lineWrapper");
    cx.line(
        Dom::ROOT,
        (
            timeline_x,
            content_top_y - arrow_top,
            timeline_x,
            b.1 + b.3 + arrow_bottom,
        ),
        "4",
        "url(#arrowhead)",
        false,
    );
    let axis = std::mem::replace(&mut cx.dom, main);
    let mut out = String::new();
    axis.serialize(Dom::ROOT, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_tasks_v(
    cx: &mut Ctx,
    tasks: &[&Task],
    mut section_color: f64,
    timeline_x: f64,
    mut master_y: f64,
    mut max_task_height: f64,
    task_spacing: f64,
    without_sections: bool,
    multicolor: bool,
) {
    for task in tasks {
        let wrapper = cx.wrapper(Some("taskWrapper"));
        let node = Node {
            descr: task.task,
            width: NODE_WIDTH,
            padding: NODE_PADDING,
            max_height: max_task_height,
        };
        let task_x = timeline_x - TASK_AXIS_GAP - (NODE_WIDTH + 2.0 * NODE_PADDING);
        let (h, _) = cx.draw_node(
            wrapper,
            &node,
            section_color,
            "undefined",
            false,
            task_x,
            master_y,
        );
        cx.translate(wrapper, task_x, master_y);
        max_task_height = max_task_height.max(h);
        if !task.events.is_empty() {
            let events_x = timeline_x + EVENT_AXIS_GAP;
            let mut y = master_y;
            for e in &task.events {
                let w = cx.wrapper(Some("eventWrapper"));
                let (eh, _) = cx.draw_node(
                    w,
                    &Node {
                        descr: e,
                        width: EVENT_WIDTH,
                        padding: NODE_PADDING,
                        max_height: 0.0,
                    },
                    section_color,
                    "undefined",
                    false,
                    events_x,
                    y,
                );
                cx.translate(w, events_x, y);
                let lw = cx.wrapper(Some("lineWrapper"));
                let line_y = y + eh / 2.0;
                cx.line(
                    lw,
                    (timeline_x, line_y, events_x, line_y),
                    "2",
                    "url(#arrowhead)",
                    true,
                );
                y = y + eh + EVENT_SPACING;
            }
        }
        master_y += task_spacing;
        if without_sections && multicolor {
            section_color += 1.0;
        }
    }
    let _ = max_task_height;
}
