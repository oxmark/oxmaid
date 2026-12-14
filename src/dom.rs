//! A tiny SVG document model that mirrors what Mermaid does with d3:
//! append, `lower()` (move to first child), attributes, inline styles and text,
//! then serialization the way a browser's `innerHTML` writes it. Renderers that
//! follow Mermaid step by step use it to produce the same element order.

use std::borrow::Cow;

/// Index of a node in a [`Dom`].
pub(crate) type NodeId = usize;

struct Node {
    tag: &'static str,
    attrs: Vec<(&'static str, Cow<'static, str>)>,
    style: Vec<(&'static str, String)>,
    text: Option<String>,
    children: Vec<NodeId>,
    parent: Option<NodeId>,
}

/// An element tree, rooted at node 0.
pub(crate) struct Dom {
    nodes: Vec<Node>,
}

impl Dom {
    pub fn new(root: &'static str) -> Self {
        Dom {
            nodes: vec![Node {
                tag: root,
                attrs: Vec::new(),
                style: Vec::new(),
                text: None,
                children: Vec::new(),
                parent: None,
            }],
        }
    }

    pub const ROOT: NodeId = 0;

    fn create(&mut self, parent: NodeId, tag: &'static str) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Node {
            tag,
            attrs: Vec::new(),
            style: Vec::new(),
            text: None,
            children: Vec::new(),
            parent: Some(parent),
        });
        id
    }

    /// Appends a new element as the last child of `parent`.
    pub fn append(&mut self, parent: NodeId, tag: &'static str) -> NodeId {
        let id = self.create(parent, tag);
        self.nodes[parent].children.push(id);
        id
    }

    /// Appends markup that is serialized as is: for large constant
    /// fragments, which then skip escaping.
    pub fn append_raw(&mut self, parent: NodeId, markup: String) -> NodeId {
        let id = self.create(parent, "");
        self.nodes[id].text = Some(markup);
        self.nodes[parent].children.push(id);
        id
    }

    /// Replaces the element, in place, by markup serialized as is: d3's
    /// `insertBefore(markup, node)` followed by `node.remove()`.
    pub fn replace_raw(&mut self, id: NodeId, markup: String) {
        let node = &mut self.nodes[id];
        node.tag = "";
        node.attrs.clear();
        node.style.clear();
        node.children.clear();
        node.text = Some(markup);
    }

    /// Inserts a new element as the first child of `parent`.
    pub fn prepend(&mut self, parent: NodeId, tag: &'static str) -> NodeId {
        let id = self.create(parent, tag);
        self.nodes[parent].children.insert(0, id);
        id
    }

    /// d3's `lower()`: moves the element to the front of its parent.
    pub fn lower(&mut self, id: NodeId) {
        if let Some(p) = self.nodes[id].parent {
            let children = &mut self.nodes[p].children;
            if let Some(i) = children.iter().position(|&c| c == id) {
                children.remove(i);
                children.insert(0, id);
            }
        }
    }

    /// Sets an attribute, keeping its position if it already exists.
    pub fn attr(
        &mut self,
        id: NodeId,
        name: &'static str,
        value: impl Into<Cow<'static, str>>,
    ) -> &mut Self {
        if name == "xlink:href" {
            self.attr(Self::ROOT, "xmlns:xlink", "http://www.w3.org/1999/xlink");
        }
        let value = value.into();
        let attrs = &mut self.nodes[id].attrs;
        match attrs.iter_mut().find(|(k, _)| *k == name) {
            Some(slot) => slot.1 = value,
            None => attrs.push((name, value)),
        }
        self
    }

    /// Sets a numeric attribute, formatted like JavaScript's `String(n)`.
    pub fn num(&mut self, id: NodeId, name: &'static str, value: f64) -> &mut Self {
        self.attr(id, name, js_num(value))
    }

    /// Sets an inline style property. Colors are normalized to `rgb(...)`,
    /// as the browser's CSS object model does.
    pub fn style(&mut self, id: NodeId, name: &'static str, value: &str) -> &mut Self {
        let value = normalize_color(value).unwrap_or_else(|| value.to_string());
        let style = &mut self.nodes[id].style;
        match style.iter_mut().find(|(k, _)| *k == name) {
            Some(slot) => slot.1 = value,
            None => style.push((name, value)),
        }
        self
    }

    /// Sets an inline style property to a value already in the form the
    /// browser serializes it (no color normalization).
    pub fn style_raw(&mut self, id: NodeId, name: &'static str, value: String) -> &mut Self {
        let style = &mut self.nodes[id].style;
        match style.iter_mut().find(|(k, _)| *k == name) {
            Some(slot) => slot.1 = value,
            None => style.push((name, value)),
        }
        self
    }

    /// Sets the text content (children are dropped).
    pub fn text(&mut self, id: NodeId, text: impl Into<String>) -> &mut Self {
        self.nodes[id].children.clear();
        self.nodes[id].text = Some(text.into());
        self
    }

    /// Serializes `id` and its subtree like `outerHTML`.
    pub fn serialize(&self, id: NodeId, out: &mut String) {
        let node = &self.nodes[id];
        if node.tag.is_empty() {
            out.push_str(node.text.as_deref().unwrap_or_default());
            return;
        }
        out.push('<');
        out.push_str(node.tag);
        for (k, v) in &node.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            if matches!(*k, "name" | "class" | "data-id" | "data-from" | "data-to") {
                escape_attr(&crate::source::decode_entity_markers(v), out);
            } else {
                escape_attr(v, out);
            }
            out.push('"');
        }
        if !node.style.is_empty() {
            out.push_str(" style=\"");
            for (i, (k, v)) in node.style.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(k);
                out.push_str(": ");
                escape_attr(v, out);
                out.push(';');
            }
            out.push('"');
        }
        out.push('>');
        if let Some(t) = &node.text {
            if node.tag == "style" {
                escape_text(t, out);
            } else {
                escape_text(&crate::source::decode_entity_markers(t), out);
            }
        }
        for &c in &node.children {
            self.serialize(c, out);
        }
        out.push_str("</");
        out.push_str(node.tag);
        out.push('>');
    }
}

pub(crate) fn escape_attr(s: &str, out: &mut String) {
    escape(s, out, true);
}

pub(crate) fn escape_text(s: &str, out: &mut String) {
    escape(s, out, false);
}

/// Copies `s` in runs between the characters that need XML escaping.
fn escape(s: &str, out: &mut String, quote: bool) {
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' if quote => "&quot;",
            '\u{a0}' => "&#160;",
            _ if crate::svg::is_xml_char(c) => continue,
            _ => "�",
        };
        out.push_str(&s[start..i]);
        out.push_str(rep);
        start = i + c.len_utf8();
    }
    out.push_str(&s[start..]);
}

/// Appends `v` as JavaScript's `String(n)` spells it: [`js_num`] without
/// its allocations wherever Rust's shortest spelling cannot be a tie (fewer
/// than 16 digits, or no exact halfway point at that many decimals).
pub(crate) fn push_js_num(out: &mut String, v: f64) {
    use std::fmt::Write;
    let a = v.abs();
    if a <= 9_007_199_254_740_992.0 && v.trunc() == v {
        // `-0` is `0`.
        let _ = write!(out, "{}", v as i64);
        return;
    }
    if (1e-6..1e21).contains(&a) {
        let mut buf = [0u8; 40];
        if let Some(p) = crate::ryu::write_plain(v, &mut buf) {
            if p.significant < 16 || !crate::svg::may_be_tie(v, p.decimals) {
                // Only ASCII was written.
                out.push_str(std::str::from_utf8(&buf[..p.len]).unwrap_or_default());
                return;
            }
        }
    }
    out.push_str(&js_num(v));
}

/// The significant digits of a plain decimal spelling.
fn significant_digits(s: &str) -> usize {
    s.bytes()
        .filter(u8::is_ascii_digit)
        .skip_while(|&b| b == b'0')
        .count()
}

/// Formats a number like JavaScript's `String(n)`.
pub(crate) fn js_num(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if (1e-6..1e21).contains(&a) {
        return ties_to_even(v, crate::svg::Decimal(v).to_string());
    }
    // Exponent form: `1e-7`, `1.5e+21`.
    let s = format!("{v:e}");
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if exp >= 0 {
        format!("{mant}e+{exp}")
    } else {
        format!("{mant}e{exp}")
    }
}

/// JavaScript's `Number::toString` picks the even last digit when the value
/// lies exactly halfway between the two shortest spellings that round-trip
/// (`82.555084228515625` is `82.55508422851562`); Rust's formatting rounds
/// such ties up.
fn ties_to_even(v: f64, s: String) -> String {
    if s.find('.').is_none() {
        return s;
    }
    let digits = crate::svg::decimals(&s);
    let last = s.as_bytes()[s.len() - 1];
    // Two spellings of fewer than 16 digits are never both `v`'s.
    if (last - b'0') % 2 == 0 || significant_digits(&s) < 16 || !crate::svg::may_be_tie(v, digits) {
        return s;
    }
    // The exact expansion, far enough to see whether it ends in a lone 5.
    let exact = format!("{:.*}", digits + 30, v);
    let tail = &exact[exact.len() - 30..];
    if !tail.starts_with('5') || tail[1..].bytes().any(|b| b != b'0') {
        return s;
    }
    let truncated = &exact[..exact.len() - 30];
    let mut other = s[..s.len() - 1].to_string();
    // Rust rounded the tie away from the truncated spelling, or kept it.
    other.push(if truncated == s { last + 1 } else { last - 1 } as char);
    if other.parse::<f64>() == Ok(v) {
        other
    } else {
        s
    }
}

/// Converts a hex or named color to the `rgb(r, g, b)` / `rgba(...)` form the
/// browser serializes inline styles with. Returns `None` for other values.
pub(crate) fn normalize_color(v: &str) -> Option<String> {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#') {
        let mut digits = [0; 8];
        for (digit, byte) in digits.get_mut(..hex.len())?.iter_mut().zip(hex.bytes()) {
            *digit = char::from(byte).to_digit(16)? as u8;
        }
        let (r, g, b, a) = match hex.len() {
            3 => (digits[0] * 17, digits[1] * 17, digits[2] * 17, None),
            4 => (
                digits[0] * 17,
                digits[1] * 17,
                digits[2] * 17,
                Some(digits[3] * 17),
            ),
            6 => (
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                None,
            ),
            8 => (
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                Some(digits[6] * 16 + digits[7]),
            ),
            _ => return None,
        };
        return Some(match a {
            None | Some(255) => format!("rgb({r}, {g}, {b})"),
            Some(a) => format!("rgba({r}, {g}, {b}, {})", alpha(a)),
        });
    }
    let (r, g, b, a) = crate::color::css_rgba(v)?;
    Some(if a >= 1.0 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgba({r}, {g}, {b}, {})", alpha((a * 255.0).round() as u8))
    })
}

/// Alpha as Chromium serializes an 8-bit alpha: the shortest decimal that
/// maps back to the same byte.
fn alpha(a: u8) -> String {
    for digits in 1..=3 {
        let scale = 10f64.powi(digits);
        let v = (f64::from(a) / 255.0 * scale).round() / scale;
        if (v * 255.0).round() as u8 == a {
            return js_num(v);
        }
    }
    js_num(f64::from(a) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_js_num_spells_like_js_num() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut values = vec![0.0, -0.0, 1e-7, 1e21, 1.5e20, 82.5 + 0.055_084_228_515_625];
        for _ in 0..20_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            values.push(f64::from_bits(state >> 2));
            values.push((state >> 40) as f64 / 64.0 - 1e5);
        }
        for v in values {
            let mut out = String::from("x");
            push_js_num(&mut out, v);
            assert_eq!(out[1..], js_num(v), "{v:e}");
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(js_num(75.0), "75");
        assert_eq!(js_num(-0.0), "0");
        assert_eq!(js_num(20.307692307692307), "20.307692307692307");
        assert_eq!(js_num(1e-7), "1e-7");
        assert_eq!(js_num(0.5), "0.5");
        assert_eq!(js_num(82.5 + 0.055_084_228_515_625), "82.55508422851562");
        assert_eq!(js_num(-82.5 - 0.055_084_228_515_625), "-82.55508422851562");
        // A 17-digit tie goes to the even candidate, as in JavaScript.
        let tie: f64 = "254.500152587890625".parse().unwrap();
        assert_eq!(js_num(tie), "254.50015258789062");
        assert_eq!(js_num(-tie), "-254.50015258789062");
    }

    #[test]
    fn colors() {
        assert_eq!(normalize_color("#E879F9").unwrap(), "rgb(232, 121, 249)");
        assert_eq!(normalize_color("#fff").unwrap(), "rgb(255, 255, 255)");
        assert!(normalize_color("none").is_none());
    }

    #[test]
    fn tree() {
        let mut d = Dom::new("svg");
        let a = d.append(Dom::ROOT, "g");
        let b = d.append(Dom::ROOT, "rect");
        d.num(b, "x", 1.5).style(b, "fill", "#000");
        d.lower(b);
        d.text(a, "a<b");
        let mut s = String::new();
        d.serialize(Dom::ROOT, &mut s);
        assert_eq!(
            s,
            "<svg><rect x=\"1.5\" style=\"fill: rgb(0, 0, 0);\"></rect><g>a&lt;b</g></svg>"
        );
    }
}

#[cfg(test)]
mod js_num_tests {
    #[test]
    fn ties_round_to_even_like_javascript() {
        assert_eq!(
            super::js_num(-187.244_415_283_203_12),
            "-187.24441528320312"
        );
        assert_eq!(super::js_num(729.336_975_097_656_2), "729.3369750976562");
        assert_eq!(super::js_num(0.1), "0.1");
        assert_eq!(super::js_num(-219.936_523_437_5), "-219.9365234375");
    }
}
