use std::fmt::Write;

use super::{Agentflow, NodeKind};
use crate::config::Value;
use crate::elk::js;
use crate::flowchart::{self, EdgeEnd, Flowchart, Node, NodeShape};
use crate::svg::{css_color, esc, safe_css_value};
use crate::RenderOptions;

const PALETTE: [(&str, &str); 12] = [
    ("#E879F9", "#FDF4FF"),
    ("#2DD4BF", "#F0FDFA"),
    ("#FB923C", "#FFF7ED"),
    ("#22D3EE", "#ECFEFF"),
    ("#4ADE80", "#F0FDF4"),
    ("#A78BFA", "#F5F3FF"),
    ("#F87171", "#FEF2F2"),
    ("#FACC15", "#FEFCE8"),
    ("#818CF8", "#EEF2FF"),
    ("#A3E635", "#F7FEE7"),
    ("#38BDF8", "#F0F9FF"),
    ("#FB7185", "#FFF1F2"),
];

const KINDS: [NodeKind; 7] = [
    NodeKind::Tool,
    NodeKind::Task,
    NodeKind::Decision,
    NodeKind::Input,
    NodeKind::Refdoc,
    NodeKind::Connector,
    NodeKind::Action,
];

pub(crate) fn render(agent: &Agentflow, options: &RenderOptions) -> String {
    let graph = visible_graph(agent);
    let svg = flowchart::render(&graph, options);
    let end = svg.find('>').unwrap_or_default();
    let mut head = svg[..end]
        .replace("class=\"flowchart\"", "class=\"agentflow\"")
        .replace("class=\"oxmaid flowchart\"", "class=\"agentflow\"")
        .replace(
            "aria-roledescription=\"flowchart-v2\"",
            "aria-roledescription=\"agentflow\"",
        )
        .replace(
            "aria-roledescription=\"flowchart\"",
            "aria-roledescription=\"agentflow\"",
        );
    if graph
        .config
        .lookup("agentflow", "useMaxWidth")
        .and_then(Value::as_bool)
        == Some(false)
    {
        if let Some((_, view)) = head.split_once("viewBox=\"") {
            if let Some((view, _)) = view.split_once('"') {
                if let Some(width) = view.split_whitespace().nth(2) {
                    let width = width.to_string();
                    head = head.replacen("width=\"100%\"", &format!("width=\"{width}\""), 1);
                    if let Some((_, style)) = head.split_once(" style=\"max-width: ") {
                        if let Some((style, _)) = style.split_once('"') {
                            head = head.replacen(&format!(" style=\"max-width: {style}\""), "", 1);
                        }
                    }
                }
            }
        }
    }
    let mut body = decorate(&svg[end..], &graph, options);
    if let Some(at) = body.find("</style>") {
        let css = stylesheet(&graph, options);
        body.insert_str(at, &css);
    }
    head.push_str(&body);
    head
}

fn visible_graph(agent: &Agentflow) -> Flowchart {
    let mut graph = agent.graph.clone();
    let original = &agent.graph;
    let collapsed: Vec<bool> = original
        .subgraphs
        .iter()
        .map(|s| {
            agent
                .metadata
                .get(&s.id)
                .and_then(|m| m.get("view"))
                .and_then(Value::as_str)
                == Some("collapsed")
        })
        .collect();
    let top_collapsed = |mut parent: Option<usize>| {
        let mut visible = None;
        while let Some(i) = parent {
            if collapsed[i] {
                visible = Some(i);
            }
            parent = original.subgraphs[i].parent;
        }
        visible
    };

    graph.nodes.clear();
    graph.subgraphs.clear();
    let mut flow_ends = vec![None; original.subgraphs.len()];
    let mut node_ends = Vec::with_capacity(original.nodes.len());
    let order = declaration_order(original);
    for (i, group) in original.subgraphs.iter().enumerate() {
        if top_collapsed(group.parent).is_some() {
            continue;
        }
        let class = format!("af-flow-{}", 7 + order[i] % 5);
        if collapsed[i] {
            flow_ends[i] = Some(EdgeEnd::Node(graph.nodes.len()));
            let mut classes = vec![class, "af-collapsed".to_string()];
            classes.extend(group.classes.iter().cloned());
            graph.nodes.push(Node {
                id: group.id.clone(),
                label: group.title.clone(),
                label_type: group.label_type,
                shape: NodeShape::Rounded,
                classes,
                styles: group.styles.clone(),
                subgraph: group.parent,
                ..Node::default()
            });
        } else {
            flow_ends[i] = Some(EdgeEnd::Subgraph(graph.subgraphs.len()));
            let mut group = group.clone();
            group.classes.insert(0, class);
            group.classes.push("flow-cluster".to_string());
            graph.subgraphs.push(group);
        }
    }
    for (i, group) in original.subgraphs.iter().enumerate() {
        if let Some(ancestor) = top_collapsed(group.parent) {
            flow_ends[i] = flow_ends[ancestor];
        }
    }
    for node in &original.nodes {
        if let Some(ancestor) = top_collapsed(node.subgraph) {
            node_ends.push(flow_ends[ancestor].unwrap());
        } else {
            let mut node = node.clone();
            if let Some(kind) = agent.kinds.get(&node.id) {
                node.classes.insert(0, format!("af-kind-{}", kind.name()));
            }
            node_ends.push(EdgeEnd::Node(graph.nodes.len()));
            graph.nodes.push(node);
        }
    }
    let parent = |old: Option<usize>| match old.and_then(|i| flow_ends[i]) {
        Some(EdgeEnd::Subgraph(i)) => Some(i),
        _ => None,
    };
    for node in &mut graph.nodes {
        node.subgraph = parent(node.subgraph);
    }
    for group in &mut graph.subgraphs {
        group.parent = parent(group.parent);
    }
    let endpoint = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => node_ends[i],
        EdgeEnd::Subgraph(i) => flow_ends[i].unwrap(),
    };
    let elk = graph.config.layout.as_deref().unwrap_or("elk") == "elk";
    graph.edges.retain_mut(|edge| {
        let original_loop = edge.from == edge.to;
        edge.from = endpoint(edge.from);
        edge.to = endpoint(edge.to);
        if elk {
            edge.length = 1;
        }
        original_loop || edge.from != edge.to
    });
    graph
}

fn declaration_order(graph: &Flowchart) -> Vec<usize> {
    let mut children = vec![Vec::new(); graph.subgraphs.len() + 1];
    let root = graph.subgraphs.len();
    for (i, subgraph) in graph.subgraphs.iter().enumerate() {
        children[subgraph.parent.unwrap_or(root)].push(i);
    }
    let mut stack: Vec<_> = children[root].iter().rev().copied().collect();
    let mut order = vec![0; root];
    let mut ordinal = 0;
    while let Some(i) = stack.pop() {
        order[i] = ordinal;
        ordinal += 1;
        stack.extend(children[i].iter().rev().copied());
    }
    order
}

fn stylesheet(graph: &Flowchart, options: &RenderOptions) -> String {
    let id = esc(&options.id_prefix);
    let theme = graph.config.theme.as_deref().unwrap_or("redux-color");
    let (fill, border, text, line, cluster, cluster_border) = match theme {
        "dark" => ("#1f2020", "#ccc", "#ccc", "#d3d3d3", "#272b2b", "#eee"),
        "forest" => ("#cde498", "#13540c", "#333", "#333", "#cdffb2", "#6eaa49"),
        "neutral" => ("#eee", "#999", "#333", "#666", "#fff", "#bbb"),
        "default" | "base" => ("#ECECFF", "#9370DB", "#333", "#333", "#ffffde", "#aaaa33"),
        "redux-dark" | "redux-dark-color" => (
            "#191919", "#adabbe", "#f5f3ff", "#ebe9fd", "#191919", "#6f6c83",
        ),
        _ => ("#fff", "#28253D", "#28253D", "#000", "#F9F9FB", "#BDBCCC"),
    };
    let prop = |names: &[&str], fallback: &str| {
        names
            .iter()
            .find_map(|name| {
                let value = graph
                    .config
                    .lookup("agentflow", "themeVariables")?
                    .get(name)?
                    .as_str()?;
                safe_css_value(value).map(css_color)
            })
            .unwrap_or_else(|| fallback.to_string())
    };
    let fill = prop(&["mainBkg", "primaryColor"], fill);
    let border = prop(&["nodeBorder", "primaryBorderColor"], border);
    let text = prop(&["nodeTextColor", "primaryTextColor", "textColor"], text);
    let line = prop(&["lineColor"], line);
    let cluster = prop(&["clusterBkg", "tertiaryColor"], cluster);
    let cluster_border = prop(&["clusterBorder", "tertiaryBorderColor"], cluster_border);
    let mut css = format!(
        "#{id} .node[class*=\"af-\"] :is(rect,path,polygon){{fill:{fill};stroke:{border}}}#{id} .cluster.flow-cluster[data-look][data-color-id] > rect{{fill:{cluster};stroke:{cluster_border};filter:none;stroke-width:.75px}}#{id} .label span,#{id} .label text,#{id} .agentflowTitleText{{color:{text};fill:{text}}}#{id} .flowchart-link{{stroke:{line}}}#{id} .marker{{fill:{line};stroke:{line}}}"
    );
    if matches!(theme, "redux-color" | "redux-dark-color") {
        for (slot, (light_border, light_fill)) in PALETTE.iter().enumerate() {
            let fill = if theme == "redux-dark-color" {
                fill.as_str()
            } else {
                light_fill
            };
            let class = KINDS.get(slot).map_or_else(
                || format!("af-flow-{slot}"),
                |kind| format!("af-kind-{}", kind.name()),
            );
            let _ = write!(css, "#{id} .{class}:is(.node,.cluster)[class][data-look] :is(rect,path,polygon){{stroke:{light_border};fill:{fill}}}");
        }
    }
    let _ = write!(css, "#{id} .node[data-look] .collapsed-indicator{{fill:currentColor;stroke:none;opacity:.55}}#{id} .node[data-look] .collapsed-separator,#{id} .node[data-look] .af-document-line{{stroke-width:.75px;fill:none}}");
    css
}

fn decorate(body: &str, graph: &Flowchart, options: &RenderOptions) -> String {
    let id = esc(&options.id_prefix);
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = group_start(rest) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(tag_end) = rest.find('>') else { break };
        let tag = &rest[..tag_end];
        let tail = &rest[tag_end + 1..];
        let mut tag = tag.replace(
            &format!("id=\"{id}-flowchart-"),
            &format!("id=\"{id}-agentflow-"),
        );
        let collapsed = tag.contains(" af-collapsed");
        let cluster = tag.contains(" flow-cluster");
        let refdoc = tag.contains(" af-kind-refdoc");
        if collapsed || cluster {
            if let Some(slot) = tag
                .split(" af-flow-")
                .nth(1)
                .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
                .map(str::to_string)
            {
                if let Some((_, attr)) = tag.split_once(" data-color-id=\"color-") {
                    if let Some((old, _)) = attr.split_once('"') {
                        tag = tag.replacen(&format!(" data-color-id=\"color-{old}\""), "", 1);
                    }
                }
                let _ = write!(tag, " data-color-id=\"color-{slot}\"");
            }
        }
        if collapsed {
            if let Some(at) = tag.find(&format!("id=\"{id}-agentflow-")) {
                if let Some((old, _)) = tag[at + 4..].split_once('"') {
                    if let Some(name) = old
                        .strip_prefix(&format!("{id}-agentflow-"))
                        .and_then(|name| name.strip_suffix("-0"))
                    {
                        tag = tag.replacen(
                            &format!("id=\"{old}\""),
                            &format!("id=\"{id}-{name}\""),
                            1,
                        );
                    }
                }
            }
        }
        tag.push('>');
        out.push_str(&tag);
        if let Some(after) = tail.strip_prefix("<rect ") {
            if let Some(rect_end) = after.find("</rect>") {
                let rect = &after[..rect_end];
                if cluster {
                    let _ = write!(out, "<rect rx=\"10\" ry=\"10\" {rect}</rect>");
                    rest = &after[rect_end + "</rect>".len()..];
                    continue;
                } else if collapsed || refdoc {
                    out.push_str(&outline(rect, refdoc));
                    rest = &after[rect_end + "</rect>".len()..];
                    continue;
                }
            }
        }
        rest = tail;
    }
    out.push_str(rest);
    let mut out = out
        .replace(" .flowchartTitleText", " .agentflowTitleText")
        .replace(
            "class=\"flowchartTitleText\"",
            "class=\"agentflowTitleText\"",
        )
        .replace(
            &format!("id=\"{id}_flowchart-v2-"),
            &format!("id=\"{id}_agentflow-"),
        )
        .replace(
            &format!("url(#{id}_flowchart-v2-"),
            &format!("url(#{id}_agentflow-"),
        );
    if let Some(margin) = graph
        .config
        .lookup("agentflow", "titleTopMargin")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 25.0)
    {
        out = out.replace(
            "y=\"-25\" class=\"agentflowTitleText\"",
            &format!("y=\"{}\" class=\"agentflowTitleText\"", js(-margin)),
        );
    }
    out
}

fn group_start(svg: &str) -> Option<usize> {
    let prefix = "<g class=\"";
    svg.match_indices(prefix).find_map(|(at, _)| {
        let tail = &svg[at + prefix.len()..];
        (tail.starts_with("node ") || tail.starts_with("cluster ")).then_some(at)
    })
}

fn outline(rect: &str, refdoc: bool) -> String {
    let attr = |key: &str| {
        rect.split_once(&format!(" {key}=\""))
            .and_then(|(_, s)| s.split_once('"').map(|(value, _)| value))
    };
    let n = |key: &str| attr(key).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
    let (right, bottom) = (x + w, y + h);
    if refdoc && w > 0.0 {
        let left_line = js(x + 7.0);
        return format!(
            "<path class=\"basic label-container outer-path\" style=\"{}\" d=\"M{} {}H{}V{}C{} {} {} {} {} {}V{}Z\"></path><path class=\"af-document-line\" d=\"M{left_line} {}V{}\"></path>",
            attr("style").unwrap_or_default(), js(x), js(y), js(right), js(bottom - 4.0),
            js(right - w * 0.4), js(bottom - 20.0), js(x + w * 0.4), js(bottom + 12.0), js(x), js(bottom - 4.0),
            js(y), js(y), js(bottom - 3.0)
        );
    }
    let rect = rect
        .replacen("label-container", "label-container flow-collapsed", 1)
        .replacen("rx=\"12\" ry=\"12\"", "rx=\"10\" ry=\"10\"", 1);
    let sep = js(right - 17.0);
    format!("<rect {rect}</rect><path class=\"collapsed-separator\" d=\"M{sep} {}V{}\"></path><path class=\"collapsed-indicator\" d=\"M{} -5l5 5-5 5Z\"></path>", js(y + 4.0), js(bottom - 4.0), js(right - 11.0))
}
