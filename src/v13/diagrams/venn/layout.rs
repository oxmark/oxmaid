//! Lays out a venn diagram. Ports `src/layout/{layout,geometry,metrics,styles,types}.ts` and
//! `src/config.ts` of `@mermaid-js/diagram-venn` (warnings are dropped).

use super::solver::{intersection_area_path, solve, Area, Circle, Point, RegionPath};
use super::{added_pairs, laid_out_size, set_id_of, VennModel, VennTextNode, VENN_SLOTS};
use crate::jsmath::hypot;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::charts_common::{js_max, js_min, raw_config_number};

// `VENN_METRICS`.
const REFERENCE_WIDTH: f64 = 1600.0;
const TITLE_HEIGHT: f64 = 48.0;
const TITLE_BASELINE: f64 = 32.0;
const TITLE_FONT_SIZE: f64 = 32.0;
const LABEL_FONT_SIZE: f64 = 48.0;
const TEXT_FONT_SIZE: f64 = 40.0;
const CIRCLE_STROKE: f64 = 5.0;
const MAX_LABEL_LINES: usize = 3;
const LABEL_WIDTH_STEPS: usize = 24;
const TEXT_BOX_MIN_WIDTH: f64 = 80.0;
const TEXT_BOX_MIN_HEIGHT: f64 = 60.0;
const TEXT_BOX_FACTOR: f64 = 1.9;
const INNER_RADIUS_FALLBACK: f64 = 0.6;
const LABEL_OFFSET_MAX: f64 = 32.0;
const LABEL_OFFSET_FACTOR: f64 = 0.25;
const LABEL_TEXT_GAP: f64 = 10.0;
const GRID_PASSES: usize = 8;
const FEW_NODES_OFFSET: f64 = 30.0;
const FEW_NODES: usize = 2;
const CELL_FACTOR: f64 = 0.9;
const DEBUG_CIRCLE_STROKE: f64 = 1.5;
const DEBUG_CELL_STROKE: f64 = 1.0;
const NORMAL_WEIGHT: f64 = 400.0;

/// A box.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `PlacedLabel`.
#[derive(Clone)]
pub(super) struct Placed {
    pub r: Rect,
    pub text: MeasuredLabel,
}

/// A drawn area: a set's circle or an overlap.
pub(super) struct AreaLayout {
    pub sets: Vec<String>,
    pub ast: Option<String>,
    pub path: Option<RegionPath>,
    pub label: Option<Placed>,
    pub style: Option<Vec<(String, String)>>,
    /// A set's circle: (circle, stroke width, index, slot).
    pub circle: Option<(Circle, f64, usize, usize)>,
}

pub(super) struct TextNodeLayout {
    pub ast: String,
    pub id: String,
    pub cell: Rect,
    pub label: Placed,
    pub style: Option<Vec<(String, String)>>,
    box_: Rect,
}

pub(super) struct TextArea {
    pub inner: Circle,
    pub nodes: Vec<TextNodeLayout>,
}

pub(super) struct Debug {
    pub circle_stroke: f64,
    pub cell_stroke: f64,
}

/// `VennLayout`.
pub(super) struct VennLayout {
    pub scale: f64,
    pub offset: Point,
    pub areas: Vec<AreaLayout>,
    pub text_areas: Vec<TextArea>,
    pub title: Option<Placed>,
    pub debug: Option<Debug>,
    pub label_size: f64,
    pub text_size: f64,
    pub title_size: f64,
    pub bounds: Rect,
}

/// A style target's sets and its merged properties.
type TargetStyle = (Vec<String>, Vec<(String, String)>);

/// A drawn datum (`Datum`).
struct Datum {
    sets: Vec<String>,
    size: f64,
    ast: Option<String>,
    label: Option<String>,
    markdown: bool,
}

/// JavaScript's `parseFloat`.
fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(crate::v13::core::preprocess::is_space);
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut any = i > digits_start;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > f || any {
            any = any || j > f;
            i = j;
        }
    }
    if !any {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e0 = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e0 {
            i = j;
        }
    }
    t[..i].trim_end_matches('.').parse().unwrap_or(f64::NAN)
}

/// `RE_BREAK` split: `\n` written, CRLF, CR, LF and `<br>` tags.
fn split_breaks(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut run = 0;
    let mut i = 0;
    while i < b.len() {
        let len = if b[i] == b'\\' && b.get(i + 1) == Some(&b'n') {
            2
        } else if b[i] == b'\r' {
            if b.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            }
        } else if b[i] == b'\n' {
            1
        } else if b[i] == b'<'
            && b.len() >= i + 3
            && b[i + 1].eq_ignore_ascii_case(&b'b')
            && b[i + 2].eq_ignore_ascii_case(&b'r')
        {
            let mut j = i + 3;
            while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c') {
                j += 1;
            }
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.get(j) == Some(&b'>') {
                j + 1 - i
            } else {
                0
            }
        } else {
            0
        };
        if len > 0 {
            out.push(&text[run..i]);
            i += len;
            run = i;
        } else {
            i += 1;
        }
    }
    out.push(&text[run..]);
    out
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn circle_box(c: &Circle, grow: f64) -> Rect {
    let r = c.radius + grow;
    Rect {
        x: c.x - r,
        y: c.y - r,
        width: 2.0 * r,
        height: 2.0 * r,
    }
}

fn place_centred(text: MeasuredLabel, x: f64, y: f64) -> Placed {
    Placed {
        r: Rect {
            x: x - text.width / 2.0,
            y: y - text.height / 2.0,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
    label_font: FontKey,
    text_font: FontKey,
    scale: f64,
}

impl Env<'_, '_> {
    /// `measure`.
    fn measure(&self, text: &str, font: &FontKey, max_width: f64, markdown: bool) -> MeasuredLabel {
        let written = if markdown {
            let mut c = text.chars();
            c.next();
            c.next_back();
            c.as_str()
        } else {
            text
        };
        let source = label_source(written, markdown, self.always);
        layout_label(
            &source.text,
            font,
            max_width,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                keep_words: true,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        )
    }

    /// `capped`.
    fn capped(&self, text: &str, max_width: f64, markdown: bool) -> MeasuredLabel {
        let font = &self.label_font;
        let parts = split_breaks(text);
        let source = if parts.len() > MAX_LABEL_LINES {
            let mut head: Vec<String> = parts[..MAX_LABEL_LINES - 1]
                .iter()
                .map(|s| s.to_string())
                .collect();
            head.push(parts[MAX_LABEL_LINES - 1..].join(" "));
            head.join("<br>")
        } else {
            text.to_string()
        };
        let first = self.measure(&source, font, max_width, markdown);
        if first.lines.len() <= MAX_LABEL_LINES {
            return first;
        }
        let natural = self.measure(&source, font, f64::INFINITY, markdown);
        if natural.lines.len() >= MAX_LABEL_LINES {
            return natural;
        }
        let mut lo = max_width;
        let mut hi = natural.width;
        let mut best = natural;
        for _ in 0..LABEL_WIDTH_STEPS {
            let mid = (lo + hi) / 2.0;
            let at = self.measure(&source, font, mid, markdown);
            if at.lines.len() <= MAX_LABEL_LINES {
                hi = mid;
                best = at;
            } else {
                lo = mid;
            }
        }
        best
    }
}

/// `vennLayoutConfig`: (width, height, padding, useDebugLayout).
fn layout_config(ctx: &RenderContext<'_>) -> (f64, f64, f64, bool) {
    let length = |key: &str, min: f64, fallback: f64| {
        let n = match ctx.config.at(&format!("venn.{key}")) {
            None => f64::NAN,
            v => raw_config_number(v),
        };
        if n.is_finite() && n >= min {
            n
        } else {
            fallback
        }
    };
    let debug = matches!(
        ctx.config.at("venn.useDebugLayout"),
        Some(Value::Bool(true))
    );
    (
        length("width", 1.0, 800.0),
        length("height", 1.0, 450.0),
        length("padding", 0.0, 15.0),
        debug,
    )
}

/// `vennStyles`.
fn venn_styles(model: &VennModel) -> Vec<TargetStyle> {
    let mut out: Vec<TargetStyle> = Vec::new();
    for s in &model.styles {
        match out.iter_mut().find(|(k, _)| *k == s.targets) {
            Some((_, props)) => {
                for (k, v) in &s.properties {
                    match props.iter_mut().find(|(pk, _)| pk == k) {
                        Some(slot) => slot.1 = v.clone(),
                        None => props.push((k.clone(), v.clone())),
                    }
                }
            }
            None => out.push((s.targets.clone(), s.properties.clone())),
        }
    }
    out
}

fn style_of(styles: &[TargetStyle], key: &[String]) -> Option<Vec<(String, String)>> {
    styles
        .iter()
        .find(|(k, _)| k.as_slice() == key)
        .map(|(_, p)| p.clone())
}

/// `drawnAreas` (with `withPairs`).
fn drawn_areas(model: &VennModel) -> Vec<Datum> {
    let mut data: Vec<Datum> = model
        .subsets
        .iter()
        .map(|s| Datum {
            sets: s.sets.clone(),
            size: laid_out_size(s.size),
            ast: Some(s.ast.clone()),
            label: s.label.clone(),
            markdown: s.markdown,
        })
        .collect();
    let mut sizes: Vec<(String, f64)> = Vec::new();
    for d in &data {
        if let Some(id) = set_id_of(&d.sets) {
            match sizes.iter_mut().find(|(k, _)| k == id) {
                Some(slot) => slot.1 = d.size,
                None => sizes.push((id.to_string(), d.size)),
            }
        }
    }
    let size = |id: &str| sizes.iter().find(|(k, _)| k == id).map_or(0.0, |(_, s)| *s);
    let entries: Vec<Vec<String>> = data.iter().map(|d| d.sets.clone()).collect();
    for [a, b] in added_pairs(&entries) {
        let s = js_min(size(&a), size(&b)) / 4.0;
        data.push(Datum {
            sets: vec![a, b],
            size: s,
            ast: None,
            label: None,
            markdown: false,
        });
    }
    let mut declared = std::collections::HashSet::new();
    let mut dropped = std::collections::HashSet::new();
    for d in &data {
        if let Some(id) = set_id_of(&d.sets) {
            declared.insert(id.to_string());
            if d.size == 0.0 {
                dropped.insert(id.to_string());
            }
        }
    }
    data.retain(|d| {
        d.sets
            .iter()
            .all(|id| declared.contains(id) && !dropped.contains(id))
    });
    data
}

/// `layoutVenn`.
pub(super) fn layout(model: &VennModel, ctx: &RenderContext<'_>) -> VennLayout {
    let (width, height, config_padding, debug_on) = layout_config(ctx);
    let scale = width / REFERENCE_WIDTH;
    let family = ctx.theme.value("fontFamily");
    let font = |size: f64| FontKey {
        family: family.clone(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let env = Env {
        ctx,
        always: matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true))),
        label_font: font(LABEL_FONT_SIZE * scale),
        text_font: font(TEXT_FONT_SIZE * scale),
        scale,
    };
    let title_font = font(TITLE_FONT_SIZE);
    let title_text = model
        .title
        .as_ref()
        .map(|t| env.measure(t, &title_font, f64::INFINITY, model.title_markdown));
    let title_height = if title_text.is_some() {
        TITLE_HEIGHT * scale
    } else {
        0.0
    };
    let chart_height = js_max(0.0, height - title_height);
    let padding = if 2.0 * config_padding < js_min(width, chart_height) {
        config_padding
    } else {
        0.0
    };

    let drawn = drawn_areas(model);
    let areas_in: Vec<Area> = drawn
        .iter()
        .map(|d| Area {
            sets: d.sets.clone(),
            size: d.size,
        })
        .collect();
    let solved = solve(&areas_in, width, chart_height, padding);

    // `placeLabels`.
    let mut labels: Vec<(Vec<String>, Option<Placed>)> = Vec::new();
    let mut taken: Vec<Rect> = Vec::new();
    for d in &drawn {
        if labels.iter().any(|(k, _)| *k == d.sets) {
            continue;
        }
        let labelled = drawn
            .iter()
            .rev()
            .find(|x| x.sets == d.sets && x.label.as_deref().is_some_and(|l| !l.is_empty()));
        let at = solved.visible(&d.sets);
        let text = labelled
            .and_then(|l| l.label.clone())
            .or_else(|| set_id_of(&d.sets).map(str::to_string));
        let (Some(at), Some(text)) = (at, text.filter(|t| !t.is_empty())) else {
            labels.push((d.sets.clone(), None));
            continue;
        };
        let radius = solved
            .circles
            .get(&d.sets[0])
            .map_or(f64::NAN, |c| c.radius);
        let markdown = labelled.unwrap_or(d).markdown;
        let wrapped = env.capped(&text, radius, markdown);
        let mut label = place_centred(wrapped, at.x.floor(), at.y.floor());
        loop {
            let on: Vec<&Rect> = taken.iter().filter(|t| overlaps(&label.r, t)).collect();
            if on.is_empty() {
                break;
            }
            let mut y = label.r.y;
            for t in on {
                y = js_max(y, t.y + t.height);
            }
            label.r.y = y;
        }
        taken.push(label.r);
        labels.push((d.sets.clone(), Some(label)));
    }
    let label_of = |sets: &[String]| {
        labels
            .iter()
            .find(|(k, _)| k.as_slice() == sets)
            .and_then(|(_, l)| l.clone())
    };

    let styles = venn_styles(model);
    let circle_stroke = CIRCLE_STROKE * scale;
    let mut set_index = 0;
    let areas: Vec<AreaLayout> = drawn
        .iter()
        .map(|d| {
            let members: Vec<Circle> = d
                .sets
                .iter()
                .filter_map(|id| solved.circles.get(id))
                .collect();
            let path = intersection_area_path(&members);
            let style = style_of(&styles, &d.sets);
            let circle = set_id_of(&d.sets)
                .and_then(|_| members.first().copied())
                .map(|c| {
                    let index = set_index;
                    set_index += 1;
                    let stroke = style
                        .as_ref()
                        .and_then(|s| s.iter().find(|(k, _)| k == "stroke-width"))
                        .map(|(_, v)| parse_float(v))
                        .filter(|n| n.is_finite() && *n >= 0.0)
                        .unwrap_or(circle_stroke);
                    (c, stroke, index, index % VENN_SLOTS)
                });
            AreaLayout {
                sets: d.sets.clone(),
                ast: d.ast.clone(),
                path,
                label: label_of(&d.sets),
                style,
                circle,
            }
        })
        .collect();

    // `textAreasOf`.
    let mut groups: Vec<(Vec<String>, Vec<&VennTextNode>)> = Vec::new();
    for node in &model.text_nodes {
        match groups.iter_mut().find(|(k, _)| *k == node.sets) {
            Some((_, g)) => g.push(node),
            None => groups.push((node.sets.clone(), vec![node])),
        }
    }
    let all_labels: Vec<Rect> = labels
        .iter()
        .filter_map(|(_, l)| l.as_ref().map(|l| l.r))
        .collect();
    let mut text_areas = Vec::new();
    for (key, nodes) in &groups {
        let Some(area) = drawn.iter().rev().find(|d| d.sets == *key) else {
            continue;
        };
        let Some(centre) = solved.visible(key) else {
            continue;
        };
        let members: Vec<Circle> = area
            .sets
            .iter()
            .filter_map(|id| solved.circles.get(id))
            .collect();
        let mut min_circle_radius = f64::INFINITY;
        let mut inner_raw = f64::INFINITY;
        for c in &members {
            min_circle_radius = js_min(min_circle_radius, c.radius);
            inner_raw = js_min(inner_raw, c.radius - hypot(centre.x - c.x, centre.y - c.y));
        }
        let mut inner_radius = if inner_raw.is_finite() {
            js_max(0.0, inner_raw)
        } else {
            0.0
        };
        if inner_radius == 0.0 && min_circle_radius.is_finite() {
            inner_radius = min_circle_radius * INNER_RADIUS_FALLBACK;
        }
        let inner_width = js_max(TEXT_BOX_MIN_WIDTH * scale, inner_radius * TEXT_BOX_FACTOR);
        let inner_height = js_max(TEXT_BOX_MIN_HEIGHT * scale, inner_radius * TEXT_BOX_FACTOR);
        let has_label = area.label.as_deref().is_some_and(|l| !l.is_empty());
        let label_offset = if has_label {
            js_min(LABEL_OFFSET_MAX * scale, inner_radius * LABEL_OFFSET_FACTOR)
        } else {
            0.0
        };
        let few_offset = if nodes.len() <= FEW_NODES {
            FEW_NODES_OFFSET * scale
        } else {
            0.0
        };
        let inner = Circle {
            x: centre.x,
            y: centre.y,
            radius: inner_radius,
        };
        let v12 = Rect {
            x: centre.x - inner_width / 2.0,
            y: centre.y - inner_height / 2.0 + label_offset + few_offset,
            width: inner_width,
            height: inner_height,
        };
        let cols = 1usize.max((nodes.len() as f64).sqrt().ceil() as usize);
        let rows = 1usize.max(nodes.len().div_ceil(cols));
        let cells = Cells {
            inner,
            v12,
            nodes,
            cols,
            rows,
            own: label_of(key).map(|l| l.r),
        };
        let v12_nodes = place_nodes(&env, &cells, &v12, &styles);
        let placed = match clear_grid(&env, &cells, &v12_nodes, &all_labels, &styles) {
            Some((cells, grid)) => place_nodes(&env, &cells, &grid, &styles),
            None => v12_nodes,
        };
        text_areas.push(TextArea {
            inner,
            nodes: placed,
        });
    }

    let debug = debug_on.then_some(Debug {
        circle_stroke: DEBUG_CIRCLE_STROKE * scale,
        cell_stroke: DEBUG_CELL_STROKE * scale,
    });
    let title = title_text.map(|t| place_centred(t, width / 2.0, TITLE_BASELINE * scale));
    let offset = Point {
        x: 0.0,
        y: title_height,
    };

    // `drawnBoxes` and `boxUnion`.
    let mut boxes: Vec<Rect> = vec![Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }];
    let moved = |r: Rect| Rect {
        x: r.x + offset.x,
        y: r.y + offset.y,
        ..r
    };
    if let Some(t) = &title {
        boxes.push(t.r);
    }
    for a in &areas {
        if let Some((c, stroke, _, _)) = &a.circle {
            boxes.push(moved(circle_box(c, stroke / 2.0)));
        }
        if let Some(l) = &a.label {
            boxes.push(moved(l.r));
        }
    }
    for t in &text_areas {
        for n in &t.nodes {
            boxes.push(moved(n.label.r));
        }
    }
    if let Some(d) = &debug {
        for t in &text_areas {
            boxes.push(moved(circle_box(&t.inner, d.circle_stroke / 2.0)));
        }
        for t in &text_areas {
            for n in &t.nodes {
                let c = n.cell;
                let h = d.cell_stroke / 2.0;
                boxes.push(moved(Rect {
                    x: c.x - h,
                    y: c.y - h,
                    width: c.width + 2.0 * h,
                    height: c.height + 2.0 * h,
                }));
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for r in &boxes {
        x0 = js_min(x0, r.x);
        y0 = js_min(y0, r.y);
        x1 = js_max(x1, r.x + r.width);
        y1 = js_max(y1, r.y + r.height);
    }
    VennLayout {
        scale,
        offset,
        areas,
        text_areas,
        title,
        debug,
        label_size: env.label_font.size,
        text_size: env.text_font.size,
        title_size: title_font.size,
        bounds: Rect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        },
    }
}

/// `GridCells`.
#[derive(Clone)]
struct Cells<'a> {
    inner: Circle,
    v12: Rect,
    nodes: &'a [&'a VennTextNode],
    cols: usize,
    rows: usize,
    own: Option<Rect>,
}

/// `placeNodes`.
fn place_nodes(
    env: &Env<'_, '_>,
    cells: &Cells<'_>,
    grid: &Rect,
    styles: &[TargetStyle],
) -> Vec<TextNodeLayout> {
    let cell_width = grid.width / cells.cols as f64;
    let cell_height = grid.height / cells.rows as f64;
    cells
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let col = (i % cells.cols) as f64;
            let row = (i / cells.cols) as f64;
            let x = grid.x + cell_width * (col + 1.0 / 2.0);
            let y = grid.y + cell_height * (row + 1.0 / 2.0);
            let box_width = cell_width * CELL_FACTOR;
            let box_height = cell_height * CELL_FACTOR;
            let text = env.measure(
                node.label.as_deref().unwrap_or(&node.id),
                &env.text_font,
                box_width,
                node.markdown,
            );
            TextNodeLayout {
                ast: node.ast.clone(),
                id: node.id.clone(),
                cell: Rect {
                    x: grid.x + cell_width * col,
                    y: grid.y + cell_height * row,
                    width: cell_width,
                    height: cell_height,
                },
                box_: Rect {
                    x: x - box_width / 2.0,
                    y: y - box_height / 2.0,
                    width: box_width,
                    height: box_height,
                },
                label: place_centred(text, x, y),
                style: style_of(styles, std::slice::from_ref(&node.id)),
            }
        })
        .collect()
}

/// `clearGrid`.
fn clear_grid<'a>(
    env: &Env<'_, '_>,
    v12_cells: &Cells<'a>,
    v12_nodes: &[TextNodeLayout],
    labels: &[Rect],
    styles: &[TargetStyle],
) -> Option<(Cells<'a>, Rect)> {
    let gap = LABEL_TEXT_GAP * env.scale;
    let first: Vec<Rect> = match v12_cells.own {
        Some(own) => vec![own],
        None => labels
            .iter()
            .filter(|l| v12_nodes.iter().any(|n| overlaps(&n.label.r, l)))
            .copied()
            .collect(),
    };
    if first.is_empty() {
        return None;
    }
    let cells = fewer_columns(env, v12_cells);
    let below = |met: &[Rect]| {
        let mut m = f64::NEG_INFINITY;
        for l in met {
            m = js_max(m, l.y + l.height + gap);
        }
        m
    };
    let mut grid = fitted(env, &cells, js_max(cells.v12.y, below(&first)));
    // Each pass moves the grid below a label it met; a label is met at most once per height.
    for _ in 0..=labels.len() + 1 {
        let boxes: Vec<Rect> = place_nodes(env, &cells, &grid, styles)
            .into_iter()
            .map(|n| n.box_)
            .collect();
        let met: Vec<Rect> = labels
            .iter()
            .filter(|l| boxes.iter().any(|b| overlaps(b, l)))
            .copied()
            .collect();
        if met.is_empty() {
            return Some((cells, grid));
        }
        grid = fitted(env, &cells, below(&met));
    }
    Some((cells, grid))
}

/// `fitted`.
fn fitted(env: &Env<'_, '_>, cells: &Cells<'_>, top: f64) -> Rect {
    let scale = env.scale;
    let least_width = TEXT_BOX_MIN_WIDTH * scale;
    let least_height = TEXT_BOX_MIN_HEIGHT * scale;
    let fit = |width: f64| {
        let (texts, fits) = boxed(env, cells, cells.cols, width);
        let mut tallest = f64::NEG_INFINITY;
        for t in &texts {
            tallest = js_max(tallest, t.height);
        }
        (
            js_max(least_height, (cells.rows as f64 * tallest) / CELL_FACTOR),
            fits,
        )
    };
    let mut width = cells.v12.width;
    let (mut height, _) = fit(width);
    for _ in 0..GRID_PASSES {
        let next = js_max(least_width, js_min(width, chord(&cells.inner, top, height)));
        if next >= width {
            break;
        }
        let (h, fits) = fit(next);
        if !fits || top + h > cells.inner.y + cells.inner.radius {
            break;
        }
        width = next;
        height = h;
    }
    Rect {
        x: cells.inner.x - width / 2.0,
        y: top,
        width,
        height,
    }
}

/// `fewerColumns`.
fn fewer_columns<'a>(env: &Env<'_, '_>, cells: &Cells<'a>) -> Cells<'a> {
    let mut word = f64::NEG_INFINITY;
    for n in cells.nodes {
        let w = env
            .measure(
                n.label.as_deref().unwrap_or(&n.id),
                &env.text_font,
                0.0,
                n.markdown,
            )
            .width;
        word = js_max(word, w);
    }
    let room = ((cells.v12.width * CELL_FACTOR) / word).floor();
    let cols = js_max(1.0, js_min(cells.cols as f64, room));
    let cols = if cols.is_finite() { cols as usize } else { 1 };
    if cols == cells.cols {
        return cells.clone();
    }
    Cells {
        cols,
        rows: cells.nodes.len().div_ceil(cols.max(1)),
        ..cells.clone()
    }
}

/// `boxed`.
fn boxed(
    env: &Env<'_, '_>,
    cells: &Cells<'_>,
    cols: usize,
    width: f64,
) -> (Vec<MeasuredLabel>, bool) {
    let b = (width / cols as f64) * CELL_FACTOR;
    let texts: Vec<MeasuredLabel> = cells
        .nodes
        .iter()
        .map(|n| {
            env.measure(
                n.label.as_deref().unwrap_or(&n.id),
                &env.text_font,
                b,
                n.markdown,
            )
        })
        .collect();
    let fits = texts.iter().all(|t| t.width <= b);
    (texts, fits)
}

/// `chord`.
fn chord(inner: &Circle, top: f64, height: f64) -> f64 {
    let r = inner.radius;
    let d0 = top - inner.y;
    let d1 = d0 + height;
    let far = if d1 <= r {
        js_max(d0.abs(), d1)
    } else {
        d0.abs()
    };
    2.0 * js_max(0.0, r * r - far * far).sqrt()
}
