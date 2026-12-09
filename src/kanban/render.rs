//! Kanban rendering, after Mermaid 12.3's kanban `kanbanRenderer.ts` and
//! `styles.ts`, with the shared `kanbanSection` cluster
//! (`rendering-elements/clusters.js`), the `kanbanItem` shape
//! (`rendering-elements/shapes/kanbanItem.ts`) and the HTML labels of
//! `createText` / `labelHelper` / `insertLabel`.

use super::{Item, Kanban};
use crate::color;
use crate::config::Value;
use crate::doc;
use crate::dom::{escape_attr, escape_text, js_num, Dom};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::styles::{fill, fill_with, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::theme::Theme;
use crate::RenderOptions;
use std::fmt::Write;

const FONT_SIZE: f64 = 16.0;
/// `line-height: 1.5` of HTML labels.
const LINE_HEIGHT: f64 = 24.0;
/// The renderer's `padding`.
const PADDING: f64 = 10.0;

const STYLES: &str = r#"
  .edge {
    stroke-width: 3;
  }
  ${genSections(options)}
  .section-root rect, .section-root path, .section-root circle, .section-root polygon  {
    fill: ${options.git0};
  }
  .section-root text {
    fill: ${options.gitBranchLabel0};
  }
  .icon-container {
    height:100%;
    display: flex;
    justify-content: center;
    align-items: center;
  }
  .edge {
    fill: none;
  }
  .cluster-label, .label {
    color: ${options.textColor};
    fill: ${options.textColor};
    }
  .kanban-label {
    dy: 1em;
    alignment-baseline: middle;
    text-anchor: middle;
    dominant-baseline: middle;
    text-align: center;
  }
    ${getIconStyles()}
"#;

const SECTION_STYLES: &str = r#"
    .section-${i - 1} rect, .section-${i - 1} path, .section-${i - 1} circle, .section-${
      i - 1
    } polygon, .section-${i - 1} path  {
      fill: ${adjuster(options['cScale' + i], 10)};
      stroke: ${adjuster(options['cScale' + i], 10)};

    }
    .section-${i - 1} text {
     fill: ${options['cScaleLabel' + i]};
    }
    .node-icon-${i - 1} {
      font-size: 40px;
      color: ${options['cScaleLabel' + i]};
    }
    .section-edge-${i - 1}{
      stroke: ${options['cScale' + i]};
    }
    .edge-depth-${i - 1}{
      stroke-width: ${sw};
    }
    .section-${i - 1} line {
      stroke: ${options['cScaleInv' + i]} ;
      stroke-width: 3;
    }

    .disabled, .disabled circle, .disabled text {
      fill: lightgray;
    }
    .disabled text {
      fill: #efefef;
    }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon,
  .node path {
    fill: ${options.background};
    stroke: ${options.nodeBorder};
    stroke-width: 1px;
  }

  .kanban-ticket-link {
    fill: ${options.background};
    stroke: ${options.nodeBorder};
    text-decoration: underline;
  }
    "#;

/// `getIconStyles()` of `globalStyles.ts`.
const ICON_STYLES: &str = r#"
  /* Font Awesome icon styling - consolidated */
  .label-icon {
    display: inline-block;
    height: 1em;
    overflow: visible;
    vertical-align: -0.125em;
  }

  .node .label-icon path {
    fill: currentColor;
    stroke: revert;
    stroke-width: revert;
  }
"#;

/// The kanban stylesheet (`styles.ts`).
fn diagram_styles(o: &StyleOptions) -> String {
    let dark = o.get("darkMode").truthy();
    fill(STYLES, o, &mut |expr| match expr {
        "genSections(options)" => {
            let limit = o.get("THEME_COLOR_LIMIT").to_num();
            let mut out = String::new();
            let mut i = 0.0;
            while i < limit {
                let var = |name: &str| o.s(&format!("{name}{}", js_num(i)));
                let sw = js_num(17.0 - 3.0 * i);
                let cscale = var("cScale");
                let adjusted = if dark {
                    color::darken(&cscale, 10.0)
                } else {
                    color::lighten(&cscale, 10.0)
                };
                out.push_str(&fill_with(SECTION_STYLES, &mut |e| match e {
                    "i - 1" => js_num(i - 1.0),
                    "adjuster(options['cScale' + i], 10)" => adjusted.clone(),
                    "options['cScaleLabel' + i]" => var("cScaleLabel"),
                    "options['cScale' + i]" => cscale.clone(),
                    "options['cScaleInv' + i]" => var("cScaleInv"),
                    "sw" => sw.clone(),
                    e => match e.strip_prefix("options.") {
                        Some(name) => o.s(name),
                        None => panic!("kanban style {e}"),
                    },
                }));
                i += 1.0;
            }
            out
        }
        "getIconStyles()" => ICON_STYLES.to_string(),
        e => panic!("kanban style {e}"),
    })
}

/// An HTML label as `createText` builds it, measured like the browser lays
/// out its `<div>`.
struct Label {
    /// The span's content (`markdownToHTML`).
    html: String,
    width: f64,
    height: f64,
    /// Whether the text overflowed `max-width`, so that the div was switched
    /// to `display: table; white-space: break-spaces`.
    wrapped: bool,
}

impl Label {
    fn new(text: &str, wrap: f64) -> Label {
        if text.is_empty() {
            return Label {
                html: String::new(),
                width: 0.0,
                height: 0.0,
                wrapped: false,
            };
        }
        let mut html = String::from("<p>");
        let mut lines: Vec<Vec<(String, FontStyle)>> = vec![Vec::new()];
        // Inline HTML tags open in the label, for the font of its text.
        let mut open: Vec<String> = Vec::new();
        for seg in parse_markdown(text).into_iter().flat_map(html_segments) {
            match seg {
                Seg::Text(t, style) => {
                    escape_text(&t, &mut html);
                    let has = |names: &[&str]| open.iter().any(|t| names.contains(&t.as_str()));
                    let style = if style == FontStyle::Bold || has(&["b", "strong"]) {
                        FontStyle::Bold
                    } else if style == FontStyle::Italic || has(&["i", "em"]) {
                        FontStyle::Italic
                    } else {
                        style
                    };
                    lines.last_mut().expect("a line").push((t, style));
                }
                Seg::Tag(t) => {
                    let name: String = t[1..]
                        .trim_start_matches('/')
                        .chars()
                        .take_while(char::is_ascii_alphanumeric)
                        .collect::<String>()
                        .to_ascii_lowercase();
                    if t.starts_with("</") {
                        if let Some(i) = open.iter().rposition(|o| *o == name) {
                            open.remove(i);
                        }
                    } else if !t.ends_with("/>") {
                        open.push(name);
                    }
                    html.push_str(&t);
                }
                Seg::Break => {
                    html.push_str("<br>");
                    lines.push(Vec::new());
                }
            }
        }
        html.push_str("</p>");
        // Each run of text is an inline box snapped to layout units.
        let natural = lines
            .iter()
            .map(|l| {
                l.iter()
                    .map(|(t, s)| layout_units(arial_width(t, FONT_SIZE, *s)))
                    .sum()
            })
            .fold(0.0, f64::max);
        if natural <= wrap {
            return Label {
                html,
                width: natural,
                height: lines.len() as f64 * LINE_HEIGHT,
                wrapped: false,
            };
        }
        // `white-space: break-spaces` in a box `wrap` wide: lines break at
        // spaces, and a word wider than the box widens it.
        let space = arial_width(" ", FONT_SIZE, FontStyle::Regular);
        let mut count = 0usize;
        let mut widest = wrap;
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
                        current += arial_width(piece, FONT_SIZE, *s);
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
        Label {
            html,
            width: widest,
            height: count as f64 * LINE_HEIGHT,
            wrapped: true,
        }
    }

    /// `<foreignObject>` with the label's div and span. `item` labels carry
    /// the `text-align: left` label style of kanban items.
    fn write(&self, out: &mut String, wrap: f64, item: bool, class: &str) {
        let w = js_num(wrap);
        let layout = if self.wrapped {
            "display: table; white-space: break-spaces; line-height: 1.5;"
        } else {
            "display: table-cell; white-space: nowrap; line-height: 1.5;"
        };
        let width = if self.wrapped {
            format!(" width: {w}px;")
        } else {
            String::new()
        };
        let _ = write!(
            out,
            r#"<foreignObject width="{}" height="{}">"#,
            js_num(self.width),
            js_num(self.height)
        );
        if item {
            let _ = write!(
                out,
                r#"<div style="text-align: center; {layout} max-width: {w}px;{width}" xmlns="http://www.w3.org/1999/xhtml"><span style="text-align:left !important" class="{class}">"#
            );
        } else {
            let _ = write!(
                out,
                r#"<div xmlns="http://www.w3.org/1999/xhtml" style="{layout} max-width: {w}px; text-align: center;{width}"><span class="{class}">"#
            );
        }
        out.push_str(&self.html);
        out.push_str("</span></div></foreignObject>");
    }
}

/// Splits the sanitized HTML of a text segment: `<br>` breaks the line,
/// other (already sanitized) tags pass as markup, and character references
/// are decoded, as the browser parses the label.
fn html_segments(seg: Seg) -> Vec<Seg> {
    let Seg::Text(text, style) = seg else {
        return vec![seg];
    };
    let mut out = Vec::new();
    let mut buf = String::new();
    let flush = |out: &mut Vec<Seg>, buf: &mut String| {
        if !buf.is_empty() {
            out.push(Seg::Text(
                crate::purify::decode_refs(&std::mem::take(buf)),
                style,
            ));
        }
    };
    let mut rest = text.as_str();
    while let Some(start) = rest.find('<') {
        let tag = rest[start..]
            .find('>')
            .map(|end| &rest[start..start + end + 1]);
        let Some(tag) = tag.filter(|t| {
            t[1..]
                .trim_start_matches('/')
                .starts_with(|c: char| c.is_ascii_alphabetic())
        }) else {
            buf.push_str(&rest[..start + 1]);
            rest = &rest[start + 1..];
            continue;
        };
        buf.push_str(&rest[..start]);
        flush(&mut out, &mut buf);
        let name = tag[1..tag.len() - 1].trim_end_matches('/').trim();
        if name.eq_ignore_ascii_case("br") {
            out.push(Seg::Break);
        } else {
            out.push(Seg::Tag(tag.to_string()));
        }
        rest = &rest[start + tag.len()..];
    }
    buf.push_str(rest);
    flush(&mut out, &mut buf);
    out
}

/// A box in SVG user units, for `getBBox()`.
#[derive(Clone, Copy)]
struct BBox {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl BBox {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        BBox {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    /// Union, skipping empty boxes as Chromium does.
    fn add(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if w <= 0.0 && h <= 0.0 {
            return;
        }
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x + w);
        self.y1 = self.y1.max(y + h);
    }
}

fn priority_color(priority: &str) -> Option<&'static str> {
    match priority {
        "Very High" => Some("red"),
        "High" => Some("orange"),
        "Low" => Some("blue"),
        "Very Low" => Some("lightblue"),
        _ => None,
    }
}

/// A `kanbanItem` node drawn around the origin: its markup, its `getBBox()`
/// and the boxes of its parts (for the diagram's bounds).
struct DrawnItem {
    markup: String,
    bbox: BBox,
}

fn draw_item(item: &Item, dom_id: &str, width: f64, ticket_base: Option<&str>) -> DrawnItem {
    // `kanbanNode.width` is narrowed by 10 while its labels are created.
    let wrap = width - 10.0;
    let padding = 10.0;
    let title = Label::new(&item.label, wrap);
    let ticket = Label::new(item.ticket.as_deref().unwrap_or_default(), wrap);
    let assigned = Label::new(item.assigned.as_deref().unwrap_or_default(), wrap);
    let label_padding = 10.0;
    let total_width = width;
    let height_adj = ticket.height.max(assigned.height) / 2.0;
    let total_height = (title.height + label_padding * 2.0).max(0.0) + height_adj;
    let x = -total_width / 2.0;
    let y = -total_height / 2.0;
    let title_at = (
        padding - total_width / 2.0,
        -height_adj - title.height / 2.0,
    );
    let ticket_at = (
        padding - total_width / 2.0,
        -height_adj + title.height / 2.0,
    );
    let assigned_at = (
        padding + total_width / 2.0 - assigned.width - 2.0 * label_padding,
        -height_adj + title.height / 2.0,
    );

    let label = |out: &mut String, l: &Label, at: (f64, f64), class: &str| {
        let _ = write!(
            out,
            r#"<g class="label" style="text-align:left !important" transform="translate({}, {})"><rect></rect>"#,
            js_num(at.0),
            js_num(at.1)
        );
        l.write(out, wrap, true, class);
        out.push_str("</g>");
    };

    let mut m = String::new();
    let _ = write!(m, r#"<g class="node undefined" id=""#);
    escape_attr(dom_id, &mut m);
    m.push_str("\" transform=\"{TRANSFORM}\">");
    let _ = write!(
        m,
        r#"<rect class="basic label-container __APA__" style="" rx="5" ry="5" x="{}" y="{}" width="{}" height="{}"></rect>"#,
        js_num(x),
        js_num(y),
        js_num(total_width),
        js_num(total_height)
    );
    let link = item.ticket.as_deref().and_then(|t| {
        ticket_base
            .filter(|base| !base.is_empty())
            .map(|base| base.replacen("#TICKET#", t, 1))
    });
    let mut ticket_markup = String::new();
    label(&mut ticket_markup, &ticket, ticket_at, "nodeLabel");
    let mut title_markup = String::new();
    label(
        &mut title_markup,
        &title,
        title_at,
        "nodeLabel markdown-node-label",
    );
    match link {
        Some(link) => {
            // The ticket's link is inserted first; DOMPurify keeps safe URLs
            // and drops `target`.
            m.push_str(r#"<a class="kanban-ticket-link""#);
            if safe_ticket_link(&link) {
                m.push_str(r#" xlink:href=""#);
                escape_attr(&link, &mut m);
                m.push('"');
            }
            m.push('>');
            m.push_str(&ticket_markup);
            m.push_str("</a>");
            m.push_str(&title_markup);
        }
        None => {
            m.push_str(&title_markup);
            m.push_str(&ticket_markup);
        }
    }
    label(&mut m, &assigned, assigned_at, "nodeLabel");
    if let Some(stroke) = item.priority.as_deref().map(priority_color) {
        let line_x = x + 2.0;
        // `Math.floor(rx / 2)` with `rx = 5`.
        let _ = write!(
            m,
            r#"<line x1="{x}" y1="{}" x2="{x}" y2="{}" stroke-width="4""#,
            js_num(y + 2.0),
            js_num(y + total_height - 2.0),
            x = js_num(line_x),
        );
        if let Some(stroke) = stroke {
            let _ = write!(m, r#" stroke="{stroke}""#);
        }
        m.push_str("></line>");
    }
    m.push_str("</g>");

    let mut bbox = BBox::new(x, y, total_width, total_height);
    for (l, at) in [
        (&title, title_at),
        (&ticket, ticket_at),
        (&assigned, assigned_at),
    ] {
        bbox.add(at.0, at.1, l.width, l.height);
    }
    DrawnItem { markup: m, bbox }
}

/// Renders a Kanban board to SVG, as Mermaid 12.3's kanban renderer.
pub fn render(board: &Kanban, options: &RenderOptions) -> String {
    let config = &board.config;
    let raw = config.raw.as_ref();
    let setting = |path: &str| raw.and_then(|r| r.path(path));
    // `conf.kanban.sectionWidth || 200`
    let section_width = setting("kanban.sectionWidth")
        .and_then(Value::as_f64)
        .filter(|w| *w != 0.0 && !w.is_nan())
        .unwrap_or(200.0);
    let view_padding = setting("mindmap.padding")
        .and_then(Value::as_f64)
        .unwrap_or(10.0);
    let use_max_width = setting("mindmap.useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let ticket_base = setting("kanban.ticketBaseUrl").and_then(Value::as_str);
    let look = config.look.as_deref().unwrap_or("classic");

    let theme = Theme::resolve(config, "kanban");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &diagram_styles(&style_options),
        &user_styles(config),
    );

    // Sections: their labels first, as `insertCluster` measures them.
    let mut max_label_height: f64 = 25.0;
    let labels: Vec<Label> = board
        .columns
        .iter()
        .map(|c| {
            let l = Label::new(&c.heading.label, section_width);
            max_label_height = max_label_height.max(l.height);
            l
        })
        .collect();

    let mut sections = String::new();
    let mut items = String::new();
    let mut bounds: Option<BBox> = None;
    let mut grow = |x: f64, y: f64, w: f64, h: f64| match bounds.as_mut() {
        Some(b) => b.add(x, y, w, h),
        None => bounds = Some(BBox::new(x, y, w, h)),
    };
    for (index, (column, label)) in board.columns.iter().zip(&labels).enumerate() {
        let cnt = (index + 1) as f64;
        let sx = section_width * cnt + ((cnt - 1.0) * PADDING) / 2.0;
        let sheight = section_width * 3.0;
        let rect_x = sx - section_width / 2.0;
        let rect_y = 0.0 - sheight / 2.0;

        // The items, stacked from the top.
        let top = (-section_width * 3.0) / 2.0 + max_label_height;
        let mut y = top;
        let item_width = section_width - 1.5 * PADDING;
        for item in &column.cards {
            let dom_id = format!("{id}-{}", item.id);
            let drawn = draw_item(item, &dom_id, item_width, ticket_base);
            let h = drawn.bbox.y1 - drawn.bbox.y0;
            let iy = y + h / 2.0;
            items.push_str(&drawn.markup.replacen(
                "{TRANSFORM}",
                &format!("translate({}, {})", js_num(sx), js_num(iy)),
                1,
            ));
            grow(
                sx + drawn.bbox.x0,
                iy + drawn.bbox.y0,
                drawn.bbox.x1 - drawn.bbox.x0,
                h,
            );
            y = iy + h / 2.0 + PADDING / 2.0;
        }
        let height = (y - top + 3.0 * PADDING).max(50.0) + (max_label_height - 25.0);

        sections.push_str(r#"<g class="cluster undefined section-"#);
        sections.push_str(&js_num(cnt));
        sections.push_str(r#"" id=""#);
        escape_attr(&format!("{id}-{}", column.heading.id), &mut sections);
        sections.push_str(r#"" data-look=""#);
        escape_attr(look, &mut sections);
        let _ = write!(
            sections,
            r#""><rect style="" rx="5" ry="5" x="{}" y="{}" width="{}" height="{}"></rect>"#,
            js_num(rect_x),
            js_num(rect_y),
            js_num(section_width),
            js_num(height)
        );
        let label_x = sx - label.width / 2.0;
        let _ = write!(
            sections,
            r#"<g class="cluster-label" transform="translate({}, {})">"#,
            js_num(label_x),
            js_num(rect_y)
        );
        label.write(&mut sections, section_width, false, "nodeLabel");
        sections.push_str("</g></g>");
        grow(rect_x, rect_y, section_width, height);
        grow(label_x, rect_y, label.width, label.height);
    }

    let mut dom = doc::root(id);
    let b = bounds.unwrap_or(BBox::new(0.0, 0.0, 0.0, 0.0));
    let (bw, bh) = (b.x1 - b.x0, b.y1 - b.y0);
    doc::configure_size(
        &mut dom,
        js_num(bh + view_padding * 2.0),
        js_num(bw + view_padding * 2.0),
        use_max_width,
    );
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(b.x0 - view_padding),
            js_num(b.y0 - view_padding),
            js_num(bw + 2.0 * view_padding),
            js_num(bh + 2.0 * view_padding)
        ),
    );
    dom.append_raw(
        Dom::ROOT,
        format!(r#"<g class="sections">{sections}</g><g class="items">{items}</g>"#),
    );
    doc::finish(dom, id, "kanban", None, None, css)
}

fn safe_ticket_link(link: &str) -> bool {
    let link = link.trim();
    if link.is_empty() || link.chars().any(char::is_control) {
        return false;
    }
    let scheme = link.split(['/', '?', '#']).next().unwrap_or_default();
    !scheme.contains(':')
        || scheme.eq_ignore_ascii_case("http:")
        || scheme.eq_ignore_ascii_case("https:")
}
