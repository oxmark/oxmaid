//! Ishikawa (fishbone) rendering, after Mermaid 12.3's `ishikawaRenderer.ts`
//! and `ishikawaStyles.ts`.
//!
//! Mermaid lays the diagram out with `getBBox()` of its labels and sizes the
//! SVG with the `getBBox()` of the whole drawing, so this module reproduces
//! Chromium's text boxes (Liberation Sans, the fallback of the theme's
//! `"trebuchet ms",verdana,arial` here) and its single-precision rectangle
//! arithmetic.

use std::fmt::Write;

use super::bold::{BOLD_EXTENT, BOLD_HEXTENT};
use super::Ishikawa;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};
use crate::RenderOptions;

const STYLES: &str = r#"
.ishikawa .ishikawa-spine,
.ishikawa .ishikawa-branch,
.ishikawa .ishikawa-sub-branch {
  stroke: ${options.lineColor};
  stroke-width: 2;
  fill: none;
}

.ishikawa .ishikawa-sub-branch {
  stroke-width: 1;
}

.ishikawa .ishikawa-arrow {
  fill: ${options.lineColor};
}

.ishikawa .ishikawa-head {
  fill: ${options.mainBkg};
  stroke: ${options.lineColor};
  stroke-width: 2;
}

.ishikawa .ishikawa-label-box {
  fill: ${options.mainBkg};
  stroke: ${options.lineColor};
  stroke-width: 2;
}

.ishikawa text {
  font-family: ${options.fontFamily};
  font-size: ${options.fontSize};
  fill: ${options.textColor};
}

.ishikawa .ishikawa-head-label {
  font-weight: 600;
  text-anchor: middle;
  dominant-baseline: middle;
  font-size: 14px;
}

.ishikawa .ishikawa-label {
  text-anchor: end;
}

.ishikawa .ishikawa-label.cause {
  text-anchor: middle;
  dominant-baseline: middle;
}

.ishikawa .ishikawa-label.align {
  text-anchor: end;
  dominant-baseline: middle;
}

.ishikawa .ishikawa-label.up {
  dominant-baseline: baseline;
}

.ishikawa .ishikawa-label.down {
  dominant-baseline: hanging;
}
"#;

const SPINE_BASE_LENGTH: f64 = 250.0;
const BONE_STUB: f64 = 30.0;
const BONE_BASE: f64 = 60.0;
const BONE_PER_CHILD: f64 = 5.0;
/// `Math.cos(82 * Math.PI / 180)` and `Math.sin(...)`, as V8 computes them.
const COS_A: f64 = 0.1391731009600657;
const SIN_A: f64 = 0.9902680687415703;

/// A `gfx::RectF`: Chromium's single-precision bounding box.
#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn right(self) -> f32 {
        self.x + self.w
    }
    fn bottom(self) -> f32 {
        self.y + self.h
    }
    /// `UnionEvenIfEmpty`, which widens the result by an ulp when rounding
    /// left it short of the right or bottom edge.
    fn union(self, o: Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        let mut out = Rect {
            x,
            y,
            w: r - x,
            h: b - y,
        };
        if out.right() < r {
            out.w = next_up(out.w);
        }
        if out.bottom() < b {
            out.h = next_up(out.h);
        }
        out
    }
    fn translate(self, tx: f32, ty: f32) -> Rect {
        Rect {
            x: self.x + tx,
            y: self.y + ty,
            ..self
        }
    }
    fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> Rect {
        let (x1, y1, x2, y2) = (x1 as f32, y1 as f32, x2 as f32, y2 as f32);
        let (x, y) = (x1.min(x2), y1.min(y2));
        Rect {
            x,
            y,
            w: x1.max(x2) - x,
            h: y1.max(y2) - y,
        }
    }
}

/// The next larger `f32` (`std::nextafter` toward infinity).
fn next_up(v: f32) -> f32 {
    if v.is_nan() || v == f32::INFINITY {
        return v;
    }
    if v == 0.0 {
        return f32::from_bits(1);
    }
    let bits = v.to_bits();
    f32::from_bits(if v > 0.0 { bits + 1 } else { bits - 1 })
}

/// The bounding box of a group of elements, as SVG containers accumulate it.
#[derive(Default)]
struct BBox(Option<Rect>);

impl BBox {
    fn add(&mut self, r: Rect) {
        self.0 = Some(match self.0 {
            Some(b) => b.union(r),
            None => r,
        });
    }
    fn add_box(&mut self, b: BBox) {
        if let Some(r) = b.0 {
            self.add(r);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum Baseline {
    Alphabetic,
    Middle,
    Hanging,
}

/// Font of a label: size in pixels, bold or regular Liberation Sans.
#[derive(Clone, Copy)]
struct Font {
    size: f64,
    bold: bool,
}

/// A kerning pair: left and right characters, adjustment in em units.
type Kern = (u8, u8, i16);

/// Horizontal metrics of one line: the advance (rounded up to layout units)
/// and the ink, rounded out to pixels, relative to the line's start.
fn line_extent(line: &str, font: Font) -> (f64, f64, f64) {
    use crate::font_metrics as m;
    use crate::font_metrics_svg as s;
    let (advances, kerning, ink): (&[u16], &[Kern], &[(i16, i16)]) = if font.bold {
        (&m::BOLD_ADVANCE, &m::BOLD_KERN, &BOLD_HEXTENT)
    } else {
        (&m::REGULAR_ADVANCE, &m::REGULAR_KERN, &s::ARIAL_HEXTENT)
    };
    let px = font.size / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut prev: Option<char> = None;
    for c in collapse_white_space(line).chars() {
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = kerning.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(kerning[i].2);
                }
            }
        }
        let i = code.checked_sub(m::FIRST).map(|i| i as usize);
        let (advance, (x0, x1)) = match i.filter(|&i| i < advances.len()) {
            Some(i) => (f64::from(advances[i]), ink[i]),
            None if (0x200B..=0x200D).contains(&code) || code == 0xFEFF => (0.0, (0, 0)),
            None if code >= 0x2E80 => (2048.0, (0, 0)),
            None => (1139.0, (0, 0)),
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (f64::from(x0) * px).floor());
            right = right.max(o + (f64::from(x1) * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    let advance = crate::text::layout_units(units * px);
    (advance, left, right.max(advance))
}

/// Top and bottom of one line's box around its baseline position, in
/// pixels: the font's rounded ascent and descent, widened by glyphs reaching
/// past them, moved by the dominant baseline (snapped to 1/64 px).
fn line_vertical(line: &str, font: Font, baseline: Baseline) -> (f32, f32) {
    use crate::font_metrics_svg as s;
    let px = font.size / 2048.0;
    let ascent = (s::ARIAL_ASCENT * px).round();
    let descent = (s::ARIAL_DESCENT * px).round();
    let (mut top, mut bottom) = (-ascent, descent);
    let extents: &[(i16, i16)] = if font.bold {
        &BOLD_EXTENT
    } else {
        &s::ARIAL_EXTENT
    };
    for c in collapse_white_space(line).chars() {
        if let Some(&(y0, y1)) = (c as u32)
            .checked_sub(32)
            .and_then(|i| extents.get(i as usize))
        {
            if y0 != 0 || y1 != 0 {
                top = top.min((-f64::from(y1) * px).floor());
                bottom = bottom.max((-f64::from(y0) * px).ceil());
            }
        }
    }
    let inked = bottom > descent;
    // The shift, in 1/64 px: half the x-height for `middle` (a tie rounds
    // toward the baseline, except for the font's own descent), 80% of the
    // ascent for `hanging`.
    let (shift_top, shift_bottom) = match baseline {
        Baseline::Alphabetic => (0.0, 0.0),
        Baseline::Middle => {
            let half = 1082.0 * px / 2.0 * 64.0;
            let down = (half - 0.5).ceil();
            (down, if inked { down } else { half.round() })
        }
        Baseline::Hanging => {
            let h = (0.8 * ascent * 64.0).round();
            (h, h)
        }
    };
    (
        ((top * 64.0 + shift_top) / 64.0) as f32,
        ((bottom * 64.0 + shift_bottom) / 64.0) as f32,
    )
}

/// SVG text without `xml:space`: white space runs become one space, and the
/// ends are trimmed.
fn collapse_white_space(line: &str) -> String {
    line.split([' ', '\t', '\n', '\r'])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `getBBox()` of a `drawMultilineText` element.
fn text_bbox(
    lines: &[&str],
    x: f64,
    y: f64,
    line_height: f64,
    font: Font,
    anchor: Anchor,
    baseline: Baseline,
) -> Option<Rect> {
    let mut bbox = BBox::default();
    let mut line_y = y as f32;
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            line_y += line_height as f32;
        }
        if collapse_white_space(line).is_empty() {
            continue;
        }
        let (advance, left, right) = line_extent(line, font);
        let start = match anchor {
            Anchor::Start => x as f32,
            Anchor::Middle => x as f32 - (advance / 2.0) as f32,
            Anchor::End => x as f32 - advance as f32,
        };
        let (top, bottom) = line_vertical(line, font, baseline);
        bbox.add(Rect {
            x: start + left as f32,
            y: line_y + top,
            w: (right - left) as f32,
            h: (line_y + bottom) - (line_y + top),
        });
    }
    bbox.0
}

/// Mermaid's `parseFontSize(...)[0]`.
fn parse_font_size(v: &Value) -> Option<f64> {
    match v {
        Value::Num(n) => Some(*n),
        Value::Str(s) => leading_int(s),
        _ => None,
    }
}

/// `parseInt`: the leading integer of a string.
fn leading_int(s: &str) -> Option<f64> {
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

/// What `drawMultilineText` needs to know about a label.
struct Label<'a> {
    text: &'a str,
    class: &'static str,
    anchor: Anchor,
    font: Font,
    baseline: Baseline,
}

/// Rough.js colors and switches for the hand-drawn look.
struct Rough {
    line: String,
    fill: String,
}

struct Ctx<'a> {
    dom: Dom,
    font_size: f64,
    label_font: Font,
    rough: Option<&'a Rough>,
    /// Branch lines, which get the arrow marker once everything is drawn.
    bones: Vec<NodeId>,
}

impl Ctx<'_> {
    /// `drawMultilineText`: a `<text>` with one `<tspan>` per line.
    fn text(&mut self, parent: NodeId, label: &Label, x: f64, y: f64) -> (NodeId, Option<Rect>) {
        let lines = split_lines(label.text);
        let lh = self.font_size * 1.05;
        let el = self.dom.append(parent, "text");
        let first = y - ((lines.len() as f64 - 1.0) * lh) / 2.0;
        self.dom
            .attr(el, "class", label.class)
            .attr(
                el,
                "text-anchor",
                match label.anchor {
                    Anchor::Start => "start",
                    Anchor::Middle => "middle",
                    Anchor::End => "end",
                },
            )
            .num(el, "x", x)
            .num(el, "y", first);
        for (i, line) in lines.iter().enumerate() {
            let t = self.dom.append(el, "tspan");
            self.dom
                .num(t, "x", x)
                .num(t, "dy", if i == 0 { 0.0 } else { lh });
            self.dom.text(t, line.to_string());
        }
        // The stylesheet's anchors and baselines win over the attribute.
        let anchor = match label.class {
            "ishikawa-head-label" | "ishikawa-label cause" => Anchor::Middle,
            _ => Anchor::End,
        };
        let bbox = text_bbox(&lines, x, first, lh, label.font, anchor, label.baseline);
        (el, bbox)
    }

    /// `drawLine`: a `<line>`, or a rough.js stroke in a classed `<g>`.
    fn line(
        &mut self,
        parent: NodeId,
        a: (f64, f64),
        b: (f64, f64),
        class: &'static str,
    ) -> NodeId {
        if let Some(r) = self.rough {
            let g = self.dom.append(parent, "g");
            let path = self.dom.append(g, "path");
            self.dom
                .attr(path, "d", rough_line(a, b))
                .attr(path, "stroke", r.line.clone())
                .attr(path, "stroke-width", "2")
                .attr(path, "fill", "none");
            self.dom.attr(g, "class", class);
            return g;
        }
        let l = self.dom.append(parent, "line");
        self.dom
            .attr(l, "class", class)
            .num(l, "x1", a.0)
            .num(l, "y1", a.1)
            .num(l, "x2", b.0)
            .num(l, "y2", b.1);
        if class != "ishikawa-spine" {
            self.bones.push(l);
        }
        l
    }

    /// `drawArrowMarker`: rough.js has no markers, so a small filled triangle.
    fn arrow(&mut self, parent: NodeId, x: f64, y: f64, dx: f64, dy: f64) {
        let Some(r) = self.rough else { return };
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            return;
        }
        let (ux, uy) = (dx / len, dy / len);
        let s = 6.0;
        let (px, py) = (-uy * s, ux * s);
        let pts = [
            (x, y),
            (x - ux * s * 2.0 + px, y - uy * s * 2.0 + py),
            (x - ux * s * 2.0 - px, y - uy * s * 2.0 - py),
        ];
        let g = self.dom.append(parent, "g");
        let solid = self.dom.append(g, "path");
        self.dom
            .attr(solid, "d", polygon_path(&pts))
            .attr(solid, "stroke", "none")
            .attr(solid, "stroke-width", "0")
            .attr(solid, "fill", r.line.clone());
        let outline = self.dom.append(g, "path");
        self.dom
            .attr(outline, "d", rough_polygon(&pts))
            .attr(outline, "stroke", r.line.clone())
            .attr(outline, "stroke-width", "1")
            .attr(outline, "fill", "none");
    }

    /// A rough.js shape with a hachure fill, inserted as the first child.
    fn rough_shape(&mut self, parent: NodeId, outline: &[(f64, f64)], class: &'static str) {
        let Some(r) = self.rough else { return };
        let g = self.dom.prepend(parent, "g");
        let hatch = self.dom.append(g, "path");
        self.dom
            .attr(hatch, "d", hachure(outline, 5.0))
            .attr(hatch, "stroke", r.fill.clone())
            .attr(hatch, "stroke-width", "2.5")
            .attr(hatch, "fill", "none");
        let stroke = self.dom.append(g, "path");
        self.dom
            .attr(stroke, "d", rough_polygon(outline))
            .attr(stroke, "stroke", r.line.clone())
            .attr(stroke, "stroke-width", "2")
            .attr(stroke, "fill", "none");
        self.dom.attr(g, "class", class);
    }
}

/// Renders a fishbone diagram to a standalone SVG, as Mermaid 12.3's
/// ishikawa renderer.
pub fn render(diagram: &Ishikawa, options: &RenderOptions) -> String {
    let cfg = &diagram.config;
    let raw = cfg.raw.as_ref();
    let theme = Theme::resolve(cfg, "ishikawa");
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let look = cfg.look.as_deref().unwrap_or("classic");
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let diagram_css = fill(STYLES, &style_options, &mut |e| {
        panic!("ishikawa style {e}")
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(cfg));

    let font_size = raw
        .and_then(|r| r.get("fontSize"))
        .and_then(parse_font_size)
        .filter(|n| n.is_finite())
        .unwrap_or(16.0);
    // The stylesheet's `font-size`, which the labels are measured with.
    let css_size = match theme.get("fontSize") {
        V::Num(n) => Some(n),
        V::Str(s) => leading_int(&s),
        _ => None,
    }
    .filter(|n| *n > 0.0)
    .unwrap_or(16.0);
    let padding = raw
        .and_then(|r| r.path("ishikawa.diagramPadding"))
        .and_then(Value::as_f64)
        .unwrap_or(20.0);
    let use_max_width = raw
        .and_then(|r| r.path("ishikawa.useMaxWidth"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let rough = (look == "handDrawn").then(|| {
        let color = |name: &str, default: &str| match theme.get(name) {
            v if v.is_nullish() => default.to_string(),
            v => v.to_js_string(),
        };
        Rough {
            line: color("lineColor", "#333"),
            fill: color("mainBkg", "#fff"),
        }
    });

    let mut cx = Ctx {
        dom: doc::root(id),
        font_size,
        label_font: Font {
            size: css_size,
            bold: false,
        },
        rough: rough.as_ref(),
        bones: Vec::new(),
    };
    let g = cx.dom.append(Dom::ROOT, "g");
    cx.dom.attr(g, "class", "ishikawa");
    let marker_id = format!("ishikawa-arrow-{id}");
    if rough.is_none() {
        let defs = cx.dom.append(g, "defs");
        let marker = cx.dom.append(defs, "marker");
        cx.dom
            .attr(marker, "id", marker_id.clone())
            .attr(marker, "viewBox", "0 0 10 10")
            .attr(marker, "refX", "0")
            .attr(marker, "refY", "5")
            .attr(marker, "markerWidth", "6")
            .attr(marker, "markerHeight", "6")
            .attr(marker, "orient", "auto");
        let path = cx.dom.append(marker, "path");
        cx.dom
            .attr(path, "d", "M 10 0 L 0 5 L 10 10 Z")
            .attr(path, "class", "ishikawa-arrow");
    }

    let mut children = vec![Vec::new(); diagram.nodes.len()];
    for (index, node) in diagram.nodes.iter().enumerate().skip(1) {
        let parent = node.parent.filter(|&p| p < index).unwrap_or(0);
        children[parent].push(index);
    }
    let causes = children[0].clone();

    let mut spine_x = 0.0;
    let mut spine_y = SPINE_BASE_LENGTH;
    let mut bbox = BBox::default();
    let spine = rough
        .is_none()
        .then(|| cx.line(g, (spine_x, spine_y), (spine_x, spine_y), "ishikawa-spine"));
    let (head, head_box) = draw_head(&mut cx, g, spine_y, &diagram.nodes[0].text);

    let mut pairs = Vec::new();
    if !causes.is_empty() {
        spine_x -= 20.0;
        let side = |parity: usize| {
            causes
                .iter()
                .enumerate()
                .filter(|(i, _)| i % 2 == parity)
                .fold((0usize, 0usize), |(total, max), (_, &c)| {
                    let d = descendants(&children, c);
                    (total + d, max.max(d))
                })
        };
        let (upper_total, upper_max) = side(0);
        let (lower_total, lower_max) = side(1);
        let total = upper_total + lower_total;
        let mut upper_len = SPINE_BASE_LENGTH;
        let mut lower_len = SPINE_BASE_LENGTH;
        if total > 0 {
            let pool = SPINE_BASE_LENGTH * 2.0;
            let min_len = SPINE_BASE_LENGTH * 0.3;
            upper_len = min_len.max(pool * (upper_total as f64 / total as f64));
            lower_len = min_len.max(pool * (lower_total as f64 / total as f64));
        }
        let min_spacing = font_size * 2.0;
        upper_len = upper_len.max(upper_max as f64 * min_spacing);
        lower_len = lower_len.max(lower_max as f64 * min_spacing);
        spine_y = upper_len.max(SPINE_BASE_LENGTH);
        if let Some(s) = spine {
            cx.dom.num(s, "y1", spine_y).num(s, "y2", spine_y);
        }
        cx.dom.attr(
            head,
            "transform",
            format!("translate(0,{})", js_num(spine_y)),
        );

        for pair in causes.chunks(2) {
            let pg = cx.dom.append(g, "g");
            cx.dom.attr(pg, "class", "ishikawa-pair");
            let mut group = BBox::default();
            let mut left = f64::INFINITY;
            for (i, &cause) in pair.iter().enumerate() {
                let (dir, len) = if i == 0 {
                    (-1.0, upper_len)
                } else {
                    (1.0, lower_len)
                };
                draw_branch(
                    &mut cx,
                    diagram,
                    &children,
                    pg,
                    cause,
                    (spine_x, spine_y),
                    dir,
                    len,
                    &mut group,
                    &mut left,
                );
            }
            spine_x = left;
            pairs.push(group);
        }
    }

    let spine_box = Rect::line(spine_x, spine_y, 0.0, spine_y);
    if spine.is_some() {
        bbox.add(spine_box);
    }
    if let Some(h) = head_box {
        bbox.add(h.translate(0.0, spine_y as f32));
    }
    for pair in pairs {
        bbox.add_box(pair);
    }
    match spine {
        Some(s) => {
            cx.dom.num(s, "x1", spine_x);
            let url = format!("url(#{marker_id})");
            for n in std::mem::take(&mut cx.bones) {
                cx.dom.attr(n, "marker-start", url.clone());
            }
        }
        None => {
            cx.line(g, (spine_x, spine_y), (0.0, spine_y), "ishikawa-spine");
            bbox.add(spine_box);
        }
    }

    let b = bbox.0.unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    });
    let w = f64::from(b.w) + padding * 2.0;
    let h = f64::from(b.h) + padding * 2.0;
    let mut dom = cx.dom;
    doc::configure_size(&mut dom, js_num(h), js_num(w), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(f64::from(b.x) - padding),
            js_num(f64::from(b.y) - padding),
            js_num(w),
            js_num(h)
        ),
    );
    doc::finish(dom, id, "ishikawa", None, None, css)
}

fn descendants(children: &[Vec<usize>], node: usize) -> usize {
    children[node]
        .iter()
        .map(|&c| 1 + descendants(children, c))
        .sum()
}

/// `drawHead`: the fish head and its label. Returns the group and its
/// bounding box before the group's own translation.
fn draw_head(cx: &mut Ctx, parent: NodeId, y: f64, label: &str) -> (NodeId, Option<Rect>) {
    let max_chars = 6f64.max((110.0 / (cx.font_size * 0.6)).floor());
    let group = cx.dom.append(parent, "g");
    cx.dom.attr(group, "class", "ishikawa-head-group").attr(
        group,
        "transform",
        format!("translate(0,{})", js_num(y)),
    );
    let wrapped = wrap_text(label, max_chars);
    let (text, tb) = cx.text(
        group,
        &Label {
            text: &wrapped,
            class: "ishikawa-head-label",
            anchor: Anchor::Start,
            font: Font {
                size: 14.0,
                bold: true,
            },
            baseline: Baseline::Middle,
        },
        0.0,
        0.0,
    );
    let tb = tb.unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    });
    let (tx, ty, tw, th) = (
        f64::from(tb.x),
        f64::from(tb.y),
        f64::from(tb.w),
        f64::from(tb.h),
    );
    let w = 60f64.max(tw + 6.0);
    let h = 40f64.max(th * 2.0 + 40.0);
    let top = -h / 2.0;
    let bottom = h / 2.0;
    let ctrl = w * 2.4;
    if cx.rough.is_some() {
        let mut outline = vec![(0.0, top), (0.0, bottom)];
        for i in 1..=16 {
            let t = f64::from(i) / 16.0;
            let mt = 1.0 - t;
            outline.push((2.0 * mt * t * ctrl, mt * mt * bottom + t * t * top));
        }
        cx.rough_shape(group, &outline, "ishikawa-head");
    } else {
        let path = cx.dom.prepend(group, "path");
        cx.dom.attr(path, "class", "ishikawa-head").attr(
            path,
            "d",
            format!(
                "M 0 {} L 0 {} Q {} 0 0 {} Z",
                js_num(top),
                js_num(bottom),
                js_num(ctrl),
                js_num(top)
            ),
        );
    }
    let shift_x = (w - tw) / 2.0 - tx + 3.0;
    let shift_y = -ty - th / 2.0;
    cx.dom.attr(
        text,
        "transform",
        format!("translate({},{})", js_num(shift_x), js_num(shift_y)),
    );
    // The path's tight bounds: the quadratic peaks at half its control point.
    let (top32, bottom32) = (top as f32, bottom as f32);
    let mut bbox = BBox::default();
    bbox.add(Rect {
        x: 0.0,
        y: top32,
        w: ctrl as f32 * 0.5,
        h: bottom32 - top32,
    });
    bbox.add(tb.translate(shift_x as f32, shift_y as f32));
    (group, bbox.0)
}

struct Entry {
    node: usize,
    depth: usize,
    parent: Option<usize>,
    text: String,
}

/// `flattenTree`: even depths in pre-order, odd depths in post-order.
fn flatten(
    diagram: &Ishikawa,
    children: &[Vec<usize>],
    nodes: &[usize],
    direction: f64,
) -> (Vec<Entry>, Vec<usize>) {
    #[allow(clippy::too_many_arguments)]
    fn walk(
        diagram: &Ishikawa,
        children: &[Vec<usize>],
        nodes: &[usize],
        pid: Option<usize>,
        depth: usize,
        direction: f64,
        entries: &mut Vec<Entry>,
        order: &mut Vec<usize>,
    ) {
        let mut ordered = nodes.to_vec();
        if direction == -1.0 {
            ordered.reverse();
        }
        for child in ordered {
            let idx = entries.len();
            entries.push(Entry {
                node: child,
                depth,
                parent: pid,
                text: wrap_text(&diagram.nodes[child].text, 15.0),
            });
            let gc = &children[child];
            if depth % 2 == 0 {
                order.push(idx);
                if !gc.is_empty() {
                    walk(
                        diagram,
                        children,
                        gc,
                        Some(idx),
                        depth + 1,
                        direction,
                        entries,
                        order,
                    );
                }
            } else {
                if !gc.is_empty() {
                    walk(
                        diagram,
                        children,
                        gc,
                        Some(idx),
                        depth + 1,
                        direction,
                        entries,
                        order,
                    );
                }
                order.push(idx);
            }
        }
    }
    let mut entries = Vec::new();
    let mut order = Vec::new();
    walk(
        diagram,
        children,
        nodes,
        None,
        2,
        direction,
        &mut entries,
        &mut order,
    );
    (entries, order)
}

#[derive(Clone, Copy)]
struct Bone {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    child_count: usize,
    drawn: usize,
}

/// `drawBranch`: a cause's bone, its boxed label and its sub-causes. Adds
/// what it draws to `bbox` and the left edge of its labels to `left`.
#[allow(clippy::too_many_arguments)]
fn draw_branch(
    cx: &mut Ctx,
    diagram: &Ishikawa,
    children: &[Vec<usize>],
    parent: NodeId,
    node: usize,
    (start_x, start_y): (f64, f64),
    direction: f64,
    length: f64,
    bbox: &mut BBox,
    left: &mut f64,
) {
    let kids = &children[node];
    let line_len = length * if kids.is_empty() { 0.2 } else { 1.0 };
    let dx = -COS_A * line_len;
    let dy = SIN_A * line_len * direction;
    let end_x = start_x + dx;
    let end_y = start_y + dy;

    cx.line(
        parent,
        (start_x, start_y),
        (end_x, end_y),
        "ishikawa-branch",
    );
    bbox.add(Rect::line(start_x, start_y, end_x, end_y));
    cx.arrow(parent, start_x, start_y, start_x - end_x, start_y - end_y);

    // drawCauseLabel
    let lg = cx.dom.append(parent, "g");
    cx.dom.attr(lg, "class", "ishikawa-label-group");
    let font = cx.label_font;
    let (_, tb) = cx.text(
        lg,
        &Label {
            text: &diagram.nodes[node].text,
            class: "ishikawa-label cause",
            anchor: Anchor::Middle,
            font,
            baseline: Baseline::Middle,
        },
        end_x,
        end_y + 11.0 * direction,
    );
    let tb = tb.unwrap_or(Rect {
        x: end_x as f32,
        y: (end_y + 11.0 * direction) as f32,
        w: 0.0,
        h: 0.0,
    });
    let (rx, ry, rw, rh) = (
        f64::from(tb.x) - 20.0,
        f64::from(tb.y) - 2.0,
        f64::from(tb.w) + 40.0,
        f64::from(tb.h) + 4.0,
    );
    if cx.rough.is_some() {
        let pts = [(rx, ry), (rx + rw, ry), (rx + rw, ry + rh), (rx, ry + rh)];
        cx.rough_shape(lg, &pts, "ishikawa-label-box");
    } else {
        let rect = cx.dom.prepend(lg, "rect");
        cx.dom
            .attr(rect, "class", "ishikawa-label-box")
            .num(rect, "x", rx)
            .num(rect, "y", ry)
            .num(rect, "width", rw)
            .num(rect, "height", rh);
    }
    let mut label_box = BBox::default();
    label_box.add(Rect {
        x: rx as f32,
        y: ry as f32,
        w: rw as f32,
        h: rh as f32,
    });
    label_box.add(tb);
    bbox.add_box(label_box);
    *left = left.min(f64::from(tb.x));

    if kids.is_empty() {
        return;
    }

    let (entries, order) = flatten(diagram, children, kids, direction);
    let count = entries.len();
    let mut ys = vec![0.0; count];
    for (slot, &idx) in order.iter().enumerate() {
        ys[idx] = start_y + dy * ((slot as f64 + 1.0) / (count as f64 + 1.0));
    }
    let mut root = Bone {
        x0: start_x,
        y0: start_y,
        x1: end_x,
        y1: end_y,
        child_count: kids.len(),
        drawn: 0,
    };
    let mut bones: Vec<Option<Bone>> = vec![None; count];
    let diagonal_x = -COS_A;
    let diagonal_y = SIN_A * direction;
    let odd_class = if direction < 0.0 {
        "ishikawa-label up"
    } else {
        "ishikawa-label down"
    };

    for (i, e) in entries.iter().enumerate() {
        let y = ys[i];
        let par: &mut Bone = match e.parent {
            None => &mut root,
            Some(p) => bones[p].as_mut().expect("parent bone"),
        };
        let grp = cx.dom.append(parent, "g");
        cx.dom.attr(grp, "class", "ishikawa-sub-group");
        let child_count = children[e.node].len();
        let (bx0, by0, bx1);
        let (class, baseline) = if e.depth % 2 == 0 {
            let dyp = par.y1 - par.y0;
            bx0 = lerp(
                par.x0,
                par.x1,
                if dyp != 0.0 { (y - par.y0) / dyp } else { 0.5 },
            );
            by0 = y;
            bx1 = bx0
                - if child_count > 0 {
                    BONE_BASE + child_count as f64 * BONE_PER_CHILD
                } else {
                    BONE_STUB
                };
            cx.line(grp, (bx0, y), (bx1, y), "ishikawa-sub-branch");
            cx.arrow(grp, bx0, y, 1.0, 0.0);
            ("ishikawa-label align", Baseline::Middle)
        } else {
            let k = par.drawn;
            par.drawn += 1;
            bx0 = lerp(
                par.x0,
                par.x1,
                (par.child_count as f64 - k as f64) / (par.child_count as f64 + 1.0),
            );
            by0 = par.y0;
            bx1 = bx0 + diagonal_x * ((y - by0) / diagonal_y);
            cx.line(grp, (bx0, by0), (bx1, y), "ishikawa-sub-branch");
            cx.arrow(grp, bx0, by0, bx0 - bx1, by0 - y);
            (
                odd_class,
                if direction < 0.0 {
                    Baseline::Alphabetic
                } else {
                    Baseline::Hanging
                },
            )
        };
        let mut sub_box = BBox::default();
        sub_box.add(Rect::line(bx0, by0, bx1, y));
        let (_, tb) = cx.text(
            grp,
            &Label {
                text: &e.text,
                class,
                anchor: Anchor::End,
                font,
                baseline,
            },
            bx1,
            y,
        );
        if let Some(tb) = tb {
            sub_box.add(tb);
            *left = left.min(f64::from(tb.x));
        }
        bbox.add_box(sub_box);
        if child_count > 0 {
            bones[i] = Some(Bone {
                x0: bx0,
                y0: by0,
                x1: bx1,
                y1: y,
                child_count,
                drawn: 0,
            });
        }
    }
}

/// `splitLines`: `<br>` variants and newlines.
fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for part in split_br(text) {
        out.extend(part.split('\n'));
    }
    out
}

/// Splits on `/<br\s*\/?>/` (case-sensitive, as Mermaid's regex).
fn split_br(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        if b[i..].starts_with(b"<br") {
            let mut j = i + 3;
            while j < b.len() && is_js_space(b[j]) {
                j += 1;
            }
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j) == Some(&b'>') {
                out.push(&text[start..i]);
                start = j + 1;
                i = start;
                continue;
            }
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

fn is_js_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// `wrapText`: greedy word wrap at `max` UTF-16 units.
fn wrap_text(text: &str, max: f64) -> String {
    let len = |s: &str| s.encode_utf16().count() as f64;
    if len(text) <= max {
        return text.to_string();
    }
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(char::is_whitespace).filter(|w| !w.is_empty()) {
        match lines.last_mut() {
            Some(last) if len(last) + 1.0 + len(word) <= max => {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines.join("\n")
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

// Hand-drawn look. Rough.js draws from a random seed, so the shapes only
// follow its structure: a double stroke per line, a hachure fill under each
// outline.

fn rough_line(a: (f64, f64), b: (f64, f64)) -> String {
    let mut d = String::new();
    for (k, t) in [0.25, 0.32].into_iter().enumerate() {
        if k > 0 {
            d.push(' ');
        }
        let _ = write!(
            d,
            "M{} {} C{} {}, {} {}, {} {}",
            js_num(a.0),
            js_num(a.1),
            js_num(a.0 + (b.0 - a.0) * t),
            js_num(a.1 + (b.1 - a.1) * t),
            js_num(a.0 + (b.0 - a.0) * 2.0 * t),
            js_num(a.1 + (b.1 - a.1) * 2.0 * t),
            js_num(b.0),
            js_num(b.1)
        );
    }
    d
}

fn rough_polygon(pts: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, &a) in pts.iter().enumerate() {
        let b = pts[(i + 1) % pts.len()];
        if i > 0 {
            d.push(' ');
        }
        d.push_str(&rough_line(a, b));
    }
    d
}

fn polygon_path(pts: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(
            d,
            "{}{} {} ",
            if i == 0 { "M" } else { "L" },
            js_num(p.0),
            js_num(p.1)
        );
    }
    d.push('Z');
    d
}

/// Hachure lines at rough.js's default -41° angle, `gap` apart, clipped to
/// the polygon.
fn hachure(pts: &[(f64, f64)], gap: f64) -> String {
    let (sin, cos) = (-41f64).to_radians().sin_cos();
    // Rotate so the hachure lines are horizontal, scan, rotate back.
    let rot = |p: (f64, f64), s: f64| (p.0 * cos - p.1 * s, p.0 * s + p.1 * cos);
    let r: Vec<_> = pts.iter().map(|&p| rot(p, sin)).collect();
    let (lo, hi) = r
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.1), b.max(p.1))
        });
    let mut d = String::new();
    let mut y = lo + gap;
    while y < hi {
        let mut xs = Vec::new();
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a.1 <= y) != (b.1 <= y) {
                xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(f64::total_cmp);
        for seg in xs.chunks_exact(2) {
            let a = rot((seg[0], y), -sin);
            let b = rot((seg[1], y), -sin);
            if !d.is_empty() {
                d.push(' ');
            }
            d.push_str(&rough_line(a, b));
        }
        y += gap;
    }
    d
}
