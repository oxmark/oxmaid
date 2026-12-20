//! Mermaid style statements (`style`, `classDef`, `linkStyle`) as checked presentation
//! attributes: `packages/core/src/svg/declarations.ts` (`checkStyle`, `joinStyle`) and
//! `checkLength` of `style.ts`. Warnings (`STYLE_PROPERTY_DROPPED`, `STYLE_VALUE_DROPPED`) are
//! not reported.

use super::style::{
    check_css_color, declaration_value, font_family_value, is_css_number, is_js_space,
    is_safe_style_value, js_trim,
};
use super::{set_attr, Attr, Attrs};

/// `RE_LENGTH`: `^-?(?:\d{1,10}(?:\.\d{1,10})?|\.\d{1,10})(?:px|em|…|%)?$`, case-insensitive.
pub(crate) fn is_css_length(v: &str) -> bool {
    let s = v.strip_prefix('-').unwrap_or(v);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        frac = j - f;
        if frac == 0 {
            return false;
        }
        i = j;
    }
    if int > 10 || frac > 10 || (int == 0 && frac == 0) {
        return false;
    }
    let unit = s[i..].to_ascii_lowercase();
    matches!(
        unit.as_str(),
        "" | "px"
            | "em"
            | "rem"
            | "ex"
            | "ch"
            | "pt"
            | "pc"
            | "cm"
            | "mm"
            | "in"
            | "vw"
            | "vh"
            | "%"
    )
}

/// `checkLength`: a CSS length or plain number, trimmed.
pub(crate) fn check_length(value: &str) -> Option<&str> {
    let v = js_trim(value);
    is_css_length(v).then_some(v)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blend,
    Color,
    Length,
    Size,
    Spacing,
    Opacity,
    Dash,
    Weight,
    FontStyle,
    Family,
    Decoration,
    Cap,
    Join,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Shape,
    Text,
    Both,
    Style,
}

/// `PROPERTIES`.
const PROPERTIES: &[(&str, Kind, Target)] = &[
    ("fill", Kind::Color, Target::Shape),
    ("stroke", Kind::Color, Target::Shape),
    ("stroke-width", Kind::Length, Target::Shape),
    ("rx", Kind::Length, Target::Shape),
    ("ry", Kind::Length, Target::Shape),
    ("stroke-dasharray", Kind::Dash, Target::Shape),
    ("stroke-dashoffset", Kind::Length, Target::Shape),
    ("stroke-opacity", Kind::Opacity, Target::Shape),
    ("stroke-linecap", Kind::Cap, Target::Shape),
    ("stroke-linejoin", Kind::Join, Target::Shape),
    ("fill-opacity", Kind::Opacity, Target::Shape),
    ("opacity", Kind::Opacity, Target::Both),
    ("color", Kind::Color, Target::Text),
    ("font-size", Kind::Size, Target::Text),
    ("font-family", Kind::Family, Target::Text),
    ("font-weight", Kind::Weight, Target::Text),
    ("font-style", Kind::FontStyle, Target::Text),
    ("text-decoration", Kind::Decoration, Target::Text),
    ("letter-spacing", Kind::Spacing, Target::Text),
    ("mix-blend-mode", Kind::Blend, Target::Style),
];

const FONT_SIZES: &[&str] = &[
    "xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "smaller", "larger",
];
const WEIGHTS: &[&str] = &[
    "normal", "bold", "bolder", "lighter", "100", "200", "300", "400", "500", "600", "700", "800",
    "900",
];

fn one_of(set: &[&str], lower: String) -> Option<String> {
    set.contains(&lower.as_str()).then_some(lower)
}

fn check_value(kind: Kind, v: &str) -> Option<String> {
    let lower = v.to_lowercase();
    match kind {
        Kind::Blend => one_of(&["normal", "multiply"], lower),
        Kind::Color => check_css_color(v).map(str::to_string),
        Kind::Length => check_length(v).map(str::to_string),
        Kind::Size => {
            if FONT_SIZES.contains(&lower.as_str()) {
                Some(lower)
            } else {
                check_length(v).map(str::to_string)
            }
        }
        Kind::Spacing => {
            if lower == "normal" {
                Some(lower)
            } else {
                check_length(v).map(str::to_string)
            }
        }
        Kind::Opacity => is_css_number(v).then(|| v.to_string()),
        Kind::Dash => {
            if lower == "none" {
                return Some(lower);
            }
            let parts: Vec<&str> = v
                .split(|c: char| c == ',' || is_js_space(c))
                .filter(|p| !p.is_empty())
                .collect();
            (!parts.is_empty() && parts.len() <= 32 && parts.iter().all(|p| is_css_length(p)))
                .then(|| parts.join(" "))
        }
        Kind::Weight => one_of(WEIGHTS, lower),
        Kind::FontStyle => one_of(&["normal", "italic", "oblique"], lower),
        Kind::Family => font_family_value(v).map(str::to_string),
        Kind::Decoration => {
            let words: Vec<&str> = split_js_space_runs(&lower);
            (words.len() <= 3
                && words
                    .iter()
                    .all(|w| matches!(*w, "none" | "underline" | "overline" | "line-through")))
            .then(|| words.join(" "))
        }
        Kind::Cap => one_of(&["butt", "round", "square"], lower),
        Kind::Join => one_of(&["miter", "round", "bevel"], lower),
    }
}

/// `s.split(/\s+/)`: empty pieces at the ends kept, as JavaScript's split keeps them.
fn split_js_space_runs(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (i, c) in s.char_indices() {
        if is_js_space(c) {
            if !in_space {
                out.push(&s[start..i]);
                in_space = true;
            }
        } else if in_space {
            start = i;
            in_space = false;
        }
    }
    out.push(if in_space { "" } else { &s[start..] });
    out
}

/// `CheckedStyle`: checked declarations as presentation attributes.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct CheckedStyle {
    /// For the shape or line: fill, stroke, stroke-*, opacity, and `style` holding only
    /// `mix-blend-mode`.
    pub shape: Vec<(&'static str, String)>,
    /// For the label: `color` becomes `fill`, plus font-* and text-decoration.
    pub text: Vec<(&'static str, String)>,
}

fn put(list: &mut Vec<(&'static str, String)>, name: &'static str, value: String) {
    if let Some(slot) = list.iter_mut().find(|(n, _)| *n == name) {
        slot.1 = value;
    } else {
        list.push((name, value));
    }
}

impl CheckedStyle {
    /// Whether no declaration was kept.
    pub(crate) fn is_empty(&self) -> bool {
        self.shape.is_empty() && self.text.is_empty()
    }

    /// The shape declarations as writer attributes.
    pub(crate) fn shape_attrs(&self) -> Attrs<'_> {
        self.shape.iter().map(|(n, v)| (*n, Attr::Str(v))).collect()
    }

    /// The text declarations as writer attributes.
    pub(crate) fn text_attrs(&self) -> Attrs<'_> {
        self.text.iter().map(|(n, v)| (*n, Attr::Str(v))).collect()
    }

    /// A shape declaration's value.
    pub(crate) fn shape_get(&self, name: &str) -> Option<&str> {
        self.shape
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    /// A text declaration's value.
    pub(crate) fn text_get(&self, name: &str) -> Option<&str> {
        self.text
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Spreads checked declarations over attributes (`{ ...attrs, ...style.shape }`).
pub(crate) fn spread_style<'a>(attrs: &mut Attrs<'a>, decls: &'a [(&'static str, String)]) {
    for (n, v) in decls {
        set_attr(attrs, n, Attr::Str(v));
    }
}

fn open_paren(s: &str) -> bool {
    let mut depth = 0;
    for c in s.chars() {
        if c == '(' {
            depth += 1;
        } else if c == ')' && depth > 0 {
            depth -= 1;
        }
    }
    depth > 0
}

/// `/^\s*font-family\s*:/i`.
fn starts_font_family(s: &str) -> bool {
    let t = s.trim_start_matches(is_js_space);
    let Some(head) = t.get(..11) else {
        return false;
    };
    head.eq_ignore_ascii_case("font-family")
        && t[11..].trim_start_matches(is_js_space).starts_with(':')
}

/// `joinStyle`: rejoins the pieces of one value a split at commas cut (D706).
pub(crate) fn join_style<S: AsRef<str>>(declarations: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(declarations.len());
    for piece in declarations {
        let piece = piece.as_ref();
        if let Some(prev) = out.last_mut() {
            if declarations.len() >= 2
                && !piece.contains(':')
                && !js_trim(piece).is_empty()
                && (open_paren(prev) || starts_font_family(prev))
            {
                let joined = format!("{}, {}", prev.trim_end_matches(is_js_space), js_trim(piece));
                *prev = joined;
                continue;
            }
        }
        out.push(piece.to_string());
    }
    out
}

fn apply(decl: &str, out: &mut CheckedStyle) -> bool {
    let at = decl.find(':');
    let prop = js_trim(at.map_or(decl, |a| &decl[..a])).to_lowercase();
    if prop.is_empty() {
        return false;
    }
    let Some(&(name, kind, target)) = PROPERTIES.iter().find(|(p, _, _)| *p == prop) else {
        return false;
    };
    let Some(at) = at else {
        return false;
    };
    let raw = declaration_value(&decl[at + 1..]);
    if !is_safe_style_value(&raw) {
        return false;
    }
    let Some(value) = check_value(kind, &raw) else {
        return false;
    };
    match target {
        Target::Style => put(&mut out.shape, "style", format!("{name}:{value}")),
        Target::Shape => put(&mut out.shape, name, value),
        Target::Text => put(
            &mut out.text,
            if name == "color" { "fill" } else { name },
            value,
        ),
        Target::Both => {
            put(&mut out.shape, name, value.clone());
            put(&mut out.text, name, value);
        }
    }
    true
}

/// `checkStyle`: checks style declarations as the parser split them. Pieces of one value cut
/// at a comma are joined first unless `joined`. Unknown properties and unsafe values are
/// dropped; later declarations win.
pub(crate) fn check_style<S: AsRef<str>>(declarations: &[S], joined: bool) -> CheckedStyle {
    let mut out = CheckedStyle::default();
    if declarations.is_empty() {
        return out;
    }
    if joined {
        for d in declarations {
            apply(d.as_ref(), &mut out);
        }
    } else {
        for d in join_style(declarations) {
            apply(&d, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_declarations() {
        let s = check_style(
            &[
                "fill:#f9f",
                "stroke-width:4px",
                "color:red",
                "font-family:Arial",
                " Helvetica",
                "opacity:0.5",
                "mix-blend-mode:Multiply",
                "bogus:1",
                "fill:rgb(1",
                "2",
                "3)",
            ],
            false,
        );
        assert_eq!(
            s.shape,
            vec![
                ("fill", "rgb(1, 2, 3)".to_string()),
                ("stroke-width", "4px".to_string()),
                ("opacity", "0.5".to_string()),
                ("style", "mix-blend-mode:multiply".to_string()),
            ]
        );
        assert_eq!(
            s.text,
            vec![
                ("fill", "red".to_string()),
                ("font-family", "Arial, Helvetica".to_string()),
                ("opacity", "0.5".to_string()),
            ]
        );
    }
}
