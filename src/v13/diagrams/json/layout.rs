//! The JSON diagram's layout, in px or cells: `packages/diagram-json/src/layout/` (`boxes.ts`,
//! `layout.ts`, `metrics.ts`, `wrap.ts`, `align.ts`). The boxes of rows are measured, joined by
//! edges that leave from their rows' ports, laid out with `layered` and aligned rank by rank;
//! [`super::alias`] then routes the edges of YAML aliases, which text leaves out.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::alias::{route_aliases, AliasEdge};
use super::model::{AliasTarget, JsonModel, Node, Val};
use super::parser::ROOT_PATH;
use crate::v13::core::config::value::Value;
use crate::v13::core::layout::types::{
    Dir, EdgePort, EdgeRouting, Ends, Heads, LayoutEdge, LayoutGraph, LayoutModel, LayoutModelNode,
    LayoutNode, LayoutSpacing, PortSide, RoutePoint, Side,
};
use crate::v13::core::layout::units::UnitProfile;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::surrogates::lone_surrogate;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::style::check_color;
use crate::v13::core::text::label::Run;
use crate::v13::core::text::measurer::Measurer;
use crate::v13::core::text::{style, FontKey, MeasuredLabel};
use crate::v13::diagrams::flowchart::document::{layout, StyleCache};
use crate::v13::shared::svg::graph::text_style;

/// `JSON_METRICS` (px).
pub(super) mod m {
    pub const PAD_X: f64 = 14.0;
    pub const ROW_PAD_Y: f64 = 8.0;
    pub const HEADER_PAD_Y: f64 = 10.0;
    pub const COLUMN_GAP: f64 = 16.0;
    pub const SWATCH: f64 = 12.0;
    pub const SWATCH_GAP: f64 = 8.0;
    pub const SWATCH_RADIUS: f64 = 3.0;
    pub const HEADER_WEIGHT: f64 = 700.0;
    pub const RULE: f64 = 1.0;
    pub const EDGE: f64 = 1.5;
    pub const PORT_RADIUS: f64 = 4.0;
    pub const PORT_RING: f64 = 2.0;
    pub const DOT: f64 = 4.0;
    pub const DOT_GAP: f64 = 3.0;
    /// `fold.after`: an 8 px gap, the three dots and their two gaps (`fold.before` is 0).
    pub const FOLD_AFTER: f64 = 8.0 + 3.0 * 4.0 + 2.0 * 3.0;
    pub const DIAGRAM_PADDING: f64 = 8.0;
}

/// `JsonBoxMetrics`: the lengths a box is measured with.
struct BoxMetrics {
    pad_x: f64,
    row_pad_y: f64,
    header_pad_y: f64,
    column_gap: f64,
    /// A colour value's square and its gap.
    swatch: f64,
    swatch_gap: f64,
    fold_before: f64,
    fold_after: f64,
    spacing: (f64, f64, f64),
    diagram_padding: f64,
    /// The border's thickness inside the box, and the header's rule.
    frame: f64,
    header_rule: f64,
}

/// `JSON_METRICS`.
const PX: BoxMetrics = BoxMetrics {
    pad_x: m::PAD_X,
    row_pad_y: m::ROW_PAD_Y,
    header_pad_y: m::HEADER_PAD_Y,
    column_gap: m::COLUMN_GAP,
    swatch: m::SWATCH,
    swatch_gap: m::SWATCH_GAP,
    fold_before: 0.0,
    fold_after: m::FOLD_AFTER,
    spacing: (24.0, 80.0, 20.0),
    diagram_padding: m::DIAGRAM_PADDING,
    frame: 0.0,
    header_rule: 0.0,
};

/// `FOLD_MARKER`: what text draws before a folded value.
pub(super) const FOLD_MARKER: &str = "+ ";

/// `cellMetrics`.
fn cell_metrics(units: &UnitProfile) -> BoxMetrics {
    let b = &units.builder;
    BoxMetrics {
        pad_x: b.node_pad.0,
        row_pad_y: 0.0,
        header_pad_y: 0.0,
        column_gap: 2.0,
        swatch: 0.0,
        swatch_gap: 0.0,
        fold_before: FOLD_MARKER.len() as f64,
        fold_after: 0.0,
        spacing: b.spacing,
        diagram_padding: b.diagram_padding,
        frame: 1.0,
        header_rule: 1.0,
    }
}

/// `RowKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum RowKind {
    String,
    Number,
    Boolean,
    Null,
    Summary,
    Empty,
    /// A YAML alias of an object or an array.
    Alias,
}

impl RowKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            RowKind::String => "string",
            RowKind::Number => "number",
            RowKind::Boolean => "boolean",
            RowKind::Null => "null",
            RowKind::Summary => "summary",
            RowKind::Empty => "empty",
            RowKind::Alias => "alias",
        }
    }
}

/// `JsonRow`.
pub(super) struct JsonRow<'m> {
    pub path: &'m str,
    pub ast: &'m str,
    pub key: Option<String>,
    pub index: bool,
    /// The value's text, a literal block's lines apart from each other.
    pub lines: Vec<String>,
    pub kind: RowKind,
    /// A YAML alias, drawn with its `*name`.
    pub alias: bool,
    /// The text that may name a colour.
    pub swatch: Option<&'m str>,
    /// The object or the array a YAML alias names.
    pub target: Option<usize>,
    /// The boxes a YAML alias leads to.
    pub aliases: Vec<&'m str>,
    /// The boxes that draw the value; empty when it has none.
    pub children: Vec<&'m str>,
    pub folded: bool,
}

/// `JsonBox`.
pub(super) struct JsonBox<'m> {
    pub path: &'m str,
    pub ast: &'m str,
    pub depth: usize,
    pub header: Option<String>,
    pub rows: Vec<JsonRow<'m>>,
    pub stub: bool,
}

/// `drawn`: a string with each character a line of text cannot hold written as its JSON escape.
pub(super) fn drawn(text: &str) -> String {
    let needs = |c: char| (c as u32) <= 0x1f || c == '\u{7f}' || lone_surrogate(c).is_some();
    if !text.chars().any(needs) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if !needs(c) {
            out.push(c);
            continue;
        }
        match c {
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => {
                let unit = lone_surrogate(c).unwrap_or(c as u32);
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// `fansOut`: every item of a non-empty array is a non-empty object or array.
fn fans_out(nodes: &[Node], node: &Node) -> bool {
    match &node.value {
        Val::Array(items) => !items.is_empty() && items.iter().all(|&i| nodes[i].nested()),
        _ => false,
    }
}

/// `cell`: a value as its row draws it. An alias of an object or an array is its name.
fn cell(value: &Val) -> (String, RowKind) {
    match value {
        Val::Str(s) | Val::Lines(s) => (drawn(s), RowKind::String),
        Val::Alias { name, .. } => (format!("*{name}"), RowKind::Alias),
        Val::Num(t) => (t.clone(), RowKind::Number),
        Val::Bool(b) => (b.to_string(), RowKind::Boolean),
        Val::Null => ("null".into(), RowKind::Null),
        Val::Object(m) if m.is_empty() => ("{ }".into(), RowKind::Empty),
        Val::Object(m) => (format!("{{{}}}", count(m.len(), "key")), RowKind::Summary),
        Val::Array(a) if a.is_empty() => ("[ ]".into(), RowKind::Empty),
        Val::Array(a) => (format!("[{}]", count(a.len(), "item")), RowKind::Summary),
    }
}

/// `row`: the row of the value `nodes[value]`, its boxes still to come.
fn row(nodes: &[Node], value: usize, key: Option<String>, index: bool) -> JsonRow<'_> {
    let node = &nodes[value];
    // `aliasCell`: an alias of a scalar or of an empty value draws the value.
    let (name, shown) = match &node.value {
        Val::Alias {
            name,
            target: AliasTarget::Scalar(v),
        } => (Some(name), v.as_ref()),
        Val::Alias {
            name,
            target: AliasTarget::Value(v),
        } if !nodes[*v].nested() => (Some(name), &nodes[*v].value),
        v => (None, v),
    };
    let (mut lines, kind) = match shown {
        Val::Lines(s) => (
            s.strip_suffix('\n')
                .unwrap_or(s)
                .split('\n')
                .map(drawn)
                .collect(),
            RowKind::String,
        ),
        v => {
            let (text, kind) = cell(v);
            (vec![text], kind)
        }
    };
    if let (Some(name), Some(last)) = (name, lines.last_mut()) {
        // `markedCell`.
        if !last.is_empty() {
            last.push(' ');
        }
        last.push_str(&format!("(*{name})"));
    }
    JsonRow {
        path: &node.path,
        ast: &node.ast,
        key,
        index,
        lines,
        kind,
        alias: matches!(node.value, Val::Alias { .. }),
        swatch: match shown {
            Val::Str(s) => Some(s),
            // One line of a literal block still names a colour, but not an alias's.
            Val::Lines(s) if name.is_none() => Some(s.strip_suffix('\n').unwrap_or(s)),
            _ => None,
        },
        target: match node.value {
            Val::Alias {
                target: AliasTarget::Value(v),
                ..
            } if nodes[v].nested() => Some(v),
            _ => None,
        },
        aliases: Vec::new(),
        children: Vec::new(),
        folded: false,
    }
}

/// The boxes an alias of `nodes[target]` leads to (`resolvedTargets`), those of an array that
/// fans out one per item.
fn alias_targets<'m, 'd>(
    nodes: &'m [Node],
    target: usize,
    drawn: &'d HashSet<&'m str>,
) -> impl Iterator<Item = &'m str> + use<'m, 'd> {
    let node = &nodes[target];
    let whole = drawn.contains(node.ast.as_str());
    let items: &[usize] = match &node.value {
        Val::Array(items) if !whole && fans_out(nodes, node) => items,
        _ => &[],
    };
    let one = whole.then_some(node.ast.as_str());
    let each = items.iter().map(|&i| nodes[i].ast.as_str());
    one.into_iter().chain(each.filter(|a| drawn.contains(a)))
}

/// `Pending`: a box still to add.
#[derive(Clone)]
struct Pending {
    value: usize,
    depth: usize,
    name: String,
    header: Option<String>,
    open: bool,
    stub: bool,
}

/// `JsonFolds`.
struct Folds<'m> {
    folded: HashSet<&'m str>,
    expanded: HashSet<&'m str>,
    depth: Option<f64>,
}

impl Folds<'_> {
    fn too_deep(&self, b: &Pending) -> bool {
        self.depth.is_some_and(|d| b.depth as f64 > d) && !b.open
    }
}

/// `jsonBoxes`: the boxes in document order, each before its children, the folded ones left out.
pub(super) fn json_boxes(model: &JsonModel, collapse_depth: Option<f64>) -> Vec<JsonBox<'_>> {
    let Some(root) = model.root else {
        return Vec::new();
    };
    let nodes = &model.nodes;
    let f = Folds {
        folded: model.folded.iter().map(String::as_str).collect(),
        expanded: model.expanded.iter().map(String::as_str).collect(),
        depth: collapse_depth,
    };
    let ast = |i: usize| nodes[i].ast.as_str();
    let mut out = Vec::new();
    let mut todo = vec![Pending {
        value: root,
        depth: 0,
        name: ROOT_PATH.to_string(),
        header: model.title.clone().filter(|t| !t.is_empty()),
        open: f.expanded.contains(ast(root)),
        stub: false,
    }];
    while let Some(bx) = todo.pop() {
        let mut next: Vec<Pending> = Vec::new();
        let rows = if bx.stub {
            Vec::new()
        } else {
            box_rows(nodes, &bx, &f, &mut next)
        };
        let node = &nodes[bx.value];
        out.push(JsonBox {
            path: &node.path,
            ast: &node.ast,
            depth: bx.depth,
            header: bx.header,
            rows,
            stub: bx.stub,
        });
        todo.extend(next.into_iter().rev());
    }
    if model.aliased {
        resolve_aliases(model, &mut out);
    }
    out
}

/// `resolveAliases`: the boxes each alias row leads to, among those drawn. A row past
/// [`MAX_ALIAS_EDGES`] leads to one box too many for the drawing.
fn resolve_aliases<'m>(model: &'m JsonModel, boxes: &mut [JsonBox<'m>]) {
    let nodes = &model.nodes;
    let drawn: HashSet<&str> = boxes.iter().map(|b| b.ast).collect();
    let mut left = MAX_ALIAS_EDGES;
    for row in boxes.iter_mut().flat_map(|b| &mut b.rows) {
        if let Some(target) = row.target {
            row.aliases = alias_targets(nodes, target, &drawn).take(left).collect();
            left -= row.aliases.len();
        }
    }
}

/// The most alias edges a drawing has: more than any limit on edges lets through.
const MAX_ALIAS_EDGES: usize = 200_000;

/// `boxesOf`: the boxes that draw the value of a row.
fn boxes_of(nodes: &[Node], value: usize, depth: usize, name: &str, header: &str) -> Vec<Pending> {
    let node = &nodes[value];
    if !node.nested() {
        return Vec::new();
    }
    if let (Val::Array(items), true) = (&node.value, fans_out(nodes, node)) {
        return items
            .iter()
            .enumerate()
            .map(|(i, &item)| Pending {
                value: item,
                depth,
                name: i.to_string(),
                header: Some(format!("{name}[{i}]")),
                open: false,
                stub: false,
            })
            .collect();
    }
    vec![Pending {
        value,
        depth,
        name: name.to_string(),
        header: Some(header.to_string()),
        open: false,
        stub: false,
    }]
}

/// `rows`: the rows of `bx`, pushing the boxes they lead to onto `next`.
fn box_rows<'m>(
    nodes: &'m [Node],
    bx: &Pending,
    f: &Folds<'_>,
    next: &mut Vec<Pending>,
) -> Vec<JsonRow<'m>> {
    let row = |value: usize, key: Option<String>, index: bool| row(nodes, value, key, index);
    let mut joined = |mut r: JsonRow<'m>, of: usize, all: Vec<Pending>| -> JsonRow<'m> {
        let of_ast = nodes[of].ast.as_str();
        let total = all.len();
        for mut c in all {
            let c_ast = nodes[c.value].ast.as_str();
            // `opened`.
            if bx.open || f.expanded.contains(of_ast) || f.expanded.contains(c_ast) {
                c.open = true;
            }
            // `stubs`.
            if c.value != of
                && f.folded.contains(c_ast)
                && !f.folded.contains(of_ast)
                && !f.too_deep(&c)
            {
                c.stub = true;
            }
            // `folds`.
            let folds = f.folded.contains(of_ast) || f.folded.contains(c_ast) || f.too_deep(&c);
            if c.stub || !folds {
                r.children.push(&nodes[c.value].ast);
                next.push(c);
            }
        }
        if r.children.is_empty() && total > 0 {
            r.folded = true;
        }
        r
    };
    let depth = bx.depth + 1;
    match &nodes[bx.value].value {
        Val::Object(members) => members
            .iter()
            .map(|(key, v)| {
                let k = drawn(key);
                let all = boxes_of(nodes, *v, depth, &k, &k);
                joined(row(*v, Some(k), false), *v, all)
            })
            .collect(),
        Val::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let name = i.to_string();
                let all = boxes_of(nodes, v, depth, &name, &format!("{}[{i}]", bx.name));
                joined(row(v, Some(name), true), v, all)
            })
            .collect(),
        _ => vec![row(bx.value, None, false)],
    }
}

/// `RowView`.
pub(super) struct RowView<'m> {
    pub row: JsonRow<'m>,
    pub key: Option<MeasuredLabel>,
    pub value: MeasuredLabel,
    pub swatch: Option<String>,
    pub offset: f64,
    pub y: f64,
    pub height: f64,
    pub style: Option<Rc<CheckedStyle>>,
}

/// `BoxView`.
pub(super) struct BoxView<'m> {
    pub bx: JsonBox<'m>,
    pub header: Option<MeasuredLabel>,
    pub header_height: f64,
    pub key_x: f64,
    pub value_x: f64,
    pub rows: Vec<RowView<'m>>,
    pub width: f64,
    pub height: f64,
    pub style: Option<Rc<CheckedStyle>>,
}

impl BoxView<'_> {
    pub(super) fn id(&self) -> &str {
        self.bx.ast
    }
}

/// `wrapped`: `parts` as a label of lines at most `max` px wide.
fn wrapped(parts: &[String], max: f64, font: &FontKey, ms: &Measurer, st: u32) -> MeasuredLabel {
    let width = |s: &str| ms.width(s, font, st);
    let mut lines: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        if width(part) <= max {
            lines.push(part.clone());
        } else {
            lines.extend(break_lines(part, max, &width));
        }
    }
    let vm = ms.metrics(font);
    let widths: Vec<f64> = lines.iter().map(|t| width(t)).collect();
    let n = lines.len();
    MeasuredLabel {
        width: widths.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        lines: lines
            .into_iter()
            .zip(&widths)
            .map(|(t, &w)| vec![Run::plain(t, 0, w)])
            .collect(),
        indents: vec![0.0; n],
        widths,
        height: vm.line_height * n as f64,
        line_height: vm.line_height,
        baseline: vm.ascent,
        left: true,
        baselines: None,
    }
}

/// `breakLines`.
fn break_lines(text: &str, max: f64, width: &dyn Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line: Option<String> = None;
    for word in text.split(' ') {
        if let Some(l) = &line {
            let joined = format!("{l} {word}");
            if width(&joined) <= max {
                line = Some(joined);
                continue;
            }
        }
        if let Some(l) = line.take() {
            lines.push(l);
        }
        if width(word) <= max {
            line = Some(word.to_string());
            continue;
        }
        // `pieces`: cut by the sum of the characters' widths.
        let mut piece = String::new();
        let mut w = 0.0;
        let mut buf = [0u8; 4];
        for ch in word.chars() {
            let cw = width(ch.encode_utf8(&mut buf));
            if !piece.is_empty() && w + cw > max {
                lines.push(std::mem::take(&mut piece));
                w = 0.0;
            }
            piece.push(ch);
            w += cw;
        }
        line = Some(piece);
    }
    lines.push(line.unwrap_or_default());
    lines
}

/// `line`: one line of text, drawn exactly as given.
fn line(text: &str, font: &FontKey, ms: &Measurer, st: u32) -> MeasuredLabel {
    wrapped(&[text.to_string()], f64::INFINITY, font, ms, st)
}

/// `HEX`: `^#(?:[0-9a-f]{3}|[0-9a-f]{6})$` (case-insensitive).
fn is_hex(text: &str) -> bool {
    let b = text.as_bytes();
    b.first() == Some(&b'#')
        && (b.len() == 4 || b.len() == 7)
        && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// `rowStyle`: a row's own style, its text part over the box's.
fn row_style(
    own: Option<Rc<CheckedStyle>>,
    bx: Option<&Rc<CheckedStyle>>,
) -> Option<Rc<CheckedStyle>> {
    let (own, bx) = match (own, bx) {
        (Some(o), Some(b)) => (o, b),
        (own, _) => return own,
    };
    let mut text = bx.text.clone();
    for (n, v) in &own.text {
        match text.iter_mut().find(|(k, _)| k == n) {
            Some(slot) => slot.1 = v.clone(),
            None => text.push((n, v.clone())),
        }
    }
    Some(Rc::new(CheckedStyle {
        shape: own.shape.clone(),
        text,
    }))
}

/// `StyleOf`.
struct StyleOf<'m> {
    cache: StyleCache<'m>,
    styled: HashMap<&'m str, &'m super::model::Styled>,
    by_default: bool,
}

impl StyleOf<'_> {
    fn bx(&self, ast: &str) -> Option<Rc<CheckedStyle>> {
        let s = self.styled.get(ast);
        if s.is_none() && !self.by_default {
            return None;
        }
        let base: &[&str] = if self.by_default { &["default"] } else { &[] };
        let empty: &[String] = &[];
        Some(self.cache.style_of(
            base,
            s.map_or(empty, |s| &s.classes),
            s.map(|s| s.styles.as_slice()),
        ))
    }

    fn row(&self, ast: &str) -> Option<Rc<CheckedStyle>> {
        let s = self.styled.get(ast)?;
        Some(self.cache.style_of(&[], &s.classes, Some(&s.styles)))
    }
}

struct Measure<'a, 'm> {
    ms: &'a Measurer,
    max_value_width: f64,
    style_of: StyleOf<'m>,
    boxed: HashSet<&'m str>,
    metrics: BoxMetrics,
}

fn measure_box<'m>(bx: JsonBox<'m>, base: &FontKey, m: &Measure<'_, 'm>) -> BoxView<'m> {
    let ms = m.ms;
    let mt = &m.metrics;
    let style = m.style_of.bx(bx.ast);
    let (font, bits) = match &style {
        Some(s) => text_style(s, base),
        None => (base.clone(), 0),
    };
    let header = bx.header.as_ref().map(|h| {
        let f = FontKey {
            weight: m::HEADER_WEIGHT,
            ..font.clone()
        };
        line(h, &f, ms, bits & style::ITALIC)
    });
    let stub = bx.stub && header.is_some();
    let header_height = header.as_ref().map_or(0.0, |h| {
        let rule = if stub { 0.0 } else { mt.header_rule };
        mt.frame + h.height + 2.0 * mt.header_pad_y + rule
    });
    let mut key_width: f64 = 0.0;
    let mut value_width: f64 = 0.0;
    let mut y = if header.is_some() {
        header_height
    } else {
        mt.frame
    };
    let JsonBox {
        path,
        ast,
        depth,
        header: header_text,
        rows: box_rows,
        stub: is_stub,
    } = bx;
    let mut rows = Vec::with_capacity(box_rows.len());
    for row in box_rows {
        let own = if m.boxed.contains(row.ast) {
            None
        } else {
            row_style(m.style_of.row(row.ast), style.as_ref())
        };
        let (row_font, row_bits) = match &own {
            Some(s) => text_style(s, base),
            None => (font.clone(), bits),
        };
        let key = row.key.as_ref().map(|k| line(k, &row_font, ms, row_bits));
        let italic = if row.kind == RowKind::Null {
            style::ITALIC
        } else {
            0
        };
        let value = wrapped(
            &row.lines,
            m.max_value_width,
            &row_font,
            ms,
            row_bits | italic,
        );
        let swatch = row
            .swatch
            .filter(|text| is_hex(text))
            .and_then(check_color)
            .map(str::to_string);
        let (fold_before, fold_after) = if row.folded {
            (mt.fold_before, mt.fold_after)
        } else {
            (0.0, 0.0)
        };
        let offset = if swatch.is_some() {
            mt.swatch + mt.swatch_gap
        } else {
            0.0
        } + fold_before;
        let height = key
            .as_ref()
            .map_or(0.0, |k| k.height)
            .max(value.height)
            .max(if swatch.is_some() { mt.swatch } else { 0.0 })
            + 2.0 * mt.row_pad_y;
        key_width = key_width.max(key.as_ref().map_or(0.0, |k| k.width));
        value_width = value_width.max(offset + value.width + fold_after);
        rows.push(RowView {
            row,
            key,
            value,
            swatch,
            offset,
            y,
            height,
            style: own,
        });
        y += height;
    }
    let keyed = rows.iter().any(|r| r.key.is_some());
    let key_x = mt.frame + mt.pad_x;
    let value_x = key_x
        + if keyed {
            key_width + mt.column_gap
        } else {
            0.0
        };
    let head = header.as_ref().map_or(0.0, |h| {
        h.width
            + if stub {
                mt.fold_before + mt.fold_after
            } else {
                0.0
            }
    });
    let width = (value_x + value_width).max(key_x + head) + mt.pad_x + mt.frame;
    BoxView {
        bx: JsonBox {
            path,
            ast,
            depth,
            header: header_text,
            rows: Vec::new(),
            stub: is_stub,
        },
        header,
        header_height,
        key_x,
        value_x,
        rows,
        width,
        height: y + mt.frame,
        style,
    }
}

/// `edgeId`.
pub(super) fn edge_id(child: &str) -> String {
    format!("edge:{child}")
}

/// `aliasEdgeId`: the id of an alias edge from the row `row` to the box `target`.
pub(super) fn alias_edge_id(row: &str, target: &str) -> String {
    format!("alias:{row}:{target}")
}

/// `aliasSpecsOf`.
fn alias_edges<'v>(boxes: &'v [BoxView<'_>], direction: Dir) -> Vec<AliasEdge<'v>> {
    let by_id: HashMap<&str, &BoxView<'_>> = boxes.iter().map(|b| (b.id(), b)).collect();
    let mut out = Vec::new();
    for bx in boxes {
        if bx.rows.iter().all(|r| r.row.aliases.is_empty()) {
            continue;
        }
        // `boxHasSingleTarget`.
        let mut targets = bx.rows.iter().flat_map(|r| {
            let own = &r.row.children;
            if own.is_empty() {
                &r.row.aliases
            } else {
                own
            }
        });
        let first = targets.next();
        let single_target = targets.all(|t| Some(t) == first);
        for rv in &bx.rows {
            for id in &rv.row.aliases {
                let Some(target) = by_id.get(id) else {
                    continue;
                };
                let port = target_port(target, direction);
                let PortSide::Side(target_side) = port.side else {
                    continue;
                };
                out.push(AliasEdge {
                    id: alias_edge_id(rv.row.ast, id),
                    source: bx.id(),
                    target: target.id(),
                    source_offset: rv.y + rv.height / 2.0,
                    target_side,
                    target_offset: port.offset,
                    row_targets: &rv.row.aliases,
                    single_target,
                });
            }
        }
    }
    out
}

/// `targetPort`.
fn target_port(child: &BoxView<'_>, direction: Dir) -> EdgePort {
    match direction {
        Dir::TB | Dir::BT => EdgePort {
            offset: child.width / 2.0,
            side: PortSide::Side(if direction == Dir::TB {
                Side::Top
            } else {
                Side::Bottom
            }),
        },
        _ => EdgePort {
            offset: if child.header_height > 0.0 {
                child.header_height / 2.0
            } else {
                child.height / 2.0
            },
            side: PortSide::Side(if direction == Dir::LR {
                Side::Left
            } else {
                Side::Right
            }),
        },
    }
}

/// `edgesOf`: with the edges of YAML aliases if `aliases`.
fn edges_of(boxes: &[BoxView<'_>], direction: Dir, aliases: bool) -> Vec<LayoutEdge> {
    let by_id: HashMap<&str, &BoxView<'_>> = boxes.iter().map(|b| (b.id(), b)).collect();
    let mut edges = Vec::new();
    for bx in boxes {
        for rv in &bx.rows {
            let offset = rv.y + rv.height / 2.0;
            let own = &rv.row.children;
            let to = if own.is_empty() && aliases {
                &rv.row.aliases
            } else {
                own
            };
            for id in to {
                let Some(child) = by_id.get(id) else {
                    continue;
                };
                edges.push(LayoutEdge {
                    id: if own.is_empty() {
                        alias_edge_id(rv.row.ast, id)
                    } else {
                        edge_id(id)
                    },
                    source: bx.id().to_string(),
                    target: child.id().to_string(),
                    min_len: 1.0,
                    heads: Some(Heads {
                        source: false,
                        target: false,
                    }),
                    ports: Some(Ends {
                        source: Some(EdgePort {
                            offset,
                            side: PortSide::Facing,
                        }),
                        target: Some(target_port(child, direction)),
                    }),
                    ..Default::default()
                });
            }
        }
    }
    edges
}

/// `JsonPrepared` with the laid-out model.
pub(super) struct Laid<'m> {
    pub boxes: Vec<BoxView<'m>>,
    pub layout: LayoutModel,
}

fn json_number(config: &crate::v13::core::config::value::Map, key: &str) -> Option<f64> {
    match config.get("json").and_then(|j| j.get(key)) {
        Some(Value::Num(n)) => Some(*n),
        _ => None,
    }
}

/// The boxes [`lay_out`] draws, and the edges it draws for aliases.
pub(super) fn counts(
    model: &JsonModel,
    config: &crate::v13::core::config::value::Map,
) -> (usize, usize) {
    let boxes = json_boxes(model, json_number(config, "collapseDepth"));
    let edges = boxes.iter().flat_map(|b| &b.rows);
    let aliases = edges.map(|r| r.aliases.len()).sum();
    (boxes.len(), aliases)
}

/// `layoutJson` in px: measures the model, lays it out, aligns the ranks.
pub(super) fn lay_out<'m>(model: &'m JsonModel, ctx: &RenderContext<'_>) -> Laid<'m> {
    let theme = &ctx.theme;
    let font = FontKey {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400.0,
    };
    let max_value_width =
        json_number(ctx.config, "maxValueWidth").unwrap_or(300.0) / ctx.units.px_per_unit.0;
    let units = ctx.units;
    let metrics = if units.cells { cell_metrics(units) } else { PX };
    let (node, rank, edge) = metrics.spacing;
    let diagram_padding = metrics.diagram_padding;
    let views = json_boxes(model, json_number(ctx.config, "collapseDepth"));
    let boxed: HashSet<&str> = views.iter().map(|b| b.ast).collect();
    let style_of = StyleOf {
        cache: StyleCache::new(
            model
                .class_defs
                .iter()
                .map(|(n, s)| (n.as_str(), s.as_slice())),
        ),
        styled: model.styled.iter().map(|s| (s.ast.as_str(), s)).collect(),
        by_default: model.class_defs.iter().any(|(n, _)| n == "default"),
    };
    let measure = Measure {
        ms: &ctx.measurer,
        max_value_width,
        style_of,
        boxed,
        metrics,
    };
    let boxes: Vec<BoxView<'m>> = views
        .into_iter()
        .map(|b| measure_box(b, &font, &measure))
        .collect();
    let graph = LayoutGraph {
        direction: model.direction,
        nodes: boxes
            .iter()
            .map(|b| LayoutNode {
                id: b.id().to_string(),
                width: b.width,
                height: b.height,
                ..Default::default()
            })
            .collect(),
        edges: edges_of(&boxes, model.direction, !units.cells),
        spacing: LayoutSpacing { node, rank, edge },
        diagram_padding: Some(diagram_padding),
        routing: Some(EdgeRouting::Stepped),
        grid: units.grid,
        metrics: units.cells.then_some(units.engine),
        ..Default::default()
    };
    let laid = crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| layout(&graph));
    let aligned = align_ranks(laid, &graph.edges);
    let layout = if units.cells {
        aligned
    } else {
        route_aliases(
            aligned,
            &alias_edges(&boxes, model.direction),
            m::DIAGRAM_PADDING,
        )
    };
    Laid { boxes, layout }
}

// ---- align.ts --------------------------------------------------------------------------

const EPS: f64 = 1e-6;

#[derive(Clone, Copy)]
struct Band {
    lo: f64,
    hi: f64,
}

struct Axis {
    across: bool,
    lead: bool,
}

impl Axis {
    fn at(&self, x: f64, y: f64) -> f64 {
        if self.across {
            y
        } else {
            x
        }
    }

    fn half(&self, n: &LayoutModelNode) -> f64 {
        (if self.across { n.height } else { n.width }) / 2.0
    }

    fn move_point(&self, p: RoutePoint, d: f64) -> RoutePoint {
        if self.across {
            RoutePoint { y: p.y + d, ..p }
        } else {
            RoutePoint { x: p.x + d, ..p }
        }
    }
}

/// `alignRanks`: the boxes of each rank moved to the rank's incoming side.
fn align_ranks(mut model: LayoutModel, edges: &[LayoutEdge]) -> LayoutModel {
    let ops = Axis {
        across: matches!(model.direction, Dir::TB | Dir::BT),
        lead: matches!(model.direction, Dir::LR | Dir::TB),
    };
    let at = |n: &LayoutModelNode| ops.at(n.x, n.y);
    // `ranksOf`.
    let mut forward: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges {
        if e.source == e.target {
            continue;
        }
        let (Some(s), Some(t)) = (model.nodes.get(&e.source), model.nodes.get(&e.target)) else {
            continue;
        };
        let is_forward = if ops.lead {
            at(t) > at(s) + EPS
        } else {
            at(t) < at(s) - EPS
        };
        if is_forward {
            forward.entry(&e.source).or_default().push(&e.target);
        }
    }
    let mut order: Vec<(&str, f64)> = model.nodes.iter().map(|(id, n)| (id, at(n))).collect();
    order.sort_by(|a, b| {
        let d = if ops.lead { a.1 - b.1 } else { b.1 - a.1 };
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut ranks: HashMap<&str, usize> = order.iter().map(|&(id, _)| (id, 0)).collect();
    for &(id, _) in &order {
        let next_rank = ranks[id] + 1;
        if let Some(list) = forward.get(id) {
            for &t in list {
                if next_rank > ranks[t] {
                    ranks.insert(t, next_rank);
                }
            }
        }
    }
    // `collectBands`, in the order the ranks are first met.
    let mut bands: Vec<(usize, Band)> = Vec::new();
    let mut band_of: HashMap<usize, usize> = HashMap::new();
    for (id, n) in model.nodes.iter() {
        let r = ranks.get(id).copied().unwrap_or(0);
        let i = *band_of.entry(r).or_insert_with(|| {
            bands.push((
                r,
                Band {
                    lo: f64::INFINITY,
                    hi: f64::NEG_INFINITY,
                },
            ));
            bands.len() - 1
        });
        let pos = at(n);
        let half = ops.half(n);
        let b = &mut bands[i].1;
        b.lo = b.lo.min(pos - half);
        b.hi = b.hi.max(pos + half);
    }
    // `overlap`.
    let mut sorted: Vec<Band> = bands.iter().map(|(_, b)| *b).collect();
    sorted.sort_by(|a, b| {
        (a.lo - b.lo)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if sorted
        .iter()
        .enumerate()
        .any(|(i, b)| i > 0 && b.lo < sorted[i - 1].hi - EPS)
    {
        return model;
    }
    let band = |r: usize| bands[band_of[&r]].1;
    let mut shifts: HashMap<String, f64> = HashMap::new();
    let rank_of: HashMap<String, usize> = ranks.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    for (id, n) in model.nodes.iter() {
        let b = band(rank_of.get(id).copied().unwrap_or(0));
        let pos = at(n);
        let half = ops.half(n);
        let d = if ops.lead {
            b.lo - (pos - half)
        } else {
            b.hi - (pos + half)
        };
        shifts.insert(id.to_string(), d);
    }
    let ids: Vec<String> = model.nodes.iter().map(|(id, _)| id.to_string()).collect();
    for id in &ids {
        let d = shifts[id];
        if let Some(n) = model.nodes.get_mut(id) {
            if ops.across {
                n.y += d;
            } else {
                n.x += d;
            }
        }
    }
    let inside = |p: &RoutePoint, r: usize| {
        let b = band(r);
        let pos = ops.at(p.x, p.y);
        pos >= b.lo - EPS && pos <= b.hi + EPS
    };
    for e in edges {
        let (Some(&ds), Some(&dt)) = (shifts.get(&e.source), shifts.get(&e.target)) else {
            continue;
        };
        let Some(route) = model.edges.get_mut(&e.id) else {
            continue;
        };
        if e.source == e.target {
            for p in route.points.iter_mut() {
                *p = ops.move_point(*p, ds);
            }
            continue;
        }
        let s_rank = rank_of.get(&e.source).copied().unwrap_or(0);
        let t_rank = rank_of.get(&e.target).copied().unwrap_or(0);
        if s_rank == t_rank {
            continue;
        }
        let original = route.points.clone();
        let mut i = 0;
        while i < route.points.len() && inside(&route.points[i], s_rank) {
            route.points[i] = ops.move_point(route.points[i], ds);
            i += 1;
        }
        for i in (0..original.len()).rev() {
            if !inside(&original[i], t_rank) {
                break;
            }
            route.points[i] = ops.move_point(route.points[i], dt);
        }
    }
    model
}
