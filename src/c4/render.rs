use std::collections::BTreeMap;
use std::fmt::Write;

use super::shape::{rect_intersect, size_setting, ShapeBox, Text};
use super::{Boundary, Kind, RelationshipKind, C4};
use crate::config::Value;
use crate::elk::Rect;
use crate::layout::Point;
use crate::svg::{esc, num, safe_css_value, Decimal};
use crate::text::FontStyle;
use crate::RenderOptions;

const FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const CAPTION_FONT: &str = "\"Open Sans\", sans-serif";
// Use a fixed viewport for the C4 grid so native SVG rendering is deterministic.
const GRID_WIDTH: f64 = 1280.0;

struct Grid {
    margin_x: f64,
    margin_y: f64,
    gap: f64,
    next_line_x: f64,
    shapes_in_row: usize,
    boundaries_in_row: usize,
}

struct Caption {
    lines: Vec<(Text, f64)>,
    height: f64,
}

impl Caption {
    fn new(label: &str, kind: &str, description: &str, size: f64) -> Self {
        let mut height = 8.0;
        let mut lines = Vec::new();
        for (s, size, font, before) in [
            (label.to_string(), size + 2.0, FontStyle::Bold, 0.0),
            (
                if kind.is_empty() {
                    String::new()
                } else {
                    format!("[{kind}]")
                },
                size,
                FontStyle::Regular,
                5.0,
            ),
            (
                description.to_string(),
                (size - 2.0).max(0.0),
                FontStyle::Regular,
                20.0,
            ),
        ] {
            if s.is_empty() {
                continue;
            }
            let text = Text::new(&s, size, font, f64::INFINITY);
            height += before;
            let offset = height;
            height += text.height();
            lines.push((text, offset));
        }
        Self { lines, height }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    index: usize,
    rect: Rect,
    next_group: usize,
    previous: Option<Rect>,
    limit: f64,
}

impl Frame {
    fn new(
        i: usize,
        start: Point,
        limit: f64,
        grid: &Grid,
        elements: &[usize],
        boxes: &[ShapeBox<'_>],
        placed: &mut [Option<Rect>],
    ) -> Self {
        let mut rect = Rect {
            x: start.x,
            y: start.y,
            w: 0.0,
            h: 0.0,
        };
        let mut row_start = start.y;
        let mut row_bottom = start.y;
        let mut right = start.x;
        let mut count = 0;
        for &element in elements {
            let shape = &boxes[element];
            let mut x = if count == 0 {
                start.x + grid.gap
            } else {
                right + grid.gap * 2.0
            };
            let mut y = row_start + grid.gap * 2.0;
            if x + shape.width >= limit || count >= grid.shapes_in_row {
                x = start.x + grid.gap + grid.next_line_x;
                row_start = row_bottom;
                y = row_start + grid.gap * 2.0;
                row_bottom = y;
                count = 0;
            }
            let r = Rect {
                x,
                y,
                w: shape.width,
                h: shape.height,
            };
            placed[element] = Some(r);
            right = r.x + r.w;
            row_bottom = row_bottom.max(r.y + r.h);
            rect.w = rect.w.max(right - start.x);
            rect.h = rect.h.max(row_bottom - start.y);
            count += 1;
        }
        if !elements.is_empty() {
            rect.w += grid.gap;
            rect.h += grid.gap;
        }
        Self {
            index: i,
            rect,
            next_group: 0,
            previous: None,
            limit,
        }
    }
}

struct Geometry {
    shapes: Vec<Option<Rect>>,
    shape_order: Vec<usize>,
    groups: Vec<Option<Rect>>,
    width: f64,
    height: f64,
}

fn geometry(
    chart: &C4,
    boxes: &[ShapeBox<'_>],
    captions: &[Caption],
    virtual_caption: f64,
    grid: &Grid,
) -> Geometry {
    let virtual_root = chart.boundaries.len();
    let mut shape_owners = vec![Vec::new(); virtual_root + 1];
    let mut group_owners = vec![Vec::new(); virtual_root + 1];
    let ids: BTreeMap<_, _> = chart
        .boundaries
        .iter()
        .enumerate()
        .map(|(i, b)| (b.alias.as_str(), i))
        .collect();
    let parent = |s: Option<&str>| s.and_then(|p| ids.get(p).copied()).unwrap_or(virtual_root);
    for (i, element) in chart.elements.iter().enumerate() {
        shape_owners[parent(element.boundary.as_deref())].push(i);
    }
    for (i, boundary) in chart.boundaries.iter().enumerate() {
        group_owners[parent(boundary.boundary.as_deref())].push(i);
    }
    let mut shapes = vec![None; boxes.len()];
    let mut shape_order = shape_owners[virtual_root].clone();
    let mut groups = vec![None; virtual_root];
    let mut stack = vec![Frame::new(
        virtual_root,
        Point {
            x: grid.margin_x * 2.0,
            y: grid.margin_y * 2.0 + virtual_caption,
        },
        GRID_WIDTH,
        grid,
        &shape_owners[virtual_root],
        boxes,
        &mut shapes,
    )];
    let root = loop {
        let current = stack.last_mut().expect("included root frame");
        let children = &group_owners[current.index];
        if let Some(&child) = children.get(current.next_group) {
            let i = current.next_group;
            current.next_group += 1;
            let start = if i % grid.boundaries_in_row == 0 {
                Point {
                    x: current.rect.x + grid.margin_x,
                    y: current.rect.y + current.rect.h + grid.margin_y + captions[child].height,
                }
            } else {
                let last = current.previous.expect("prior sibling is placed");
                Point {
                    x: if last.w > 0.0 {
                        last.x + last.w + grid.margin_x
                    } else {
                        last.x
                    },
                    y: last.y,
                }
            };
            let limit = current.limit / (grid.boundaries_in_row.min(children.len()) as f64);
            shape_order.extend(&shape_owners[child]);
            stack.push(Frame::new(
                child,
                start,
                limit,
                grid,
                &shape_owners[child],
                boxes,
                &mut shapes,
            ));
        } else {
            let frame = stack.pop().expect("included root frame");
            let rect = frame.rect;
            let Some(parent) = stack.last_mut() else {
                break rect;
            };
            groups[frame.index] = Some(rect);
            parent.previous = Some(rect);
            parent.rect.w = parent
                .rect
                .w
                .max(rect.x + rect.w + grid.gap - parent.rect.x);
            parent.rect.h = parent
                .rect
                .h
                .max(rect.y + rect.h + grid.gap - parent.rect.y);
        }
    };
    Geometry {
        shapes,
        shape_order,
        groups,
        width: root.x + root.w + grid.gap + grid.margin_x,
        height: root.y + root.h + grid.gap + grid.margin_y,
    }
}

/// Renders one of the five C4 diagram kinds to SVG.
pub fn render(chart: &C4, options: &RenderOptions) -> String {
    let c4 = |key| chart.config.lookup("c4", key);
    let number = |key, default| size_setting(c4(key), default);
    let value = |key, default| c4(key).and_then(Value::as_str).unwrap_or(default);
    let grid = Grid {
        margin_x: number("diagramMarginX", 50.0),
        margin_y: number("diagramMarginY", 10.0),
        gap: number("c4ShapeMargin", 50.0),
        next_line_x: c4("nextLinePaddingX")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .unwrap_or(0.0),
        shapes_in_row: chart
            .layout
            .shapes_in_row
            .unwrap_or_else(|| number("c4ShapeInRow", 4.0) as usize)
            .max(1),
        boundaries_in_row: chart
            .layout
            .boundaries_in_row
            .unwrap_or_else(|| number("c4BoundaryInRow", 2.0) as usize)
            .max(1),
    };
    let width = number("width", 216.0).max(1.0);
    let padding = number("c4ShapePadding", 20.0);
    let boundary_size = number("boundaryFontSize", 14.0);
    let message_size = number("messageFontSize", 12.0);
    let boundary_font = value("boundaryFontFamily", CAPTION_FONT);
    let message_font = value("messageFontFamily", CAPTION_FONT);
    let wrap = c4("wrap").and_then(Value::as_bool).unwrap_or(true);
    let responsive = c4("useMaxWidth").and_then(Value::as_bool).unwrap_or(true);
    let boxes: Vec<_> = chart
        .elements
        .iter()
        .map(|e| ShapeBox::new(e, &chart.config, width, padding, wrap))
        .collect();
    let captions: Vec<_> = chart
        .boundaries
        .iter()
        .map(|b| {
            Caption::new(
                &b.label,
                b.attributes.get("type").map(String::as_str).unwrap_or(""),
                b.attributes.get("descr").map(String::as_str).unwrap_or(""),
                boundary_size,
            )
        })
        .collect();
    let geometry = geometry(
        chart,
        &boxes,
        &captions,
        Caption::new("global", "global", "", boundary_size).height,
        &grid,
    );

    let title = chart.title.as_deref().filter(|s| !s.is_empty());
    let pad = if title.is_some() { 60.0 } else { 0.0 };
    let id = esc(&options.id_prefix);
    let marker_base: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_-.:".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" class="c4Diagram" viewBox="0 {} {} {}" font-family="{}" role="graphics-document document" aria-roledescription="c4""#,
        Decimal(-grid.margin_y - pad),
        Decimal(geometry.width),
        Decimal(geometry.height + pad),
        esc(FONT)
    );
    if responsive {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            Decimal(geometry.width)
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            Decimal(geometry.width),
            Decimal(geometry.height)
        );
    }
    let desc = chart.acc_descr.as_deref().filter(|s| !s.is_empty());
    if desc.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(desc) = desc {
        let _ = write!(svg, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(desc));
    }

    svg.push_str(r##"<defs>"##);
    for (kind, ref_x, d) in [
        ("arrowhead", 9, "M 0 0 L 10 5 L 0 10 z"),
        ("arrowend", 1, "M 10 0 L 0 5 L 10 10 z"),
    ] {
        let _ = write!(
            svg,
            r##"<marker id="{marker_base}-{kind}" refX="{ref_x}" refY="5" orient="auto" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12"><path d="{d}" fill="#333"/></marker>"##
        );
    }
    svg.push_str(r#"</defs><g class="c4-boundaries">"#);
    for ((group, rect), caption) in chart.boundaries.iter().zip(&geometry.groups).zip(&captions) {
        if let Some(rect) = rect {
            draw_boundary(&mut svg, group, *rect, caption, boundary_font);
        }
    }
    svg.push_str(r#"</g><g class="c4-elements">"#);
    for &i in &geometry.shape_order {
        if let Some(rect) = geometry.shapes[i] {
            boxes[i].draw(&mut svg, rect, &id);
        }
    }
    svg.push_str(r#"</g><g class="c4-relations">"#);
    let elements: BTreeMap<_, _> = chart
        .elements
        .iter()
        .enumerate()
        .map(|(i, e)| (e.alias.as_str(), i))
        .collect();
    let boundaries: BTreeMap<_, _> = chart
        .boundaries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.alias.as_str(), i))
        .collect();
    let locate = |alias: &str| {
        if let Some(&i) = elements.get(alias) {
            Some((geometry.shapes[i]?, Some(&boxes[i])))
        } else {
            Some((geometry.groups[*boundaries.get(alias)?]?, None))
        }
    };
    for (i, rel) in chart.relationships.iter().enumerate() {
        let (Some((from, from_shape)), Some((to, to_shape))) = (locate(&rel.from), locate(&rel.to))
        else {
            continue;
        };
        let intersect = |rect: Rect, shape: Option<&ShapeBox<'_>>, target: Point| {
            shape.map_or_else(
                || rect_intersect(rect, target),
                |shape| shape.intersect(rect, target),
            )
        };
        let start = intersect(from, from_shape, to.center());
        let end = intersect(to, to_shape, from.center());
        let get = |k: &str| rel.attributes.get(k).map(String::as_str).unwrap_or("");
        let text_color = safe_css_value(get("textColor")).unwrap_or("#444444");
        let line_color = safe_css_value(get("lineColor")).unwrap_or("#444444");
        let label = if chart.kind == Kind::Dynamic {
            format!("{}: {}", i + 1, rel.label)
        } else {
            rel.label.clone()
        };
        let label = Text::new(&label, message_size, FontStyle::Regular, f64::INFINITY);
        let center = Point {
            x: (start.x + end.x) / 2.0 + offset(get("offsetX")),
            y: (start.y + end.y) / 2.0 + offset(get("offsetY")),
        };
        let _ = write!(
            svg,
            r#"<g class="c4-relation" data-from="{}" data-to="{}">"#,
            esc(&rel.from),
            esc(&rel.to)
        );
        if i == 0 {
            let _ = write!(
                svg,
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}""#,
                num(start.x),
                num(start.y),
                num(end.x),
                num(end.y)
            );
        } else {
            let _ = write!(
                svg,
                r#"<path d="M{},{} Q{},{} {},{}""#,
                num(start.x),
                num(start.y),
                num((start.x * 3.0 + end.x) / 4.0),
                num((start.y + end.y) / 2.0),
                num(end.x),
                num(end.y)
            );
        }
        let _ = write!(
            svg,
            r#" fill="none" stroke="{line_color}" stroke-width="1""#
        );
        if rel.kind != RelationshipKind::Back {
            let _ = write!(svg, r#" marker-end="url(#{marker_base}-arrowhead)""#);
        }
        if matches!(rel.kind, RelationshipKind::Back | RelationshipKind::Both) {
            let _ = write!(svg, r#" marker-start="url(#{marker_base}-arrowend)""#);
        }
        svg.push_str("/>");
        label.draw(
            &mut svg,
            Point {
                x: center.x + label.width() / 2.0,
                y: center.y,
            },
            "c4-rel-label",
            message_font,
            text_color,
        );
        if !get("techn").is_empty() {
            let tech = Text::new(
                &format!("[{}]", get("techn")),
                message_size,
                FontStyle::Italic,
                f64::INFINITY,
            );
            tech.draw(
                &mut svg,
                Point {
                    x: center.x + label.width().max(tech.width()) / 2.0,
                    y: center.y + message_size + 5.0,
                },
                "c4-rel-technology",
                message_font,
                text_color,
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g>");
    if let Some(title) = title {
        let x =
            ((geometry.width - grid.margin_x * 2.0) / 2.0 - grid.margin_x * 4.0).max(grid.margin_x);
        let _ = write!(
            svg,
            r##"<text class="c4-title" x="{}" y="{}" fill="#333" font-size="16">{}</text>"##,
            num(x),
            num(grid.margin_y * 2.0),
            esc(title)
        );
    }
    svg.push_str("</svg>");
    svg
}

fn draw_boundary(svg: &mut String, b: &Boundary, rect: Rect, caption: &Caption, font: &str) {
    let color = |key: &str, default| {
        b.attributes
            .get(key)
            .map(String::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let body = if b.kind.is_deployment() {
        " c4-deployment-node"
    } else {
        ""
    };
    let _ = write!(
        svg,
        r#"<g class="c4-boundary{body}" data-boundary="{}"><rect x="{}" y="{}" width="{}" height="{}" rx="2.5" ry="2.5" fill="{}" stroke="{}" stroke-width="1""#,
        esc(&b.alias),
        num(rect.x),
        num(rect.y),
        num(rect.w),
        num(rect.h),
        color("bgColor", "none"),
        color("borderColor", "#444444")
    );
    if !b.kind.is_deployment() {
        svg.push_str(r#" stroke-dasharray="7 7""#);
    }
    svg.push_str("/>");
    for (text, y) in &caption.lines {
        text.draw(
            svg,
            Point {
                x: rect.center().x,
                y: rect.y + y,
            },
            "c4-boundary-label",
            font,
            color("fontColor", "#444444"),
        );
    }
    svg.push_str("</g>");
}

fn offset(s: &str) -> f64 {
    let s = s.trim_start();
    let start = usize::from(s.starts_with(['+', '-']));
    let end = start + s[start..].bytes().take_while(u8::is_ascii_digit).count();
    s[..end]
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}
