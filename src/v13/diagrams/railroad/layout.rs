//! The railroad custom layout: each expression is a box `width` wide with its track `up` from
//! the top and `down` from the bottom, built bottom-up as v12 built it.
//!
//! Ports `src/layout/{layout,geometry,metrics,text}.ts` and the parts of `src/config.ts` the
//! layout and render read, of `@mermaid-js/diagram-railroad` (the px profile; the cell profile
//! is the text output's).

use std::cell::RefCell;
use std::collections::HashMap;

use super::{Node, NodeKind, RailroadModel, Rule};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::svg::style::{check_css_color, check_font_family, js_trim};
use crate::v13::core::text::{
    decode_entities, label_source, layout_label, FontKey, LabelOptions, Markup, MeasuredLabel,
};
use crate::v13::shared::layout::Rect;

// metrics.ts
const TERMINAL_CORNER_RADIUS: f64 = 10.0;
pub(crate) const SPECIAL_DASH: [f64; 2] = [5.0, 3.0];
const EMPTY_WIDTH: f64 = 200.0;
const EMPTY_HEIGHT: f64 = 100.0;
const NORMAL_WEIGHT: f64 = 400.0;
const BOLD_WEIGHT: f64 = 700.0;
const ON_LINE: f64 = 1e-6;
const MAX_LENGTH: f64 = 1e4;

/// `RailroadMetrics`: the lengths no option sets.
#[derive(Clone, Copy)]
struct Metrics {
    name_gap: f64,
    definition_gap: f64,
    end_gap: f64,
    min_baseline: f64,
    min_rule_height: f64,
}

/// `RAILROAD_METRICS`.
const PX_METRICS: Metrics = Metrics {
    name_gap: 20.0,
    definition_gap: 20.0,
    end_gap: 10.0,
    min_baseline: 20.0,
    min_rule_height: 40.0,
};

/// `RAILROAD_CELL_METRICS`.
const CELL_METRICS: Metrics = Metrics {
    name_gap: 1.0,
    definition_gap: 2.0,
    end_gap: 2.0,
    min_baseline: 0.0,
    min_rule_height: 0.0,
};

/// The rows kept between a choice's main track and the tracks beside it, in cells.
const CELL_MAIN_CLEARANCE: f64 = 2.0;

/// `RAILROAD_CELL_LENGTHS`.
fn cell_lengths(roomy: bool) -> Lengths {
    Lengths {
        padding: if roomy { 2.0 } else { 1.0 },
        vertical_separation: 1.0,
        horizontal_separation: 2.0,
        arc_radius: 1.0,
        marker_radius: 0.0,
        stroke_width: 0.0,
    }
}

/// `RAILROAD_COLOUR_KEYS`: the config key and the theme variable it beats.
pub(crate) const COLOUR_KEYS: [(&str, &str); 11] = [
    ("terminalFill", "railroadTerminalFill"),
    ("terminalStroke", "railroadTerminalStroke"),
    ("terminalTextColor", "railroadTerminalTextColor"),
    ("nonTerminalFill", "railroadNonTerminalFill"),
    ("nonTerminalStroke", "railroadNonTerminalStroke"),
    ("nonTerminalTextColor", "railroadNonTerminalTextColor"),
    ("lineColor", "railroadLineColor"),
    ("markerFill", "railroadMarkerFill"),
    ("specialFill", "railroadSpecialFill"),
    ("specialStroke", "railroadSpecialStroke"),
    ("ruleNameColor", "railroadRuleNameColor"),
];

/// `RailroadLayoutConfig`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lengths {
    pub padding: f64,
    pub vertical_separation: f64,
    pub horizontal_separation: f64,
    pub arc_radius: f64,
    pub marker_radius: f64,
    pub stroke_width: f64,
}

/// `RailroadConfig`.
pub(crate) struct Config {
    pub lengths: Lengths,
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
    /// The usable colours it sets, by index into [`COLOUR_KEYS`].
    pub colours: [Option<String>; 11],
    pub use_max_width: bool,
}

/// `parseFloat`.
fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(crate::v13::core::svg::style::is_js_space);
    for word in ["Infinity", "+Infinity", "-Infinity"] {
        if t.starts_with(word) {
            return if word.starts_with('-') {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
        }
    }
    let b = t.as_bytes();
    let mut j = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        j += 1;
    }
    let digits_from = j;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    let mut mantissa = j > digits_from;
    if j < b.len() && b[j] == b'.' {
        let f = j + 1;
        let mut k = f;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        if k > f || mantissa {
            mantissa = true;
            j = k;
        }
    }
    if !mantissa {
        return f64::NAN;
    }
    if j < b.len() && (b[j] | 0x20) == b'e' {
        let mut k = j + 1;
        if k < b.len() && matches!(b[k], b'+' | b'-') {
            k += 1;
        }
        let e = k;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        if k > e {
            j = k;
        }
    }
    t[..j].parse().unwrap_or(f64::NAN)
}

/// `configLength`.
fn config_length(v: Option<&Value>) -> Option<f64> {
    let n = match v? {
        Value::Num(n) => *n,
        Value::Str(s) => parse_float(s),
        _ => f64::NAN,
    };
    (n.is_finite() && (0.0..MAX_LENGTH).contains(&n)).then_some(n)
}

/// `railroadConfig`.
fn config_of(ctx: &RenderContext<'_>) -> Config {
    let section = match ctx.config.at("railroad") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let get = |k: &str| section.and_then(|m| m.get(k));
    let len = |k: &str, d: f64| config_length(get(k)).unwrap_or(d);
    let mut colours: [Option<String>; 11] = Default::default();
    for (i, (key, _)) in COLOUR_KEYS.iter().enumerate() {
        if let Some(Value::Str(s)) = get(key) {
            colours[i] = check_css_color(js_trim(s)).map(str::to_string);
        }
    }
    let font_family = match get("fontFamily") {
        Some(Value::Str(s)) if !js_trim(s).is_empty() => check_font_family(js_trim(s)),
        _ => None,
    };
    Config {
        lengths: Lengths {
            padding: len("padding", 10.0),
            vertical_separation: len("verticalSeparation", 8.0),
            horizontal_separation: len("horizontalSeparation", 10.0),
            arc_radius: len("arcRadius", 10.0),
            marker_radius: len("markerRadius", 5.0),
            stroke_width: len("strokeWidth", 2.0),
        },
        font_family,
        font_size: config_length(get("fontSize")),
        colours,
        use_max_width: !matches!(get("useMaxWidth"), Some(Value::Bool(false))),
    }
}

// types.ts

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Segment {
    Line(f64, f64),
    /// radius, sweep, x, y.
    Arc(f64, bool, f64, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrackPath {
    pub start: (f64, f64),
    pub segments: Vec<Segment>,
}

/// `Track`: v12's path builder.
struct Track(TrackPath);

impl Track {
    fn from(x: f64, y: f64) -> Track {
        Track(TrackPath {
            start: (x, y),
            segments: Vec::new(),
        })
    }
    fn line_to(mut self, x: f64, y: f64) -> Track {
        self.0.segments.push(Segment::Line(x, y));
        self
    }
    fn arc_to(mut self, r: f64, sweep: bool, x: f64, y: f64) -> Track {
        self.0.segments.push(Segment::Arc(r, sweep, x, y));
        self
    }
    fn done(self) -> TrackPath {
        self.0
    }
}

/// `PlacedText`.
pub(crate) struct PlacedText {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub centred: bool,
    pub r#box: Rect,
    pub label: Option<MeasuredLabel>,
}

/// `TrackBox`.
pub(crate) struct TrackBox {
    pub width: f64,
    pub height: f64,
    pub corner_radius: f64,
    pub dash: bool,
}

/// `RailroadExpressionLayout`.
pub(crate) struct Expr<'m> {
    pub kind: NodeKind,
    pub ast: &'m str,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub up: f64,
    pub down: f64,
    pub children: Vec<Expr<'m>>,
    pub paths: Vec<TrackPath>,
    pub paths_after: Vec<usize>,
    pub r#box: Option<TrackBox>,
    pub text: Option<PlacedText>,
}

impl Expr<'_> {
    fn height(&self) -> f64 {
        self.up + self.down
    }
}

pub(crate) struct Marker {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// `RailroadRuleLayout`.
pub(crate) struct RuleLayout<'m> {
    pub ast: &'m str,
    pub origin_y: f64,
    pub label: PlacedText,
    pub start: Marker,
    pub end: Marker,
    pub definition: Expr<'m>,
    pub lead_in: TrackPath,
    pub lead_out: TrackPath,
    pub width: f64,
    pub height: f64,
}

/// `RailroadLayout`.
pub(crate) struct Layout<'m> {
    pub config: Config,
    pub rules: Vec<RuleLayout<'m>>,
    pub bounds: Rect,
}

// text.ts

fn is_xml_break(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
}

/// `drawnText` and `oneLine`: each tab and line break a space.
fn one_line_text(text: &str) -> String {
    text.replace(is_xml_break, " ")
}

fn is_blank_text(text: &str) -> bool {
    text.chars().all(|c| c == ' ' || is_xml_break(c))
}

/// `keepsSpaces`.
pub(crate) fn keeps_spaces(text: &str) -> bool {
    !is_blank_text(text)
        && (text.starts_with(' ')
            || text.ends_with(' ')
            || text.contains("  ")
            || text.contains(is_xml_break))
}

fn is_formatted(label: &MeasuredLabel) -> bool {
    label.lines.len() != 1 || label.lines[0].iter().any(|r| r.style != 0 || !r.is_plain())
}

fn plain_text(label: &MeasuredLabel) -> String {
    label
        .lines
        .iter()
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

// layout.ts

/// `layoutRailroad`.
pub(crate) fn layout<'m>(model: &'m RailroadModel, ctx: &RenderContext<'_>) -> Layout<'m> {
    let mut config = config_of(ctx);
    let cells = ctx.units.cells;
    if cells {
        config.lengths = cell_lengths(ctx.ascii.roomy);
    }
    let o = config.lengths;
    let text = FontKey {
        family: config
            .font_family
            .clone()
            .unwrap_or_else(|| ctx.theme.value("fontFamily")),
        size: config
            .font_size
            .unwrap_or_else(|| ctx.theme.number("fontSize")),
        weight: NORMAL_WEIGHT,
    };
    if model.rules.is_empty() {
        let canvas = Rect {
            x: 0.0,
            y: 0.0,
            width: EMPTY_WIDTH,
            height: EMPTY_HEIGHT,
        };
        return Layout {
            config,
            rules: Vec::new(),
            bounds: canvas,
        };
    }
    let rule_font = FontKey {
        weight: BOLD_WEIGHT,
        ..text.clone()
    };
    let placer = Placer {
        o,
        ctx,
        m: if cells { CELL_METRICS } else { PX_METRICS },
        // In cells a text takes the row of its track, whatever its font.
        line_height: if cells {
            0.0
        } else {
            ctx.measurer.metrics(&text).line_height
        },
        font: text,
        rule_font,
        widths: RefCell::new(HashMap::new()),
        markdown_always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let mut rules = Vec::with_capacity(model.rules.len());
    let mut y = o.padding;
    let mut widest: f64 = 0.0;
    for rule in &model.rules {
        let r = placer.rule(rule, y);
        y += r.height + o.vertical_separation;
        widest = widest.max(r.width);
        rules.push(r);
    }
    let width = widest + 2.0 * o.padding;
    let height = y + o.padding;
    let mut b = BoxUnion::new();
    b.add(0.0, 0.0, width, height);
    let half = o.stroke_width / 2.0;
    for r in &rules {
        visit_rule(r, &mut b, half);
    }
    Layout {
        config,
        rules,
        bounds: b.rect(),
    }
}

/// `Box`: the union of rectangles.
struct BoxUnion {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

impl BoxUnion {
    fn new() -> Self {
        BoxUnion {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }
    fn add(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.x0 = js_min(self.x0, x);
        self.y0 = js_min(self.y0, y);
        self.x1 = js_max(self.x1, x + w);
        self.y1 = js_max(self.y1, y + h);
    }
    /// `shifted(r, dx, dy, grow)` added.
    fn add_shifted(&mut self, r: &Rect, dx: f64, dy: f64, grow: f64) {
        self.add(
            r.x + dx - grow,
            r.y + dy - grow,
            r.width + 2.0 * grow,
            r.height + 2.0 * grow,
        );
    }
    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// `pathBox`.
fn path_box(p: &TrackPath) -> Rect {
    let mut b = BoxUnion::new();
    b.add(p.start.0, p.start.1, 0.0, 0.0);
    for s in &p.segments {
        let (x, y) = match *s {
            Segment::Line(x, y) | Segment::Arc(_, _, x, y) => (x, y),
        };
        b.add(x, y, 0.0, 0.0);
    }
    b.rect()
}

/// `visitRule`, adding each drawn part (stroked ones grown by `half`).
fn visit_rule(rule: &RuleLayout<'_>, b: &mut BoxUnion, half: f64) {
    let oy = rule.origin_y;
    b.add_shifted(&rule.label.r#box, 0.0, oy, 0.0);
    for m in [&rule.start, &rule.end] {
        let r = Rect {
            x: m.cx - m.r,
            y: m.cy - m.r,
            width: 2.0 * m.r,
            height: 2.0 * m.r,
        };
        b.add_shifted(&r, 0.0, oy, 0.0);
    }
    for p in [&rule.lead_in, &rule.lead_out] {
        b.add_shifted(&path_box(p), 0.0, oy, half);
    }
    let mut stack = vec![(&rule.definition, rule.definition.x, oy + rule.definition.y)];
    while let Some((e, dx, dy)) = stack.pop() {
        for p in &e.paths {
            b.add_shifted(&path_box(p), dx, dy, half);
        }
        if let Some(bx) = &e.r#box {
            let r = Rect {
                x: 0.0,
                y: 0.0,
                width: bx.width,
                height: bx.height,
            };
            b.add_shifted(&r, dx, dy, half);
        }
        if let Some(t) = &e.text {
            b.add_shifted(&t.r#box, dx, dy, 0.0);
        }
        for c in e.children.iter().rev() {
            stack.push((c, dx + c.x, dy + c.y));
        }
    }
}

struct Placer<'c> {
    o: Lengths,
    m: Metrics,
    ctx: &'c RenderContext<'c>,
    font: FontKey,
    rule_font: FontKey,
    line_height: f64,
    widths: RefCell<HashMap<String, f64>>,
    markdown_always: bool,
}

/// A laid-out expression before its parent places it.
fn sized<'m>(kind: NodeKind, ast: &'m str, width: f64, up: f64, down: f64) -> Expr<'m> {
    Expr {
        kind,
        ast,
        x: 0.0,
        y: 0.0,
        width,
        up,
        down,
        children: Vec::new(),
        paths: Vec::new(),
        paths_after: Vec::new(),
        r#box: None,
        text: None,
    }
}

fn at(mut e: Expr<'_>, x: f64, y: f64) -> Expr<'_> {
    e.x = x;
    e.y = y;
    e
}

fn on_side(d: f64) -> i8 {
    if d.abs() <= ON_LINE {
        0
    } else if d > 0.0 {
        1
    } else {
        -1
    }
}

/// `cellText`: controls and line separators as spaces.
pub(super) fn cell_text(text: &str) -> String {
    let blank = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    text.replace(blank, " ")
}

/// `pxGuard`: makes room for the arcs on either side of a choice's main track; gives the
/// track.
fn px_guard(items: &[Expr<'_>], tops: &mut [f64], side: &[i8], centre: f64, r: f64) -> f64 {
    let mut near_above = f64::INFINITY;
    let mut near_below = f64::INFINITY;
    for (i, it) in items.iter().enumerate() {
        let d = (tops[i] + it.up - centre).abs();
        if side[i] < 0 {
            near_above = js_min(near_above, d);
        } else if side[i] > 0 {
            near_below = js_min(near_below, d);
        }
    }
    let raise = if near_above < 2.0 * r {
        2.0 * r - near_above
    } else {
        0.0
    };
    let lower = if near_below < 2.0 * r {
        2.0 * r - near_below
    } else {
        0.0
    };
    let main = centre + raise;
    for (i, it) in items.iter().enumerate() {
        if side[i] == 0 {
            tops[i] = main - it.up;
        } else if side[i] > 0 {
            tops[i] = tops[i] + raise + lower;
        }
    }
    main
}

/// `cellGuard`: the same in whole cells.
fn cell_guard(items: &[Expr<'_>], tops: &mut [f64], side: &[i8], centre: f64) -> f64 {
    let mut main = if side.contains(&0) {
        js_round(centre)
    } else {
        centre.ceil()
    };
    let mut above = f64::NEG_INFINITY;
    for (i, it) in items.iter().enumerate() {
        if side[i] < 0 {
            above = js_max(above, tops[i] + it.up + it.down);
        }
    }
    let raise = js_max(0.0, above + CELL_MAIN_CLEARANCE - main);
    main += raise;
    let mut below = f64::INFINITY;
    for (i, it) in items.iter().enumerate() {
        if side[i] == 0 {
            tops[i] = main - it.up;
        } else if side[i] > 0 {
            tops[i] += raise;
            below = js_min(below, tops[i]);
        }
    }
    let lower = js_max(0.0, main + CELL_MAIN_CLEARANCE - below);
    for (top, _) in tops.iter_mut().zip(side).filter(|(_, &s)| s > 0) {
        *top += lower;
    }
    main
}

impl Placer<'_> {
    fn width(&self, text: &str) -> f64 {
        if let Some(&w) = self.widths.borrow().get(text) {
            return w;
        }
        let w = if self.ctx.units.cells {
            // One column more: a box is drawn from cell to cell.
            self.ctx.measurer.width(&cell_text(text), &self.font, 0) + 1.0
        } else {
            self.ctx.measurer.width(text, &self.font, 0)
        };
        self.widths.borrow_mut().insert(text.to_string(), w);
        w
    }

    fn rule<'m>(&self, rule: &'m Rule, y: f64) -> RuleLayout<'m> {
        let Lengths {
            padding,
            marker_radius: m_r,
            ..
        } = self.o;
        let name = format!("{} =", rule.name);
        let cells = self.ctx.units.cells;
        let shown = if cells {
            cell_text(&name)
        } else {
            name.clone()
        };
        let name_width = self.ctx.measurer.width(&shown, &self.rule_font, 0);
        let marker_x = name_width + self.m.name_gap;
        let def_x = marker_x + self.m.definition_gap;
        let def = self.expression(&rule.definition);
        let baseline = js_max(self.m.min_baseline, def.up);
        let def_y = baseline - def.up;
        let def_end = def_x + def.width;
        let end_x = def_end + self.m.end_gap;
        let vm = self.ctx.measurer.metrics(&self.rule_font);
        let label = PlacedText {
            text: name,
            x: 0.0,
            y: baseline,
            centred: false,
            r#box: Rect {
                x: 0.0,
                y: baseline - vm.ascent,
                width: name_width,
                height: vm.ascent + vm.descent,
            },
            label: None,
        };
        let def_h = def.height();
        RuleLayout {
            ast: &rule.ast,
            origin_y: y,
            label,
            start: Marker {
                cx: marker_x,
                cy: baseline,
                r: m_r,
            },
            end: Marker {
                cx: end_x,
                cy: baseline,
                r: m_r,
            },
            definition: at(def, def_x, def_y),
            lead_in: Track::from(marker_x + m_r, baseline)
                .line_to(def_x, baseline)
                .done(),
            lead_out: Track::from(def_end, baseline)
                .line_to(end_x - m_r, baseline)
                .done(),
            width: end_x + m_r,
            height: js_max(
                self.m.min_rule_height,
                def_y + def_h + if cells { 1.0 } else { 2.0 * padding },
            ),
        }
    }

    fn expression<'m>(&self, node: &'m Node) -> Expr<'m> {
        match node.kind {
            NodeKind::Terminal => self.leaf(node, &node.text, TERMINAL_CORNER_RADIUS, false, None),
            NodeKind::Nonterminal => self.leaf(node, &node.text, 0.0, false, None),
            NodeKind::Special => self.special(node),
            NodeKind::Sequence => {
                let items = node.children.iter().map(|c| self.expression(c)).collect();
                self.sequence(node, items)
            }
            NodeKind::Choice => {
                let items = node.children.iter().map(|c| self.expression(c)).collect();
                self.choice(node, items)
            }
            NodeKind::Optional => self.optional(node, self.expression(&node.children[0])),
            NodeKind::Repetition => {
                self.repetition(node, self.expression(&node.children[0]), node.min == 0.0)
            }
        }
    }

    fn leaf<'m>(
        &self,
        node: &'m Node,
        written: &str,
        corner_radius: f64,
        dash: bool,
        drawn: Option<(String, Option<MeasuredLabel>)>,
    ) -> Expr<'m> {
        let (text, label) = match drawn {
            Some((t, l)) => (t, l),
            None => (written.to_string(), None),
        };
        let padding = self.o.padding;
        let (tw, th) = match &label {
            Some(l) => (l.width, l.height),
            None => self.text_size(node, &text),
        };
        let width = tw + 2.0 * padding;
        let h = th + 2.0 * padding;
        let mut e = sized(node.kind, &node.ast, width, h / 2.0, h / 2.0);
        e.r#box = Some(TrackBox {
            width,
            height: h,
            corner_radius,
            dash,
        });
        e.text = Some(PlacedText {
            text,
            x: width / 2.0,
            y: h / 2.0,
            centred: true,
            r#box: Rect {
                x: width / 2.0 - tw / 2.0,
                y: h / 2.0 - th / 2.0,
                width: tw,
                height: th,
            },
            label,
        });
        e
    }

    fn text_size(&self, node: &Node, text: &str) -> (f64, f64) {
        if node.kind == NodeKind::Terminal && !self.ctx.units.cells {
            if is_blank_text(text) {
                return (0.0, 0.0);
            }
            return (self.width(&one_line_text(text)), self.line_height);
        }
        (self.width(text), self.line_height)
    }

    fn special<'m>(&self, node: &'m Node) -> Expr<'m> {
        if node.literal {
            let written = format!("? {} ?", one_line_text(&node.text));
            return self.leaf(node, &written, 0.0, true, None);
        }
        let source = label_source(&node.text, false, self.markdown_always);
        let written = format!("? {} ?", source.text);
        let label = layout_label(
            &one_line_text(&written),
            &self.font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        let formatted = is_formatted(&label);
        let as_written = !formatted && source.markup == Markup::Plain && !source.text.contains('<');
        let text = if as_written {
            decode_entities(&written)
        } else {
            plain_text(&label)
        };
        let drawn = (text, (formatted && !self.ctx.units.cells).then_some(label));
        self.leaf(node, &written, 0.0, true, Some(drawn))
    }

    fn sequence<'m>(&self, node: &'m Node, items: Vec<Expr<'m>>) -> Expr<'m> {
        let hs = self.o.horizontal_separation;
        let n = items.len();
        let mut up: f64 = 0.0;
        let mut down: f64 = 0.0;
        let mut width = n.saturating_sub(1) as f64 * hs;
        for r in &items {
            width += r.width;
            up = js_max(up, r.up);
            down = js_max(down, r.down);
        }
        let mut e = sized(node.kind, &node.ast, width, up, down);
        let mut x = 0.0;
        for (i, r) in items.into_iter().enumerate() {
            let rw = r.width;
            let ry = up - r.up;
            e.children.push(at(r, x, ry));
            if i + 1 < n {
                e.paths
                    .push(Track::from(x + rw, up).line_to(x + rw + hs, up).done());
            }
            x += rw + hs;
        }
        e.paths_after = (0..n).map(|i| usize::from(i + 1 < n)).collect();
        e
    }

    fn choice<'m>(&self, node: &'m Node, items: Vec<Expr<'m>>) -> Expr<'m> {
        let vs = self.o.vertical_separation;
        let r = self.o.arc_radius;
        let n = items.len();
        let mut max_width: f64 = 0.0;
        let mut total = n.saturating_sub(1) as f64 * vs;
        for it in &items {
            max_width = js_max(max_width, it.width);
            total += it.height();
        }
        let width = max_width + 4.0 * r;
        let mut centre = total / 2.0;
        let mut tops = Vec::with_capacity(n);
        let mut y = 0.0;
        for it in &items {
            tops.push(y);
            y += it.height() + vs;
        }
        let side: Vec<i8> = items
            .iter()
            .enumerate()
            .map(|(i, it)| on_side(tops[i] + it.up - centre))
            .collect();
        centre = if self.ctx.units.cells {
            cell_guard(&items, &mut tops, &side, centre)
        } else {
            px_guard(&items, &mut tops, &side, centre, r)
        };
        let mut bottom: f64 = 0.0;
        for (i, it) in items.iter().enumerate() {
            bottom = js_max(bottom, tops[i] + it.height());
        }
        let mut e = sized(node.kind, &node.ast, width, centre, bottom - centre);
        for (i, it) in items.into_iter().enumerate() {
            let top = tops[i];
            let ty = top + it.up;
            let x = 2.0 * r + (max_width - it.width) / 2.0;
            let exit = x + it.width;
            e.children.push(at(it, x, top));
            if side[i] == 0 {
                e.paths.push(Track::from(0.0, centre).line_to(x, ty).done());
                e.paths
                    .push(Track::from(exit, ty).line_to(width, centre).done());
                continue;
            }
            let below = side[i] > 0;
            let toward = if below { r } else { -r };
            e.paths.push(
                Track::from(0.0, centre)
                    .arc_to(r, below, r, centre + toward)
                    .line_to(r, ty - toward)
                    .arc_to(r, !below, 2.0 * r, ty)
                    .line_to(x, ty)
                    .done(),
            );
            e.paths.push(
                Track::from(exit, ty)
                    .line_to(width - 2.0 * r, ty)
                    .arc_to(r, !below, width - r, ty - toward)
                    .line_to(width - r, centre + toward)
                    .arc_to(r, below, width, centre)
                    .done(),
            );
        }
        e.paths_after = vec![2; n];
        e
    }

    fn gap(&self) -> f64 {
        js_max(2.0 * self.o.arc_radius, self.o.vertical_separation)
    }

    fn bypass(&self, width: f64, track: f64) -> TrackPath {
        let r = self.o.arc_radius;
        Track::from(0.0, track)
            .arc_to(r, false, r, track - r)
            .line_to(r, r)
            .arc_to(r, true, 2.0 * r, 0.0)
            .line_to(width - 2.0 * r, 0.0)
            .arc_to(r, true, width - r, r)
            .line_to(width - r, track - r)
            .arc_to(r, false, width, track)
            .done()
    }

    fn stubs(&self, width: f64, inner_width: f64, track: f64) -> [TrackPath; 2] {
        let ex = 2.0 * self.o.arc_radius;
        [
            Track::from(0.0, track).line_to(ex, track).done(),
            Track::from(ex + inner_width, track)
                .line_to(width, track)
                .done(),
        ]
    }

    fn optional<'m>(&self, node: &'m Node, inner: Expr<'m>) -> Expr<'m> {
        let r = self.o.arc_radius;
        let width = inner.width + 4.0 * r;
        let top = self.gap();
        let track = top + inner.up;
        let mut e = sized(node.kind, &node.ast, width, track, inner.down);
        let [a, b] = self.stubs(width, inner.width, track);
        e.paths = vec![a, b, self.bypass(width, track)];
        e.children.push(at(inner, 2.0 * r, top));
        e.paths_after = vec![0];
        e
    }

    fn repetition<'m>(&self, node: &'m Node, inner: Expr<'m>, skippable: bool) -> Expr<'m> {
        let r = self.o.arc_radius;
        let width = inner.width + 4.0 * r;
        let top = if skippable { self.gap() } else { 0.0 };
        let track = top + inner.up;
        let ex = 2.0 * r;
        let exit = ex + inner.width;
        let lp = top + inner.height() + self.gap() - r;
        let back = Track::from(exit, track)
            .arc_to(r, true, exit + r, track + r)
            .line_to(exit + r, lp)
            .arc_to(r, true, exit, lp + r)
            .line_to(ex, lp + r)
            .arc_to(r, true, r, lp)
            .line_to(r, track + r)
            .arc_to(r, true, ex, track)
            .done();
        let mut e = sized(node.kind, &node.ast, width, track, lp + r - track);
        let [a, b] = self.stubs(width, inner.width, track);
        e.paths = vec![a, b, back];
        if skippable {
            e.paths.push(self.bypass(width, track));
        }
        e.children.push(at(inner, ex, top));
        e.paths_after = vec![0];
        e
    }
}
