//! The state layout: `src/layout/prepare.ts` (the model as a `LayoutGraph`, every state and note
//! measured first), `src/layout/layout.ts` (the engine's model with the composite titles seated
//! and the region frames stretched, and the dividers between regions), `src/layout/metrics.ts`
//! (the px set), `src/layout/symbol-ends.ts` and `src/layout/curve.ts`, with the px profile.

use std::collections::{HashMap, HashSet};

use super::generated::state_config_defaults;
use super::{StateKind, StateModel, StateNode};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::embed::folded::{folded_cells, Fold, FOLDED_TYPE_SIZE};
use crate::v13::core::embed::framed::{embed_text_size, framed_size};
use crate::v13::core::layout::types::{
    Dir, EdgeCurve, EdgeRouting, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelGroup, Point,
    Sides4, Size,
};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::graph_common::{layout, StyleCache};
use crate::v13::shared::config::readers::config_length;
use crate::v13::shared::config::{title_group, GroupTitles};
use crate::v13::shared::layout::graph::{graph_spacing, grown_box, labelled_edge, sideways};
use crate::v13::shared::layout::pin::{layout_node, with_config_pins};
use crate::v13::shared::layout::symbol_end::{ends_on_symbols, rect_polygon};
use crate::v13::shared::shapes::kit::{ellipse_polygon, rounded_polygon, TIP_STEPS};
use crate::v13::shared::svg::graph::text_style;
use crate::v13::shared::svg::route::{curve_routing, resolve_curve};

/// `StateMetrics`: a state's label padding, the gap under a described state's title, a start or
/// end dot and a note's padding, in px or in cells.
struct Metrics {
    state_pad: (f64, f64),
    desc_gap: f64,
    pseudo: f64,
    note_pad: (f64, f64),
}

pub(crate) const STATE_PAD: (f64, f64) = (8.0, 8.0);
pub(crate) const DESC_GAP: f64 = 8.0;
static PX: Metrics = Metrics {
    state_pad: STATE_PAD,
    desc_gap: DESC_GAP,
    pseudo: 14.0,
    note_pad: (15.0, 15.0),
};
/// A pseudo-state is a 3 × 3 text box, so its edge ends get a cell off its corners.
static CELL: Metrics = Metrics {
    state_pad: (1.0, 0.0),
    desc_gap: 1.0,
    pseudo: 3.0,
    note_pad: (1.0, 0.0),
};
/// The choice diamond and a fork or join bar, which text output draws as labelled boxes.
const CHOICE: f64 = 28.0;
const BAR: (f64, f64) = (70.0, 10.0);

/// `StateShape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    State,
    Described,
    Start,
    End,
    Choice,
    Fork,
    Join,
    Note,
    /// An embedded diagram block: a frame, a title strip, the inner diagram; or folded.
    Embed,
}

/// `StateNodeView`.
pub(crate) struct NodeView {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) shape: Shape,
    pub(crate) label: MeasuredLabel,
    pub(crate) rows: Option<MeasuredLabel>,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) parent: Option<String>,
    pub(crate) style: CheckedStyle,
    /// A folded block's inner type.
    pub(crate) fold: Option<Fold>,
    /// The state's index in the model; `None` for a note.
    pub(crate) state: Option<usize>,
}

/// `StateGroupView`.
pub(crate) struct GroupView {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) region: bool,
    pub(crate) label: MeasuredLabel,
    pub(crate) parent: Option<String>,
    pub(crate) depth: usize,
    pub(crate) flow: Dir,
    pub(crate) style: CheckedStyle,
    pub(crate) state: Option<usize>,
}

/// `StateEdgeView`.
pub(crate) struct EdgeView {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) label: MeasuredLabel,
    pub(crate) note: bool,
}

/// `StateDivider`.
pub(crate) struct Divider {
    pub(crate) composite: String,
    pub(crate) x1: f64,
    pub(crate) y1: f64,
    pub(crate) x2: f64,
    pub(crate) y2: f64,
}

/// `CompleteStateLayout`: the laid-out model with its views and dividers.
pub(crate) struct StateLayout {
    pub(crate) model: LayoutModel,
    pub(crate) nodes: Vec<NodeView>,
    /// Composites and regions, outermost first.
    pub(crate) groups: Vec<GroupView>,
    pub(crate) edges: Vec<EdgeView>,
    /// A composite's regions in declaration order.
    pub(crate) regions: Vec<(String, Vec<String>)>,
    pub(crate) dividers: Vec<Divider>,
    pub(crate) curve: EdgeCurve,
    /// The graph the engine laid out.
    pub(crate) graph: LayoutGraph,
}

impl StateLayout {
    pub(crate) fn regions_of(&self, id: &str) -> &[String] {
        self.regions
            .iter()
            .find(|(c, _)| c == id)
            .map_or(&[], |(_, r)| r.as_slice())
    }
}

/// A label as written, and whether the parser found it a markdown string without its quotes.
struct Text<'a> {
    text: &'a str,
    markdown: bool,
}

fn plain(text: &str) -> Text<'_> {
    Text {
        text,
        markdown: false,
    }
}

/// Description `i` of `s`, marked when it was written as a markdown string.
fn description(s: &StateNode, i: usize) -> Text<'_> {
    Text {
        text: s.descriptions.get(i).map_or("", String::as_str),
        markdown: s.markdown.contains(&i) && i < s.descriptions.len(),
    }
}

struct Measure<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    sm: &'static Metrics,
    cells: bool,
    font: FontKey,
    always: bool,
    wrap: f64,
    min_width: f64,
}

impl Measure<'_, '_> {
    fn label(&self, written: Text<'_>, style: &CheckedStyle, max: f64) -> MeasuredLabel {
        let t = written.text;
        let text = if written.markdown {
            let t = crate::v13::core::svg::style::js_trim(t);
            t.get(1..t.len().saturating_sub(1)).unwrap_or("")
        } else {
            t
        };
        let source = label_source(text, written.markdown, self.always);
        let (font, bits) = text_style(style, &self.font);
        layout_label(
            &source.text,
            &font,
            max,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: bits,
                keep_words: !self.cells,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `boxOf`: the label and its padding (in cells, a border cell on each side too).
fn box_of(label: &MeasuredLabel, pad: (f64, f64), min_width: f64, cells: bool) -> (f64, f64) {
    if cells {
        return (
            label.width + 2.0 * (pad.0 + 1.0),
            label.lines.len() as f64 + 2.0 * (pad.1 + 1.0),
        );
    }
    (
        js_max(label.width, min_width) + 2.0 * pad.0,
        label.height + 2.0 * pad.1,
    )
}

fn section<'a>(ctx: &RenderContext<'a>) -> Option<&'a Map> {
    match ctx.config.get("state") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

/// `stateConfigDefaults[key]` when it is a number.
fn default_of(key: &str) -> Option<f64> {
    static DEFAULTS: std::sync::OnceLock<Option<Value>> = std::sync::OnceLock::new();
    match DEFAULTS.get_or_init(state_config_defaults) {
        Some(Value::Obj(m)) => match m.get(key) {
            Some(Value::Num(n)) => Some(*n),
            _ => None,
        },
        _ => None,
    }
}

/// Group membership, edge ends and the direction each scope is laid out in (`scopes`).
struct Scopes {
    regions_of: Vec<(String, Vec<String>)>,
    group_parent: HashMap<String, Option<String>>,
    group_dir: HashMap<String, Option<Dir>>,
    group_ast: HashMap<String, String>,
    node_parent: HashMap<String, Option<String>>,
    crossed: HashSet<String>,
    direction: Dir,
    flow_memo: HashMap<Option<String>, Dir>,
}

impl Scopes {
    fn in_group(&self, p: Option<&str>) -> Option<String> {
        p.filter(|p| self.group_parent.contains_key(*p))
            .map(str::to_string)
    }

    fn parent_of(&self, id: &str) -> Option<String> {
        match self.group_parent.get(id) {
            Some(p) => self.in_group(p.as_deref()),
            None => self.node_parent.get(id).cloned().flatten(),
        }
    }

    fn known(&self, id: &str) -> bool {
        self.group_parent.contains_key(id) || self.node_parent.contains_key(id)
    }

    fn ancestors(&self, id: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut p = self.parent_of(id);
        while let Some(g) = p {
            if out.contains(&g) {
                break;
            }
            p = self.parent_of(&g);
            out.push(g);
        }
        out
    }

    fn flow_of(&mut self, scope: Option<&str>) -> Dir {
        let key = scope.map(str::to_string);
        if let Some(&d) = self.flow_memo.get(&key) {
            return d;
        }
        let mut d = self.direction;
        if let Some(s) = scope {
            let own = self.group_dir.get(s).copied().flatten();
            d = match own {
                Some(own) if !self.crossed.contains(s) => own,
                _ => {
                    let parent = self.parent_of(s);
                    // The parents form a tree; a guard against a cycle all the same.
                    self.flow_memo.insert(key.clone(), d);
                    self.flow_of(parent.as_deref())
                }
            };
        }
        self.flow_memo.insert(key, d);
        d
    }

    fn regions(&self, id: &str) -> &[String] {
        self.regions_of
            .iter()
            .find(|(c, _)| c == id)
            .map_or(&[], |(_, r)| r.as_slice())
    }
}

/// `layoutState`: measures the model, lays it out, seats the titles and stretches the regions.
pub(crate) fn layout_state(model: &StateModel, ctx: &RenderContext<'_>) -> StateLayout {
    let units = ctx.units;
    let b = &units.builder;
    let cfg = section(ctx);
    let length = |key: &str| config_length(cfg, key, default_of(key));
    let titles = GroupTitles::new(ctx.config, "state", false, false);
    let m = Measure {
        ctx,
        sm: if units.cells { &CELL } else { &PX },
        cells: units.cells,
        font: FontKey {
            family: ctx.theme.value("fontFamily"),
            size: ctx.theme.number("fontSize"),
            weight: 400.0,
        },
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
        wrap: units.x_from_px(length("wrappingWidth").unwrap_or(120.0), 0.0),
        min_width: units.x_from_px(length("minNodeWidth").unwrap_or(120.0), 0.0),
    };
    let mut styles = StyleCache::new(
        model
            .classes
            .iter()
            .map(|c| (c.id.as_str(), c.styles.as_slice())),
    );
    let mut sc = scopes(model);

    let mut note_edges: Vec<(usize, String, String, String)> = Vec::new();
    for (k, n) in model.notes.iter().enumerate() {
        if !sc.known(&n.target) {
            continue;
        }
        let parent = sc.parent_of(&n.target);
        sc.node_parent.insert(n.ast.clone(), parent);
        let (from, to) = if n.left {
            (n.ast.clone(), n.target.clone())
        } else {
            (n.target.clone(), n.ast.clone())
        };
        note_edges.push((k, format!("{from}-{to}"), from, to));
    }
    let transitions: Vec<usize> = (0..model.transitions.len())
        .filter(|&i| {
            let t = &model.transitions[i];
            sc.known(&t.from) && sc.known(&t.to)
        })
        .collect();
    // A group an edge crosses lays out in its parent's direction.
    let ends = transitions
        .iter()
        .map(|&i| (&model.transitions[i].from, &model.transitions[i].to))
        .chain(note_edges.iter().map(|(_, _, f, t)| (f, t)));
    let mut crossed = HashSet::new();
    for (s, t) in ends {
        if s == t {
            continue;
        }
        let a = sc.ancestors(s);
        let c = sc.ancestors(t);
        for g in &a {
            if !c.contains(g) {
                crossed.insert(g.clone());
            }
        }
        for g in &c {
            if !a.contains(g) {
                crossed.insert(g.clone());
            }
        }
    }
    sc.crossed = crossed;

    // Views.
    let mut nodes: Vec<NodeView> = Vec::new();
    let mut groups: Vec<GroupView> = Vec::new();
    let empty_style = CheckedStyle::default();
    let empty = m.label(plain(""), &empty_style, 0.0);
    for (k, s) in model.states.iter().enumerate() {
        let style = styles.of(&s.classes, &s.styles);
        if s.kind == StateKind::Composite {
            let text = if s.descriptions.len() == 1 {
                description(s, 0)
            } else {
                plain(&s.id)
            };
            let flow = sc.flow_of(Some(&s.id));
            groups.push(GroupView {
                id: s.id.clone(),
                ast: s.ast.clone(),
                region: false,
                label: m.label(text, &style, f64::INFINITY),
                parent: sc.parent_of(&s.id),
                depth: sc.ancestors(&s.id).len(),
                flow,
                style: style.clone(),
                state: Some(k),
            });
            for r in sc.regions(&s.id).to_vec() {
                let flow = sc.flow_of(Some(&r));
                groups.push(GroupView {
                    ast: sc.group_ast.get(&r).cloned().unwrap_or_default(),
                    region: true,
                    label: empty.clone(),
                    parent: Some(s.id.clone()),
                    depth: sc.ancestors(&r).len(),
                    flow,
                    style: style.clone(),
                    state: None,
                    id: r,
                });
            }
            continue;
        }
        let parent = sc.parent_of(&s.id);
        let flow = sc.flow_of(parent.as_deref());
        nodes.push(measure_state(k, s, style, parent, flow, &m));
    }
    for (k, _, _, _) in &note_edges {
        let note = &model.notes[*k];
        let parent = sc.parent_of(&note.ast);
        let label = m.label(plain(&note.text), &empty_style, b.wrap_width);
        let (w, h) = box_of(&label, m.sm.note_pad, 0.0, m.cells);
        nodes.push(NodeView {
            id: note.ast.clone(),
            ast: note.ast.clone(),
            shape: Shape::Note,
            label,
            rows: None,
            w,
            h,
            parent,
            style: CheckedStyle::default(),
            fold: None,
            state: None,
        });
    }
    // `sort((g, h) => g.depth - h.depth)`: stable.
    groups.sort_by_key(|g| g.depth);

    let mut edges: Vec<EdgeView> = Vec::new();
    for &i in &transitions {
        let t = &model.transitions[i];
        edges.push(EdgeView {
            id: t.id.clone(),
            ast: t.ast.clone(),
            source: t.from.clone(),
            target: t.to.clone(),
            label: m.label(plain(&t.label), &empty_style, b.edge_wrap),
            note: false,
        });
    }
    for (k, id, from, to) in &note_edges {
        edges.push(EdgeView {
            id: id.clone(),
            ast: model.notes[*k].ast.clone(),
            source: from.clone(),
            target: to.clone(),
            label: empty.clone(),
            note: true,
        });
    }
    let curve = {
        let own = cfg.and_then(|c| c.get("curve")).and_then(Value::as_str);
        resolve_curve(&[own], ctx.config.str("curve"), EdgeCurve::Rounded)
    };

    // `layoutGraph`.
    let (spacing, turned_spacing) = graph_spacing(units, model.direction, length, 0.0);
    let mut mixed: HashSet<&str> = HashSet::new();
    let parents = nodes.iter().map(|n| n.parent.as_deref()).chain(
        groups
            .iter()
            .filter(|g| !g.region)
            .map(|g| g.parent.as_deref()),
    );
    for p in parents.flatten() {
        if !sc.regions(p).is_empty() {
            mixed.insert(p);
        }
    }
    let mut order: HashMap<&str, f64> = HashMap::new();
    for st in &model.states {
        let n = order.len() as f64;
        order.insert(&st.id, n);
        for r in sc.regions(&st.id) {
            let n = order.len() as f64;
            order.insert(r, n);
        }
    }
    let graph_nodes = nodes
        .iter()
        .map(|n| {
            let round = matches!(n.shape, Shape::Start | Shape::End | Shape::Choice);
            let mut node = layout_node(
                &n.id,
                n.w,
                n.h,
                shape_name(n.shape),
                n.parent.as_deref(),
                round.then_some(0.0),
                None,
                None,
            );
            node.order = order.get(n.id.as_str()).copied();
            node
        })
        .collect();
    let graph_groups = groups
        .iter()
        .map(|g| {
            let split =
                !g.region && !sc.regions(&g.id).is_empty() && !mixed.contains(g.id.as_str());
            let half = b.title_pad / 2.0;
            // In cells the title is on the border row and no strip is drawn.
            let strip = if units.cells {
                b.title_pad
            } else {
                half + half / 2.0 + if split { 0.0 } else { b.group_pad }
            };
            let top = if g.label.height > 0.0 {
                strip
            } else {
                b.group_pad
            };
            let padding = if split {
                Sides4 {
                    top,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                }
            } else {
                Sides4 {
                    top,
                    right: b.group_pad,
                    bottom: b.group_pad,
                    left: b.group_pad,
                }
            };
            let mut group = LayoutGroup {
                id: g.id.clone(),
                padding,
                parent: g.parent.clone(),
                order: order.get(g.id.as_str()).copied(),
                direction: sc.group_dir.get(&g.id).copied().flatten(),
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
            group
        })
        .collect();
    let graph_edges = edges
        .iter()
        .map(|e| {
            labelled_edge(
                b,
                &e.id,
                &e.source,
                &e.target,
                Some(Size {
                    width: e.label.width,
                    height: e.label.height,
                }),
                1.0,
            )
        })
        .collect();
    let mut graph = LayoutGraph {
        direction: model.direction,
        nodes: graph_nodes,
        groups: graph_groups,
        edges: graph_edges,
        spacing,
        turned_spacing,
        diagram_padding: Some(b.diagram_padding),
        routing: Some(if units.cells {
            EdgeRouting::Stepped
        } else {
            curve_routing(curve)
        }),
        head_room: Some(b.head_room),
        metrics: Some(units.engine),
        grid: units.grid,
        ..Default::default()
    };
    with_config_pins(&mut graph, ctx.config, |id| vec![id.to_string()]);

    let mut laid = crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| layout(&graph));
    if !units.cells {
        // `endsOnPseudoStates`.
        let choice_radius = ctx.theme.number("stateChoiceRadius");
        let view_of: HashMap<&str, &NodeView> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let end_of: HashMap<&str, (&str, &str)> = edges
            .iter()
            .map(|e| (e.id.as_str(), (e.source.as_str(), e.target.as_str())))
            .collect();
        ends_on_symbols(
            &mut laid,
            |id| end_of.get(id).map(|(s, t)| (s.to_string(), t.to_string())),
            |id, b| {
                let v = view_of.get(id)?;
                let frame = grown_box(
                    Size {
                        width: v.w,
                        height: v.h,
                    },
                    Some(Size {
                        width: b.width,
                        height: b.height,
                    }),
                );
                let rounded = v.shape == Shape::Choice && choice_radius > 0.0;
                if frame.dx == 0.0 && frame.dy == 0.0 && !rounded {
                    return None;
                }
                match v.shape {
                    Shape::Start | Shape::End => {
                        Some(vec![ellipse_polygon(0.0, 0.0, v.w / 2.0, v.w / 2.0, 64)])
                    }
                    Shape::Choice => {
                        let s = v.w / 2.0;
                        let sharp = vec![0.0, -s, s, 0.0, 0.0, s, -s, 0.0];
                        Some(vec![if choice_radius > 0.0 {
                            rounded_polygon(&sharp, choice_radius, TIP_STEPS)
                        } else {
                            sharp
                        }])
                    }
                    Shape::Fork | Shape::Join => Some(rect_polygon(v.w, v.h)),
                    _ => None,
                }
            },
        );
        seat_titles(&graph, &mut laid);
    }
    let dividers = stretch_regions(&graph, &groups, &sc.regions_of, &mut laid);
    StateLayout {
        model: laid,
        nodes,
        groups,
        edges,
        regions: sc.regions_of,
        dividers,
        curve,
        graph,
    }
}

fn shape_name(s: Shape) -> &'static str {
    match s {
        Shape::State => "state",
        Shape::Described => "described",
        Shape::Start => "start",
        Shape::End => "end",
        Shape::Choice => "choice",
        Shape::Fork => "fork",
        Shape::Join => "join",
        Shape::Note => "note",
        Shape::Embed => "embed",
    }
}

/// `scopes`: groups, parents and edge ends (the crossings come later).
fn scopes(model: &StateModel) -> Scopes {
    let mut sc = Scopes {
        regions_of: Vec::new(),
        group_parent: HashMap::new(),
        group_dir: HashMap::new(),
        group_ast: HashMap::new(),
        node_parent: HashMap::new(),
        crossed: HashSet::new(),
        direction: model.direction,
        flow_memo: HashMap::new(),
    };
    for s in &model.states {
        if s.kind != StateKind::Composite {
            continue;
        }
        sc.group_parent.insert(s.id.clone(), s.parent.clone());
        // v12's `getDir` gives a composite with no `direction` of its own TB.
        sc.group_dir
            .insert(s.id.clone(), Some(s.dir.unwrap_or(Dir::TB)));
        sc.group_ast.insert(s.id.clone(), s.ast.clone());
    }
    for r in &model.regions {
        if !sc.group_parent.contains_key(&r.parent) {
            continue;
        }
        sc.group_parent.insert(r.id.clone(), Some(r.parent.clone()));
        sc.group_dir.insert(r.id.clone(), r.dir);
        sc.group_ast.insert(r.id.clone(), r.ast.clone());
        match sc.regions_of.iter_mut().find(|(c, _)| *c == r.parent) {
            Some((_, list)) => list.push(r.id.clone()),
            None => sc.regions_of.push((r.parent.clone(), vec![r.id.clone()])),
        }
    }
    for s in &model.states {
        if s.kind != StateKind::Composite {
            let p = sc.in_group(s.parent.as_deref());
            sc.node_parent.insert(s.id.clone(), p);
        }
    }
    sc
}

fn measure_state(
    k: usize,
    s: &StateNode,
    style: CheckedStyle,
    parent: Option<String>,
    flow: Dir,
    m: &Measure<'_, '_>,
) -> NodeView {
    let mut view = NodeView {
        id: s.id.clone(),
        ast: s.ast.clone(),
        shape: Shape::State,
        label: MeasuredLabel::default(),
        rows: None,
        w: 0.0,
        h: 0.0,
        parent,
        style,
        fold: None,
        state: Some(k),
    };
    let symbol = |shape: Shape, w: f64, h: f64, view: &mut NodeView| {
        view.shape = shape;
        view.label = m.label(plain(""), &view.style, 0.0);
        view.w = w;
        view.h = h;
    };
    let labelled = match s.kind {
        StateKind::Choice => Some(("choice", Shape::Choice)),
        StateKind::Fork => Some(("fork", Shape::Fork)),
        StateKind::Join => Some(("join", Shape::Join)),
        _ => None,
    };
    if let Some((kind, shape)) = labelled.filter(|_| m.cells) {
        view.shape = shape;
        view.label = m.label(plain(&format!("{kind} {}", s.id)), &view.style, m.wrap);
        (view.w, view.h) = box_of(&view.label, m.sm.state_pad, 0.0, true);
        return view;
    }
    let dot = m.sm.pseudo;
    match s.kind {
        StateKind::Start => symbol(Shape::Start, dot, dot, &mut view),
        StateKind::End => symbol(Shape::End, dot, dot, &mut view),
        StateKind::Choice => symbol(Shape::Choice, CHOICE, CHOICE, &mut view),
        StateKind::Fork | StateKind::Join => {
            let (w, h) = if sideways(flow) {
                (BAR.1, BAR.0)
            } else {
                (BAR.0, BAR.1)
            };
            let shape = if s.kind == StateKind::Fork {
                Shape::Fork
            } else {
                Shape::Join
            };
            symbol(shape, w, h, &mut view);
        }
        StateKind::Embed => {
            view.shape = Shape::Embed;
            if let Some(name) = m.ctx.folded_type(&s.id) {
                // Without a title it shows its id.
                let title = if s.title.is_empty() { &s.id } else { &s.title };
                view.label = m.label(plain(title), &view.style, f64::INFINITY);
                let font = FontKey {
                    size: FOLDED_TYPE_SIZE,
                    ..m.font.clone()
                };
                let fold = Fold::new(name, |t| {
                    let options = LabelOptions::default();
                    layout_label(t, &font, f64::INFINITY, &m.ctx.measurer, options)
                });
                let units = m.ctx.units;
                let size = if units.cells {
                    folded_cells(&view.label, &fold, units.builder.node_pad)
                } else {
                    fold.size(&view.label)
                };
                (view.w, view.h) = (size.width, size.height);
                view.fold = Some(fold);
            } else if let Some(inner) = m.ctx.embed(&s.id) {
                // The title stays on one line: the strip is as wide as the inner diagram allows.
                view.label = m.label(plain(&s.title), &view.style, f64::INFINITY);
                let (width, height) = (view.label.width, view.label.height);
                let size = framed_size(inner, Size { width, height });
                (view.w, view.h) = (size.width, size.height);
            } else if let Some(inner) = m.ctx.embed_text(&s.id) {
                view.label = m.label(plain(&s.title), &view.style, f64::INFINITY);
                let pad = m.ctx.units.builder.node_pad;
                let size = embed_text_size((inner.columns, inner.rows), &view.label, pad);
                (view.w, view.h) = (size.width, size.height);
            }
        }
        StateKind::Plain | StateKind::Composite => {
            if s.descriptions.len() > 1 {
                let label = m.label(description(s, 0), &view.style, f64::INFINITY);
                let joined;
                let rows_text = if s.descriptions.len() == 2 {
                    description(s, 1)
                } else {
                    joined = s.descriptions[1..].join("\n");
                    plain(&joined)
                };
                let rows = m.label(rows_text, &view.style, f64::INFINITY);
                let wide = if label.width > rows.width {
                    &label
                } else {
                    &rows
                };
                let (w, _) = box_of(wide, m.sm.state_pad, m.min_width, m.cells);
                view.shape = Shape::Described;
                view.h = if m.cells {
                    (label.lines.len() + rows.lines.len()) as f64
                        + m.sm.desc_gap
                        + 2.0 * (m.sm.state_pad.1 + 1.0)
                } else {
                    label.height + rows.height + m.sm.desc_gap + 2.0 * m.sm.state_pad.1
                };
                view.w = w;
                view.label = label;
                view.rows = Some(rows);
            } else {
                let least = if m.min_width <= 0.0 { 0.0 } else { m.min_width };
                let text = if s.descriptions.len() == 1 {
                    description(s, 0)
                } else {
                    plain(&s.id)
                };
                let label = m.label(text, &view.style, m.wrap);
                let (w, h) = box_of(&label, m.sm.state_pad, least, m.cells);
                view.label = label;
                view.w = w;
                view.h = h;
            }
        }
    }
    view
}

/// `seatTitles`: each composite's title `titlePad / 2` below its frame's top, at least
/// `groupPad` in from its sides.
fn seat_titles(graph: &LayoutGraph, laid: &mut LayoutModel) {
    let b = &PX_BUILDER;
    for g in &graph.groups {
        let Some(title) = g.title else { continue };
        let Some(bx) = laid.groups.get_mut(&g.id) else {
            continue;
        };
        let y = bx.y - bx.height / 2.0 + b.title_pad / 2.0 + title.height / 2.0;
        let reach = js_max(0.0, bx.width / 2.0 - b.group_pad - title.width / 2.0);
        let x = js_max(bx.x - reach, js_min(bx.x + reach, bx.title.x));
        bx.title = Point { x, y };
    }
}

/// Floating-point noise, not a length.
const EPS: f64 = 1e-6;

fn span_of(g: &LayoutModelGroup, x_axis: bool) -> (f64, f64) {
    if x_axis {
        (g.x - g.width / 2.0, g.x + g.width / 2.0)
    } else {
        (g.y - g.height / 2.0, g.y + g.height / 2.0)
    }
}

fn sort_spans(spans: &mut [(f64, f64)]) {
    let mut cmp =
        |a: &(f64, f64), b: &(f64, f64)| crate::v13::diagrams::chart_kit::js_order(a.0 - b.0);
    crate::v13::diagrams::chart_kit::stable_sort_by(spans, &mut cmp);
}

/// True when the regions' spans on the axis are pairwise disjoint.
fn apart(boxes: &[LayoutModelGroup], x_axis: bool) -> bool {
    let mut spans: Vec<(f64, f64)> = boxes.iter().map(|g| span_of(g, x_axis)).collect();
    sort_spans(&mut spans);
    spans
        .windows(2)
        .all(|w| w[1].0.partial_cmp(&(w[0].1 - EPS)) != Some(std::cmp::Ordering::Less))
}

/// `stretchRegions`: each composite's region frames stretched to its inner extent along the
/// axis they share; the dividers between them.
fn stretch_regions(
    graph: &LayoutGraph,
    views: &[GroupView],
    regions_of: &[(String, Vec<String>)],
    laid: &mut LayoutModel,
) -> Vec<Divider> {
    let mut dividers = Vec::new();
    let padding = |id: &str| {
        graph.groups.iter().find(|g| g.id == id).map(|g| Sides4 {
            top: g.padding.top + g.title.map_or(0.0, |t| t.height),
            ..g.padding
        })
    };
    for (comp, ids) in regions_of {
        let Some(outer) = laid.groups.get(comp).copied() else {
            continue;
        };
        let boxes: Option<Vec<LayoutModelGroup>> =
            ids.iter().map(|id| laid.groups.get(id).copied()).collect();
        let Some(regions) = boxes else { continue };
        let Some(pad) = padding(comp) else { continue };
        let inner_x = (
            outer.x - outer.width / 2.0 + pad.left,
            outer.x + outer.width / 2.0 - pad.right,
        );
        let inner_y = (
            outer.y - outer.height / 2.0 + pad.top,
            outer.y + outer.height / 2.0 - pad.bottom,
        );
        let flow = views.iter().find(|v| v.id == *comp).map(|v| v.flow);
        let prefer = if matches!(flow, Some(Dir::LR | Dir::RL)) {
            [false, true]
        } else {
            [true, false]
        };
        let across = if regions.len() == 1 {
            None
        } else {
            prefer.into_iter().find(|&a| apart(&regions, a))
        };
        if regions.len() > 1 && across.is_none() {
            continue;
        }
        let stretch: &[bool] = match across {
            Some(true) => &[false],
            Some(false) => &[true],
            None => &[true, false],
        };
        for (id, r0) in ids.iter().zip(&regions) {
            let mut r = *r0;
            for &x_axis in stretch {
                if x_axis {
                    r.x = (inner_x.0 + inner_x.1) / 2.0;
                    r.width = inner_x.1 - inner_x.0;
                } else {
                    r.y = (inner_y.0 + inner_y.1) / 2.0;
                    r.height = inner_y.1 - inner_y.0;
                }
            }
            laid.groups.set(id, r);
        }
        let Some(across) = across else { continue };
        let mut sorted: Vec<(f64, f64)> = ids
            .iter()
            .filter_map(|id| laid.groups.get(id).map(|g| span_of(g, across)))
            .collect();
        sort_spans(&mut sorted);
        for w in sorted.windows(2) {
            let at = (w[0].1 + w[1].0) / 2.0;
            dividers.push(if across {
                Divider {
                    composite: comp.clone(),
                    x1: at,
                    y1: inner_y.0,
                    x2: at,
                    y2: inner_y.1,
                }
            } else {
                Divider {
                    composite: comp.clone(),
                    x1: inner_x.0,
                    y1: at,
                    x2: inner_x.1,
                    y2: at,
                }
            });
        }
    }
    dividers
}
