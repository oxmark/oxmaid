//! The ER layout: `packages/diagram-er/src/layout/{prepare,ends,size-keys,name-wrap,layout}.ts`
//! for the px profile. Every entity is measured as a table (v12 `erBox`), every relationship
//! label and subgraph title measured, then the graph goes to the layout engine.

use std::collections::HashMap;

use super::{Entity, ErModel, Relationship, Subgraph};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::{
    EdgeRouting, Heads, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, Size,
};
use crate::v13::core::layout::units::{LayoutMetrics, PX_ENGINE};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::erreq_kit::{
    generic_types, layout_graph, read_label, StyleCache, REFERENCES,
};
use crate::v13::shared::config::readers::config_length;
use crate::v13::shared::config::{title_group, GroupTitles};
use crate::v13::shared::layout::graph::{graph_spacing, group_padding, labelled_edge};
use crate::v13::shared::layout::pin::{with_config_pins, with_placement_keys};
use crate::v13::shared::svg::graph::text_style;

/// `PX_END`: the px geometry of the cardinality ends, as drawn.
pub(super) mod end {
    pub const HALF: f64 = 9.0;
    pub const BAR: f64 = 9.0;
    pub const BAR2: f64 = 15.0;
    pub const BAR_MANY: f64 = 24.0;
    pub const TOE: f64 = 18.0;
    pub const CIRCLE_R: f64 = 6.0;
    pub const CIRCLE_ONE: f64 = 21.0;
    pub const CIRCLE_MANY_MAX: f64 = 30.0;
}

/// `V12_NODE_GAP`.
const V12_NODE_GAP: f64 = 40.0;

/// A band of a table: its offset from the table's top (or left) and its size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Band {
    pub at: f64,
    pub size: f64,
}

/// `RowView`.
pub(super) struct RowView {
    pub band: Band,
    pub cells: [MeasuredLabel; 4],
}

/// `EntityView`.
pub(super) struct EntityView<'m> {
    pub entity: &'m Entity,
    pub label: MeasuredLabel,
    pub style: CheckedStyle,
    pub classes: Vec<String>,
    pub order: usize,
    pub width: f64,
    pub height: f64,
    pub header: Band,
    pub columns: Vec<Band>,
    pub rows: Vec<RowView>,
}

/// `EdgeView`.
pub(super) struct EdgeView<'m> {
    pub index: usize,
    pub relationship: &'m Relationship,
    pub source: String,
    pub target: String,
    pub label: MeasuredLabel,
}

/// `GroupView`.
pub(super) struct GroupView<'m> {
    pub subgraph: &'m Subgraph,
    pub label: MeasuredLabel,
    pub style: CheckedStyle,
    pub parent: Option<String>,
    pub depth: usize,
}

/// `ErPrepared` with the engine's model.
pub(super) struct ErLayout<'m> {
    pub model: LayoutModel,
    pub entities: Vec<EntityView<'m>>,
    pub edges: Vec<EdgeView<'m>>,
    pub groups: Vec<GroupView<'m>>,
    pub pad_x: f64,
    /// The graph the engine laid out.
    pub graph: LayoutGraph,
}

/// The ER section's numeric defaults, `nodeSpacing` read as v12's gap (`configLengths`).
fn section_default(key: &str) -> Option<f64> {
    Some(match key {
        "titleTopMargin" => 25.0,
        "diagramPadding" => 20.0,
        "minEntityWidth" => 100.0,
        "minEntityHeight" => 75.0,
        "entityPadding" => 15.0,
        "wrappingWidth" => 120.0,
        "nodeSpacing" => V12_NODE_GAP,
        "rankSpacing" => 80.0,
        "fontSize" => 12.0,
        _ => return None,
    })
}

/// The generated defaults (`erConfigDefaults`).
fn generated_default(key: &str) -> Option<f64> {
    if key == "nodeSpacing" {
        Some(140.0)
    } else {
        section_default(key)
    }
}

struct Lengths<'a> {
    section: Option<&'a Map>,
    /// Text output: a size left at its default takes the cell profile's.
    cells: bool,
}

impl Lengths<'_> {
    fn get(&self, key: &str) -> Option<f64> {
        let default = if self.cells {
            generated_default(key)
        } else {
            section_default(key)
        };
        config_length(self.section, key, default)
    }

    /// `sizeKey`.
    fn size_key(&self, key: &str) -> Option<f64> {
        let px = self.get(key);
        let unset = px.is_none() || px == generated_default(key);
        if self.cells {
            px.filter(|_| !unset)
        } else if unset && key == "nodeSpacing" {
            Some(V12_NODE_GAP)
        } else {
            px
        }
    }
}

struct Measure<'c, 'a> {
    ctx: &'c RenderContext<'a>,
    font: FontKey,
}

impl Measure<'_, '_> {
    fn label(
        &self,
        text: &str,
        f: &FontKey,
        max: f64,
        bits: u32,
        markdown: bool,
        keep_words: bool,
    ) -> MeasuredLabel {
        let source = if markdown && text.len() >= 2 {
            read_label(&text[1..text.len() - 1], true, self.ctx)
        } else {
            read_label(text, false, self.ctx)
        };
        layout_label(
            &source.text,
            f,
            max,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: bits,
                keep_words,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `nesting`: group membership as v12's `getData` sets `parentId`.
struct Nesting {
    parent_of: HashMap<String, String>,
    entity_id: HashMap<String, String>,
    subgraph_ids: HashMap<String, Vec<String>>,
}

impl Nesting {
    fn new(model: &ErModel) -> Self {
        let mut entity_id = HashMap::new();
        for e in &model.entities {
            entity_id.insert(e.name.clone(), e.id.clone());
        }
        let mut subgraph_ids: HashMap<String, Vec<String>> = HashMap::new();
        for sg in &model.subgraphs {
            subgraph_ids
                .entry(sg.name.clone())
                .or_default()
                .push(sg.id.clone());
        }
        let mut parent_of: HashMap<String, String> = HashMap::new();
        for sg in &model.subgraphs {
            for member in &sg.members {
                if let Some(e) = entity_id.get(member) {
                    parent_of.entry(e.clone()).or_insert_with(|| sg.id.clone());
                    continue;
                }
                for id in subgraph_ids.get(member).into_iter().flatten() {
                    if !parent_of.contains_key(id) && !above(&parent_of, id, &sg.id) {
                        parent_of.insert(id.clone(), sg.id.clone());
                    }
                }
            }
        }
        Nesting {
            parent_of,
            entity_id,
            subgraph_ids,
        }
    }

    fn depth_of(&self, id: &str) -> usize {
        let mut d = 0;
        let mut seen = std::collections::HashSet::new();
        let mut at = id;
        while let Some(p) = self.parent_of.get(at) {
            if !seen.insert(p.as_str()) {
                break;
            }
            d += 1;
            at = p;
        }
        d
    }

    fn end_of(&self, name: &str) -> Option<String> {
        self.entity_id
            .get(name)
            .cloned()
            .or_else(|| self.subgraph_ids.get(name).and_then(|v| v.last().cloned()))
    }
}

/// Whether `id` is `of` or one of its ancestors.
fn above(parent_of: &HashMap<String, String>, id: &str, of: &str) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut p = Some(of);
    while let Some(x) = p {
        if !seen.insert(x) {
            break;
        }
        if x == id {
            return true;
        }
        p = parent_of.get(x).map(String::as_str);
    }
    false
}

/// `typeLabel`.
fn type_label(input: &str) -> String {
    generic_types(input, REFERENCES)
}

/// `entityView`: v12 `erBox`.
fn entity_view<'m>(
    entity: &'m Entity,
    order: usize,
    m: &Measure<'_, '_>,
    styles: &StyleCache<'_>,
    pad: (f64, f64),
    name_wrap: f64,
    min_width: f64,
) -> EntityView<'m> {
    // A border cell on each side and at each rule (text output), nothing in px.
    let rule = if m.ctx.units.cells { 1.0 } else { 0.0 };
    let mut classes = Vec::with_capacity(entity.classes.len() + 1);
    classes.push("default".to_string());
    classes.extend(entity.classes.iter().cloned());
    let style = styles.get(&classes, &entity.styles);
    let (f, bits) = text_style(&style, &m.font);
    let wrap = if entity.attributes.is_empty() {
        name_wrap
    } else {
        f64::INFINITY
    };
    let label = if entity.alias.is_empty() {
        m.label(&entity.name, &f, wrap, bits, entity.name_markdown, true)
    } else {
        m.label(&entity.alias, &f, wrap, bits, entity.alias_markdown, true)
    };
    let header_height = label.height + 2.0 * pad.1;
    if entity.attributes.is_empty() {
        let width = (label.width + 2.0 * (pad.0 + rule)).max(min_width);
        return EntityView {
            entity,
            label,
            style,
            classes,
            order,
            width: if width.is_nan() { min_width } else { width },
            height: header_height + 2.0 * rule,
            header: Band {
                at: rule,
                size: header_height,
            },
            columns: Vec::new(),
            rows: Vec::new(),
        };
    }
    let cells: Vec<[MeasuredLabel; 4]> = entity
        .attributes
        .iter()
        .map(|a| {
            [
                m.label(&type_label(&a.ty), &f, f64::INFINITY, bits, false, false),
                m.label(&a.name, &f, f64::INFINITY, bits, false, false),
                m.label(&a.keys.join(","), &f, f64::INFINITY, bits, false, false),
                m.label(
                    &a.comment,
                    &f,
                    f64::INFINITY,
                    bits,
                    a.comment_markdown,
                    false,
                ),
            ]
        })
        .collect();
    let mut widths = [0.0f64; 4];
    for (c, w) in widths.iter_mut().enumerate() {
        let mut max = 0.0f64;
        for row in &cells {
            max = max.max(row[c].width);
        }
        *w = if c < 2 || max > 0.0 {
            max + 2.0 * pad.0
        } else {
            0.0
        };
    }
    let used = widths.iter().filter(|&&w| w > 0.0).count();
    let rules = (used as f64 - 1.0) * rule;
    let inner = widths.iter().sum::<f64>() + rules;
    let spare = label.width + 2.0 * pad.0 - inner;
    if spare > 0.0 {
        let share = if rule > 0.0 {
            (spare / used as f64).floor()
        } else {
            spare / used as f64
        };
        let mut left = spare;
        let mut last = 0;
        for (c, w) in widths.iter_mut().enumerate() {
            if *w == 0.0 {
                continue;
            }
            *w += share;
            left -= share;
            last = c;
        }
        widths[last] += left;
    }
    let width = widths.iter().sum::<f64>() + rules + 2.0 * rule;
    let header = Band {
        at: rule,
        size: header_height,
    };
    let mut columns = Vec::with_capacity(4);
    let mut at = 0.0;
    for &size in &widths {
        if size > 0.0 {
            at += rule;
        }
        columns.push(Band { at, size });
        at += size;
    }
    let mut y = header.at + header.size + rule;
    let rows = cells
        .into_iter()
        .map(|row| {
            let h = row.iter().fold(0.0f64, |h, c| h.max(c.height));
            let band = Band {
                at: y,
                size: h + 2.0 * pad.1,
            };
            y += band.size;
            RowView { band, cells: row }
        })
        .collect();
    EntityView {
        entity,
        label,
        style,
        classes,
        order,
        width,
        height: y + rule,
        header,
        columns,
        rows,
    }
}

/// `prepareEr` and `layoutEr`: measures the model and lays it out.
pub(super) fn layout<'m>(model: &'m ErModel, ctx: &RenderContext<'_>) -> ErLayout<'m> {
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("fontSize"),
        weight: 400.0,
    };
    let units = ctx.units;
    let b = &units.builder;
    let section = match ctx.config.get("er") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let lengths = Lengths {
        section,
        cells: units.cells,
    };
    let pad = match lengths.get("entityPadding").filter(|_| !units.cells) {
        Some(px) => (px, px),
        None => b.node_pad,
    };
    let name_wrap = match lengths.get("wrappingWidth") {
        None | Some(120.0) if units.cells => b.wrap_width,
        px => units.x_from_px(px.unwrap_or(120.0), 0.0),
    };
    let min_width = lengths
        .size_key("minEntityWidth")
        .map_or(0.0, |px| units.x_from_px(px, 0.0));
    let m = Measure { ctx, font };
    let styles = StyleCache::new(
        model
            .classes
            .iter()
            .map(|c| (c.name.as_str(), c.styles.as_slice())),
    );
    let nest = Nesting::new(model);

    let entities: Vec<EntityView<'m>> = model
        .entities
        .iter()
        .enumerate()
        .map(|(order, e)| entity_view(e, order, &m, &styles, pad, name_wrap, min_width))
        .collect();
    let mut groups: Vec<GroupView<'m>> = model
        .subgraphs
        .iter()
        .map(|sg| {
            let style = styles.get(&sg.classes, &sg.styles);
            let (f, bits) = text_style(&style, &m.font);
            GroupView {
                subgraph: sg,
                label: m.label(&sg.title, &f, f64::INFINITY, bits, sg.title_markdown, false),
                style,
                parent: nest.parent_of.get(&sg.id).cloned(),
                depth: nest.depth_of(&sg.id),
            }
        })
        .collect();
    groups.sort_by_key(|g| g.depth);

    let mut edges = Vec::new();
    for (index, r) in model.relationships.iter().enumerate() {
        let (Some(source), Some(target)) = (nest.end_of(&r.from.name), nest.end_of(&r.to.name))
        else {
            continue;
        };
        edges.push(EdgeView {
            index,
            relationship: r,
            source,
            target,
            label: m.label(&r.label, &m.font, b.edge_wrap, 0, r.label_markdown, false),
        });
    }

    // Room for both ends' marks and a cell of line on each side.
    let ends_gap = if units.cells { 6.0 } else { 0.0 };
    let (spacing, turned_spacing) = graph_spacing(
        units,
        model.direction,
        |key| lengths.size_key(key),
        ends_gap,
    );
    let titles = GroupTitles::new(ctx.config, "er", true, false);
    let metrics = if units.cells {
        units.engine
    } else {
        er_metrics()
    };
    let mut graph = LayoutGraph {
        direction: model.direction,
        nodes: entities
            .iter()
            .map(|e| LayoutNode {
                id: e.entity.id.clone(),
                width: e.width,
                height: e.height,
                shape: Some("erBox".into()),
                parent: nest.parent_of.get(&e.entity.id).cloned(),
                ..Default::default()
            })
            .collect(),
        groups: groups
            .iter()
            .map(|g| {
                let padding = group_padding(b, g.label.height > 0.0, 0.0);
                let mut group = LayoutGroup {
                    id: g.subgraph.id.clone(),
                    padding,
                    ..Default::default()
                };
                title_group(
                    &mut group,
                    Size {
                        width: g.label.width,
                        height: g.label.height,
                    },
                    if units.cells { None } else { titles.read(None) },
                );
                group.parent = g.parent.clone();
                group.direction = g.subgraph.direction;
                group
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| {
                let mut edge = labelled_edge(
                    b,
                    &e.relationship.id,
                    &e.source,
                    &e.target,
                    Some(Size {
                        width: e.label.width,
                        height: e.label.height,
                    }),
                    1.0,
                );
                edge.heads = Some(Heads {
                    source: true,
                    target: true,
                });
                edge
            })
            .collect(),
        spacing,
        turned_spacing,
        diagram_padding: Some(
            lengths
                .get("diagramPadding")
                .filter(|_| !units.cells)
                .unwrap_or(b.diagram_padding),
        ),
        routing: Some(EdgeRouting::Stepped),
        head_room: Some(b.head_room),
        metrics: Some(metrics),
        grid: units.grid,
        ..Default::default()
    };
    with_config_pins(&mut graph, ctx.config, |id| vec![format!("n:{id}")]);
    let subgraph_name: HashMap<&str, &str> = model
        .subgraphs
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    with_placement_keys(&mut graph, ctx.config, |id| {
        if let Some(n) = id.strip_prefix("n:") {
            Some(n.to_string())
        } else {
            subgraph_name.get(id).map(|s| s.to_string())
        }
    });
    let laid =
        crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| layout_graph(&graph));
    ErLayout {
        model: laid,
        entities,
        edges,
        groups,
        pad_x: pad.0,
        graph,
    }
}

/// `erMetrics(pxProfile)`.
fn er_metrics() -> LayoutMetrics {
    let m = PX_ENGINE;
    let reach = end::BAR_MANY
        .max(end::CIRCLE_ONE + end::CIRCLE_R)
        .max(end::CIRCLE_MANY_MAX + end::CIRCLE_R);
    let span = 2.0 * end::HALF;
    LayoutMetrics {
        r#loop: m.r#loop.max(reach + m.loop_gap),
        port_pitch: m.port_pitch.max(span + m.min_pitch),
        ..m
    }
}
