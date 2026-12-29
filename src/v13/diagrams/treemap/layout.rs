//! The treemap layout. Ports `src/layout/{layout,text,metrics,types}.ts` and `src/config.ts`
//! of `@mermaid-js/diagram-treemap`: d3's tiling, each section's header label truncated and
//! each leaf's label fitted as v12 did, values formatted by `valueFormat`, and the bounds of
//! what is drawn. The measurer is monotone, so the searches take its paths.

use std::collections::HashMap;

use super::format::ValueFormat;
use super::tiles::{tile_treemap, Tile};
use super::TreemapModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::font_size::font_size_px;
use crate::v13::core::text::{
    decode_entities, label_source, layout_label, style, FontKey, InlineSpans, LabelOptions,
    LabelSource, Markup, MeasuredLabel, Measurer, Run,
};
use crate::v13::diagrams::chart_kit::{config_range, js_max, js_min};
use crate::v13::shared::layout::{Rect, RectUnion};

const CANVAS_SCALE: f64 = 10.0;
const FALLBACK_WIDTH: f64 = 960.0;
const FALLBACK_HEIGHT: f64 = 500.0;
const TITLE_BAND: f64 = 30.0;
pub(super) const SECTION_HEADER: f64 = 25.0;
const SECTION_LABEL_X: f64 = 6.0;
const SECTION_LABEL_SIZE: f64 = 12.0;
const SECTION_VALUE_INSET: f64 = 10.0;
const SECTION_VALUE_SIZE: f64 = 10.0;
const SECTION_VALUE_ESTIMATE: f64 = 30.0;
const SECTION_LABEL_GAP: f64 = 10.0;
const SECTION_LABEL_RIGHT_PAD: f64 = 6.0;
const SECTION_LABEL_MIN_WIDTH: f64 = 15.0;
const LEAF_VALUE_BOTTOM_PAD: f64 = 4.0;
const VALUE_SCALE: f64 = 0.6;
const COMPLEX_LEAVES: usize = 20;
const BOLD_WEIGHT: f64 = 700.0;
const NORMAL_WEIGHT: f64 = 400.0;
const MAX_WEIGHT: f64 = 1000.0;
const FILL_SLOTS: usize = 13;
const LABEL_SLOTS: usize = 12;
const ELLIPSIS: &str = "...";

/// `LeafFit`.
#[derive(Clone, Copy, PartialEq)]
struct LeafFit {
    label_size: f64,
    value_size: f64,
    min_label_size: f64,
    min_value_size: f64,
    padding: f64,
    min_box: f64,
    gap: f64,
    complex: bool,
}

const SIMPLE: LeafFit = LeafFit {
    label_size: 38.0,
    value_size: 28.0,
    min_label_size: 8.0,
    min_value_size: 6.0,
    padding: 4.0,
    min_box: 10.0,
    gap: 2.0,
    complex: false,
};

const COMPLEX: LeafFit = LeafFit {
    label_size: 16.0,
    value_size: 14.0,
    min_label_size: 4.0,
    min_value_size: 4.0,
    padding: 2.0,
    min_box: 8.0,
    gap: 1.0,
    complex: true,
};

/// `text-anchor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

impl Anchor {
    fn shift(self) -> f64 {
        match self {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
}

/// `TextAt`.
#[derive(Debug, Clone, Copy)]
struct At {
    x: f64,
    y: f64,
    anchor: Anchor,
    hanging: bool,
}

/// `TreemapText`.
#[derive(Debug, Clone)]
pub(super) struct Text {
    pub text: String,
    pub font: FontKey,
    pub x: f64,
    pub y: f64,
    pub anchor: Anchor,
    /// `dominant-baseline` is `hanging` (else `middle`).
    pub hanging: bool,
    pub bbox: Rect,
    pub block: Option<MeasuredLabel>,
}

/// A section or a leaf.
pub(super) struct Item {
    pub node: usize,
    pub value: f64,
    /// v12's `section<i>` or `leaf<i>` index.
    pub index: usize,
    pub bbox: Rect,
    pub fill: usize,
    pub label_color: usize,
    pub label: Option<Text>,
    pub value_text: Option<Text>,
}

/// `TreemapLayout`.
pub(super) struct Layout {
    pub sections: Vec<Item>,
    pub leaves: Vec<Item>,
    pub title: Option<Text>,
    pub section_stroke: f64,
    pub leaf_stroke: f64,
    pub bounds: Rect,
}

/// `ClassFontOverride`.
#[derive(Default, Clone)]
struct ClassFont {
    family: Option<String>,
    size: Option<String>,
    weight: Option<f64>,
}

/// `weightOf`.
fn weight_of(value: Option<&str>) -> Option<f64> {
    let v = value?.to_lowercase();
    match v.as_str() {
        "bold" | "bolder" => Some(BOLD_WEIGHT),
        "normal" | "lighter" => Some(NORMAL_WEIGHT),
        _ => {
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n: f64 = v.parse().ok()?;
            (1.0..=MAX_WEIGHT).contains(&n).then_some(n)
        }
    }
}

fn style_value(style: &str, colon: Option<usize>) -> Option<String> {
    let colon = colon?;
    let rest = &style[colon + 1..];
    let v = match rest.find(':') {
        Some(i) => &rest[..i],
        None => rest,
    };
    Some(js_trim(v).to_string())
}

/// `parseClassFont`.
fn parse_class_font(styles: &[String]) -> Option<ClassFont> {
    let mut out = ClassFont::default();
    let mut any = false;
    for s in styles {
        let colon = s.find(':');
        let key = js_trim(colon.map_or(s.as_str(), |c| &s[..c]));
        match key {
            "font-size" => {
                out.size = style_value(s, colon);
                any = true;
            }
            "font-family" => {
                out.family = style_value(s, colon).filter(|v| !v.is_empty());
                any = true;
            }
            "font-weight" => {
                out.weight = weight_of(style_value(s, colon).as_deref());
                any = true;
            }
            _ => {}
        }
    }
    // Set means not undefined: a key whose value read as undefined does not count.
    (any && (out.family.is_some() || out.size.is_some() || out.weight.is_some())).then_some(out)
}

/// `applyClassFont`.
fn apply_class_font(o: Option<&ClassFont>, base: &FontKey) -> FontKey {
    let Some(o) = o else { return base.clone() };
    let size = o.size.as_deref().and_then(|s| font_size_px(s, base.size));
    FontKey {
        family: o.family.clone().unwrap_or_else(|| base.family.clone()),
        size: match size {
            Some(s) if s > 0.0 => s,
            _ => base.size,
        },
        weight: o.weight.unwrap_or(base.weight),
    }
}

fn base_style(font: &FontKey) -> u32 {
    if font.weight >= BOLD_WEIGHT {
        style::BOLD
    } else {
        0
    }
}

/// `textWidth`.
fn text_width(m: &Measurer, text: &str, font: &FontKey) -> f64 {
    if text.is_empty() {
        0.0
    } else {
        m.width(text, font, base_style(font))
    }
}

/// `TreemapLabelText`: one line of plain text, or a label for the label layout.
struct LabelText {
    line: Option<String>,
    source: LabelSource,
}

/// `[<&\n\r\t\u00ad\u200b]| {2}|[^\S ]`.
fn plain_special(s: &str) -> bool {
    s.contains("  ")
        || s.chars().any(|c| {
            matches!(c, '<' | '&' | '\n' | '\r' | '\t' | '\u{ad}' | '\u{200b}')
                || (c != ' ' && is_js_space(c))
        })
}

/// The frame every text of one layout reads.
struct Frame<'a> {
    m: &'a Measurer,
    inline: &'a InlineSpans,
    always: bool,
    show_values: bool,
    format: ValueFormat,
    class_fonts: HashMap<String, ClassFont>,
    band: f64,
}

impl Frame<'_> {
    fn class_font(&self, name: Option<&str>, base: &FontKey) -> FontKey {
        match name {
            Some(n) if !self.class_fonts.is_empty() => {
                apply_class_font(self.class_fonts.get(n), base)
            }
            _ => base.clone(),
        }
    }

    fn shows(&self, value: f64) -> bool {
        self.show_values && value != 0.0 && value.is_finite()
    }

    /// `readTreemapLabel`.
    fn read(&self, written: &str, markdown: bool, font: &FontKey) -> LabelText {
        let inner = if markdown && written.len() >= 2 {
            &written[1..written.len() - 1]
        } else {
            written
        };
        let source = label_source(inner, markdown, self.always);
        if source.markup != Markup::Plain {
            return LabelText { line: None, source };
        }
        let plain = !plain_special(written) && !written.contains("$$");
        if plain && js_trim(&source.text) == js_trim(written) {
            return LabelText {
                line: Some(written.to_string()),
                source,
            };
        }
        let decoded = decode_entities(written);
        let read = LabelText { line: None, source };
        let block = self.block(&read, font);
        let one = if block.lines.is_empty() {
            js_trim(&decoded).is_empty()
        } else {
            block.lines.len() == 1
                && block.lines[0].len() == 1
                && !block.lines[0][0].is_box()
                && block.lines[0][0].style == base_style(font)
                && block.lines[0][0].text == js_trim(&decoded)
        };
        if one {
            LabelText {
                line: Some(decoded),
                ..read
            }
        } else {
            read
        }
    }

    /// `blockOf`.
    fn block(&self, label: &LabelText, font: &FontKey) -> MeasuredLabel {
        layout_label(
            &label.source.text,
            font,
            f64::INFINITY,
            self.m,
            LabelOptions {
                markup: label.source.markup,
                style: base_style(font),
                inline: Some(self.inline),
                ..LabelOptions::default()
            },
        )
    }
}

/// `TruncatedText`.
struct Truncated {
    text: String,
    width: f64,
}

/// `truncateWithWidth`.
fn truncate_with_width(
    m: &Measurer,
    text: &str,
    font: &FontKey,
    space: f64,
    known: Option<f64>,
) -> Option<Truncated> {
    let full = known.unwrap_or_else(|| text_width(m, text, font));
    if full <= space {
        return Some(Truncated {
            text: text.to_string(),
            width: full,
        });
    }
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let cut = |n: usize| -> String {
        let mut s: String = chars[..n].iter().collect();
        s.push_str(ELLIPSIS);
        s
    };
    // `probeCut`
    let hi0 = len.saturating_sub(1);
    let (mut lo, mut hi, mut best_text, mut best_width) = (0usize, hi0, String::new(), 0.0);
    if len >= 3 && full > space {
        let est = ((len as f64 * space / full).floor() as usize).clamp(1, hi0);
        let candidate = cut(est);
        let w = text_width(m, &candidate, font);
        if w <= space {
            if est < hi0 {
                let next = cut(est + 1);
                let nw = text_width(m, &next, font);
                if nw > space {
                    return Some(Truncated {
                        text: candidate,
                        width: w,
                    });
                }
                lo = est + 1;
                best_text = next;
                best_width = nw;
            } else {
                lo = est;
                best_text = candidate;
                best_width = w;
            }
        } else if est >= 2 {
            let prev = cut(est - 1);
            let pw = text_width(m, &prev, font);
            if pw <= space {
                return Some(Truncated {
                    text: prev,
                    width: pw,
                });
            }
            hi = est - 2;
        } else {
            hi = 0;
        }
    }
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        let candidate = cut(mid);
        let w = text_width(m, &candidate, font);
        if w <= space {
            lo = mid;
            best_text = candidate;
            best_width = w;
        } else {
            hi = mid - 1;
        }
    }
    if lo > 0 {
        return Some(Truncated {
            text: best_text,
            width: best_width,
        });
    }
    let ew = text_width(m, ELLIPSIS, font);
    (ew <= space).then(|| Truncated {
        text: ELLIPSIS.to_string(),
        width: ew,
    })
}

/// `buildCutLine`. A unit is a character, or none for a box, and its run.
fn build_cut_line(
    runs: &[Run],
    units: &[(Option<char>, usize)],
    count: usize,
    font: &FontKey,
    m: &Measurer,
) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut dots = false;
    for i in 0..count {
        let (c, r) = units[i];
        let joins = i > 0 && units[i - 1].1 == r;
        match (c, out.last_mut()) {
            (Some(c), Some(last)) if joins => last.text.push(c),
            (Some(c), _) => out.push(runs[r].with_text(c.to_string(), 0.0)),
            (None, _) => out.push(runs[r].clone()),
        }
    }
    match out.last_mut().filter(|end| !end.is_box()) {
        Some(end) => end.text.push_str(ELLIPSIS),
        None => {
            // Not bold itself: the text around it is.
            let width = m.width(ELLIPSIS, font, base_style(font));
            out.push(Run::plain(ELLIPSIS.to_string(), 0, width));
            dots = true;
        }
    }
    let read = out.len() - usize::from(dots);
    for run in out[..read].iter_mut().filter(|run| !run.is_box()) {
        run.width = m.width(&run.text, font, run.style);
    }
    out
}

fn line_width(line: &[Run]) -> f64 {
    line.iter().fold(0.0, |s, r| s + r.width)
}

/// `cutRuns`.
fn cut_runs(
    runs: &[Run],
    font: &FontKey,
    m: &Measurer,
    space: f64,
    more: bool,
) -> Option<Vec<Run>> {
    if space <= 0.0 || space.is_nan() {
        return None;
    }
    let mut units: Vec<(Option<char>, usize)> = Vec::new();
    for (r, run) in runs.iter().enumerate() {
        if run.is_box() {
            units.push((None, r));
        } else {
            units.extend(run.text.chars().map(|c| (Some(c), r)));
        }
    }
    let mut lo = 0usize;
    let mut hi = if more {
        units.len()
    } else {
        units.len().saturating_sub(1)
    };
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        if line_width(&build_cut_line(runs, &units, mid, font, m)) <= space {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let line = build_cut_line(runs, &units, lo, font, m);
    (lo > 0 || line_width(&line) <= space).then_some(line)
}

/// `truncateBlock`.
fn truncate_block(
    label: MeasuredLabel,
    font: &FontKey,
    m: &Measurer,
    space: f64,
    one_line: bool,
) -> Option<MeasuredLabel> {
    let kept = if one_line {
        label.lines.len().min(1)
    } else {
        label.lines.len()
    };
    let more = kept < label.lines.len();
    if !more && label.width <= space {
        return Some(label);
    }
    let mut lines = Vec::with_capacity(kept);
    let mut widths = Vec::with_capacity(kept);
    for i in 0..kept {
        let runs = &label.lines[i];
        let last = more && i == kept - 1;
        let fits = !last && label.widths[i] <= space;
        if fits {
            lines.push(runs.clone());
            widths.push(label.widths[i]);
        } else {
            let line = cut_runs(runs, font, m, space, last)?;
            widths.push(line_width(&line));
            lines.push(line);
        }
    }
    let width = widths.iter().fold(0.0f64, |a, &b| js_max(a, b));
    let mut out = MeasuredLabel {
        indents: vec![0.0; lines.len()],
        lines,
        widths,
        width,
        height: 0.0,
        line_height: label.line_height,
        baseline: label.baseline,
        left: false,
        baselines: None,
    };
    out.measure_lines();
    Some(out)
}

/// `placedWithWidth`.
fn placed_with_width(text: String, width: f64, font: &FontKey, at: At) -> Text {
    let shift = at.anchor.shift() * width;
    let top = if at.hanging {
        at.y
    } else {
        at.y - font.size / 2.0
    };
    Text {
        text,
        font: font.clone(),
        x: at.x,
        y: at.y,
        anchor: at.anchor,
        hanging: at.hanging,
        bbox: Rect::new(at.x - shift, top, width, font.size),
        block: None,
    }
}

/// `placed`.
fn placed(text: String, font: &FontKey, m: &Measurer, at: At) -> Text {
    let width = text_width(m, &text, font);
    placed_with_width(text, width, font, at)
}

/// `placedBlock`.
fn placed_block(mut label: MeasuredLabel, font: &FontKey, at: At) -> Text {
    let bbox = Rect::new(
        at.x - at.anchor.shift() * label.width,
        at.y - label.height / 2.0,
        label.width,
        label.height,
    );
    let text = label
        .lines
        .iter()
        .map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    if at.anchor == Anchor::Start {
        label.left = true;
    }
    Text {
        text,
        font: font.clone(),
        x: at.x,
        y: at.y,
        anchor: at.anchor,
        hanging: at.hanging,
        bbox,
        block: Some(label),
    }
}

fn inside(inner: &Rect, outer: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y + inner.height <= outer.y + outer.height
}

/// d3's `scaleOrdinal` with an implicit domain (`Ordinal`).
struct Ordinal {
    index: HashMap<String, usize>,
    n: usize,
    reserved: usize,
}

impl Ordinal {
    fn new(n: usize, reserved: usize) -> Self {
        Ordinal {
            index: HashMap::new(),
            n,
            reserved,
        }
    }

    fn slot(&mut self, key: &str) -> usize {
        let size = self.index.len();
        let i = *self.index.entry(key.to_string()).or_insert(size);
        let r = self.reserved;
        if i < r {
            i
        } else {
            r + (i - r) % (self.n - r)
        }
    }
}

fn rect_of(t: &Tile, band: f64) -> Rect {
    Rect::new(t.x0, t.y0 + band, t.x1 - t.x0, t.y1 - t.y0)
}

fn grow(r: &Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by)
}

/// `layoutTreemap`.
/// `treemapValueOptions`: the values' format, and whether they show.
pub(super) fn value_options(config: &Map) -> (ValueFormat, bool) {
    let format = match config.at("treemap.valueFormat") {
        Some(Value::Str(s)) if !s.is_empty() => ValueFormat::new(s),
        _ => ValueFormat::new(","),
    };
    let shown = !matches!(config.at("treemap.showValues"), Some(Value::Bool(false)));
    (format, shown)
}

/// `layoutTreemap`.
pub(super) fn layout(model: &TreemapModel, ctx: &RenderContext<'_>) -> Layout {
    let c = ctx.config;
    let n = |key: &str, d: f64| config_range(c, &format!("treemap.{key}"), d, 0.0, f64::INFINITY);
    let node_width = n("nodeWidth", 100.0);
    let node_height = n("nodeHeight", 40.0);
    let padding = n("padding", 10.0);
    let diagram_padding = n("diagramPadding", 8.0);
    let (format, show_values) = value_options(c);
    let width = if node_width != 0.0 {
        node_width * CANVAS_SCALE
    } else {
        FALLBACK_WIDTH
    };
    let height = if node_height != 0.0 {
        node_height * CANVAS_SCALE
    } else {
        FALLBACK_HEIGHT
    };
    let theme = &ctx.theme;
    let family = theme.value("fontFamily");
    let font = |size: f64, weight: f64| FontKey {
        family: family.clone(),
        size,
        weight,
    };
    let title_font = font(theme.number("treemapTitleFontSize"), NORMAL_WEIGHT);
    let mut class_fonts = HashMap::new();
    for cl in &model.classes {
        if let Some(f) = parse_class_font(&cl.styles) {
            class_fonts.insert(cl.name.clone(), f);
        }
    }
    let mut frame = Frame {
        m: &ctx.measurer,
        inline: &ctx.inline,
        always: matches!(c.at("markdownAlwaysOn"), Some(Value::Bool(true))),
        show_values,
        format,
        class_fonts,
        band: 0.0,
    };

    // `readTitle`
    let mut title_read: Option<(LabelText, Option<MeasuredLabel>)> = None;
    if let Some(title) = model.title.as_deref().filter(|t| !t.is_empty()) {
        let text = frame.read(title, false, &title_font);
        if text.line.is_some() {
            frame.band = TITLE_BAND;
            title_read = Some((text, None));
        } else {
            let block = frame.block(&text, &title_font);
            frame.band =
                TITLE_BAND + js_max(0.0, block.lines.len() as f64 - 1.0) * block.line_height;
            title_read = Some((text, Some(block)));
        }
    }

    let tree = tile_treemap(model, width, height, padding);
    let complex = tree.leaves.len() > COMPLEX_LEAVES;
    let fit = if complex { COMPLEX } else { SIMPLE };
    let name_of = |t: &Tile| t.node.map_or("", |k| model.nodes[k].name.as_str());
    let mut fills = Ordinal::new(FILL_SLOTS, 1);
    let mut labels = Ordinal::new(LABEL_SLOTS, 0);
    for &t in &tree.branches {
        fills.slot(name_of(&tree.tiles[t]));
    }
    for &t in &tree.branches {
        if tree.tiles[t].node.is_some() {
            labels.slot(name_of(&tree.tiles[t]));
        }
    }
    for &t in &tree.leaves {
        if tree.tiles[t].node.is_some() {
            labels.slot(name_of(&tree.tiles[t]));
        }
    }

    let section_label_font = font(SECTION_LABEL_SIZE, BOLD_WEIGHT);
    let section_value_font = font(SECTION_VALUE_SIZE, NORMAL_WEIGHT);
    let mut sections = Vec::new();
    for (index, &ti) in tree.branches.iter().enumerate() {
        let t = &tree.tiles[ti];
        let Some(k) = t.node else { continue };
        let node = &model.nodes[k];
        let bbox = rect_of(t, frame.band);
        let header_y = bbox.y + SECTION_HEADER / 2.0;
        let show_value = frame.shows(t.value);
        let label_font = frame.class_font(node.class_selector.as_deref(), &section_label_font);
        let space = if show_value {
            bbox.width
                - SECTION_VALUE_INSET
                - SECTION_VALUE_ESTIMATE
                - SECTION_LABEL_GAP
                - SECTION_LABEL_X
        } else {
            bbox.width - SECTION_LABEL_X - SECTION_LABEL_RIGHT_PAD
        };
        let at = At {
            x: bbox.x + SECTION_LABEL_X,
            y: header_y,
            anchor: Anchor::Start,
            hanging: false,
        };
        let label = section_label(
            &frame,
            &node.name,
            node.markdown,
            &label_font,
            js_max(SECTION_LABEL_MIN_WIDTH, space),
            at,
        );
        let value_text = show_value.then(|| {
            placed(
                frame.format.format(t.value),
                &frame.class_font(node.class_selector.as_deref(), &section_value_font),
                frame.m,
                At {
                    x: bbox.x + bbox.width - SECTION_VALUE_INSET,
                    y: header_y,
                    anchor: Anchor::End,
                    hanging: false,
                },
            )
        });
        sections.push(Item {
            node: k,
            value: t.value,
            index,
            fill: fills.slot(&node.name),
            label_color: labels.slot(&node.name),
            label: label.filter(|l| inside(&l.bbox, &bbox)),
            value_text: value_text.filter(|v| inside(&v.bbox, &bbox)),
            bbox,
        });
    }

    let mut leaves = Vec::new();
    for (index, &ti) in tree.leaves.iter().enumerate() {
        let t = &tree.tiles[ti];
        let Some(k) = t.node else { continue };
        let node = &model.nodes[k];
        let bbox = rect_of(t, frame.band);
        let color_key = t.parent.map_or("", |p| name_of(&tree.tiles[p]));
        let (label, value_text) = fit_leaf(&frame, t, model, &bbox, fit, &family);
        leaves.push(Item {
            node: k,
            value: t.value,
            index,
            fill: fills.slot(color_key),
            label_color: labels.slot(&node.name),
            label,
            value_text,
            bbox,
        });
    }

    let title = title_read.map(|(text, block)| {
        let at = At {
            x: width / 2.0,
            y: frame.band / 2.0,
            anchor: Anchor::Middle,
            hanging: false,
        };
        match block {
            Some(b) => placed_block(b, &title_font, at),
            None => placed(text.line.unwrap_or_default(), &title_font, frame.m, at),
        }
    });
    let section_stroke = theme.number("treemapSectionStrokeWidth");
    let leaf_stroke = theme.number("treemapLeafStrokeWidth");

    // `computeBounds`
    let mut b = RectUnion::new();
    for s in &sections {
        b.add(&grow(&s.bbox, section_stroke / 2.0));
        b.add(&Rect::new(s.bbox.x, s.bbox.y, s.bbox.width, SECTION_HEADER));
        for t in s.label.iter().chain(&s.value_text) {
            b.add(&t.bbox);
        }
    }
    for l in &leaves {
        b.add(&grow(&l.bbox, leaf_stroke / 2.0));
        for t in l.label.iter().chain(&l.value_text) {
            b.add(&t.bbox);
        }
    }
    if sections.is_empty() && leaves.is_empty() {
        b.add(&Rect::new(0.0, 0.0, width, height + frame.band));
    }
    if let Some(t) = &title {
        b.add(&t.bbox);
    }
    let bounds = grow(&b.rect(), diagram_padding);
    Layout {
        sections,
        leaves,
        title,
        section_stroke,
        leaf_stroke,
        bounds,
    }
}

/// `sectionLabel`.
fn section_label(
    frame: &Frame<'_>,
    name: &str,
    markdown: bool,
    font: &FontKey,
    space: f64,
    at: At,
) -> Option<Text> {
    let read = frame.read(name, markdown, font);
    if let Some(line) = &read.line {
        let cut = truncate_with_width(frame.m, line, font, space, None)?;
        return (!cut.text.is_empty()).then(|| placed_with_width(cut.text, cut.width, font, at));
    }
    let block = truncate_block(frame.block(&read, font), font, frame.m, space, true)?;
    (!block.lines.is_empty()).then(|| placed_block(block, font, at))
}

/// What a leaf's fitting reads (`LeafFitContext`).
struct LeafCtx<'a, 'f> {
    frame: &'a Frame<'f>,
    value: f64,
    bbox: Rect,
    fit: LeafFit,
    start_size: f64,
    start: FontKey,
    aw: f64,
    ah: f64,
}

impl LeafCtx<'_, '_> {
    fn font_at(&self, size: f64) -> FontKey {
        FontKey {
            family: self.start.family.clone(),
            size,
            weight: self.start.weight,
        }
    }

    fn width(&self, line: &str, size: f64) -> f64 {
        text_width(self.frame.m, line, &self.font_at(size))
    }

    fn value_size_of(&self, size: f64) -> f64 {
        js_max(
            self.fit.min_value_size,
            js_min(self.fit.value_size, js_round(size * VALUE_SCALE)),
        )
    }
}

type Texts = (Option<Text>, Option<Text>);

/// `fitLeaf`.
fn fit_leaf(
    frame: &Frame<'_>,
    t: &Tile,
    model: &TreemapModel,
    bbox: &Rect,
    fit: LeafFit,
    family: &str,
) -> Texts {
    let aw = bbox.width - 2.0 * fit.padding;
    let ah = bbox.height - 2.0 * fit.padding;
    if aw < fit.min_box || ah < fit.min_box {
        return (None, None);
    }
    let node = &model.nodes[t.node.unwrap_or(0)];
    let base = FontKey {
        family: family.to_string(),
        size: fit.label_size,
        weight: NORMAL_WEIGHT,
    };
    let start = frame.class_font(node.class_selector.as_deref(), &base);
    let read = frame.read(&node.name, node.markdown, &start);
    let ctx = LeafCtx {
        frame,
        value: t.value,
        bbox: *bbox,
        fit,
        start_size: start.size.trunc(),
        start,
        aw,
        ah,
    };
    match &read.line {
        Some(line) => fit_single_line(&ctx, line),
        None => fit_block(&ctx, &read),
    }
}

/// `searchLineSize`.
fn search_line_size(
    ctx: &LeafCtx<'_, '_>,
    line: &str,
    lo: f64,
    lo_w: f64,
    upper: f64,
) -> (f64, f64) {
    let (mut best, mut best_w, mut hi) = (lo, lo_w, upper);
    while best < hi {
        let mid = best + ((hi - best) / 2.0).ceil();
        let w = ctx.width(line, mid);
        if w <= ctx.aw {
            best = mid;
            best_w = w;
        } else {
            hi = mid - 1.0;
        }
    }
    (best, best_w)
}

/// `probeLineSize`: a fit, or the new upper bound.
fn probe_line_size(
    ctx: &LeafCtx<'_, '_>,
    line: &str,
    probe: f64,
    hi: f64,
) -> Result<(f64, f64), f64> {
    let probe_w = ctx.width(line, probe);
    if probe_w <= ctx.aw {
        if probe == hi {
            return Ok((probe, probe_w));
        }
        let up_w = ctx.width(line, probe + 1.0);
        if up_w > ctx.aw {
            return Ok((probe, probe_w));
        }
        return Ok(search_line_size(ctx, line, probe + 1.0, up_w, hi));
    }
    let down = probe - 1.0;
    if down < ctx.fit.min_label_size {
        return Err(down);
    }
    let down_w = ctx.width(line, down);
    if down_w <= ctx.aw {
        Ok((down, down_w))
    } else {
        Err(down - 1.0)
    }
}

/// `fitLineSize`.
fn fit_line_size(ctx: &LeafCtx<'_, '_>, line: &str, start: f64) -> (f64, f64) {
    let min = ctx.fit.min_label_size;
    let hi_w = ctx.width(line, start);
    if hi_w <= ctx.aw || start <= min {
        return (start, hi_w);
    }
    let mut hi = start - 1.0;
    let est = (start * ctx.aw / hi_w).floor();
    if est > min {
        match probe_line_size(ctx, line, js_min(hi, est), hi) {
            Ok(r) => return r,
            Err(h) => hi = h,
        }
    }
    let min_w = ctx.width(line, min);
    if min_w > ctx.aw {
        return (min, min_w);
    }
    search_line_size(ctx, line, min, min_w, hi)
}

/// `withLeafValue`.
fn with_leaf_value(
    ctx: &LeafCtx<'_, '_>,
    label: Text,
    label_height: f64,
    size: f64,
    cx: f64,
) -> Texts {
    if !ctx.frame.shows(ctx.value) {
        return (Some(label), None);
    }
    let v_size = ctx.value_size_of(size);
    let top = ctx.bbox.height / 2.0 + label_height / 2.0 + ctx.fit.gap;
    if top + v_size > ctx.bbox.height - LEAF_VALUE_BOTTOM_PAD || v_size < ctx.fit.min_value_size {
        return (Some(label), None);
    }
    let value = placed(
        ctx.frame.format.format(ctx.value),
        &ctx.font_at(v_size),
        ctx.frame.m,
        At {
            x: cx,
            y: ctx.bbox.y + top,
            anchor: Anchor::Middle,
            hanging: true,
        },
    );
    if value.bbox.width <= ctx.aw {
        (Some(label), Some(value))
    } else {
        (Some(label), None)
    }
}

fn leaf_centre(b: &Rect) -> At {
    At {
        x: b.x + b.width / 2.0,
        y: b.y + b.height / 2.0,
        anchor: Anchor::Middle,
        hanging: false,
    }
}

/// `fitSingleLineLeaf`, under a monotone measurer.
fn fit_single_line(ctx: &LeafCtx<'_, '_>, line: &str) -> Texts {
    let fit = ctx.fit;
    if ctx.start_size < fit.min_label_size || (fit.complex && ctx.ah < fit.min_label_size) {
        return (None, None);
    }
    let mut max_size = js_max(
        fit.min_label_size,
        js_min(
            ctx.start_size,
            (ctx.ah - fit.gap - fit.min_value_size).floor(),
        ),
    );
    while max_size > fit.min_label_size && max_size + fit.gap + ctx.value_size_of(max_size) > ctx.ah
    {
        max_size -= 1.0;
    }
    let (size, width) = fit_line_size(ctx, line, max_size);
    let centre = leaf_centre(&ctx.bbox);
    // `placeSingleLine`
    let font = ctx.font_at(size);
    let label = if fit.complex {
        if width <= ctx.aw {
            Some(placed_with_width(line.to_string(), width, &font, centre))
        } else {
            truncate_with_width(ctx.frame.m, line, &font, ctx.aw, Some(width))
                .map(|cut| placed_with_width(cut.text, cut.width, &font, centre))
        }
    } else if width > ctx.aw || ctx.ah < size {
        None
    } else {
        Some(placed_with_width(line.to_string(), width, &font, centre))
    };
    match label {
        Some(l) => with_leaf_value(ctx, l, size, size, centre.x),
        None => (None, None),
    }
}

/// `largestFit` (monotone).
fn largest_fit(
    min: f64,
    start: f64,
    start_fits: bool,
    fits: &dyn Fn(f64) -> bool,
    guess: f64,
) -> f64 {
    if start_fits || start <= min {
        return start;
    }
    let mut lo = min;
    let mut hi = start - 1.0;
    let ask = |wanted: f64, lo: &mut f64, hi: &mut f64| -> bool {
        let size = js_min(*hi, js_max(*lo + 1.0, wanted));
        let ok = fits(size);
        if ok {
            *lo = size;
        } else {
            *hi = size - 1.0;
        }
        ok
    };
    if lo < hi && ask(guess.floor(), &mut lo, &mut hi) && lo < hi {
        ask(lo + 1.0, &mut lo, &mut hi);
    } else if lo < hi {
        let h = hi;
        ask(h, &mut lo, &mut hi);
    }
    while lo < hi {
        let w = lo + ((hi - lo) / 2.0).ceil();
        ask(w, &mut lo, &mut hi);
    }
    lo
}

/// `fitBlockLeaf` (no inline boxes, a monotone measurer).
fn fit_block(ctx: &LeafCtx<'_, '_>, read: &LabelText) -> Texts {
    let block = |s: f64| ctx.frame.block(read, &ctx.font_at(s));
    let fit = ctx.fit;
    let min = fit.min_label_size;
    let has_value = ctx.frame.shows(ctx.value);
    let value_budget = js_min(ctx.ah, ctx.bbox.height - 2.0 * LEAF_VALUE_BOTTOM_PAD);
    let tall_label = |s: f64| block(s).height + fit.gap + ctx.value_size_of(s);
    let tall_value = |s: f64| block(s).height + 2.0 * (fit.gap + ctx.value_size_of(s));
    let size_by = |with_value: bool| -> f64 {
        let wide = block(ctx.start_size).width;
        let width_size = largest_fit(
            min,
            ctx.start_size,
            wide <= ctx.aw,
            &|s| block(s).width <= ctx.aw,
            ctx.start_size * ctx.aw / wide,
        );
        if with_value {
            let high = tall_value(width_size);
            let value_size = largest_fit(
                min,
                width_size,
                high <= value_budget,
                &|s| tall_value(s) <= value_budget,
                width_size * value_budget / high,
            );
            if tall_value(value_size) <= value_budget {
                return value_size;
            }
        }
        let high = tall_label(width_size);
        largest_fit(
            min,
            width_size,
            high <= ctx.ah,
            &|s| tall_label(s) <= ctx.ah,
            width_size * ctx.ah / high,
        )
    };
    let mut size = size_by(has_value);
    if size < min {
        return (None, None);
    }
    let centre = leaf_centre(&ctx.bbox);
    let mut b = block(size);
    let mut label = place_block_label(ctx, b.clone(), size, centre);
    if label.is_none() && has_value {
        size = size_by(false);
        if size >= min {
            b = block(size);
            label = place_block_label(ctx, b.clone(), size, centre);
        }
    }
    match label {
        Some(l) => with_leaf_value(ctx, l, b.height, size, centre.x),
        None => (None, None),
    }
}

/// `placeBlockLabel`.
fn place_block_label(
    ctx: &LeafCtx<'_, '_>,
    b: MeasuredLabel,
    size: f64,
    centre: At,
) -> Option<Text> {
    let fit = ctx.fit;
    let font = ctx.font_at(size);
    if fit.complex {
        if ctx.ah < fit.min_label_size {
            return None;
        }
        let cut = truncate_block(b, &font, ctx.frame.m, ctx.aw, false)?;
        if cut.lines.is_empty() {
            return None;
        }
        let label = placed_block(cut, &font, centre);
        return (label.bbox.height <= ctx.ah).then_some(label);
    }
    if b.width > ctx.aw || ctx.ah < b.height || b.lines.is_empty() {
        return None;
    }
    Some(placed_block(b, &font, centre))
}
