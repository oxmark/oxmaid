//! The class layout: `src/layout/prepare.ts` (the model as a `LayoutGraph`, every box measured
//! first) and `src/layout/box.ts` (a class box's rows and dividers).

use super::member::member_label;
use super::{ClassMember, ClassModel, ClassNode, RelationType};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::layout::types::{
    EdgeCurve, EdgeRouting, EndMarker, Heads, LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutNode, Sides4, Size,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{
    label_source, layout_label, style, FontKey, LabelOptions, LabelSource, MeasuredLabel,
};
use crate::v13::diagrams::graph_common::layout;
use crate::v13::shared::config::readers::config_length;
use crate::v13::shared::config::{title_group, GroupTitles};
use crate::v13::shared::layout::graph::graph_spacing;
use crate::v13::shared::layout::pin::{with_config_pins, with_placement_keys};
use crate::v13::shared::svg::route::{curve_routing, resolve_curve};

/// `class.padding ?? 12`.
const BOX_PAD: f64 = 12.0;
/// Room between two member rows.
const ROW_GAP: f64 = 3.0;
/// `class.padding ?? 6`.
const NOTE_PAD: f64 = 6.0;
/// `class.padding ?? 16`.
const GROUP_PAD: f64 = 16.0;
/// `MARKER_ACROSS`.
pub(crate) const MARKER_ACROSS: f64 = 12.0;

/// One line of text in a class box (`ClassRow`).
pub(crate) struct ClassRow {
    pub(crate) label: MeasuredLabel,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) middle: bool,
    /// `m:<class>#<k>` for member rows.
    pub(crate) ast: Option<String>,
}

/// `ClassCompartment`.
pub(crate) struct Compartment {
    pub(crate) methods: bool,
    pub(crate) rows: Vec<ClassRow>,
}

/// `ClassBoxView`.
pub(crate) struct BoxView {
    pub(crate) layout_id: String,
    /// Index into the model's classes.
    pub(crate) node: usize,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) annotation: Option<ClassRow>,
    pub(crate) name: ClassRow,
    pub(crate) compartments: Vec<Compartment>,
    pub(crate) dividers: Vec<f64>,
}

/// `NoteView`.
pub(crate) struct NoteView {
    pub(crate) layout_id: String,
    pub(crate) note: usize,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) label: MeasuredLabel,
}

/// `InterfaceView`.
pub(crate) struct InterfaceView {
    pub(crate) layout_id: String,
    pub(crate) iface: usize,
    pub(crate) label: MeasuredLabel,
}

/// `NamespaceView`.
pub(crate) struct NamespaceView {
    pub(crate) layout_id: String,
    pub(crate) id: String,
    pub(crate) ast: Option<String>,
    pub(crate) label: MeasuredLabel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EdgeKind {
    Relation,
    Lollipop,
    Note,
}

/// `ClassEdgeView`.
pub(crate) struct EdgeView {
    pub(crate) layout_id: String,
    pub(crate) kind: EdgeKind,
    /// The relation (or, for a note edge, the note) index.
    pub(crate) index: usize,
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) dashed: bool,
    pub(crate) start_marker: RelationType,
    pub(crate) end_marker: RelationType,
    pub(crate) label: Option<MeasuredLabel>,
    pub(crate) start_label: Option<MeasuredLabel>,
    pub(crate) end_label: Option<MeasuredLabel>,
}

/// `ClassPrepared` with the laid-out model (`ClassLayout`).
pub(crate) struct ClassLayout {
    pub(crate) model: LayoutModel,
    pub(crate) diagram_padding: f64,
    pub(crate) boxes: Vec<BoxView>,
    pub(crate) notes: Vec<NoteView>,
    pub(crate) interfaces: Vec<InterfaceView>,
    pub(crate) groups: Vec<NamespaceView>,
    pub(crate) edges: Vec<EdgeView>,
    pub(crate) curve: EdgeCurve,
    /// The graph the engine laid out.
    pub(crate) graph: LayoutGraph,
}

/// `MARKER_ROOM`.
fn marker_room(t: RelationType) -> f64 {
    match t {
        RelationType::None => 0.0,
        RelationType::Aggregation | RelationType::Composition => 20.0,
        RelationType::Extension => 19.0,
        RelationType::Dependency => 13.0,
        RelationType::Lollipop => 14.0,
    }
}

struct Build<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    font: FontKey,
    always: bool,
}

impl Build<'_, '_> {
    fn read(&self, text: &str, markdown: bool) -> LabelSource {
        label_source(text, markdown, self.always)
    }

    fn lay(&self, source: &LabelSource, max: f64, font: &FontKey, st: u32) -> MeasuredLabel {
        layout_label(
            &source.text,
            font,
            max,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: st,
                inline: Some(&self.ctx.inline),
                ..Default::default()
            },
        )
    }

    fn label(&self, text: &str, max: f64, markdown: bool) -> MeasuredLabel {
        self.lay(&self.read(text, markdown), max, &self.font, 0)
    }
}

/// `classTitle`.
fn class_title(node: &ClassNode, label: &str) -> String {
    if node.generic.is_empty() {
        label.to_string()
    } else {
        format!("{label}&lt;{}&gt;", node.generic)
    }
}

/// `readMember` of `box.ts`: a member written wholly as a markdown string after its visibility.
fn read_member_label(text: &str, b: &Build<'_, '_>) -> LabelSource {
    let (vis, rest) = match text.chars().next() {
        Some(c @ ('+' | '-' | '#' | '~')) => (Some(c), &text[1..]),
        _ => (None, text),
    };
    let md = rest.len() >= 4
        && rest.starts_with("\"`")
        && rest.ends_with("`\"")
        && !rest[2..rest.len() - 2].contains('`');
    if !md {
        // `^([+\-#~]?)("`[^`]*`")$` also matches with no visibility.
        return b.read(text, false);
    }
    let source = b.read(rest, false);
    match vis {
        Some(v) => LabelSource {
            text: format!("\\{v}{}", source.text),
            markup: source.markup,
        },
        None => source,
    }
}

/// `BoxMetrics`.
struct BoxMetrics {
    pad: (f64, f64),
    row_gap: f64,
    hide_empty: bool,
    /// A border cell on each side and at each rule (text output), 0 in px.
    border: f64,
    /// `<<x>>` for `«x»`.
    ascii_quotes: bool,
}

/// `measureBox`.
fn measure_box(node: &ClassNode, m: &BoxMetrics, b: &Build<'_, '_>) -> BoxView {
    let BoxMetrics { pad, border, .. } = *m;
    let font = &b.font;
    let line_height = b.ctx.measurer.metrics(font).line_height;
    let tall = |l: &MeasuredLabel| l.height.max(line_height);
    let p = pad.1;
    let mut y = p + border;
    let mut centred: Vec<(MeasuredLabel, f64)> = Vec::new();
    let mut has_annotation = false;
    if let Some(first) = node.annotations.first() {
        let text = if m.ascii_quotes {
            format!("&lt;&lt;{first}&gt;&gt;")
        } else {
            format!("«{first}»")
        };
        let label = b.lay(&b.read(&text, false), f64::INFINITY, font, 0);
        let h = tall(&label);
        centred.push((label, y));
        y += h;
        has_annotation = true;
    }
    let name_style = if border > 0.0 { 0 } else { style::BOLD };
    let title_source = if node.markdown && node.label.len() >= 2 {
        b.read(
            &class_title(node, &node.label[1..node.label.len() - 1]),
            true,
        )
    } else {
        b.read(&class_title(node, &node.label), false)
    };
    let name = b.lay(&title_source, f64::INFINITY, font, name_style);
    let h = tall(&name);
    centred.push((name, y));
    y += h + p;
    let mut widest = centred
        .iter()
        .map(|(l, _)| l.width)
        .fold(f64::NEG_INFINITY, crate::v13::core::svg::escape::js_max);
    let none = node.attributes.len() + node.methods.len() == 0;
    let mut compartments = Vec::new();
    let mut dividers = Vec::new();
    for (methods, list) in [(false, &node.attributes), (true, &node.methods)] {
        if m.hide_empty && list.is_empty() {
            continue;
        }
        dividers.push(y);
        let top = y;
        let mut rows = Vec::new();
        let mut at = top + border + p;
        for member in list.iter() {
            let text = member_label(&parts(member));
            let st = match member.classifier {
                "*" => style::ITALIC,
                "$" => style::UNDERLINE,
                _ => 0,
            };
            let label = b.lay(&read_member_label(&text, b), f64::INFINITY, font, st);
            if !rows.is_empty() {
                at += m.row_gap;
            }
            let h = tall(&label);
            widest = crate::v13::core::svg::escape::js_max(widest, label.width);
            rows.push(ClassRow {
                label,
                x: pad.0 + border,
                y: at,
                middle: false,
                ast: Some(member.ast.clone()),
            });
            at += h;
        }
        let empty = if border > 0.0 {
            border + 1.0 + 2.0 * p
        } else if none {
            1.5 * p
        } else {
            2.0 * p
        };
        let height = if rows.is_empty() { empty } else { at + p - top };
        compartments.push(Compartment { methods, rows });
        y = top + height;
    }
    let width = crate::v13::core::svg::escape::js_max(border, widest) + 2.0 * (pad.0 + border);
    let mut it = centred.into_iter();
    let row = |(label, y): (MeasuredLabel, f64)| ClassRow {
        label,
        x: width / 2.0,
        y,
        middle: true,
        ast: None,
    };
    let annotation = if has_annotation {
        it.next().map(row)
    } else {
        None
    };
    let name = it.next().map(row).expect("the name row");
    BoxView {
        layout_id: format!("c:{}", node.id),
        node: 0,
        width,
        height: y + border,
        annotation,
        name,
        compartments,
        dividers,
    }
}

fn parts(m: &ClassMember) -> super::member::MemberParts {
    super::member::MemberParts {
        method: m.method,
        visibility: m.visibility,
        name: m.name.clone(),
        parameters: m.parameters.clone(),
        return_type: m.return_type.clone(),
        classifier: m.classifier,
    }
}

fn section<'a>(ctx: &RenderContext<'a>) -> Option<&'a Map> {
    match ctx.config.get("class") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

/// `prepare` and `ctx.layout`: the measured model, laid out.
pub(crate) fn layout_class(model: &ClassModel, ctx: &RenderContext<'_>) -> ClassLayout {
    let conf = section(ctx);
    let units = ctx.units;
    let builder = &units.builder;
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("fontSize"),
        weight: 400.0,
    };
    let b = Build {
        ctx,
        font,
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let hierarchical = !matches!(
        conf.and_then(|c| c.get("hierarchicalNamespaces")),
        Some(Value::Bool(false))
    );
    // `configDefaults` of the section, for `configLengths`.
    let default_of = |key: &str| match key {
        "diagramPadding" => Some(8.0),
        "textHeight" => Some(10.0),
        "titleTopMargin" => Some(25.0),
        "dividerMargin" => Some(10.0),
        _ => None,
    };
    let length = |key: &str| config_length(conf, key, default_of(key));
    let padding = length("padding");
    let box_pad = padding.unwrap_or(BOX_PAD);
    let hide_empty = matches!(
        conf.and_then(|c| c.get("hideEmptyMembersBox")),
        Some(Value::Bool(true))
    );
    let metrics = BoxMetrics {
        pad: if units.cells {
            builder.node_pad
        } else {
            (box_pad, box_pad)
        },
        row_gap: units.y_from_px(ROW_GAP, 0.0),
        hide_empty,
        border: if units.cells { 1.0 } else { 0.0 },
        ascii_quotes: ctx.ascii.ascii,
    };

    // `namespaceGroups`.
    let ns_index: std::collections::HashMap<&str, usize> = model
        .namespaces
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let parent_of = |parent: Option<&str>| -> Option<String> {
        if hierarchical {
            return parent.map(str::to_string);
        }
        let mut at = parent;
        while let Some(id) = at {
            let ns = &model.namespaces[*ns_index.get(id)?];
            if ns.explicit {
                return Some(id.to_string());
            }
            at = ns.parent.as_deref();
        }
        None
    };
    let group_of = |ns: Option<&str>| parent_of(ns).map(|g| format!("s:{g}"));

    // `groupViews`.
    let mut depth_of: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut groups: Vec<(NamespaceView, Option<String>, usize)> = Vec::new();
    for ns in &model.namespaces {
        if !hierarchical && !ns.explicit {
            continue;
        }
        let parent = if hierarchical {
            ns.parent.as_deref()
        } else {
            None
        };
        let depth = parent.map_or(0, |p| depth_of.get(p).copied().unwrap_or(0) + 1);
        depth_of.insert(&ns.id, depth);
        let text = if hierarchical { &ns.label } else { &ns.id };
        let label = if hierarchical && ns.markdown && text.len() >= 2 {
            b.label(&text[1..text.len() - 1], f64::INFINITY, true)
        } else {
            b.label(text, f64::INFINITY, false)
        };
        groups.push((
            NamespaceView {
                layout_id: format!("s:{}", ns.id),
                id: ns.id.clone(),
                ast: ns.ast.clone(),
                label,
            },
            parent.map(|p| format!("s:{p}")),
            depth,
        ));
    }
    // `sort((g, h) => g.depth - h.depth)`: stable.
    groups.sort_by_key(|g| g.2);

    // Boxes.
    let mut nodes: Vec<LayoutNode> = Vec::new();
    let mut class_ids: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    let mut boxes = Vec::with_capacity(model.classes.len());
    let mut box_parent: Vec<Option<String>> = Vec::with_capacity(model.classes.len());
    for (i, node) in model.classes.iter().enumerate() {
        let mut view = measure_box(node, &metrics, &b);
        view.node = i;
        class_ids.insert(&node.id, view.layout_id.clone());
        box_parent.push(group_of(node.parent.as_deref()));
        boxes.push(view);
    }
    // Notes, and their edges.
    let mut edges: Vec<EdgeView> = Vec::new();
    let note_pad = if units.cells {
        (1.0 + builder.node_pad.0, 1.0 + builder.node_pad.1)
    } else {
        let pad = padding.unwrap_or(NOTE_PAD);
        (pad, pad)
    };
    let mut notes = Vec::with_capacity(model.notes.len());
    let mut note_parent = Vec::with_capacity(model.notes.len());
    for (i, note) in model.notes.iter().enumerate() {
        let label = if note.markdown && note.text.len() >= 2 {
            b.label(&note.text[1..note.text.len() - 1], f64::INFINITY, true)
        } else {
            b.label(&note.text, f64::INFINITY, false)
        };
        let view = NoteView {
            layout_id: format!("t:{}", note.id),
            note: i,
            width: label.width + 2.0 * note_pad.0,
            height: label.height + 2.0 * note_pad.1,
            label,
        };
        note_parent.push(group_of(note.parent.as_deref()));
        if let Some(target) = note.class.as_deref().and_then(|c| class_ids.get(c)) {
            edges.push(EdgeView {
                layout_id: format!("note>:{}", note.id),
                kind: EdgeKind::Note,
                index: i,
                source: view.layout_id.clone(),
                target: target.clone(),
                dashed: true,
                start_marker: RelationType::None,
                end_marker: RelationType::None,
                label: None,
                start_label: None,
                end_label: None,
            });
        }
        notes.push(view);
    }
    // Interfaces.
    let patch = builder.label_patch;
    let mut interfaces = Vec::with_capacity(model.interfaces.len());
    let mut iface_parent = Vec::new();
    let mut iface_size = Vec::new();
    let mut interface_ids: std::collections::HashMap<&str, String> =
        std::collections::HashMap::new();
    for (i, iface) in model.interfaces.iter().enumerate() {
        let label = b.label(&iface.label, f64::INFINITY, false);
        let owner = model
            .classes
            .iter()
            .position(|c| c.id == iface.class_id)
            .and_then(|k| box_parent[k].clone());
        iface_parent.push(owner);
        iface_size.push((
            label.width + patch.0,
            label.height + if units.cells { 2.0 } else { patch.1 },
        ));
        let view = InterfaceView {
            layout_id: format!("i:{}", iface.id),
            iface: i,
            label,
        };
        interface_ids.insert(&iface.id, view.layout_id.clone());
        interfaces.push(view);
    }
    // Relations.
    let terminal_size = {
        let n = ctx.theme.number("classTerminalFontSize");
        if n.is_finite() && n > 0.0 && n < 1000.0 {
            n
        } else {
            b.font.size
        }
    };
    let terminal_font = FontKey {
        size: terminal_size,
        ..b.font.clone()
    };
    for (i, rel) in model.relations.iter().enumerate() {
        let end_of = |kind: RelationType, id: &str| {
            (if kind == RelationType::Lollipop {
                interface_ids.get(id).cloned()
            } else {
                None
            })
            .or_else(|| class_ids.get(id).cloned())
        };
        let (Some(source), Some(target)) = (
            end_of(rel.start.kind, &rel.start.id),
            end_of(rel.end.kind, &rel.end.id),
        ) else {
            continue;
        };
        let middle = rel
            .label
            .as_deref()
            .filter(|l| !l.is_empty())
            .map(|l| b.label(l, builder.edge_wrap, false));
        let multiplicity = |t: &Option<String>| match t.as_deref() {
            None | Some("") | Some("none") => None,
            Some(t) => Some(b.lay(&b.read(t, false), f64::INFINITY, &terminal_font, 0)),
        };
        let start_label = multiplicity(&rel.start.multiplicity);
        let end_label = multiplicity(&rel.end.multiplicity);
        let lollipop =
            rel.start.kind == RelationType::Lollipop || rel.end.kind == RelationType::Lollipop;
        edges.push(EdgeView {
            layout_id: rel.ast.clone(),
            kind: if lollipop {
                EdgeKind::Lollipop
            } else {
                EdgeKind::Relation
            },
            index: i,
            source,
            target,
            dashed: rel.dotted,
            start_marker: rel.start.kind,
            end_marker: rel.end.kind,
            label: middle.filter(|m| m.width > 0.0),
            start_label,
            end_label,
        });
    }
    let curve = {
        let own = conf.and_then(|c| c.get("curve")).and_then(Value::as_str);
        resolve_curve(&[own], ctx.config.str("curve"), EdgeCurve::Rounded)
    };

    // `layoutGraph`.
    let both_ends = |e: &EdgeView| e.start_label.is_some() && e.end_label.is_some();
    let min_rank = if units.cells && edges.iter().any(both_ends) {
        6.0
    } else {
        0.0
    };
    let (spacing, turned_spacing) = graph_spacing(units, model.direction, length, min_rank);
    let group_px = padding.unwrap_or(GROUP_PAD);
    let group_pad = (
        units.x_from_px(group_px, 0.0),
        units.y_from_px(group_px, 0.0),
    );
    let titles = GroupTitles::new(ctx.config, "class", true, false);
    let marker = |t: RelationType| {
        let length = marker_room(t);
        (length != 0.0).then_some(if units.cells {
            EndMarker {
                length: 1.0,
                width: 1.0,
            }
        } else {
            EndMarker {
                length,
                width: MARKER_ACROSS,
            }
        })
    };
    let mut graph_nodes = Vec::new();
    for (v, parent) in boxes.iter().zip(&box_parent) {
        graph_nodes.push(LayoutNode {
            id: v.layout_id.clone(),
            width: v.width,
            height: v.height,
            shape: Some("classBox".into()),
            parent: parent.clone(),
            ..Default::default()
        });
    }
    for (v, parent) in notes.iter().zip(&note_parent) {
        graph_nodes.push(LayoutNode {
            id: v.layout_id.clone(),
            width: v.width,
            height: v.height,
            shape: Some("note".into()),
            parent: parent.clone(),
            ..Default::default()
        });
    }
    for ((v, parent), size) in interfaces.iter().zip(&iface_parent).zip(&iface_size) {
        graph_nodes.push(LayoutNode {
            id: v.layout_id.clone(),
            width: size.0,
            height: size.1,
            shape: Some("interface".into()),
            parent: parent.clone(),
            ..Default::default()
        });
    }
    nodes.extend(graph_nodes);
    let layout_groups = groups
        .iter()
        .map(|(g, parent, _)| {
            let mut lg = LayoutGroup {
                id: g.layout_id.clone(),
                padding: Sides4 {
                    top: group_pad.1,
                    right: group_pad.0,
                    bottom: group_pad.1,
                    left: group_pad.0,
                },
                parent: parent.clone(),
                ..Default::default()
            };
            title_group(
                &mut lg,
                Size {
                    width: g.label.width,
                    height: g.label.height,
                },
                titles.read(None),
            );
            lg
        })
        .collect();
    let size = |l: &MeasuredLabel| Size {
        width: l.width,
        height: l.height,
    };
    let graph_edges = edges
        .iter()
        .map(|e| LayoutEdge {
            id: e.layout_id.clone(),
            source: e.source.clone(),
            target: e.target.clone(),
            min_len: 1.0,
            label: e.label.as_ref().map(|l| Size {
                width: l.width + patch.0,
                height: l.height + patch.1,
            }),
            start_label: e.start_label.as_ref().map(size),
            end_label: e.end_label.as_ref().map(size),
            start_marker: marker(e.start_marker),
            end_marker: marker(e.end_marker),
            heads: (e.start_marker != RelationType::None || e.end_marker == RelationType::None)
                .then_some(Heads {
                    source: e.start_marker != RelationType::None,
                    target: e.end_marker != RelationType::None,
                }),
            ..Default::default()
        })
        .collect();
    let diagram_padding = match length("diagramPadding").filter(|_| !units.cells) {
        None => builder.diagram_padding,
        Some(v) => crate::v13::core::svg::escape::js_max(0.0, v),
    };
    let mut graph = LayoutGraph {
        direction: model.direction,
        nodes,
        edges: graph_edges,
        groups: layout_groups,
        spacing,
        turned_spacing,
        diagram_padding: Some(diagram_padding),
        routing: Some(if units.cells {
            EdgeRouting::Stepped
        } else {
            curve_routing(curve)
        }),
        head_room: Some(builder.head_room),
        metrics: Some(units.engine),
        grid: units.grid,
        ..Default::default()
    };
    with_config_pins(&mut graph, ctx.config, |id| vec![format!("c:{id}")]);
    with_placement_keys(&mut graph, ctx.config, |id| id.get(2..).map(str::to_string));
    let laid = crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| layout(&graph));
    ClassLayout {
        model: laid,
        diagram_padding,
        boxes,
        notes,
        interfaces,
        groups: groups.into_iter().map(|g| g.0).collect(),
        edges,
        curve,
        graph,
    }
}
