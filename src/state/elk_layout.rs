//! The `LayoutData` Mermaid's state renderer hands its ELK layout
//! (`stateDb.getData()`, `dataFetcher.ts` and `rendering-util/render.ts`),
//! laid out with [`crate::elk::mermaid`].

use std::collections::HashMap;

use super::geometry::{self, LayoutSettings, NodeText, Text};
use super::hand_drawn;
use super::{NoteSide, State, StateKind, Step};
use crate::config::Value;
use crate::elk::mermaid::{self, ElkConfig, LayoutData, OptValue, Outline, Size, P};
use crate::flowchart::Direction;
use crate::layered::route_path::RoutedEdge;

/// What a layout node stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    /// A state, a composite or a concurrency region, by node index.
    State(usize),
    /// The invisible group holding a state and its note (`noteGroup`).
    NoteGroup { node: usize, note: usize },
    /// A note, by node index and note index.
    Note { node: usize, note: usize },
}

/// What a layout edge stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EdgeItem {
    Transition(usize),
    /// The dashed line from a state to its note.
    Note {
        node: usize,
        note: usize,
    },
}

/// The laid out data, with what each node and edge stands for.
pub(super) struct Laid {
    pub data: LayoutData,
    /// Node items, by layout node id.
    pub items: HashMap<String, Item>,
    /// Edge items, by layout edge id.
    pub edge_items: HashMap<String, EdgeItem>,
    /// Leaf nodes in `data.nodes` order before ELK's paint sort: the DOM
    /// order of the `nodes` group.
    pub leaves: Vec<String>,
    /// DOM ids of note groups and notes, by layout node id.
    pub dom_ids: HashMap<String, String>,
    /// The measured sizes of the leaves, which their shapes keep.
    pub sizes: HashMap<String, (f64, f64)>,
    /// grid: each edge as `insertEdge` draws it, by `data.edges` index.
    pub grid_paint: Option<Vec<Option<crate::grid::GridEdgePaint>>>,
    /// `layered`: the routed edges, by `data.edges` index.
    pub routed: Option<Vec<Option<RoutedEdge>>>,
    /// The hand-drawn look: each leaf's rough shape and its box (shape and
    /// label), by layout node id.
    pub hd: HashMap<String, HdLeaf>,
}

/// A leaf drawn in the hand-drawn look.
pub(super) struct HdLeaf {
    /// The node group's shape children, before the label.
    pub svg: String,
    /// The node group's box, in its own coordinates.
    pub bbox: Option<crate::rough::RectF>,
}

/// The ELK algorithm Mermaid lays the diagram out with, when `layout` names
/// one the port has (`elk`, the default, is `elk.layered`).
pub(super) fn elk_algorithm(chart: &State) -> Option<&'static str> {
    match chart.config.layout.as_deref().unwrap_or("elk") {
        "elk" => Some("elk.layered"),
        "elk.box" => Some("elk.box"),
        "elk.rectpacking" => Some("elk.rectpacking"),
        "grid" => Some("grid"),
        _ => None,
    }
}

/// Whether the diagram asks for Mermaid's own `layered` layout.
fn layered(chart: &State) -> bool {
    chart.config.layout.as_deref() == Some("layered")
}

/// Whether the diagram is laid out with the ELK port (or the `layered`
/// layout, which shares its drawing).
pub(super) fn uses_elk(chart: &State) -> bool {
    elk_algorithm(chart).is_some() || layered(chart)
}

fn dir_name(d: Direction) -> &'static str {
    match d {
        Direction::TopBottom => "TB",
        Direction::BottomTop => "BT",
        Direction::LeftRight => "LR",
        Direction::RightLeft => "RL",
    }
}

/// `config.elk`, with the schema defaults.
fn elk_config(chart: &State) -> ElkConfig {
    let raw = chart.config.raw.as_ref();
    let get = |key: &str| raw.and_then(|r| r.path(&format!("elk.{key}")));
    let boolean = |key: &str, default: bool| get(key).and_then(Value::as_bool).or(Some(default));
    let string = |key: &str, default: Option<&str>| {
        get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| default.map(str::to_string))
    };
    ElkConfig {
        merge_edges: boolean("mergeEdges", false),
        straighten_edges: boolean("straightenEdges", true),
        line_hops: Some(match get("lineHops") {
            Some(Value::Bool(b)) => OptValue::Bool(*b),
            Some(Value::Str(s)) if s == "true" => OptValue::Bool(true),
            Some(Value::Str(s)) if s == "false" => OptValue::Bool(false),
            Some(Value::Str(s)) => OptValue::Str(s.clone()),
            _ => OptValue::Bool(true),
        }),
        preset: string("preset", Some("default")),
        node_placement_strategy: string("nodePlacementStrategy", None),
        node_placement_alignment: string("nodePlacementAlignment", None),
        cycle_breaking_strategy: string("cycleBreakingStrategy", None),
        layering_strategy: string("layeringStrategy", None),
        layering_layer_bound: get("layeringLayerBound")
            .and_then(Value::as_f64)
            .or(Some(4.0)),
        force_node_model_order: boolean("forceNodeModelOrder", false),
        consider_model_order: string("considerModelOrder", Some("NODES_AND_EDGES")),
        keep_entry_node_on_top: boolean("keepEntryNodeOnTop", false),
        orient_feedback_edges: boolean("orientFeedbackEdges", true),
    }
}

/// A measured transition label.
#[derive(Clone, Debug, Default)]
pub(super) struct EdgeLabel {
    /// The text between `<br>`s.
    pub segments: Vec<String>,
    pub width: f64,
    pub height: f64,
    /// Whether a line wraps (the label then takes the whole wrapping width).
    pub wrapped: bool,
}

/// What Mermaid measures before the layout.
pub(super) struct Measures<'a> {
    pub text: &'a [NodeText],
    pub labels: &'a [EdgeLabel],
    /// Note labels, measured as the `note` shape does.
    pub notes: &'a [Vec<Text>],
    /// Note group titles: the note text, unwrapped.
    pub note_titles: &'a [Vec<Text>],
    pub settings: &'a LayoutSettings,
    pub look: &'a str,
    /// The hand-drawn look's drawing context.
    pub hd: Option<&'a super::emit::Ctx<'a>>,
}

/// Builds Mermaid's layout data for the chart and lays it out.
pub(super) fn layout(chart: &State, m: &Measures) -> Option<Laid> {
    let n = chart.nodes.len();
    let mut data = LayoutData {
        direction: Some(dir_name(chart.direction).to_string()),
        elk: Some(elk_config(chart)),
        flowchart_wrapping_width: Some(120.0),
        algorithm: elk_algorithm(chart).map(str::to_string),
        ..LayoutData::default()
    };
    let grid = data.algorithm.as_deref() == Some("grid");
    if grid {
        data.grid = chart
            .config
            .raw
            .as_ref()
            .and_then(|r| r.get("grid"))
            .cloned();
    }
    let mut items = HashMap::new();
    let mut edge_items = HashMap::new();
    let mut dom_ids = HashMap::new();
    let mut node_index: HashMap<String, usize> = HashMap::new();
    let parent_id = |i: usize| -> Option<String> {
        chart.nodes[i]
            .parent
            .filter(|&p| p < n && p != i)
            .map(|p| chart.nodes[p].id.clone())
    };
    // The direction a node's shape follows: its nearest group's, else the
    // diagram's (`resolveNodeDir`). Every group has one.
    let node_dir = |i: usize| -> Direction {
        chart.nodes[i]
            .parent
            .filter(|&p| p < n)
            .map_or(chart.direction, |p| chart.nodes[p].direction)
    };
    // insertOrUpdateNode: a node keeps its place; a note group takes the
    // latest note's label.
    let push =
        |data: &mut LayoutData, node_index: &mut HashMap<String, usize>, node: mermaid::Node| {
            if let Some(&k) = node_index.get(&node.id) {
                if node.shape.as_deref() == Some("noteGroup") {
                    data.nodes[k] = node;
                }
            } else {
                node_index.insert(node.id.clone(), data.nodes.len());
                data.nodes.push(node);
            }
        };
    // The hand-drawn leaves: layout id, drawn size and drawing.
    type HdLeaves = Vec<(String, (f64, f64), HdLeaf)>;
    let hd_leaves: std::cell::RefCell<HdLeaves> = Default::default();
    let state_node = |i: usize| -> mermaid::Node {
        let node = &chart.nodes[i];
        let text = &m.text[i];
        let group = matches!(node.kind, StateKind::Composite | StateKind::Concurrent);
        let mut out = mermaid::Node {
            id: node.id.clone(),
            parent_id: parent_id(i),
            is_group: group,
            padding: Some(8.0),
            ..mermaid::Node::default()
        };
        if group {
            out.dir = Some(dir_name(node.direction).to_string());
            if node.kind == StateKind::Composite {
                out.shape = Some("roundedWithTitle".into());
                out.label = Some(node.label().to_string());
                out.label_bbox = Some(Size {
                    width: text.title.width,
                    height: text.title.height,
                });
            } else {
                out.shape = Some("divider".into());
                out.label = Some(String::new());
                out.label_bbox = Some(Size::default());
            }
            out.wrapping_width = Some(120.0);
            return out;
        }
        let (w, h) = leaf_size(chart, i, text, node_dir(i), m.settings);
        let (shape, outline) = match node.kind {
            StateKind::Start => (
                "stateStart",
                Outline::Ellipse {
                    rx: w / 2.0,
                    ry: w / 2.0,
                },
            ),
            StateKind::End => (
                "stateEnd",
                Outline::Ellipse {
                    rx: w / 2.0,
                    ry: w / 2.0,
                },
            ),
            StateKind::Fork => ("fork", Outline::Rect),
            StateKind::Join => ("join", Outline::Rect),
            StateKind::Choice => (
                "choice",
                Outline::Polygon(vec![
                    P::new(0.0, h / 2.0),
                    P::new(w / 2.0, 0.0),
                    P::new(0.0, -h / 2.0),
                    P::new(-w / 2.0, 0.0),
                ]),
            ),
            _ if !text.description.lines.is_empty() => ("rectWithTitle", Outline::Rect),
            _ => ("roundedRect", Outline::Rect),
        };
        out.shape = Some(shape.into());
        out.outline = outline;
        out.width = Some(w);
        out.height = Some(h);
        if let Some(ctx) = m.hd {
            let has_description = !text.description.lines.is_empty();
            if let Some((svg, b)) = hand_drawn::leaf_shape(ctx, node, w, h, has_description) {
                // `insertMeasuredNode`: the node group's `getBBox`, label included.
                let b = if matches!(node.kind, StateKind::Normal) {
                    let lw = (w - 16.0).max(0.0);
                    let lh = text.title.height;
                    let l = hand_drawn::label_box(-lw / 2.0, -lh / 2.0, lw, lh);
                    Some(b.map_or(l, |b| b.union(l)))
                } else {
                    b
                };
                if let Some(r) = b {
                    let (bw, bh) = (f64::from(r.w), f64::from(r.h));
                    out.width = Some(bw);
                    out.height = Some(bh);
                    if let Outline::Ellipse { .. } = out.outline {
                        out.outline = Outline::Ellipse {
                            rx: bw / 2.0,
                            ry: bw / 2.0,
                        };
                    }
                }
                hd_leaves
                    .borrow_mut()
                    .push((node.id.clone(), (w, h), HdLeaf { svg, bbox: b }));
            }
        }
        out.wrapping_width = Some(120.0);
        out
    };
    // A chart built by hand has no recorded walk: its nodes, notes and
    // transitions in order stand in for it.
    let synthesized: Vec<Step>;
    let steps = if chart.steps.is_empty() {
        synthesized = (0..n)
            .flat_map(|i| {
                std::iter::once(Step::State(i)).chain((0..chart.nodes[i].notes.len()).map(
                    move |j| Step::Note {
                        node: i,
                        note: j,
                        counter: i + j,
                    },
                ))
            })
            .chain((0..chart.transitions.len()).map(Step::Transition))
            .collect();
        &synthesized
    } else {
        &chart.steps
    };
    // ELK needs a tree of groups.
    for i in 0..n {
        let mut up = chart.nodes[i].parent;
        let mut hops = 0;
        while let Some(p) = up.filter(|&p| p < n) {
            hops += 1;
            if p == i || hops > n {
                return None;
            }
            up = chart.nodes[p].parent;
        }
    }
    for step in steps {
        match *step {
            Step::State(i) if i < n => {
                push(&mut data, &mut node_index, state_node(i));
                items.insert(chart.nodes[i].id.clone(), Item::State(i));
            }
            Step::Note {
                node: i,
                note: j,
                counter,
            } if i < n && j < chart.nodes[i].notes.len() => {
                let node = &chart.nodes[i];
                let group_id = format!("{}----parent", node.id);
                let note_id = format!("{}----note-{counter}", node.id);
                let title = &m.note_titles[i][j];
                let text = &m.notes[i][j];
                let mut note_size = (text.width + 30.0, text.height + 30.0);
                if let Some(ctx) = m.hd {
                    let (svg, b) = hand_drawn::note_shape(ctx, note_size.0, note_size.1);
                    let l = hand_drawn::label_box(
                        -text.width / 2.0,
                        -text.height / 2.0,
                        text.width,
                        text.height,
                    );
                    let b = Some(b.map_or(l, |b| b.union(l)));
                    hd_leaves.borrow_mut().push((
                        format!("{}----note-{counter}", node.id),
                        note_size,
                        HdLeaf { svg, bbox: b },
                    ));
                    if let Some(r) = b {
                        note_size = (f64::from(r.w), f64::from(r.h));
                    }
                }
                push(
                    &mut data,
                    &mut node_index,
                    mermaid::Node {
                        id: group_id.clone(),
                        is_group: true,
                        shape: Some("noteGroup".into()),
                        label: Some(node.notes[j].text.clone()),
                        padding: Some(16.0),
                        label_bbox: Some(Size {
                            width: title.width,
                            height: title.height,
                        }),
                        wrapping_width: Some(120.0),
                        ..mermaid::Node::default()
                    },
                );
                dom_ids.insert(
                    group_id.clone(),
                    format!("state-{}----parent-{counter}", node.id),
                );
                items.insert(group_id.clone(), Item::NoteGroup { node: i, note: j });
                push(
                    &mut data,
                    &mut node_index,
                    mermaid::Node {
                        id: note_id.clone(),
                        parent_id: Some(group_id.clone()),
                        shape: Some("note".into()),
                        padding: Some(15.0),
                        outline: Outline::Rect,
                        width: Some(note_size.0),
                        height: Some(note_size.1),
                        wrapping_width: Some(120.0),
                        ..mermaid::Node::default()
                    },
                );
                dom_ids.insert(
                    note_id.clone(),
                    format!("state-{}----note-{counter}", node.id),
                );
                items.insert(note_id.clone(), Item::Note { node: i, note: j });
                // The note group holds the note only, not its state.
                push(&mut data, &mut node_index, state_node(i));
                items.insert(node.id.clone(), Item::State(i));
                let (from, to) = if node.notes[j].side == NoteSide::Left {
                    (note_id.clone(), node.id.clone())
                } else {
                    (node.id.clone(), note_id.clone())
                };
                let id = format!("{from}-{to}");
                edge_items.insert(id.clone(), EdgeItem::Note { node: i, note: j });
                data.edges.push(mermaid::Edge {
                    id,
                    start: Some(from),
                    end: Some(to),
                    label: Some(String::new()),
                    arrow_type_start: Some("none".into()),
                    arrow_type_end: Some(String::new()),
                    ..mermaid::Edge::default()
                });
            }
            Step::Transition(t) => {
                let Some(tr) = chart.transitions.get(t) else {
                    continue;
                };
                if tr.from >= n || tr.to >= n {
                    continue;
                }
                let label = &m.labels[t];
                let id = format!("edge{}", tr.counter);
                edge_items.insert(id.clone(), EdgeItem::Transition(t));
                let has_label = !label.segments.is_empty();
                data.edges.push(mermaid::Edge {
                    id,
                    start: Some(chart.nodes[tr.from].id.clone()),
                    end: Some(chart.nodes[tr.to].id.clone()),
                    label: Some(tr.label.clone()),
                    width: has_label.then_some(label.width),
                    height: has_label.then_some(label.height),
                    arrow_type_start: Some("none".into()),
                    arrow_type_end: Some(
                        if m.look == "neo" {
                            "arrow_barb_neo"
                        } else {
                            "arrow_barb"
                        }
                        .into(),
                    ),
                    ..mermaid::Edge::default()
                });
            }
            _ => {}
        }
    }
    // A group's parent must exist for ELK; dangling ones are dropped.
    let ids: std::collections::HashSet<String> = data.nodes.iter().map(|n| n.id.clone()).collect();
    for node in &mut data.nodes {
        if node.parent_id.as_ref().is_some_and(|p| !ids.contains(p)) {
            node.parent_id = None;
        }
    }
    data.edges.retain(|e| {
        e.start.as_ref().is_some_and(|s| ids.contains(s))
            && e.end.as_ref().is_some_and(|s| ids.contains(s))
    });
    let leaves = data
        .nodes
        .iter()
        .filter(|n| !n.is_group)
        .map(|n| n.id.clone())
        .collect();
    let sizes = data
        .nodes
        .iter()
        .filter(|n| !n.is_group)
        .map(|n| {
            (
                n.id.clone(),
                (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0)),
            )
        })
        .collect();
    let mut sizes: HashMap<String, (f64, f64)> = sizes;
    let mut hd = HashMap::new();
    for (id, size, leaf) in hd_leaves.into_inner() {
        sizes.insert(id.clone(), size);
        hd.insert(id, leaf);
    }
    let mut routed = None;
    let grid_paint = if grid {
        let label_sizes: Vec<Option<(f64, f64)>> = data
            .edges
            .iter()
            .map(|e| match edge_items.get(&e.id) {
                Some(&EdgeItem::Transition(t)) => {
                    let l = &m.labels[t];
                    (!l.segments.is_empty()).then_some((l.width, l.height))
                }
                _ => None,
            })
            .collect();
        Some(crate::grid::lay_out(&mut data, |k| label_sizes[k]).ok()?)
    } else if layered(chart) {
        let raw = chart.config.raw.as_ref();
        // `stateRenderer-v3-unified.ts`: `state.nodeSpacing || 50`.
        let settings = crate::layered::mermaid::Settings::from_config(
            raw,
            crate::layered::mermaid::or_50(raw, "state.nodeSpacing"),
            crate::layered::mermaid::or_50(raw, "state.rankSpacing"),
        );
        data.elk = Some(crate::layered::mermaid::line_hops_config(raw));
        let routes = crate::layered::mermaid::run(&mut data, &settings).ok()?;
        // `render.ts` `paintOrder`.
        let order = crate::layered::mermaid::paint_order(&data.nodes);
        let mut nodes: Vec<Option<mermaid::Node>> = std::mem::take(&mut data.nodes)
            .into_iter()
            .map(Some)
            .collect();
        data.nodes = order.iter().filter_map(|&k| nodes[k].take()).collect();
        routed = Some(crate::layered::mermaid::routed_edges(&data, routes));
        None
    } else {
        mermaid::layout(&mut data).ok()?;
        None
    };
    Some(Laid {
        data,
        items,
        edge_items,
        leaves,
        dom_ids,
        sizes,
        grid_paint,
        routed,
        hd,
    })
}

/// The size Mermaid measures for a leaf state's shape.
fn leaf_size(
    chart: &State,
    i: usize,
    text: &NodeText,
    dir: Direction,
    settings: &LayoutSettings,
) -> (f64, f64) {
    match chart.nodes[i].kind {
        // The bounding box of the drawn end state's path.
        StateKind::End => (14.013_293_266_296_387, 14.0),
        _ => geometry::dimensions(&chart.nodes[i], text, dir, settings),
    }
}
