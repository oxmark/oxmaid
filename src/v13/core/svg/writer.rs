//! The SVG writer: `packages/core/src/svg/writer.ts` (the `Stream` backing, `writeLabel`)
//! and `encode.ts` (`formatChecked`).
//!
//! Elements are written straight into a string, attributes in the order given, an attribute
//! whose value is [`Attr::None`] left out. Every string value goes through `escAttr` and every
//! text through `esc`, which is what Mermaid's writer writes for the values it does not escape
//! (they need none). The tag and attribute allow-list is the diagram's responsibility: it is
//! checked in debug builds only.

use super::escape::{esc_attr_into, esc_into, num_into};
use crate::v13::core::text::label::{MeasuredLabel, Run};

/// An attribute value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Attr<'a> {
    /// Written through `num()`.
    Num(f64),
    /// Written escaped.
    Str(&'a str),
    /// Written escaped.
    Owned(String),
    /// A list of numbers, joined by spaces (`viewBox`).
    List(Vec<f64>),
    /// Left out, as `undefined` is.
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

fn has_attr(attrs: &[(&str, Attr<'_>)], name: &str) -> bool {
    attrs.iter().any(|(n, v)| *n == name && *v != Attr::None)
}

/// The writer of one SVG document.
#[derive(Debug, Default)]
pub(crate) struct SvgWriter {
    out: String,
    stack: Vec<&'static str>,
    pending: bool,
    /// Write `data-ast` attributes (`WriterOptions.dataAst`).
    data_ast: bool,
}

const TEXT_HOLDERS: &[&str] = &["text", "tspan", "title", "desc", "style", "textPath"];

impl SvgWriter {
    pub(crate) fn new() -> Self {
        Self {
            out: String::with_capacity(4096),
            stack: Vec::with_capacity(16),
            pending: false,
            data_ast: true,
        }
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
            Attr::None => {}
        }
    }

    fn attrs(&mut self, attrs: &[(&str, Attr<'_>)]) {
        for (name, v) in attrs {
            if *v == Attr::None || (!self.data_ast && *name == "data-ast") {
                continue;
            }
            self.out.push(' ');
            self.out.push_str(name);
            self.out.push_str("=\"");
            self.attr_value(v);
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
        self.attrs(attrs);
    }

    /// Opens `<tag …>`.
    pub(crate) fn open(&mut self, tag: &'static str, attrs: &[(&str, Attr<'_>)]) {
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
        let left_edge = left.then(|| cx - label.width / 2.0);
        let indent = |i: usize| label.indents.get(i).copied().unwrap_or(0.0);
        let anchor = if left_edge.is_some() {
            "start"
        } else {
            "middle"
        };
        let only = (lines.len() == 1 && lines[0].len() == 1).then(|| &lines[0][0]);
        if let Some(run) = only.filter(|r| r.is_plain()) {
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
        let mut a: Attrs<'_> = attrs.to_vec();
        set_attr(&mut a, "text-anchor", Attr::Str(anchor));
        set_attr(&mut a, "xml:space", Attr::Str("preserve"));
        self.open("text", &a);
        let top = cy - label.height / 2.0;
        for (i, line) in lines.iter().enumerate() {
            let x = left_edge.map_or(cx, |l| l + indent(i));
            let y = top + i as f64 * label.line_height + label.baseline;
            self.text_line(line, x, y);
        }
        self.close();
    }

    fn text_line(&mut self, line: &[Run], x: f64, y: f64) {
        if line.is_empty() {
            self.open("tspan", &[("x", Attr::Num(x)), ("y", Attr::Num(y))]);
            self.text(" ");
            self.close();
            return;
        }
        for (j, run) in line.iter().enumerate() {
            let mut a: Attrs<'_> = if j == 0 {
                vec![("x", Attr::Num(x)), ("y", Attr::Num(y))]
            } else {
                Vec::new()
            };
            run.span_attrs(&mut a);
            self.open("tspan", &a);
            self.text(&run.text);
            self.close();
        }
    }

    /// The document. Every element must be closed.
    pub(crate) fn finish(self) -> String {
        debug_assert!(
            self.stack.is_empty(),
            "SvgWriter.finish() with open elements"
        );
        self.out
    }

    /// Whether `attrs` sets `name` (to anything but [`Attr::None`]).
    pub(crate) fn has(attrs: &[(&str, Attr<'_>)], name: &str) -> bool {
        has_attr(attrs, name)
    }
}
