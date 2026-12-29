//! The C4 custom layout: `C4Model` in, [`C4Layout`] out. Text is measured first, in the fonts it
//! is drawn in; then the grid places elements and boundaries, the router draws the relations in
//! model order, and each relation's label goes along its line where it covers least. The title
//! goes above, and the canvas is everything drawn with the config margins all round.
//!
//! Ports `packages/diagram-c4/src/layout/layout.ts`, `layout/metrics.ts`, `layout/room.ts`,
//! `layout/path.ts`, `src/config.ts` (the classic layout's options and fonts) and
//! `src/label-text.ts`, and `layout/cells.ts`: text output is laid out in px too, its text
//! measured in cells of the unit profile's size.

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::units::UnitProfile;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{
    label_source, layout_label, style, FontKey, LabelOptions, Markup, MeasuredLabel, Measurer,
};
use crate::v13::diagrams::charts_common::font_size_px;
use crate::v13::shared::config::readers::{config_number, font_weight_of};
use crate::v13::shared::shapes::kit::PadXY;

use super::grid::{broken_cycles, place_grid, Spacing};
use super::labels::{
    measure_label, place_label, step_for, tag_step_of, Keep, LabelSetup, Lines, MeasuredTag, Spot,
    Taken,
};
use super::pairs::{pair_places, widen_for_labels, Place};
use super::route::{line_of, route, Lanes, Route, RouteKind, RouteOptions, Work};
use super::shapes::{
    label_blockers, port_middle, shape_of, shape_size, Form, Outline, Rect, ShapeRoom,
};
use super::{kind_parts, Boundary, C4Model, Dir, Element, Fields, Relation, ELEMENT_KINDS};

/// `C4_METRICS`: the layout's px lengths.
#[allow(non_snake_case)]
pub(crate) mod M {
    pub(crate) const SECTION_GAP: f64 = 3.0;
    pub(crate) const MIN_WRAP_WIDTH: f64 = 32.0;
    pub(crate) const TYPE_SCALE: f64 = 0.75;
    pub(crate) const DESCR_SCALE: f64 = 0.82;
    pub(crate) const BOUNDARY_LABEL_TOP: f64 = 8.0;
    pub(crate) const BOUNDARY_TYPE_GAP: f64 = 5.0;
    pub(crate) const BOUNDARY_DESCR_GAP: f64 = 20.0;
    pub(crate) const BOUNDARY_LABEL_GROW: f64 = 2.0;
    pub(crate) const BOUNDARY_DESCR_SHRINK: f64 = 2.0;
    pub(crate) const MIN_FONT_SIZE: f64 = 1.0;
    pub(crate) const BOUNDARY_HEAD_PAD_X: f64 = 16.0;
    pub(crate) const BOUNDARY_RADIUS: f64 = 2.5;
    pub(crate) const TITLE_ROW: f64 = 60.0;
    pub(crate) const TITLE_FONT_SIZE: f64 = 16.0;
    pub(crate) const SHAPE_RADIUS: f64 = 12.0;
    pub(crate) const PERSON_HEAD: f64 = 26.0;
    pub(crate) const PERSON_HEAD_RADIUS: f64 = 13.0;
    pub(crate) const PERSON_HEAD_CENTRE: f64 = 14.0;
    pub(crate) const FRAME_INSET: f64 = 8.0;
    pub(crate) const LOOP: f64 = 28.0;
    pub(crate) const LOOP_LABEL_GAP: f64 = 4.0;
    pub(crate) const LOOP_ROOM: f64 = 64.0;
    pub(crate) const LOOP_SPREAD: f64 = 10.0;
    pub(crate) const LOOP_SPREAD_INSET: f64 = 4.0;
    pub(crate) const LANE: f64 = 20.0;
    pub(crate) const LANE_STEP: f64 = 7.0;
    pub(crate) const CORNER: f64 = 8.0;
    pub(crate) const LEAN: f64 = 30.0;
    pub(crate) const NARROW: f64 = 88.0;
    pub(crate) const WIDE: f64 = 160.0;
    pub(crate) const TEXT_LABEL_PAD: f64 = 8.0;
    pub(crate) const NEAR: f64 = 6.0;
    pub(crate) const FRAME_NEAR: f64 = 3.0;
    pub(crate) const PORT_STEP: f64 = 12.0;
    pub(crate) const PORT_INSET: f64 = 8.0;
    pub(crate) const PAIR_SHIFT: f64 = 7.0;
    pub(crate) const LABEL_EDGE: f64 = 8.0;
    pub(crate) const TAG_CLEAR: f64 = 6.0;
    pub(crate) const TAG_SLACK: f64 = 1.0;
    pub(crate) const ARROW: f64 = 10.0;
    pub(crate) const MAX_OFFSET: f64 = 2000.0;
    pub(crate) const SLIDE: &[f64] = &[0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8];
    pub(crate) const FINE_SLIDE: &[f64] = &[
        0.5, 0.45, 0.55, 0.4, 0.6, 0.35, 0.65, 0.3, 0.7, 0.25, 0.75, 0.2, 0.8,
    ];
    pub(crate) const BESIDE_GAP: f64 = 2.0;
    pub(crate) const LEAN_SLACK: f64 = 14.0;
    pub(crate) const BESIDE_STEPS: f64 = 8.0;
    pub(crate) const FINE_SPLIT: f64 = 2.0;
    pub(crate) const TAG_SPLIT: f64 = 4.0;
    pub(crate) const LINE_COVER: f64 = 0.5;
    pub(crate) const BESIDE_STEP_COST: f64 = 0.5;
    pub(crate) const CARE_BUDGET: f64 = 2_000_000.0;
    pub(crate) const LANE_TRIES: usize = 4;
    pub(crate) const PORT_CANDIDATES: usize = 4;
    pub(crate) const PORT_TRIES: usize = 9;
    pub(crate) const ACROSS_TRIES: usize = 9;
    pub(crate) const LANE_SPLIT: f64 = 4.0;
    pub(crate) const ELBOW_CROSSING_COST: f64 = 1e6;
    pub(crate) const DETOUR_CROSSING_COST: f64 = 8.0;
    pub(crate) const CHANNEL_BEND: f64 = 100.0;
    pub(crate) const CHANNEL_CROSSING: f64 = 50.0;
}

/// `FONT_WEIGHT`.
pub(crate) const NORMAL: f64 = 400.0;
pub(crate) const BOLD: f64 = 700.0;

// ---------------------------------------------------------------------------------------------
// config.ts

/// `C4LayoutConfig`.
pub(crate) struct Config {
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub c4_shape_margin: f64,
    pub c4_shape_padding: f64,
    pub width: f64,
    pub next_line_padding_x: f64,
    pub c4_shape_in_row: f64,
    pub c4_boundary_in_row: f64,
    pub wrap: bool,
    pub wrap_all: bool,
}

/// `CELL_LEAST`: the least shape padding and margin in cells, across and down.
const LEAST_PADDING: (f64, f64) = (2.0, 1.0);
const LEAST_MARGIN: (f64, f64) = (2.0, 2.0);

impl Config {
    /// `cellConfig`: with room for text output's borders and lines.
    pub(super) fn in_cells(mut self, units: &UnitProfile) -> Config {
        let (x, y) = units.px_per_unit;
        let least = |cells: (f64, f64)| js_max(cells.0 * x, cells.1 * y);
        self.c4_shape_padding = js_max(
            self.c4_shape_padding + units.builder.node_pad.1 * y,
            least(LEAST_PADDING),
        );
        self.c4_shape_margin = js_max(self.c4_shape_margin, least(LEAST_MARGIN));
        self
    }
}

/// The `c4` section of the resolved config (`c4Section`).
pub(crate) fn section(config: &Map) -> Option<&Map> {
    match config.at("c4") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

/// `c4LayoutConfig`.
pub(super) fn layout_config(config: &Map) -> Config {
    let given = section(config);
    let get = |key: &str| given.and_then(|m| m.get(key));
    let num = |key: &str| config_number(get(key), f64::NEG_INFINITY, f64::INFINITY, false);
    let length = |key: &str, fallback: f64| match num(key) {
        Some(n) if n >= 0.0 => n,
        _ => fallback,
    };
    let rows = |key: &str, fallback: f64| match num(key) {
        Some(n) if n.fract() == 0.0 && n >= 1.0 => n,
        _ => fallback,
    };
    let root = match config.at("wrap") {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    };
    let sect = match get("wrap") {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    Config {
        diagram_margin_x: length("diagramMarginX", 50.0),
        diagram_margin_y: length("diagramMarginY", 10.0),
        c4_shape_margin: length("c4ShapeMargin", 50.0),
        c4_shape_padding: length("c4ShapePadding", 20.0),
        width: length("width", 216.0),
        next_line_padding_x: num("nextLinePaddingX").unwrap_or(0.0),
        c4_shape_in_row: rows("c4ShapeInRow", 4.0),
        c4_boundary_in_row: rows("c4BoundaryInRow", 2.0),
        wrap: root.unwrap_or(sect),
        wrap_all: root == Some(true),
    }
}

/// `C4Fonts`: by element kind (in [`ELEMENT_KINDS`] order), for boundaries and relations.
pub(crate) struct Fonts {
    elements: Vec<FontKey>,
    pub boundary: FontKey,
    pub message: FontKey,
}

impl Fonts {
    pub(crate) fn element(&self, kind: &str) -> &FontKey {
        let i = ELEMENT_KINDS.iter().position(|&k| k == kind).unwrap_or(0);
        &self.elements[i]
    }
}

/// `c4Fonts`.
pub(super) fn fonts(config: &Map, family: &str) -> Fonts {
    let c4 = section(config);
    let get = |key: &str| c4.and_then(|m| m.get(key));
    let font = |prefix: &str, size: f64| -> FontKey {
        let safe = match get(&format!("{prefix}FontFamily")) {
            Some(Value::Str(f)) if !js_trim(f).is_empty() => {
                check_style(&[format!("font-family:{f}")], false)
                    .text_get("font-family")
                    .map(str::to_string)
            }
            _ => None,
        };
        let s = font_size_px(get(&format!("{prefix}FontSize")), size);
        FontKey {
            family: safe.unwrap_or_else(|| family.to_string()),
            size: match s {
                Some(s) if s > 0.0 => s,
                _ => size,
            },
            weight: font_weight_of(get(&format!("{prefix}FontWeight")), BOLD, NORMAL),
        }
    };
    Fonts {
        elements: ELEMENT_KINDS.iter().map(|k| font(k, 14.0)).collect(),
        boundary: font("boundary", 14.0),
        message: font("message", 12.0),
    }
}

// ---------------------------------------------------------------------------------------------
// label-text.ts

/// A part of a drawn text: fixed words, or a user's label (`C4Field`).
#[derive(Debug, Clone)]
pub(crate) enum Part {
    Fixed(String),
    Field { text: String, markdown: bool },
}

/// `fieldText`: a field as drawn; none when unset.
pub(crate) fn field_text(markdown: &[String], field: &str, value: Option<&str>) -> Option<Part> {
    let value = value?;
    Some(if markdown.iter().any(|m| m == field) && value.len() >= 2 {
        Part::Field {
            text: value[1..value.len() - 1].to_string(),
            markdown: true,
        }
    } else {
        Part::Field {
            text: value.to_string(),
            markdown: false,
        }
    })
}

pub(super) fn has_text(p: &Part) -> bool {
    match p {
        Part::Fixed(t) | Part::Field { text: t, .. } => !t.is_empty(),
    }
}

/// `stereotypeText`: `[Person]`, `[Software System]`, `[Container: techn]`.
fn stereotype_text(e: &Element) -> Vec<Part> {
    let name = match kind_parts(e.kind).0 {
        "person" => "Person",
        "system" => "Software System",
        "container" => "Container",
        _ => "Component",
    };
    match field_text(&e.f.markdown, "techn", e.f.techn.as_deref()) {
        Some(t) if has_text(&t) => vec![
            Part::Fixed(format!("[{name}: ")),
            t,
            Part::Fixed("]".to_string()),
        ],
        _ => vec![Part::Fixed(format!("[{name}]"))],
    }
}

/// `boundaryTypeText`.
fn boundary_type_text(f: &Fields) -> Option<Vec<Part>> {
    match field_text(&f.markdown, "type", f.ty.as_deref()) {
        Some(t) if has_text(&t) => Some(vec![
            Part::Fixed("[".to_string()),
            t,
            Part::Fixed("]".to_string()),
        ]),
        _ => None,
    }
}

fn label_text(f: &Fields) -> Option<Vec<Part>> {
    field_text(&f.markdown, "label", Some(&f.label)).map(|p| vec![p])
}

fn descr_text(f: &Fields) -> Option<Vec<Part>> {
    field_text(&f.markdown, "descr", f.descr.as_deref()).map(|p| vec![p])
}

/// `relationLabelText`: C4Dynamic numbers its relations from 1.
pub(crate) fn relation_label_text(model: &C4Model, rel: &Relation, index: usize) -> Vec<Part> {
    let label = field_text(&rel.markdown, "label", Some(&rel.label)).unwrap_or(Part::Field {
        text: String::new(),
        markdown: false,
    });
    if model.dynamic {
        vec![Part::Fixed(format!("{}: ", index + 1)), label]
    } else {
        vec![label]
    }
}

/// `relationTechnText`.
pub(crate) fn relation_techn_text(rel: &Relation) -> Option<Vec<Part>> {
    match field_text(&rel.markdown, "techn", rel.techn.as_deref()) {
        Some(t) if has_text(&t) => Some(vec![
            Part::Fixed("[".to_string()),
            t,
            Part::Fixed("]".to_string()),
        ]),
        _ => None,
    }
}

/// `escaped`: markdown's characters as references.
fn push_escaped(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '*' => out.push_str("&#42;"),
            '_' => out.push_str("&#95;"),
            '`' => out.push_str("&#96;"),
            '\\' => out.push_str("&#92;"),
            c => out.push(c),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// layout.ts

/// A text measured (`Measured`).
#[derive(Debug, Clone)]
pub(crate) struct Measured {
    pub text: MeasuredLabel,
    pub font: FontKey,
}

/// A label placed: its box's top-left corner and size (`PlacedLabel`).
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: MeasuredLabel,
    pub font: FontKey,
}

pub(super) fn placed(m: &Measured, x: f64, y: f64) -> Placed {
    Placed {
        x,
        y,
        width: m.text.width,
        height: m.text.height,
        text: m.text.clone(),
        font: m.font.clone(),
    }
}

/// The one way C4 text is measured (`textMeasure`).
pub(crate) struct Texts<'c> {
    pub(super) ctx: &'c RenderContext<'c>,
    /// Text output's measurer.
    pub(super) cells: Option<Measurer>,
    pub(super) always: bool,
}

impl Texts<'_> {
    /// `readText` and `layoutLabel`: none for an empty text.
    pub(crate) fn measure(
        &self,
        parts: &[Part],
        font: &FontKey,
        max_width: f64,
        st: u32,
    ) -> Option<Measured> {
        let sources: Vec<Option<_>> = parts
            .iter()
            .map(|p| match p {
                Part::Fixed(_) => None,
                Part::Field { text, markdown } => Some(label_source(text, *markdown, self.always)),
            })
            .collect();
        let md = sources
            .iter()
            .any(|s| s.as_ref().is_some_and(|s| s.markup == Markup::Markdown));
        let mut text = String::new();
        for (p, s) in parts.iter().zip(&sources) {
            match (p, s) {
                (Part::Fixed(t), _) => {
                    if md {
                        push_escaped(&mut text, t);
                    } else {
                        text.push_str(t);
                    }
                }
                (_, Some(s)) => {
                    if md && s.markup != Markup::Markdown {
                        push_escaped(&mut text, &s.text);
                    } else {
                        text.push_str(&s.text);
                    }
                }
                _ => {}
            }
        }
        if js_trim(&text).is_empty() {
            return None;
        }
        let markup = if md { Markup::Markdown } else { Markup::Plain };
        Some(Measured {
            text: layout_label(
                &text,
                font,
                max_width,
                self.cells.as_ref().unwrap_or(&self.ctx.measurer),
                LabelOptions {
                    markup,
                    style: st,
                    keep_words: true,
                    inline: Some(&self.ctx.inline),
                },
            ),
            font: font.clone(),
        })
    }
}

/// An element as the grid places it (`Node`).
pub(crate) struct Node {
    pub index: usize,
    pub form: Form,
    pub dx: f64,
    pub dy: f64,
    pub sections: [Option<Measured>; 3],
    pub text_h: f64,
    pub port_middle: Option<f64>,
    pub gap_after: Option<f64>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A boundary (or the top level, `index` -1) as the grid places it (`Group`).
pub(crate) struct Group {
    pub index: isize,
    pub parent: isize,
    pub depth: isize,
    /// Group ids (0 the top level, `i + 1` boundary `i`).
    pub kids: Vec<usize>,
    /// Node indexes.
    pub nodes: Vec<usize>,
    pub head: f64,
    pub head_w: f64,
    pub header: [Option<Measured>; 3],
    pub direction: Option<Dir>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A drawn element (`C4ElementLayout`).
pub(crate) struct ElementOut {
    pub index: usize,
    pub shape: Form,
    pub rect: Rect,
    pub name: Option<Placed>,
    pub ty: Option<Placed>,
    pub descr: Option<Placed>,
}

/// A drawn boundary (`C4BoundaryLayout`).
pub(crate) struct BoundaryOut {
    pub index: usize,
    pub rect: Rect,
    pub label: Option<Placed>,
    pub ty: Option<Placed>,
    pub descr: Option<Placed>,
    pub head: f64,
}

/// A relation's end and the way an arrowhead there points (`C4RelationEnd`).
#[derive(Clone, Copy)]
pub(crate) struct End {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
}

/// A drawn relation (`C4RelationLayout`).
pub(crate) struct RelationOut {
    pub index: usize,
    pub kind: RouteKind,
    pub points: Vec<(f64, f64)>,
    pub controls: Option<[(f64, f64); 2]>,
    pub start: End,
    pub end: End,
    pub start_arrow: bool,
    pub end_arrow: bool,
    pub label: Option<Placed>,
    pub techn: Option<Placed>,
    pub label_box: Option<Rect>,
}

/// c4-beta's legend (`C4LegendLayout`).
pub(crate) struct LegendOut {
    pub title: Placed,
    pub rows: Vec<LegendRowOut>,
}

/// A legend row: its swatch and its text.
pub(crate) struct LegendRowOut {
    pub swatch: Rect,
    pub label: Placed,
}

/// `C4Layout`.
pub(crate) struct C4Layout {
    pub width: f64,
    pub height: f64,
    pub title: Option<Placed>,
    pub boundaries: Vec<BoundaryOut>,
    pub elements: Vec<ElementOut>,
    pub relations: Vec<RelationOut>,
    /// Every text wraps (`labelsWrap`).
    pub labels_wrap: bool,
    /// c4-beta's alone.
    pub legend: Option<LegendOut>,
}

/// What every step reads.
pub(crate) struct Setup<'c> {
    pub config: Config,
    pub fonts: Fonts,
    pub texts: Texts<'c>,
}

/// `layoutC4`.
pub(crate) fn layout<'c>(model: &C4Model, ctx: &'c RenderContext<'c>) -> C4Layout {
    let units = ctx.units;
    let mut config = layout_config(ctx.config);
    if units.cells {
        config = config.in_cells(units);
    }
    let family = ctx.theme.value("fontFamily");
    let room = shape_room(&config, ctx);
    let setup = Setup {
        fonts: fonts(ctx.config, &family),
        texts: Texts {
            ctx,
            cells: units.cells.then(|| Measurer::cells_of(units.px_per_unit)),
            always: ctx.config.flag("markdownAlwaysOn") == Some(true),
        },
        config,
    };
    let mut nodes: Vec<Node> = model
        .elements
        .iter()
        .enumerate()
        .map(|(i, e)| element_node(e, i, &setup, &room))
        .collect();
    let (mut groups, order) = groups_of(model, &mut nodes);
    let spacing = grid_spacing(model, &setup.config);
    let tags = !units.cells;
    let label_room = if tags {
        units.builder.label_patch
    } else {
        (M::TEXT_LABEL_PAD, 0.0)
    };
    let lsetup = LabelSetup {
        model,
        setup: &setup,
        label_room,
    };
    // Each relation's tag measured where every text wraps at `narrow` (`measureLabel(…, narrow)`),
    // once for the gaps and the steps between lines.
    let narrow: Vec<Option<MeasuredTag>> = (0..model.relations.len())
        .map(|i| measure_label(&lsetup, i, M::NARROW))
        .collect();
    let base = if tags { tag_step_of(&lsetup) } else { 0.0 };
    if tags {
        widen_for_labels(&groups, &mut nodes, model, &narrow, base);
    }
    {
        let s = &setup;
        let mut header_of = |g: &mut Group, content_w: f64| header(model, g, content_w, s);
        place_grid(&mut groups, &mut nodes, &order, &spacing, &mut header_of);
    }
    let outlines = outlines_of(model, &nodes, &groups, &order, units.cells);
    let budget = js_min(M::CARE_BUDGET, ctx.limits.max_layout_work as f64);
    let routed = route_all(&RouteInput {
        model,
        budget,
        outlines: &outlines,
        groups: &groups,
        order: &order,
        lsetup: &lsetup,
        narrow: &narrow,
        base,
        tags,
    });
    let title = model.title.as_ref().and_then(|t| {
        setup.texts.measure(
            &[Part::Field {
                text: t.clone(),
                markdown: false,
            }],
            &FontKey {
                family: family.clone(),
                size: M::TITLE_FONT_SIZE,
                weight: NORMAL,
            },
            f64::INFINITY,
            0,
        )
    });
    assemble(model, &nodes, &groups, &order, routed, title, &setup.config)
}

/// `shapeRoom`.
pub(super) fn shape_room(config: &Config, ctx: &RenderContext<'_>) -> ShapeRoom {
    let total = 2.0 * config.c4_shape_padding;
    let pad = |name: &str, base: f64| ctx.theme.padding(name, base);
    let mut room = ShapeRoom {
        figure: true,
        pad: config.c4_shape_padding,
        least: config.width,
        cylinder: PadXY {
            x: pad("cylinderPaddingX", total),
            y: pad("cylinderPaddingY", total),
        },
        queue: PadXY {
            x: pad("cylinderPaddingX", 2.0 * total) / 2.0,
            y: pad("cylinderPaddingY", 2.0 * total) / 2.0,
        },
        subroutine: PadXY {
            x: pad("subroutinePaddingX", total),
            y: pad("subroutinePaddingY", total),
        },
    };
    if ctx.units.cells {
        // `cellRoom`.
        let (x, y) = ctx.units.px_per_unit;
        room.figure = false;
        for p in [&mut room.cylinder, &mut room.queue, &mut room.subroutine] {
            p.x = js_max(p.x, 2.0 * LEAST_PADDING.0 * x);
            p.y = js_max(p.y, 2.0 * LEAST_PADDING.1 * y);
        }
    }
    room
}

pub(super) fn sized(font: &FontKey, scale: f64) -> FontKey {
    FontKey {
        family: font.family.clone(),
        size: font.size * scale,
        weight: font.weight,
    }
}

/// `elementNode`: an element's three sections and its shape's size round them.
fn element_node(e: &Element, index: usize, s: &Setup<'_>, room: &ShapeRoom) -> Node {
    let font = s.fonts.element(e.kind);
    let c = &s.config;
    let wrap_w = if c.wrap {
        js_max(c.width - 2.0 * c.c4_shape_padding, M::MIN_WRAP_WIDTH)
    } else {
        f64::INFINITY
    };
    let name = label_text(&e.f).and_then(|t| s.texts.measure(&t, font, wrap_w, style::BOLD));
    let ty = s
        .texts
        .measure(&stereotype_text(e), &sized(font, M::TYPE_SCALE), wrap_w, 0);
    let descr =
        descr_text(&e.f).and_then(|t| s.texts.measure(&t, &sized(font, M::DESCR_SCALE), wrap_w, 0));
    let sections = [name, ty, descr];
    let mut tw: f64 = 0.0;
    let mut text_h = 0.0;
    let mut count = 0;
    for m in sections.iter().flatten() {
        tw = js_max(tw, m.text.width);
        text_h += m.text.height;
        count += 1;
    }
    text_h += js_max(0.0, (count as f64) - 1.0) * M::SECTION_GAP;
    let form = shape_of(e);
    let size = shape_size(form, tw, text_h, room);
    let port = (room.figure && form == Form::Person).then(|| port_middle(form, size.w, size.h));
    Node {
        index,
        form,
        dx: size.dx,
        dy: size.dy,
        sections,
        text_h,
        port_middle: port,
        gap_after: None,
        x: 0.0,
        y: 0.0,
        w: size.w,
        h: size.h,
    }
}

fn new_group(index: isize, parent: isize, direction: Option<Dir>) -> Group {
    Group {
        index,
        parent,
        depth: -1,
        kids: Vec::new(),
        nodes: Vec::new(),
        head: 0.0,
        head_w: 0.0,
        header: [None, None, None],
        direction,
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    }
}

/// `groupsOf`: the groups (id 0 the top level, `i + 1` boundary `i`) and their order, parents
/// before children, breadth first, each with its fill order.
fn groups_of(model: &C4Model, nodes: &mut [Node]) -> (Vec<Group>, Vec<usize>) {
    let parents = broken_cycles(model);
    let mut groups = Vec::with_capacity(model.boundaries.len() + 1);
    groups.push(new_group(-1, -1, None));
    for (i, b) in model.boundaries.iter().enumerate() {
        groups.push(new_group(i as isize, parents[i], b.direction));
    }
    let id = |i: isize| if i >= 0 { i as usize + 1 } else { 0 };
    for k in 1..groups.len() {
        let p = id(groups[k].parent);
        groups[p].kids.push(k);
    }
    let n = model.boundaries.len() as isize;
    for node in nodes.iter() {
        let parent = model.elements[node.index].parent;
        let g = if parent < n { id(parent) } else { 0 };
        groups[g].nodes.push(node.index);
    }
    let mut order = vec![0];
    let mut i = 0;
    while i < order.len() {
        let g = order[i];
        order.extend_from_slice(&groups[g].kids);
        i += 1;
    }
    // `setDirections`: its own, else the top level's (the last top-level one) or its parent's.
    for &g in &order {
        if groups[g].direction.is_none() {
            groups[g].direction = if g == 0 {
                model.direction
            } else {
                groups[id(groups[g].parent)].direction
            };
        }
    }
    (groups, order)
}

/// `gridSpacing`.
fn grid_spacing(model: &C4Model, c: &Config) -> Spacing {
    Spacing {
        shape_gap_x: 2.0 * c.c4_shape_margin,
        shape_gap_y: 2.0 * c.c4_shape_margin,
        group_gap_x: c.diagram_margin_x,
        group_gap_y: c.c4_shape_margin + c.diagram_margin_y,
        pad: c.c4_shape_margin,
        next_line_padding_x: c.next_line_padding_x,
        head_pad_x: M::BOUNDARY_HEAD_PAD_X,
        shape_in_row: model.shape_in_row.unwrap_or(c.c4_shape_in_row),
        boundary_in_row: model.boundary_in_row.unwrap_or(c.c4_boundary_in_row),
    }
}

/// `header`: a boundary's header, wrapped to its contents' width when every text wraps.
fn header(model: &C4Model, g: &mut Group, content_w: f64, s: &Setup<'_>) {
    let b: &Boundary = &model.boundaries[g.index as usize];
    let f = &s.fonts.boundary;
    let wrap_w = if s.config.wrap_all {
        js_max(content_w, s.config.width)
    } else {
        f64::INFINITY
    };
    let label = label_text(&b.f).and_then(|t| {
        s.texts.measure(
            &t,
            &FontKey {
                family: f.family.clone(),
                size: f.size + M::BOUNDARY_LABEL_GROW,
                weight: f.weight,
            },
            wrap_w,
            style::BOLD,
        )
    });
    let ty = boundary_type_text(&b.f).and_then(|t| s.texts.measure(&t, f, wrap_w, 0));
    let descr = descr_text(&b.f).and_then(|t| {
        s.texts.measure(
            &t,
            &FontKey {
                family: f.family.clone(),
                size: js_max(M::MIN_FONT_SIZE, f.size - M::BOUNDARY_DESCR_SHRINK),
                weight: f.weight,
            },
            wrap_w,
            0,
        )
    });
    let mut head = M::BOUNDARY_LABEL_TOP + label.as_ref().map_or(0.0, |m| m.text.height);
    if let Some(t) = &ty {
        head += M::BOUNDARY_TYPE_GAP + t.text.height;
    }
    if let Some(d) = &descr {
        head += M::BOUNDARY_DESCR_GAP + d.text.height;
    }
    let w = |m: &Option<Measured>| m.as_ref().map_or(0.0, |m| m.text.width);
    g.head_w = js_max(js_max(w(&label), w(&ty)), w(&descr));
    g.head = head;
    g.header = [label, ty, descr];
}

/// The outlines the router sees.
pub(crate) struct Outlines {
    /// Every shape, in model order (an element's id is its index).
    pub shapes: Vec<Outline>,
    /// Every frame, parents first.
    pub frames: Vec<Outline>,
    /// Every boundary header, for the lines to steer clear of.
    pub headers: Vec<Outline>,
    elements: std::collections::HashMap<String, usize>,
    boundaries: std::collections::HashMap<String, usize>,
}

impl Outlines {
    /// `endOf`: an element first, then a boundary (v12 `getC4Shape`).
    pub(crate) fn end_of(&self, alias: &str) -> Option<Outline> {
        if let Some(&i) = self.elements.get(alias) {
            return Some(self.shapes[i]);
        }
        self.boundaries.get(alias).map(|&i| self.frames[i])
    }
}

fn outlines_of(
    model: &C4Model,
    nodes: &[Node],
    groups: &[Group],
    order: &[usize],
    cells: bool,
) -> Outlines {
    let mut elements = std::collections::HashMap::new();
    let mut shapes = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        shapes.push(Outline {
            id: i,
            x: n.x,
            y: n.y,
            width: n.w,
            height: n.h,
            form: n.form.outline(cells),
        });
        elements
            .entry(model.elements[n.index].alias.clone())
            .or_insert(i);
    }
    let mut boundaries = std::collections::HashMap::new();
    let mut frames = Vec::new();
    let mut headers = Vec::new();
    let mut next = nodes.len();
    for &g in order {
        let group = &groups[g];
        if group.index < 0 {
            continue;
        }
        let k = frames.len();
        frames.push(Outline {
            id: next,
            x: group.x,
            y: group.y,
            width: group.w,
            height: group.h,
            form: Form::Frame,
        });
        next += 1;
        boundaries
            .entry(model.boundaries[group.index as usize].alias.clone())
            .or_insert(k);
    }
    // Lines keep off the headers only where labels are tags.
    for &g in order.iter().filter(|_| !cells) {
        if let Some(b) = header_box(&groups[g]) {
            headers.push(Outline {
                id: next,
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
                form: Form::Header,
            });
            next += 1;
        }
    }
    Outlines {
        shapes,
        frames,
        headers,
        elements,
        boundaries,
    }
}

/// `headerBox`: a boundary's header box under the frame's top edge; none at the top level.
fn header_box(g: &Group) -> Option<Rect> {
    if g.index < 0 || g.header.iter().all(Option::is_none) {
        return None;
    }
    let y = g.y + M::BOUNDARY_LABEL_TOP;
    Some(Rect {
        x: g.x + (g.w - g.head_w) / 2.0,
        y,
        width: g.head_w,
        height: g.y + g.head - y,
    })
}

/// A relation routed and labelled (`Routed`).
struct Routed {
    index: usize,
    route: Route,
    start_arrow: bool,
    end_arrow: bool,
    spot: Spot,
}

struct RouteInput<'a, 'c> {
    model: &'a C4Model,
    budget: f64,
    outlines: &'a Outlines,
    groups: &'a [Group],
    order: &'a [usize],
    lsetup: &'a LabelSetup<'a, 'c>,
    narrow: &'a [Option<MeasuredTag>],
    base: f64,
    /// Labels are drawn as tags (SVG output).
    tags: bool,
}

/// `routeAll`.
fn route_all(input: &RouteInput<'_, '_>) -> Vec<Routed> {
    let model = input.model;
    let o = input.outlines;
    // Drawn relations: index, a, b, tag step.
    let mut drawn: Vec<(usize, Outline, Outline, f64)> = Vec::new();
    for (index, rel) in model.relations.iter().enumerate() {
        let tag_step = if input.base != 0.0 {
            step_for(input.base, input.narrow[index].as_ref())
        } else {
            0.0
        };
        if let (Some(a), Some(b)) = (o.end_of(&rel.from), o.end_of(&rel.to)) {
            drawn.push((index, a, b, tag_step));
        }
    }
    let places = pair_places(&drawn);
    let work = Work::new(input.budget);
    let mut taken = Taken::new(&work);
    let mut blocked = Taken::new(&work);
    let mut parts = Vec::new();
    for s in &o.shapes {
        label_blockers(s, &mut parts);
    }
    let clear = if input.tags { M::TAG_CLEAR } else { 0.0 };
    for s in &parts {
        blocked.add(
            s.x - clear,
            s.y - clear,
            s.x + s.width + clear,
            s.y + s.height + clear,
        );
    }
    for s in &parts {
        taken.add(
            s.x + M::LABEL_EDGE,
            s.y + M::LABEL_EDGE,
            s.x + s.width - M::LABEL_EDGE,
            s.y + s.height - M::LABEL_EDGE,
        );
    }
    let mut borders = Taken::new(&work);
    for f in &o.frames {
        let half = if input.tags {
            M::TAG_CLEAR
        } else {
            M::BESIDE_GAP
        };
        borders.border(&f.rect(), half);
    }
    let mut lanes = Lanes::new(&work);
    for f in &o.frames {
        lanes.frame(f);
    }
    let none = Place::default();
    // Each route, its arrowheads and their tips.
    let mut routes: Vec<(Route, bool, bool, Vec<f64>)> = Vec::with_capacity(drawn.len());
    for (k, &(index, a, b, _)) in drawn.iter().enumerate() {
        let place = places.get(k).unwrap_or(&none);
        let done = work.done();
        let routed = route(
            &a,
            &b,
            RouteOptions {
                shift: place.shift,
                loop_place: place.loop_place,
                others: if done { None } else { Some(&o.shapes) },
                headers: if done { &[] } else { &o.headers },
            },
            &mut lanes,
        );
        let mut r = routed;
        if place.spaced && r.kind == RouteKind::Line {
            r.nx = 0.0;
            r.ny = 0.0;
        }
        let rel = &model.relations[index];
        let start_arrow = rel.kind == "birel" || rel.kind == "rel_b";
        let end_arrow = rel.kind != "rel_b";
        let p = &r.points;
        let n = p.len();
        let mut heads = Vec::with_capacity(4);
        if start_arrow {
            heads.extend_from_slice(&[p[0], p[1]]);
        }
        if end_arrow {
            heads.extend_from_slice(&[p[n - 2], p[n - 1]]);
        }
        for h in heads.chunks_exact(2) {
            taken.around(h[0], h[1], M::ARROW);
        }
        routes.push((r, start_arrow, end_arrow, heads));
    }
    let mut lines = Lines::new(&work);
    for (k, (r, ..)) in routes.iter().enumerate() {
        lines.add(k, &line_of(&r.points, r.controls.as_deref()));
    }
    for &g in input.order {
        if let Some(b) = header_box(&input.groups[g]) {
            taken.add(b.x, b.y, b.x + b.width, b.y + b.height);
            blocked.add(b.x, b.y, b.x + b.width, b.y + b.height);
        }
    }
    let mut list = Vec::with_capacity(drawn.len());
    for (k, ((r, start_arrow, end_arrow, heads), &(index, ..))) in
        routes.into_iter().zip(&drawn).enumerate()
    {
        let keep = if work.done() {
            None
        } else {
            Some(Keep {
                taken: &mut taken,
                blocked: &mut blocked,
                borders: Some(&borders),
                heads: &heads,
                lines: &lines,
                own: k,
                work: &work,
                tags: input.tags,
            })
        };
        let measured = if input.lsetup.setup.config.wrap_all && r.room != M::NARROW {
            measure_label(input.lsetup, index, r.room)
        } else {
            input.narrow[index].clone()
        };
        let spot = place_label(&model.relations[index], &r, measured, keep, places.get(k));
        list.push(Routed {
            index,
            route: r,
            start_arrow,
            end_arrow,
            spot,
        });
    }
    list
}

/// `extent`: everything drawn, in the grid's frame.
fn extent(nodes: &[Node], groups: &[Group], order: &[usize], list: &[Routed]) -> [f64; 4] {
    let mut e = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut grow = |x: f64, y: f64, w: f64, h: f64| {
        e[0] = js_min(e[0], x);
        e[1] = js_min(e[1], y);
        e[2] = js_max(e[2], x + w);
        e[3] = js_max(e[3], y + h);
    };
    for &g in order {
        let g = &groups[g];
        if g.index >= 0 {
            grow(g.x, g.y, g.w, g.h);
        }
    }
    for n in nodes {
        grow(n.x, n.y, n.w, n.h);
    }
    for r in list {
        for p in r.route.points.chunks_exact(2) {
            grow(p[0], p[1], 0.0, 0.0);
        }
        if let Some(c) = &r.route.controls {
            for p in c.chunks_exact(2) {
                grow(p[0], p[1], 0.0, 0.0);
            }
        }
        let s = &r.spot;
        if s.label.is_some() || s.techn.is_some() {
            grow(s.cx - s.lw / 2.0, s.top, s.lw, s.lh);
        }
    }
    if e[0] == f64::INFINITY {
        [0.0; 4]
    } else {
        e
    }
}

/// `assemble`: everything moved onto the canvas, the margins round it and the title above.
fn assemble(
    model: &C4Model,
    nodes: &[Node],
    groups: &[Group],
    order: &[usize],
    list: Vec<Routed>,
    title: Option<Measured>,
    config: &Config,
) -> C4Layout {
    let [x0, y0, x1, y1] = extent(nodes, groups, order, &list);
    let (mx, my) = (config.diagram_margin_x, config.diagram_margin_y);
    let content_w = js_max(x1 - x0, title.as_ref().map_or(0.0, |t| t.text.width));
    let content_h = y1 - y0;
    let title_row = if title.is_some() { M::TITLE_ROW } else { 0.0 };
    let ox = mx - x0 + (content_w - (x1 - x0)) / 2.0;
    let oy = my + title_row - y0;
    let title = title.map(|t| {
        placed(
            &t,
            mx + (content_w - t.text.width) / 2.0,
            my + (title_row - t.text.height) / 2.0,
        )
    });
    let at = |x: f64, y: f64, w: f64, h: f64| Rect {
        x: x + ox,
        y: y + oy,
        width: w,
        height: h,
    };
    let mut boundaries = Vec::new();
    for &g in order {
        let g = &groups[g];
        if g.index < 0 {
            continue;
        }
        let centre = g.x + ox + g.w / 2.0;
        let mut y = g.y + oy + M::BOUNDARY_LABEL_TOP;
        let gaps = [0.0, M::BOUNDARY_TYPE_GAP, M::BOUNDARY_DESCR_GAP];
        let mut k = 0;
        let [label, ty, descr] = g.header.each_ref().map(|m| {
            let gap = gaps[k];
            k += 1;
            m.as_ref().map(|m| {
                y += gap;
                let out = placed(m, centre - m.text.width / 2.0, y);
                y += m.text.height;
                out
            })
        });
        boundaries.push(BoundaryOut {
            index: g.index as usize,
            rect: at(g.x, g.y, g.w, g.h),
            label,
            ty,
            descr,
            head: g.head,
        });
    }
    let elements = nodes
        .iter()
        .map(|n| {
            let centre = n.x + ox + n.w / 2.0 + n.dx;
            let mut y = n.y + oy + n.h / 2.0 + n.dy - n.text_h / 2.0;
            let [name, ty, descr] = n.sections.each_ref().map(|s| {
                s.as_ref().map(|m| {
                    let out = placed(m, centre - m.text.width / 2.0, y);
                    y += m.text.height + M::SECTION_GAP;
                    out
                })
            });
            ElementOut {
                index: n.index,
                shape: n.form,
                rect: at(n.x, n.y, n.w, n.h),
                name,
                ty,
                descr,
            }
        })
        .collect();
    let relations = list
        .into_iter()
        .map(|r| {
            let pts: Vec<(f64, f64)> = r
                .route
                .points
                .chunks_exact(2)
                .map(|p| (p[0] + ox, p[1] + oy))
                .collect();
            let controls = r.route.controls.as_ref().and_then(|c| {
                (c.len() == 4).then(|| [(c[0] + ox, c[1] + oy), (c[2] + ox, c[3] + oy)])
            });
            let first = pts[0];
            let last = pts[pts.len() - 1];
            let s = r.spot;
            let (cx, top) = (s.cx + ox, s.top + oy);
            let (mut label, mut techn, mut label_box) = (None, None, None);
            if s.label.is_some() || s.techn.is_some() {
                let label_h = s.label.as_ref().map_or(0.0, |m| m.text.height);
                let techn_h = s.techn.as_ref().map_or(0.0, |m| m.text.height);
                let text_top = top + (s.lh - label_h - techn_h) / 2.0;
                label = s
                    .label
                    .as_ref()
                    .map(|m| placed(m, cx - m.text.width / 2.0, text_top));
                techn = s
                    .techn
                    .as_ref()
                    .map(|m| placed(m, cx - m.text.width / 2.0, text_top + label_h));
                label_box = Some(Rect {
                    x: cx - s.lw / 2.0,
                    y: top,
                    width: s.lw,
                    height: s.lh,
                });
            }
            RelationOut {
                index: r.index,
                kind: r.route.kind,
                start: End {
                    x: first.0,
                    y: first.1,
                    dx: r.route.sdx,
                    dy: r.route.sdy,
                },
                end: End {
                    x: last.0,
                    y: last.1,
                    dx: r.route.edx,
                    dy: r.route.edy,
                },
                points: pts,
                controls,
                start_arrow: r.start_arrow,
                end_arrow: r.end_arrow,
                label,
                techn,
                label_box,
            }
        })
        .collect();
    let _ = model;
    C4Layout {
        width: content_w + 2.0 * mx,
        height: title_row + content_h + 2.0 * my,
        title,
        boundaries,
        elements,
        relations,
        labels_wrap: config.wrap_all,
        legend: None,
    }
}

/// A path command (`C4PathCommand`).
pub(crate) enum PathCmd {
    M(f64, f64),
    L(f64, f64),
    Q(f64, f64, f64, f64),
    C(f64, f64, f64, f64, f64, f64),
}

/// `c4RelationPath`: the line, rounded at its corners, stopped `start_trim` and `end_trim`
/// short of its ends.
pub(crate) fn relation_path(rel: &RelationOut, start_trim: f64, end_trim: f64) -> Vec<PathCmd> {
    let p = &rel.points;
    let first = p[0];
    let last = p[p.len() - 1];
    let from = (
        first.0 - rel.start.dx * start_trim,
        first.1 - rel.start.dy * start_trim,
    );
    let to = (
        last.0 - rel.end.dx * end_trim,
        last.1 - rel.end.dy * end_trim,
    );
    if rel.kind == RouteKind::Loop {
        if let Some([c1, c2]) = rel.controls {
            return vec![
                PathCmd::M(from.0, from.1),
                PathCmd::C(c1.0, c1.1, c2.0, c2.1, to.0, to.1),
            ];
        }
    }
    let sign = |v: f64| {
        if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            v
        }
    };
    let mut out = vec![PathCmd::M(from.0, from.1)];
    for i in 1..p.len().saturating_sub(1) {
        let (prev, at, next) = (p[i - 1], p[i], p[i + 1]);
        let ix = sign(at.0 - prev.0);
        let iy = sign(at.1 - prev.1);
        let ox = sign(next.0 - at.0);
        let oy = sign(next.1 - at.1);
        let r = js_min(
            js_min(M::CORNER, (at.0 - prev.0 + at.1 - prev.1).abs() / 2.0),
            (next.0 - at.0 + next.1 - at.1).abs() / 2.0,
        );
        out.push(PathCmd::L(at.0 - ix * r, at.1 - iy * r));
        out.push(PathCmd::Q(at.0, at.1, at.0 + ox * r, at.1 + oy * r));
    }
    out.push(PathCmd::L(to.0, to.1));
    out
}
