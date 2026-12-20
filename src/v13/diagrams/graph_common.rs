//! What the graph diagrams (class, state) share beyond the graph kit: `ctx.layout` as
//! `mermaid-base/src/draw-context.ts` calls it (`layoutCall`), and the helpers of
//! `shared/src/svg/document.ts` they draw with (`cls`, `clickCursor`, `paletteSlots`,
//! `placeTitle`, `titledViewBox`), and the parser kit's `AstIds`.

use std::collections::HashMap;

use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::layout::layered::layered;
use crate::v13::core::layout::title_ladder::layout_titles;
use crate::v13::core::layout::types::{LayoutGraph, LayoutModel, LayoutWarning};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::core::theme::Theme;

pub(crate) use crate::v13::diagrams::class::esc_id;

/// `AstIds` of `core/src/parser-kit/ast.ts`: hands out the AST ids of one parse, in call order.
#[derive(Default)]
pub(crate) struct AstIds {
    nodes: HashMap<String, u32>,
    edges: HashMap<(String, String), u32>,
    subgraphs: HashMap<String, u32>,
    statements: HashMap<&'static str, u32>,
}

fn bump<K: std::hash::Hash + Eq>(seen: &mut HashMap<K, u32>, key: K) -> u32 {
    let n = seen.entry(key).or_insert(0);
    *n += 1;
    *n
}

impl AstIds {
    /// `n:<name>`, then `n:<name>@2`, … for later mentions.
    pub(crate) fn node(&mut self, name: &str) -> String {
        let n = bump(&mut self.nodes, name.to_string());
        let id = format!("n:{}", esc_id(name));
        if n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// `e:<from>><to>`, then `#2`, … for parallel edges.
    pub(crate) fn edge(&mut self, from: &str, to: &str) -> String {
        let n = bump(&mut self.edges, (from.to_string(), to.to_string()));
        let id = format!("e:{}>{}", esc_id(from), esc_id(to));
        if n == 1 {
            id
        } else {
            format!("{id}#{n}")
        }
    }

    /// `s:<name>`, then `@2`, … if the same subgraph is opened again.
    pub(crate) fn subgraph(&mut self, name: &str) -> String {
        let n = bump(&mut self.subgraphs, name.to_string());
        let id = format!("s:{}", esc_id(name));
        if n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// `<kind>:<n>`: the n-th statement of `kind` with no user name.
    pub(crate) fn statement(&mut self, kind: &'static str) -> String {
        format!("{kind}:{}", bump(&mut self.statements, kind))
    }
}

/// `ctx.layout(graph)`: core's `layered` through `layoutTitles`. A graph the engine refuses
/// gives an empty model (Mermaid 13 fails the render there).
pub(crate) fn layout(graph: &LayoutGraph) -> LayoutModel {
    let engine = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| layered(g);
    layout_titles(&engine, graph, &mut Vec::new()).unwrap_or_default()
}

/// `cls`: class names as a suffix for a `class` attribute, each stripped to `[\w-]`, led by a
/// space.
pub(crate) fn cls<S: AsRef<str>>(names: &[S]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .as_ref()
            .chars()
            .filter(|&c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// `clickCursor`.
pub(crate) fn click_cursor<S: AsRef<str>>(classes: &[S]) -> Option<&'static str> {
    classes
        .iter()
        .any(|c| c.as_ref() == "clickable")
        .then_some("pointer")
}

/// `PaletteTint`.
pub(crate) struct PaletteTint {
    pub(crate) id: String,
    pub(crate) stroke: String,
    pub(crate) fill: Option<String>,
}

/// `paletteSlots(theme, fillBy)`: the palette slot of the `order`-th thing.
pub(crate) struct PaletteSlots {
    border: Vec<String>,
    bkg: Vec<String>,
    by_slot: bool,
}

impl PaletteSlots {
    pub(crate) fn new(theme: &Theme, by_slot: bool) -> Self {
        PaletteSlots {
            border: theme.palette("borderColorArray"),
            bkg: theme.palette("bkgColorArray"),
            by_slot,
        }
    }

    pub(crate) fn of(&self, order: usize) -> Option<PaletteTint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        let fill = (!self.bkg.is_empty()).then(|| {
            let k = if self.by_slot { slot } else { order };
            self.bkg[k % self.bkg.len()].clone()
        });
        Some(PaletteTint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill,
        })
    }
}

/// `PlacedTitle`.
pub(crate) struct PlacedTitle {
    pub(crate) label: MeasuredLabel,
    pub(crate) x: f64,
    pub(crate) y: f64,
}

/// `placeTitle`: the front-matter title, read by the label rule and laid out in the theme's
/// font at `size`, centred over a drawing `width` wide, its baseline `top_margin` above it.
pub(crate) fn place_title(
    text: Option<&str>,
    width: f64,
    top_margin: f64,
    ctx: &RenderContext<'_>,
    size: f64,
) -> Option<PlacedTitle> {
    let t = crate::v13::core::svg::style::js_trim(text?);
    if t.is_empty() {
        return None;
    }
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size,
        weight: 400.0,
    };
    let always = ctx.config.flag("markdownAlwaysOn") == Some(true);
    let source = label_source(t, false, always);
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

/// `titleAt`.
pub(crate) fn title_at(label: MeasuredLabel, width: f64, top_margin: f64) -> PlacedTitle {
    let y = label.height / 2.0 - top_margin - label.baseline;
    PlacedTitle {
        label,
        x: width / 2.0,
        y,
    }
}

/// `titledViewBox`: `None` for the drawing's own box (`{ width, height }`), else the grown
/// `[x, y, width, height]`.
pub(crate) fn titled_view_box(
    width: f64,
    height: f64,
    title: Option<&PlacedTitle>,
    pad: f64,
) -> Option<[f64; 4]> {
    use crate::v13::core::svg::escape::{js_max, js_min};
    let title = title?;
    let half = title.label.width / 2.0;
    let x0 = js_min(0.0, title.x - half - pad).floor();
    let y0 = js_min(0.0, title.y - title.label.height / 2.0 - pad).floor();
    let x1 = js_max(js_max(1.0, width.ceil()), title.x + half + pad).ceil();
    Some([x0, y0, x1 - x0, js_max(1.0, height.ceil()) - y0])
}

/// `config.<section>.<key>` when it is a number.
pub(crate) fn section_num(ctx: &RenderContext<'_>, section: &str, key: &str) -> Option<f64> {
    match ctx.config.get(section) {
        Some(Value::Obj(m)) => match m.get(key) {
            Some(Value::Num(n)) => Some(*n),
            _ => None,
        },
        _ => None,
    }
}

/// `styleCache` of `shared/src/svg/document.ts`: the checked style of a thing from its classes'
/// declarations, then its own; one check per distinct list.
pub(crate) struct StyleCache {
    defs: HashMap<String, Vec<String>>,
    seen: HashMap<String, CheckedStyle>,
}

impl StyleCache {
    /// `classDefs`: each class's declarations as written.
    pub(crate) fn new<'a>(class_defs: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Self {
        let mut defs = HashMap::new();
        for (id, styles) in class_defs {
            // `new Map(…)`: a later entry of the same id wins.
            defs.insert(id.to_string(), join_style(styles));
        }
        StyleCache {
            defs,
            seen: HashMap::new(),
        }
    }

    /// The style of a thing with `classes` and its `own` declarations.
    pub(crate) fn of<S: AsRef<str>>(&mut self, classes: &[S], own: &[String]) -> CheckedStyle {
        if own.is_empty() && (self.defs.is_empty() || classes.is_empty()) {
            return CheckedStyle::default();
        }
        let mut decls: Vec<String> = Vec::new();
        for name in classes {
            if let Some(def) = self.defs.get(name.as_ref()) {
                decls.extend(def.iter().map(|s| js_trim(s).to_string()));
            }
        }
        if !own.is_empty() {
            decls.extend(join_style(own).iter().map(|s| js_trim(s).to_string()));
        }
        if decls.is_empty() {
            return CheckedStyle::default();
        }
        let key = decls.join(";");
        self.seen
            .entry(key)
            .or_insert_with(|| check_style(&decls, true))
            .clone()
    }
}
