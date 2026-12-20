//! SVG fragments and what a label's spans link to or box: `SvgFragment`, `writeFragment`,
//! `LabelLink` and `LabelBoxSpan` of `packages/core/src/svg/writer.ts`.

use super::writer::{Attr, SvgWriter};

/// A child of a fragment: text or an element.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FragChild {
    Text(String),
    Node(Fragment),
}

/// `SvgFragment`: an element with its attributes in order and its children.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fragment {
    pub tag: &'static str,
    pub attrs: Vec<(&'static str, Attr<'static>)>,
    pub children: Vec<FragChild>,
}

/// `TEXT_HOLDERS`.
fn holds_text(tag: &str) -> bool {
    matches!(tag, "text" | "tspan" | "title" | "desc")
}

/// `LINK_ATTRS`: what a flattened `<a>` leaves out.
fn link_attr(name: &str) -> bool {
    matches!(name, "href" | "target" | "rel" | "cursor")
}

fn open_flattened(
    w: &mut SvgWriter,
    attrs: &[(&'static str, Attr<'static>)],
    in_text: bool,
) -> bool {
    let kept: Vec<(&str, Attr<'_>)> = attrs
        .iter()
        .filter(|(k, v)| *v != Attr::None && !link_attr(k))
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    if kept.is_empty() {
        return false;
    }
    w.open(if in_text { "tspan" } else { "g" }, &kept);
    true
}

/// `writeFragmentInner`: `node` into `w`, an `<a>` flattened (its link dropped) with
/// `flatten_a`; whether an `<a>` was flattened.
pub(crate) fn write_fragment_inner(
    w: &mut SvgWriter,
    node: &Fragment,
    flatten_a: bool,
    in_text: bool,
) -> bool {
    let drop = flatten_a && node.tag == "a";
    if node.children.is_empty() {
        if !drop {
            w.leaf(node.tag, &node.attrs);
        }
        return drop;
    }
    let wrapped = if drop {
        open_flattened(w, &node.attrs, in_text)
    } else {
        w.open(node.tag, &node.attrs);
        true
    };
    let inner_text = in_text || holds_text(node.tag);
    let mut nested = false;
    for child in &node.children {
        match child {
            FragChild::Text(t) => w.text(t),
            FragChild::Node(n) => {
                if write_fragment_inner(w, n, flatten_a, inner_text) {
                    nested = true;
                }
            }
        }
    }
    if wrapped {
        w.close();
    }
    drop || nested
}

/// `writeFragment`: replays `node` into `w`.
pub(crate) fn write_fragment(w: &mut SvgWriter, node: &Fragment) {
    write_fragment_inner(w, node, false, false);
}

/// `LabelLink`: a checked hyperlink on a label span or inline box.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LabelLink {
    pub href: String,
    pub target: Option<&'static str>,
    pub title: Option<String>,
}

/// `LabelBoxSpan` less the span's own fields: a measured box drawn for a span of label text
/// (an image, typeset math, an icon). `text` is its source as written; `node` is drawn with the
/// box's top-left corner at its origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InlineBox {
    pub text: String,
    pub width: f64,
    pub height: f64,
    /// From the top of the box to its baseline, which sits on the line's.
    pub baseline: f64,
    pub node: Fragment,
}
