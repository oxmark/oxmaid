//! Pieces of `@mermaid-js/shared` the ER and requirement ports draw with that the graph kit did
//! not have yet: `cls`, `paletteSlots`, `styleCache`, `placeTitle`, `titleAt` and
//! `titledViewBox` of `shared/src/svg/document.ts`, `parseGenericTypes` of
//! `shared/src/parser/generic-types.ts`, core's `readLabel` (`core/src/text/markdown-warning.ts`,
//! warnings dropped), the AST id escaper of `core/src/parser-kit/ast.ts` and the engine call of
//! `mermaid-base/src/draw-context.ts` (`layoutCall`, the default `layered` engine).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::{LayoutGraph, LayoutModel, LayoutWarning};
use crate::v13::core::layout::{layered, title_ladder};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::source::{label_source, LabelSource};
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::shared::svg::document::bounds_view_box;

/// `cls`: class names as a suffix of a `class` attribute, each stripped to `[\w-]`, led by a
/// space.
pub(crate) fn cls<S: AsRef<str>>(names: &[S]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .as_ref()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// `PaletteTint`: a slot of the theme's colour palette (v12 `color-<n>`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PaletteTint {
    pub id: String,
    pub stroke: String,
    pub fill: Option<String>,
}

/// `paletteSlots(theme)` (`fillBy: 'order'`).
pub(crate) struct Palette {
    border: Vec<String>,
    bkg: Vec<String>,
}

impl Palette {
    pub(crate) fn new(theme: &crate::v13::core::theme::Theme) -> Self {
        Palette {
            border: theme.palette("borderColorArray"),
            bkg: theme.palette("bkgColorArray"),
        }
    }

    /// The slot of the `order`-th thing, or `None` when the theme has no palette.
    pub(crate) fn slot(&self, order: usize) -> Option<PaletteTint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(PaletteTint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[order % self.bkg.len()].clone()),
        })
    }
}

/// `styleCache(classDefs, warn)`: the checked style of a thing from its classes' declarations,
/// then its own; one check per distinct list.
pub(crate) struct StyleCache<'a> {
    defs: HashMap<&'a str, &'a [String]>,
    styles: RefCell<HashMap<String, CheckedStyle>>,
}

impl<'a> StyleCache<'a> {
    pub(crate) fn new(defs: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Self {
        let mut map = HashMap::new();
        for (name, styles) in defs {
            // `new Map(entries)`: a later entry of one name wins.
            map.insert(name, styles);
        }
        StyleCache {
            defs: map,
            styles: RefCell::new(HashMap::new()),
        }
    }

    /// The style of a thing with `classes` and its own declarations `own`.
    pub(crate) fn get<S: AsRef<str>>(&self, classes: &[S], own: &[String]) -> CheckedStyle {
        let has_defs = !self.defs.is_empty();
        if own.is_empty() && (!has_defs || classes.is_empty()) {
            return CheckedStyle::default();
        }
        let mut decls: Vec<String> = Vec::new();
        if has_defs {
            for name in classes {
                if let Some(def) = self.defs.get(name.as_ref()) {
                    for s in join_style(def) {
                        decls.push(js_trim(&s).to_string());
                    }
                }
            }
        }
        for s in join_style(own) {
            decls.push(js_trim(&s).to_string());
        }
        if decls.is_empty() {
            return CheckedStyle::default();
        }
        let key = decls.join(";");
        self.styles
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| check_style(&decls, true))
            .clone()
    }
}

/// `PlacedTitle`: a laid-out title and its centre.
#[derive(Debug, Clone)]
pub(crate) struct PlacedTitle {
    pub label: MeasuredLabel,
    pub x: f64,
    pub y: f64,
}

/// `readLabel(label, { markdown }, ctx)`: the label rule (its warnings are not reported).
pub(crate) fn read_label(text: &str, markdown: bool, ctx: &RenderContext<'_>) -> LabelSource {
    label_source(text, markdown, markdown_always(ctx))
}

/// The resolved `markdownAlwaysOn`.
pub(crate) fn markdown_always(ctx: &RenderContext<'_>) -> bool {
    matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)))
}

/// `placeTitle(text, width, topMargin, ctx, size)`.
pub(crate) fn place_title(
    text: Option<&str>,
    width: f64,
    top_margin: f64,
    ctx: &RenderContext<'_>,
    size: f64,
) -> Option<PlacedTitle> {
    let t = js_trim(text?);
    if t.is_empty() {
        return None;
    }
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size,
        weight: 400.0,
    };
    let source = read_label(t, false, ctx);
    let tags = ctx.inline.tags_only();
    let label = layout_label(
        &source.text,
        &font,
        f64::INFINITY,
        &ctx.measurer,
        LabelOptions {
            markup: source.markup,
            inline: Some(&tags),
            ..Default::default()
        },
    );
    Some(title_at(label, width, top_margin))
}

/// `titleAt(label, width, topMargin)`.
pub(crate) fn title_at(label: MeasuredLabel, width: f64, top_margin: f64) -> PlacedTitle {
    let y = label.height / 2.0 - top_margin - label.baseline;
    PlacedTitle {
        label,
        x: width / 2.0,
        y,
    }
}

/// `titledViewBox(box, title, pad)` as the root's view box.
pub(crate) fn titled_view_box(
    width: f64,
    height: f64,
    title: Option<&PlacedTitle>,
    pad: f64,
) -> [f64; 4] {
    let Some(t) = title else {
        return bounds_view_box(0.0, 0.0, width, height);
    };
    let half = t.label.width / 2.0;
    let x0 = (0.0f64).min(t.x - half - pad).floor();
    let y0 = (0.0f64).min(t.y - t.label.height / 2.0 - pad).floor();
    let x1 = (width.ceil().max(1.0)).max(t.x + half + pad).ceil();
    [x0, y0, x1 - x0, height.ceil().max(1.0) - y0]
}

/// `LITERAL` and `REFERENCES` brackets of `parseGenericTypes`.
#[cfg(test)]
pub(crate) const LITERAL: (&str, &str) = ("<", ">");
pub(crate) const REFERENCES: (&str, &str) = ("&lt;", "&gt;");

fn tildes(s: &str) -> usize {
    s.bytes().filter(|&b| b == b'~').count()
}

fn process_set(input: &str, (open, close): (&str, &str)) -> String {
    let count = tildes(input);
    if count <= 1 {
        return input.to_string();
    }
    let mut text = input;
    let mut lead = false;
    if count % 2 != 0 && text.starts_with('~') {
        text = &text[1..];
        lead = true;
    }
    let at: Vec<usize> = text
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'~')
        .map(|(i, _)| i)
        .collect();
    let mut repl: HashMap<usize, &str> = HashMap::new();
    let mut k = 0;
    while at.len() > k + 1 && k < at.len() - 1 - k {
        repl.insert(at[k], open);
        repl.insert(at[at.len() - 1 - k], close);
        k += 1;
    }
    let mut out = String::with_capacity(text.len() + 8);
    if lead {
        out.push('~');
    }
    for (i, c) in text.char_indices() {
        match repl.get(&i) {
            Some(r) => out.push_str(r),
            None => out.push(c),
        }
    }
    out
}

/// `parseGenericTypes(input, brackets)`: `List~T~` → `List<T>`.
pub(crate) fn generic_types(input: &str, brackets: (&str, &str)) -> String {
    let mut sets: Vec<&str> = Vec::new();
    let mut from = 0;
    while let Some(at) = input[from..].find(',').map(|a| a + from) {
        sets.push(&input[from..at]);
        sets.push(",");
        from = at + 1;
    }
    sets.push(&input[from..]);
    let mut out: Vec<String> = Vec::with_capacity(sets.len());
    let mut i = 0;
    while i < sets.len() {
        let joins = sets[i] == "," && i > 0 && i + 1 < sets.len();
        if joins && tildes(sets[i - 1]) == 1 && tildes(sets[i + 1]) == 1 {
            out.pop();
            out.push(process_set(
                &format!("{},{}", sets[i - 1], sets[i + 1]),
                brackets,
            ));
            i += 2;
        } else {
            out.push(process_set(sets[i], brackets));
            i += 1;
        }
    }
    out.concat()
}

/// Core's AST id escaper (`esc` of `parser-kit/ast.ts`, `idEscaper` of `shared/parser/support`):
/// each character of `set` as `%XX`.
pub(crate) fn escape_id_with(name: &str, set: &[char]) -> String {
    if !name.contains(set) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if set.contains(&c) {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// `%`, `>`, `@` and `#`: what AST ids reserve.
pub(crate) const ID_RESERVED: &[char] = &['%', '>', '@', '#'];

/// `ctx.layout(graph)` with core's `layered`: the engine through `layoutTitles`. An input the
/// engine rejects lays out nothing.
pub(crate) fn layout_graph(graph: &LayoutGraph) -> LayoutModel {
    let engine = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| layered::layered(g);
    title_ladder::layout_titles(&engine, graph, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
        width: 0.0,
        height: 0.0,
        nodes: Default::default(),
        edges: Default::default(),
        groups: Default::default(),
        direction: graph.direction,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_types_match_v12() {
        assert_eq!(generic_types("List~T~", LITERAL), "List<T>");
        assert_eq!(generic_types("Map~K, V~", LITERAL), "Map<K, V>");
        assert_eq!(generic_types("Map~K,V~", REFERENCES), "Map&lt;K,V&gt;");
        assert_eq!(generic_types("~a~b~", LITERAL), "~a<b>");
        assert_eq!(generic_types("plain", LITERAL), "plain");
    }

    #[test]
    fn cls_strips_names() {
        assert_eq!(cls(&["default", "a b", "x.y", ""]), " default ab xy");
    }
}
