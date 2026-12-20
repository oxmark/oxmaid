//! What the flowchart draws with from `packages/shared/src/svg/document.ts` (`cls`,
//! `clickCursor`, `paletteSlots`, `styleCache`, `animateEdge`, `placeTitle`, `titleAt`,
//! `titledViewBox`), `render/config-length.ts` (`configLengths`), and `ctx.layout` as
//! `mermaid-base/src/draw-context.ts` calls it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::layout::layered::layered;
use crate::v13::core::layout::title_ladder::layout_titles;
use crate::v13::core::layout::types::{LayoutGraph, LayoutModel, LayoutWarning};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::core::theme::Theme;

/// `ctx.layout(graph)`: core's `layered` through `layoutTitles`. A graph the engine refuses
/// gives an empty model.
pub(crate) fn layout(graph: &LayoutGraph) -> LayoutModel {
    let engine = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| layered(g);
    layout_titles(&engine, graph, &mut Vec::new()).unwrap_or_default()
}

/// `cls`: class names as a suffix for a `class` attribute, each stripped to `[\w-]`, led by a
/// space.
pub(crate) fn cls<S: AsRef<str>>(names: &[S]) -> String {
    let mut out = String::new();
    for n in names {
        let start = out.len() + 1;
        out.push(' ');
        out.extend(
            n.as_ref()
                .chars()
                .filter(|&c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        );
        if out.len() == start {
            out.pop();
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

/// `paletteSlots(theme)`: the palette slot of the `order`-th thing.
pub(crate) struct PaletteSlots {
    border: Vec<String>,
    bkg: Vec<String>,
}

impl PaletteSlots {
    pub(crate) fn new(theme: &Theme) -> Self {
        PaletteSlots {
            border: theme.palette("borderColorArray"),
            bkg: theme.palette("bkgColorArray"),
        }
    }

    pub(crate) fn of(&self, order: usize) -> Option<PaletteTint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        let fill = (!self.bkg.is_empty()).then(|| self.bkg[order % self.bkg.len()].clone());
        Some(PaletteTint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill,
        })
    }
}

/// `styleCache(classDefs)`: the checked style of a thing from its classes' declarations, then
/// its own; one check per distinct list.
pub(crate) struct StyleCache<'m> {
    defs: HashMap<&'m str, &'m [String]>,
    styles: RefCell<HashMap<String, Rc<CheckedStyle>>>,
    empty: Rc<CheckedStyle>,
}

impl<'m> StyleCache<'m> {
    pub(crate) fn new(defs: impl Iterator<Item = (&'m str, &'m [String])>) -> Self {
        let mut map = HashMap::new();
        for (k, v) in defs {
            map.insert(k, v);
        }
        StyleCache {
            defs: map,
            styles: RefCell::new(HashMap::new()),
            empty: Rc::new(check_style::<&str>(&[], true)),
        }
    }

    fn add(&self, decls: &mut Vec<String>, name: &str) {
        if let Some(def) = self.defs.get(name) {
            for s in join_style(def) {
                decls.push(js_trim(&s).to_string());
            }
        }
    }

    /// The style of `base` classes, then `classes`, then `own` declarations.
    pub(crate) fn style_of<S: AsRef<str>>(
        &self,
        base: &[&str],
        classes: &[S],
        own: Option<&[String]>,
    ) -> Rc<CheckedStyle> {
        let own = own.filter(|o| !o.is_empty());
        let has_defs = !self.defs.is_empty();
        if base.is_empty() && own.is_none() && (!has_defs || classes.is_empty()) {
            return self.empty.clone();
        }
        let mut decls: Vec<String> = Vec::new();
        for name in base {
            self.add(&mut decls, name);
        }
        if has_defs {
            for name in classes {
                self.add(&mut decls, name.as_ref());
            }
        }
        if let Some(own) = own {
            for s in join_style(own) {
                decls.push(js_trim(&s).to_string());
            }
        }
        if decls.is_empty() {
            return self.empty.clone();
        }
        let key = decls.join(";");
        let mut styles = self.styles.borrow_mut();
        if let Some(s) = styles.get(&key) {
            return s.clone();
        }
        let style = Rc::new(check_style(&decls, true));
        styles.insert(key, style.clone());
        style
    }
}

/// `ANIMATED_DASH`.
pub(crate) const ANIMATED_DASH: &str = "9,5";

/// `animateEdge`: animates the open edge group as v12's `.edge-animation-*` did, and says
/// whether it did.
pub(crate) fn animate_edge(
    w: &mut SvgWriter,
    animate: Option<bool>,
    animation: Option<&str>,
) -> bool {
    if animate != Some(true) && animation.is_none() {
        return false;
    }
    w.leaf(
        "animate",
        &[
            ("attributeName", Attr::Str("stroke-dashoffset")),
            ("from", Attr::Num(900.0)),
            ("to", Attr::Num(0.0)),
            (
                "dur",
                Attr::Num(if animation == Some("slow") {
                    50.0
                } else {
                    20.0
                }),
            ),
            ("repeatCount", Attr::Str("indefinite")),
        ],
    );
    true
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
    let t = js_trim(text?);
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
    let y = label.height / 2.0 - top_margin - label.baseline;
    Some(PlacedTitle {
        label,
        x: width / 2.0,
        y,
    })
}

/// `titledViewBox`: `None` for the drawing's own box, else the grown `[x, y, width, height]`.
pub(crate) fn titled_view_box(
    width: f64,
    height: f64,
    title: Option<&PlacedTitle>,
    pad: f64,
) -> Option<[f64; 4]> {
    let title = title?;
    let half = title.label.width / 2.0;
    let x0 = js_min(0.0, title.x - half - pad).floor();
    let y0 = js_min(0.0, title.y - title.label.height / 2.0 - pad).floor();
    let x1 = js_max(js_max(1.0, width.ceil()), title.x + half + pad).ceil();
    Some([x0, y0, x1 - x0, js_max(1.0, height.ceil()) - y0])
}

/// `NUMERIC`: `/^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$/i`.
fn numeric(s: &str) -> bool {
    let b = js_trim(s).as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > s
    };
    if digits(&mut i) {
        if b.get(i) == Some(&b'.') {
            i += 1;
            digits(&mut i);
        }
    } else if b.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    } else {
        return false;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == b.len()
}

/// `configLengths(section, defaults)`: a key's length in px, or `None` when it is unset.
pub(crate) fn config_length(section: Option<&Map>, defaults: &Map, key: &str) -> Option<f64> {
    let value = section.and_then(|s| s.get(key))?;
    let n = match value {
        Value::Str(s) if numeric(s) => Some(crate::v13::plugins::jsnum::string_to_number(s)),
        Value::Num(n) => Some(*n),
        _ => None,
    };
    match n {
        Some(n) if (0.0..1e4).contains(&n) => Some(n),
        _ => match defaults.get(key) {
            Some(Value::Num(d)) => Some(*d),
            _ => None,
        },
    }
}
