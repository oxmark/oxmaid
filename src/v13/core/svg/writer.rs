//! The SVG writer: `packages/core/src/svg/writer.ts` (the `Stream` backing, `writeLabel`)
//! and `encode.ts` (`formatChecked`).
//!
//! Elements are written straight into a string, attributes in the order given, an attribute
//! whose value is [`Attr::None`] left out. Every string value goes through `escAttr` and every
//! text through `esc`, which is what Mermaid's writer writes for the values it does not escape
//! (they need none). The tag and attribute allow-list is the diagram's responsibility: it is
//! checked in debug builds only.

use super::escape::{esc_attr_into, esc_into, num_into};
use super::fragment::{write_fragment_inner, InlineBox, LabelLink};
use super::path::translate;
use crate::v13::core::text::label::{MeasuredLabel, Run};

/// An attribute value.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Attr<'a> {
    /// Written through `num()`.
    Num(f64),
    /// Written escaped.
    Str(&'a str),
    /// Written escaped.
    Owned(String),
    /// A list of numbers, joined by spaces (`viewBox`).
    List(Vec<f64>),
    /// Flat coordinates `[x0, y0, x1, y1, …]` written as `x0,y0 x1,y1` (`points`).
    Points(Vec<f64>),
    /// Left out, as `undefined` is.
    #[default]
    None,
}

impl From<f64> for Attr<'_> {
    fn from(v: f64) -> Self {
        Attr::Num(v)
    }
}

impl From<i32> for Attr<'_> {
    fn from(v: i32) -> Self {
        Attr::Num(f64::from(v))
    }
}

impl<'a> From<&'a str> for Attr<'a> {
    fn from(v: &'a str) -> Self {
        Attr::Str(v)
    }
}

impl<'a> From<&'a String> for Attr<'a> {
    fn from(v: &'a String) -> Self {
        Attr::Str(v)
    }
}

impl From<String> for Attr<'_> {
    fn from(v: String) -> Self {
        Attr::Owned(v)
    }
}

impl<'a, T: Into<Attr<'a>>> From<Option<T>> for Attr<'a> {
    fn from(v: Option<T>) -> Self {
        v.map_or(Attr::None, Into::into)
    }
}

/// An ordered attribute list, as a JavaScript object literal is: setting a name it has
/// replaces the value in place.
pub(crate) type Attrs<'a> = Vec<(&'a str, Attr<'a>)>;

/// Sets `name` in `attrs`: in place when it is there, else at the end (`{ ...attrs, name }`).
pub(crate) fn set_attr<'a>(attrs: &mut Attrs<'a>, name: &'a str, value: Attr<'a>) {
    if let Some(slot) = attrs.iter_mut().find(|(n, _)| *n == name) {
        slot.1 = value;
    } else {
        attrs.push((name, value));
    }
}

pub(crate) fn has_attr(attrs: &[(&str, Attr<'_>)], name: &str) -> bool {
    attrs.iter().any(|(n, v)| *n == name && *v != Attr::None)
}

impl Attr<'_> {
    /// The value as a number, when it is one.
    pub(crate) fn as_num(&self) -> Option<f64> {
        match self {
            Attr::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// The value as a string, when it is one.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Attr::Str(s) => Some(s),
            Attr::Owned(s) => Some(s),
            _ => None,
        }
    }

    /// The value with a `'static` lifetime (an owned copy of a borrowed string).
    pub(crate) fn to_static(&self) -> Attr<'static> {
        match self {
            Attr::Num(n) => Attr::Num(*n),
            Attr::Str(s) => Attr::Owned((*s).to_string()),
            Attr::Owned(s) => Attr::Owned(s.clone()),
            Attr::List(l) => Attr::List(l.clone()),
            Attr::Points(l) => Attr::Points(l.clone()),
            Attr::None => Attr::None,
        }
    }
}

/// The value of `name` in `attrs`, when it is set (`attrs[name]`).
pub(crate) fn get_attr<'s, 'a>(attrs: &'s [(&str, Attr<'a>)], name: &str) -> Option<&'s Attr<'a>> {
    attrs
        .iter()
        .find(|(n, v)| *n == name && *v != Attr::None)
        .map(|(_, v)| v)
}

/// What an outline draws (D302): `OutlineRole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutlineRole {
    Node,
    Part,
    Divider,
    Mark,
    Group,
    Edge,
    Label,
}

/// The elements an outline can be: `OutlineTag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutlineTag {
    Rect,
    Circle,
    Ellipse,
    Polygon,
    Line,
    Path,
}

impl OutlineTag {
    /// The element name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            OutlineTag::Rect => "rect",
            OutlineTag::Circle => "circle",
            OutlineTag::Ellipse => "ellipse",
            OutlineTag::Polygon => "polygon",
            OutlineTag::Line => "line",
            OutlineTag::Path => "path",
        }
    }
}

/// An extension's outline drawer (`OutlineDraw`, D302): writes its replacement for an outline
/// into the writer (`<g>` and `<path>` only) and returns true, or returns false for the plain
/// leaf.
pub(crate) trait OutlineDraw: std::fmt::Debug {
    fn draw(
        &self,
        role: OutlineRole,
        tag: OutlineTag,
        attrs: &[(&str, Attr<'_>)],
        sink: &mut SvgWriter,
    ) -> bool;
}

/// The render's gradient (`ThemeGradient`, D182).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SvgGradient {
    /// `<scope>-gradient`.
    pub id: String,
    /// The stop colours, written as given.
    pub start: String,
    pub stop: String,
}

/// A user-space linear gradient (`LinearGradient`, D391).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinearGradient<'a> {
    pub x1: f64,
    pub x2: f64,
    pub y: Option<f64>,
    pub from: &'a str,
    pub to: &'a str,
}

/// `WriterOptions`.
#[derive(Debug, Default)]
pub(crate) struct WriterOptions {
    /// The render's gradient, written into `<defs>` when an element refers to it.
    pub gradient: Option<SvgGradient>,
    /// The active outline drawer.
    pub outline: Option<std::rc::Rc<dyn OutlineDraw>>,
    /// The render's id prefix, which scopes user-space gradient ids (`mermaid` when absent).
    pub id_prefix: Option<String>,
    /// The render's line hops (`lineHops`, the draw step's `hopWriter`), when it draws any.
    pub hops: Option<crate::v13::core::layout::hops::HopStyle>,
}

/// The render's user-space gradients (`UserGradients`).
#[derive(Debug, Default)]
struct UserGradients {
    ids: Vec<(String, String)>,
    taken: Vec<String>,
    markup: String,
}

const BLANK_REL: &str = "noopener noreferrer";

/// The writer of one SVG document.
#[derive(Debug, Default)]
pub(crate) struct SvgWriter {
    out: String,
    stack: Vec<&'static str>,
    pending: bool,
    /// Write `data-ast` attributes (`WriterOptions.dataAst`).
    data_ast: bool,
    gradient: Option<SvgGradient>,
    /// `url(#<gradient id>)`.
    gradient_ref: Option<String>,
    referred: bool,
    drawer: Option<std::rc::Rc<dyn OutlineDraw>>,
    id_prefix: Option<String>,
    user: Option<UserGradients>,
    /// The hop step's notes (`hopWriter`), when the render draws line hops.
    hops: Option<Box<crate::v13::core::layout::hops::writer::HopNotes>>,
    /// While an outline drawer writes: the hop step sees only the calls made on it, not the
    /// drawer's own (which TypeScript makes on the wrapped writer).
    hops_quiet: bool,
}

/// A `<linearGradient>`'s two stops and its end tag.
fn stops_and_end(out: &mut String, from: &str, to: &str) {
    out.push_str("<stop offset=\"0\" stop-color=\"");
    esc_attr_into(out, from);
    out.push_str("\"/><stop offset=\"1\" stop-color=\"");
    esc_attr_into(out, to);
    out.push_str("\"/></linearGradient>");
}

const TEXT_HOLDERS: &[&str] = &["text", "tspan", "title", "desc", "style", "textPath"];

impl SvgWriter {
    pub(crate) fn new() -> Self {
        Self {
            out: String::with_capacity(4096),
            stack: Vec::with_capacity(16),
            pending: false,
            data_ast: true,
            ..Self::default()
        }
    }

    /// `streamWriter(options)`.
    pub(crate) fn with_options(options: WriterOptions) -> Self {
        let gradient_ref = options.gradient.as_ref().map(|g| format!("url(#{})", g.id));
        Self {
            gradient: options.gradient,
            gradient_ref,
            drawer: options.outline,
            id_prefix: options.id_prefix,
            hops: options
                .hops
                .map(|s| Box::new(crate::v13::core::layout::hops::writer::HopNotes::new(s))),
            ..Self::new()
        }
    }

    /// Whether an outline drawer is active (an extension may draw outlines another way).
    pub(crate) fn has_outline_drawer(&self) -> bool {
        self.drawer.is_some()
    }

    /// `outline()`: a shape outline, exactly `leaf(tag, attrs)` unless an extension's drawer
    /// is active, which may draw it another way (D302).
    pub(crate) fn outline(
        &mut self,
        role: OutlineRole,
        tag: OutlineTag,
        attrs: &[(&str, Attr<'_>)],
    ) {
        if role == OutlineRole::Edge && tag == OutlineTag::Path {
            if let Some(h) = self.hop_notes() {
                h.note(attrs);
            }
        }
        if let Some(d) = self.drawer.clone() {
            let quiet = std::mem::replace(&mut self.hops_quiet, true);
            let drawn = d.draw(role, tag, attrs, self);
            self.hops_quiet = quiet;
            if drawn {
                return;
            }
        }
        self.begin(tag.name(), attrs);
        self.out.push_str("/>");
    }

    /// `plainEdge()`: an edge line drawn plain in every look.
    pub(crate) fn plain_edge(&mut self, attrs: &[(&str, Attr<'_>)]) {
        if let Some(h) = self.hop_notes() {
            h.note(attrs);
        }
        self.begin("path", attrs);
        self.out.push_str("/>");
    }

    /// The hop step's notes, unless an outline drawer is writing.
    fn hop_notes(&mut self) -> Option<&mut crate::v13::core::layout::hops::writer::HopNotes> {
        if self.hops_quiet {
            return None;
        }
        self.hops.as_deref_mut()
    }

    /// `linearGradient()`: a user-space gradient's paint, `url(#<scope>-g-<hash>)`, its element
    /// written into the root's `<defs>` once.
    pub(crate) fn linear_gradient(&mut self, g: &LinearGradient<'_>) -> String {
        let scope = super::style::style_scope(self.id_prefix.as_deref().unwrap_or("mermaid"));
        let user = self.user.get_or_insert_with(UserGradients::default);
        let mut ends = String::new();
        let y = super::escape::num(g.y.unwrap_or(0.0));
        ends.push_str(" x1=\"");
        num_into(&mut ends, g.x1);
        ends.push_str("\" y1=\"");
        ends.push_str(&y);
        ends.push_str("\" x2=\"");
        num_into(&mut ends, g.x2);
        ends.push_str("\" y2=\"");
        ends.push_str(&y);
        ends.push('"');
        let key = format!("{ends}{} {}", g.from, g.to);
        let id = if let Some((_, id)) = user.ids.iter().find(|(k, _)| *k == key) {
            id.clone()
        } else {
            let mut k = key.clone();
            let mut id = format!("{scope}-g-{}", super::style::hash36(&k));
            while user.taken.contains(&id) {
                k.push(' ');
                id = format!("{scope}-g-{}", super::style::hash36(&k));
            }
            user.ids.push((key, id.clone()));
            user.taken.push(id.clone());
            user.markup.push_str("<linearGradient id=\"");
            user.markup.push_str(&id);
            user.markup.push_str("\" gradientUnits=\"userSpaceOnUse\"");
            user.markup.push_str(&ends);
            user.markup.push('>');
            stops_and_end(&mut user.markup, g.from, g.to);
            id
        };
        format!("url(#{id})")
    }

    /// Whether an `<a>` is open (`stack.includes('a')`).
    pub(crate) fn in_anchor(&self) -> bool {
        self.stack.contains(&"a")
    }

    fn attr_value(&mut self, v: &Attr<'_>) {
        match v {
            Attr::Num(n) => num_into(&mut self.out, *n),
            Attr::Str(s) => esc_attr_into(&mut self.out, s),
            Attr::Owned(s) => esc_attr_into(&mut self.out, s),
            Attr::List(list) => {
                for (i, n) in list.iter().enumerate() {
                    if i > 0 {
                        self.out.push(' ');
                    }
                    num_into(&mut self.out, *n);
                }
            }
            Attr::Points(list) => {
                let mut i = 0;
                while i + 1 < list.len() {
                    if i > 0 {
                        self.out.push(' ');
                    }
                    num_into(&mut self.out, list[i]);
                    self.out.push(',');
                    num_into(&mut self.out, list[i + 1]);
                    i += 2;
                }
            }
            Attr::None => {}
        }
    }

    fn attrs(&mut self, tag: &str, attrs: &[(&str, Attr<'_>)]) {
        let blank =
            tag == "a" && get_attr(attrs, "target").and_then(Attr::as_str) == Some("_blank");
        let mut rel = false;
        for (name, v) in attrs {
            if *v == Attr::None || (!self.data_ast && *name == "data-ast") {
                continue;
            }
            if blank && *name == "rel" {
                rel = true;
                self.out.push_str(" rel=\"");
                self.out.push_str(BLANK_REL);
                self.out.push('"');
                continue;
            }
            if (*name == "fill" || *name == "stroke") && !self.referred {
                if let (Some(r), Some(s)) = (&self.gradient_ref, v.as_str()) {
                    if r == s {
                        self.referred = true;
                    }
                }
            }
            self.out.push(' ');
            self.out.push_str(name);
            self.out.push_str("=\"");
            self.attr_value(v);
            self.out.push('"');
        }
        if blank && !rel {
            self.out.push_str(" rel=\"");
            self.out.push_str(BLANK_REL);
            self.out.push('"');
        }
    }

    fn flush(&mut self) {
        if self.pending {
            self.out.push('>');
            self.pending = false;
        }
    }

    fn begin(&mut self, tag: &'static str, attrs: &[(&str, Attr<'_>)]) {
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.attrs(tag, attrs);
    }

    /// Opens `<tag …>`.
    pub(crate) fn open(&mut self, tag: &'static str, attrs: &[(&str, Attr<'_>)]) {
        if let Some(h) = self.hop_notes() {
            h.mark_step(tag, attrs);
            h.open(attrs);
        }
        self.begin(tag, attrs);
        self.pending = true;
        self.stack.push(tag);
    }

    /// Closes the open element: `/>` when it holds nothing.
    pub(crate) fn close(&mut self) {
        let Some(tag) = self.stack.pop() else {
            debug_assert!(false, "SvgWriter.close() without a matching open()");
            return;
        };
        if let Some(h) = self.hop_notes() {
            h.close();
        }
        if self.pending {
            self.out.push_str("/>");
            self.pending = false;
        } else {
            self.out.push_str("</");
            self.out.push_str(tag);
            self.out.push('>');
        }
    }

    /// Writes `<tag …/>`.
    pub(crate) fn leaf(&mut self, tag: &'static str, attrs: &[(&str, Attr<'_>)]) {
        if let Some(h) = self.hop_notes() {
            h.mark_step(tag, attrs);
        }
        self.begin(tag, attrs);
        self.out.push_str("/>");
    }

    /// Writes character data into the open text holder; nothing for text that escapes to "".
    pub(crate) fn text(&mut self, content: &str) {
        debug_assert!(
            self.stack.last().is_some_and(|t| TEXT_HOLDERS.contains(t)),
            "<{:?}> cannot hold text",
            self.stack.last()
        );
        if content.chars().all(super::escape::invalid_xml) {
            return;
        }
        self.flush();
        esc_into(&mut self.out, content);
    }

    /// Writes `markup` as it is: well-formed SVG a package keeps as a constant (`writeFragment`
    /// of a fragment built from constants, serialised at compile time). Never pass input.
    pub(crate) fn markup(&mut self, markup: &'static str) {
        self.flush();
        self.out.push_str(markup);
    }

    /// `styleSheet()`: a `<style>` in the root.
    pub(crate) fn style_sheet(&mut self, css: &str) {
        self.flush();
        self.out.push_str("<style>");
        esc_into(&mut self.out, css);
        self.out.push_str("</style>");
    }

    /// Writes `<title>`/`<desc>`-like `<tag id>text</tag>`.
    pub(crate) fn text_element(&mut self, tag: &'static str, id: Option<&str>, text: &str) {
        self.open(tag, &[("id", id.into())]);
        self.text(text);
        self.close();
    }

    /// `label()`: draws a measured label centred on (`x`, `y`).
    pub(crate) fn label(
        &mut self,
        label: &MeasuredLabel,
        x: f64,
        y: f64,
        attrs: &[(&str, Attr<'_>)],
    ) {
        self.label_with(label, label.left, x, y, attrs);
    }

    /// [`label`](Self::label) with `left` (the lines left-aligned in a box `width` wide)
    /// given, as `{ ...label, left }`.
    pub(crate) fn label_with(
        &mut self,
        label: &MeasuredLabel,
        left: bool,
        cx: f64,
        cy: f64,
        attrs: &[(&str, Attr<'_>)],
    ) {
        let lines = &label.lines;
        if lines.is_empty() {
            return;
        }
        let in_anchor = self.in_anchor();
        let left_edge = left.then(|| cx - label.width / 2.0);
        let indent = |i: usize| label.indents.get(i).copied().unwrap_or(0.0);
        let anchor = if left_edge.is_some() {
            "start"
        } else {
            "middle"
        };
        let only = (lines.len() == 1 && lines[0].len() == 1).then(|| &lines[0][0]);
        if let Some(run) =
            only.filter(|r| !r.is_box() && r.is_plain() && (r.link().is_none() || in_anchor))
        {
            let mut a: Attrs<'_> = attrs.to_vec();
            set_attr(
                &mut a,
                "x",
                Attr::Num(left_edge.map_or(cx, |l| l + indent(0))),
            );
            set_attr(
                &mut a,
                "y",
                Attr::Num(cy - label.height / 2.0 + label.baseline),
            );
            set_attr(&mut a, "text-anchor", Attr::Str(anchor));
            self.open("text", &a);
            self.text(&run.text);
            self.close();
            return;
        }
        if lines.iter().any(|l| l.iter().any(Run::is_box)) {
            self.label_boxed(label, left_edge, cx, cy, attrs, in_anchor);
            return;
        }
        let mut a: Attrs<'_> = attrs.to_vec();
        set_attr(&mut a, "text-anchor", Attr::Str(anchor));
        set_attr(&mut a, "xml:space", Attr::Str("preserve"));
        self.open("text", &a);
        let top = cy - label.height / 2.0;
        for (i, line) in lines.iter().enumerate() {
            let x = left_edge.map_or(cx, |l| l + indent(i));
            let y = top + i as f64 * label.line_height + label.baseline;
            self.text_line(line, x, y, in_anchor);
        }
        self.close();
    }

    /// `openLink`.
    fn open_link(&mut self, link: &LabelLink, underline: bool) {
        self.open(
            "a",
            &[
                ("href", Attr::Str(&link.href)),
                ("target", link.target.into()),
                (
                    "text-decoration",
                    if underline {
                        Attr::Str("underline")
                    } else {
                        Attr::None
                    },
                ),
                ("cursor", Attr::Str("pointer")),
            ],
        );
        if let Some(t) = &link.title {
            self.open("title", &[]);
            self.text(t);
            self.close();
        }
    }

    /// `switchLink`: the open inline `<a>` switched to `link`; whether one is open after.
    fn switch_link<'l>(
        &mut self,
        open: Option<&'l LabelLink>,
        link: Option<&'l LabelLink>,
    ) -> Option<&'l LabelLink> {
        if open == link {
            return open;
        }
        if open.is_some() {
            self.close();
        }
        if let Some(l) = link {
            self.open_link(l, true);
        }
        link
    }

    /// `writeLinkedTspan`.
    fn linked_tspan<'l>(
        &mut self,
        run: &'l Run,
        pos: Option<(f64, f64)>,
        in_anchor: bool,
        open: Option<&'l LabelLink>,
    ) -> Option<&'l LabelLink> {
        let open = if in_anchor {
            open
        } else {
            self.switch_link(open, run.link())
        };
        let mut a: Attrs<'_> = match pos {
            Some((x, y)) => vec![("x", Attr::Num(x)), ("y", Attr::Num(y))],
            None => Vec::new(),
        };
        run.span_attrs(&mut a);
        self.open("tspan", &a);
        self.text(&run.text);
        self.close();
        open
    }

    fn text_line(&mut self, line: &[Run], x: f64, y: f64, in_anchor: bool) {
        if line.is_empty() {
            self.open("tspan", &[("x", Attr::Num(x)), ("y", Attr::Num(y))]);
            self.text(" ");
            self.close();
            return;
        }
        let mut open = None;
        for (j, run) in line.iter().enumerate() {
            open = self.linked_tspan(run, (j == 0).then_some((x, y)), in_anchor, open);
        }
        if open.is_some() {
            self.close();
        }
    }

    /// `writeInlineBox`: a box's node translated to (`x`, `y`) with the label's paint.
    fn inline_box(
        &mut self,
        x: f64,
        y: f64,
        run: &Run,
        b: &InlineBox,
        attrs: &[(&str, Attr<'_>)],
        in_anchor: bool,
    ) {
        let at = translate(x, y);
        let transform = match get_attr(attrs, "transform").and_then(Attr::as_str) {
            Some(t) => format!("{t} {at}"),
            None => at,
        };
        let pick = |n: &str| get_attr(attrs, n).cloned().unwrap_or(Attr::None);
        self.open(
            "g",
            &[
                ("class", pick("class")),
                ("fill", pick("fill")),
                ("style", pick("style")),
                ("data-id", pick("data-id")),
                ("cursor", pick("cursor")),
                ("transform", Attr::Owned(transform)),
            ],
        );
        let linked = run.link().filter(|_| !in_anchor);
        if let Some(l) = linked {
            self.open_link(l, false);
        }
        write_fragment_inner(self, &b.node, linked.is_some() || in_anchor, false);
        if linked.is_some() {
            self.close();
        }
        self.close();
    }

    /// `writeBoxed`: a label with inline boxes, every line placed from its widths with
    /// `text-anchor: start`; text runs between boxes share a `<text>`.
    fn label_boxed(
        &mut self,
        label: &MeasuredLabel,
        left_edge: Option<f64>,
        cx: f64,
        cy: f64,
        attrs: &[(&str, Attr<'_>)],
        in_anchor: bool,
    ) {
        let top = cy - label.height / 2.0;
        let mut text_attrs: Attrs<'_> = attrs.to_vec();
        set_attr(&mut text_attrs, "text-anchor", Attr::Str("start"));
        set_attr(&mut text_attrs, "xml:space", Attr::Str("preserve"));
        let mut text_open = false;
        for (i, line) in label.lines.iter().enumerate() {
            let y = top
                + match &label.baselines {
                    Some(b) => b.get(i).copied().unwrap_or(0.0),
                    None => i as f64 * label.line_height + label.baseline,
                };
            let line_width: f64 = line.iter().map(|r| r.width).sum();
            let mut x = match left_edge {
                None => cx - line_width / 2.0,
                Some(l) => l + label.indents.get(i).copied().unwrap_or(0.0),
            };
            let mut placed = false;
            let mut open: Option<&LabelLink> = None;
            for run in line {
                if let Some(b) = run.inline_box() {
                    open = self.switch_link(open, None);
                    if text_open {
                        self.close();
                        text_open = false;
                    }
                    self.inline_box(x, y - b.baseline, run, b, attrs, in_anchor);
                    placed = false;
                    x += b.width;
                    continue;
                }
                if !text_open {
                    self.open("text", &text_attrs);
                    set_attr(&mut text_attrs, "id", Attr::None);
                    set_attr(&mut text_attrs, "data-ast", Attr::None);
                    text_open = true;
                }
                open = self.linked_tspan(run, (!placed).then_some((x, y)), in_anchor, open);
                placed = true;
                x += run.width;
            }
            if open.is_some() {
                self.close();
            }
        }
        if text_open {
            self.close();
        }
    }

    /// The document. Every element must be closed. The gradients' `<defs>` are the root's
    /// first child (`withDefs`): the render's gradient when an element refers to it, then the
    /// user-space ones.
    pub(crate) fn finish(mut self) -> String {
        match self.hops.take() {
            Some(h) => h.done(self.finish_defs()),
            None => self.finish_defs(),
        }
    }

    /// `finish` before the hop step.
    fn finish_defs(self) -> String {
        debug_assert!(
            self.stack.is_empty(),
            "SvgWriter.finish() with open elements"
        );
        let g = if self.referred {
            self.gradient.as_ref()
        } else {
            None
        };
        if g.is_none() && self.user.is_none() {
            return self.out;
        }
        let Some(end) = self.out.find('>') else {
            return self.out;
        };
        let mut defs = String::from("<defs>");
        if let Some(g) = g {
            defs.push_str("<linearGradient id=\"");
            esc_attr_into(&mut defs, &g.id);
            defs.push_str(
                "\" gradientUnits=\"objectBoundingBox\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">",
            );
            stops_and_end(&mut defs, &g.start, &g.stop);
        }
        if let Some(u) = &self.user {
            defs.push_str(&u.markup);
        }
        defs.push_str("</defs>");
        let mut out = String::with_capacity(self.out.len() + defs.len());
        out.push_str(&self.out[..=end]);
        out.push_str(&defs);
        out.push_str(&self.out[end + 1..]);
        out
    }

    /// Whether `attrs` sets `name` (to anything but [`Attr::None`]).
    pub(crate) fn has(attrs: &[(&str, Attr<'_>)], name: &str) -> bool {
        has_attr(attrs, name)
    }
}
