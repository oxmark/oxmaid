//! Flowcharts (`flowchart` and `graph` headers).
//!
//! The syntax follows Mermaid 12.3 (`flow.jison` and `flowDb.ts`).

use std::fmt::Write;

use crate::svg::{esc, safe_css_value};

mod elk_layout;
pub(crate) mod hand_drawn;
mod lanes;
pub(crate) mod neo;
mod neo_shapes;
mod parser;
pub(crate) mod path_length;
mod render;
mod styles;
mod swimlane;
mod swimlane_legacy;

pub(crate) use parser::format_url;
pub use parser::parse;
pub(crate) use parser::{parse_agentflow, parse_limited};

/// Renders with the `neo` look (Mermaid 12's default), or the old look when
/// the diagram sets `look: classic`.
pub(crate) fn render(fc: &Flowchart, o: &crate::RenderOptions) -> String {
    if fc.config.layout.as_deref() == Some("swimlane") {
        swimlane::render(fc, o)
    } else if fc.config.look.as_deref() == Some("classic") {
        render::render(fc, o)
    } else {
        neo::render(fc, o)
    }
}

pub(crate) fn write_link_open(out: &mut String, node: &Node) -> bool {
    let Some(url) = node.link.as_deref().and_then(parser::format_url) else {
        return false;
    };
    let _ = write!(out, r#"<a href="{}""#, esc(&url));
    if let Some(target) = &node.link_target {
        let _ = write!(out, r#" target="{}""#, esc(target));
    }
    out.push('>');
    true
}

/// The declarations of `linkStyle default` then the link's own `linkStyle`,
/// as written, without the ones that could inject markup or scripts.
pub(crate) fn link_style_text<'a>(chart: &'a Flowchart, edge: &'a Edge) -> Vec<&'a str> {
    chart
        .default_link_style_text
        .iter()
        .chain(&edge.style_text)
        .map(String::as_str)
        .filter(|decl| match decl.split_once(':') {
            Some((key, value)) => {
                let key = key.trim();
                !key.is_empty()
                    && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    && safe_css_value(value).is_some()
            }
            None => decl.chars().all(|c| c.is_ascii_alphanumeric() || c == ' '),
        })
        .collect()
}

/// Mermaid's `style` attribute of a link path (after its dash array, in
/// the `neo` look): `a;b;` + `;` + `;a;b`.
fn link_path_style(chart: &Flowchart, edge: &Edge) -> String {
    let decls = link_style_text(chart, edge);
    let styles: String = decls.iter().map(|d| format!("{d};")).collect();
    let from_classes = edge_class_styles(chart, edge).join(";");
    let mut out = if from_classes.is_empty() {
        styles
    } else {
        format!("{from_classes};{styles};")
    };
    out.push(';');
    for d in &decls {
        out.push(';');
        out.push_str(d);
    }
    out
}

pub(crate) fn write_link_styles(out: &mut String, chart: &Flowchart, edge: &Edge) {
    for (key, value) in chart.default_link_styles.iter().chain(&edge.styles) {
        if key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            if let Some(value) = safe_css_value(value) {
                let _ = write!(out, "{key}:{value};");
            }
        }
    }
}

/// Completes the SVG opening tag and writes its accessible name and description.
pub(crate) fn finish_svg_header(out: &mut String, fc: &Flowchart, id: &str) {
    let title = fc.acc_title.as_deref().filter(|t| !t.is_empty());
    let desc = fc.acc_descr.as_deref().filter(|t| !t.is_empty());
    // `addSVGa11yTitleDescription` sets the description first.
    if desc.is_some() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if title.is_some() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if let Some(t) = title {
        let _ = write!(out, r#"<title id="chart-title-{id}">{}</title>"#, esc(t));
    }
    if let Some(d) = desc {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(d));
    }
}

/// Main flow direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    #[default]
    TopBottom,
    BottomTop,
    LeftRight,
    RightLeft,
}

impl Direction {
    /// Parses `TB`, `TD`, `BT`, `LR`, `RL` and Mermaid's `v ^ > <` aliases.
    pub fn from_keyword(s: &str) -> Option<Self> {
        match s {
            "TB" | "TD" | "v" => Some(Self::TopBottom),
            "BT" | "^" => Some(Self::BottomTop),
            "LR" | ">" => Some(Self::LeftRight),
            "RL" | "<" => Some(Self::RightLeft),
            _ => None,
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::LeftRight | Self::RightLeft)
    }
}

macro_rules! shapes {
    ($($(#[$doc:meta])* $variant:ident = $name:literal $(| $alias:literal)*;)*) => {
        /// Node shape. Each variant documents its Mermaid syntax; the string
        /// is the canonical `@{ shape: ... }` name.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum NodeShape {
            #[default]
            $($(#[$doc])* $variant,)*
        }

        impl NodeShape {
            /// Canonical short name, as used by `@{ shape: ... }`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            /// Looks up a shape by short name or alias (`@{ shape: ... }`).
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name $(| $alias)* => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

shapes! {
    /// `A[text]`, `rect`
    Rect = "rect" | "proc" | "process" | "rectangle" | "square";
    /// `A(text)`, `rounded`
    Rounded = "rounded" | "event" | "round";
    /// `A([text])`
    Stadium = "stadium" | "terminal" | "pill";
    /// `A[[text]]`
    Subroutine = "fr-rect" | "subprocess" | "subproc" | "framed-rectangle" | "subroutine";
    /// `A[(text)]`
    Cylinder = "cyl" | "db" | "database" | "cylinder";
    /// `A((text))`
    Circle = "circle" | "circ";
    /// `A(((text)))`
    DoubleCircle = "dbl-circ" | "double-circle" | "doublecircle";
    /// `A(-text-)`
    Ellipse = "ellipse";
    /// `A{text}`
    Diamond = "diam" | "decision" | "diamond" | "question";
    /// `A{{text}}`
    Hexagon = "hex" | "hexagon" | "prepare";
    /// `A>text]`
    Odd = "odd";
    /// `A[/text/]`
    LeanRight = "lean-r" | "lean-right" | "in-out" | "lean_right";
    /// `A[\text\]`
    LeanLeft = "lean-l" | "lean-left" | "out-in" | "lean_left";
    /// `A[/text\]`
    TrapezoidBottom = "trap-b" | "priority" | "trapezoid-bottom" | "trapezoid";
    /// `A[\text/]`
    TrapezoidTop = "trap-t" | "manual" | "trapezoid-top" | "inv-trapezoid" | "inv_trapezoid";
    DataStore = "datastore" | "data-store";
    Folder = "folder" | "directory";
    Bucket = "bucket";
    Console = "console";
    Browser = "browser";
    Person = "person";
    Bang = "bang";
    Cloud = "cloud";
    Text = "text";
    NotchedRect = "notch-rect" | "card" | "notched-rectangle";
    LinedRect = "lin-rect" | "lined-rectangle" | "lined-process" | "lin-proc" | "shaded-process";
    SmallCircle = "sm-circ" | "start" | "small-circle";
    FramedCircle = "fr-circ" | "stop" | "framed-circle";
    Fork = "fork" | "join";
    Hourglass = "hourglass" | "collate";
    Brace = "brace" | "comment" | "brace-l";
    BraceRight = "brace-r";
    Braces = "braces";
    Bolt = "bolt" | "com-link" | "lightning-bolt";
    Document = "doc" | "document";
    Delay = "delay" | "half-rounded-rectangle";
    HorizontalCylinder = "h-cyl" | "das" | "horizontal-cylinder";
    LinedCylinder = "lin-cyl" | "disk" | "lined-cylinder";
    CurvedTrapezoid = "curv-trap" | "curved-trapezoid" | "display";
    DividedRect = "div-rect" | "div-proc" | "divided-rectangle" | "divided-process";
    Triangle = "tri" | "extract" | "triangle";
    WindowPane = "win-pane" | "internal-storage" | "window-pane";
    FilledCircle = "f-circ" | "junction" | "filled-circle";
    NotchedPentagon = "notch-pent" | "loop-limit" | "notched-pentagon";
    FlippedTriangle = "flip-tri" | "manual-file" | "flipped-triangle";
    SlopedRect = "sl-rect" | "manual-input" | "sloped-rectangle";
    Documents = "docs" | "documents" | "st-doc" | "stacked-document";
    StackedRect = "st-rect" | "procs" | "processes" | "stacked-rectangle";
    BowTieRect = "bow-rect" | "stored-data" | "bow-tie-rectangle";
    CrossedCircle = "cross-circ" | "summary" | "crossed-circle";
    TaggedDocument = "tag-doc" | "tagged-document";
    TaggedRect = "tag-rect" | "tagged-rectangle" | "tag-proc" | "tagged-process";
    Flag = "flag" | "paper-tape";
    LinedDocument = "lin-doc" | "lined-document";
    /// A state-diagram choice diamond, drawn without its label.
    Choice = "choice";
    /// A sticky note.
    Note = "note";
    /// A small point that links attach to.
    Anchor = "anchor";
}

/// How a label's text is interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LabelType {
    /// Plain text; `<br>` and a literal `\n` break lines, inline HTML is kept.
    #[default]
    Text,
    /// A `"quoted string"`.
    String,
    /// A ``"`markdown string`"``: `**bold**`, `*italic*`, automatic wrapping.
    Markdown,
}

/// A CSS-like property such as `fill:#f9f`.
pub type StyleProp = (String, String);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub id: String,
    /// Label text; lines are separated by `\n`.
    pub label: String,
    pub label_type: LabelType,
    pub shape: NodeShape,
    /// Classes from `:::name` and `class` statements.
    pub classes: Vec<String>,
    /// Properties from `style` statements.
    pub styles: Vec<StyleProp>,
    /// The declarations of `style` statements, as written.
    pub style_text: Vec<String>,
    /// Innermost subgraph containing the node (index in [`Flowchart::subgraphs`]).
    pub subgraph: Option<usize>,
    /// Target of a `click` link.
    pub link: Option<String>,
    pub link_target: Option<String>,
    pub tooltip: Option<String>,
    /// Mermaid's vertex counter when the node was created, used in SVG ids
    /// (`flowchart-A-0`).
    pub dom_index: usize,
    /// The layout keys of the node's `@{ ... }` data (`row`, `column`,
    /// `horizontalAlign`, `verticalAlign`), as a map; `None` without any.
    pub layout_metadata: Option<crate::config::Value>,
    /// `@{ icon: ... }`: an icon drawn with the label.
    pub icon: Option<String>,
    /// `@{ form: ... }` of an icon (`square`, `circle`, `rounded`).
    pub form: Option<String>,
    /// `@{ pos: t }`: the label above the icon.
    pub pos: Option<String>,
    /// `@{ w: ..., h: ... }`: the asset size.
    pub asset_width: Option<f64>,
    pub asset_height: Option<f64>,
}

/// Line style of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Stroke {
    /// `-->`, `---`
    #[default]
    Normal,
    /// `-.->`, `-.-`
    Dotted,
    /// `==>`, `===`
    Thick,
    /// `~~~`
    Invisible,
}

/// Marker at one end of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Arrow {
    #[default]
    None,
    /// `>`
    Point,
    /// `o`
    Circle,
    /// `x`
    Cross,
}

/// One end of a link: a node, or a whole subgraph (`A --> sub1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeEnd {
    /// Index in [`Flowchart::nodes`].
    Node(usize),
    /// Index in [`Flowchart::subgraphs`].
    Subgraph(usize),
}

impl Default for EdgeEnd {
    fn default() -> Self {
        Self::Node(0)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Edge {
    /// User id (`A e1@--> B`) or a generated `L_A_B_0`.
    pub id: String,
    /// Classes from `class e1 name`.
    pub classes: Vec<String>,
    pub from: EdgeEnd,
    pub to: EdgeEnd,
    pub label: Option<String>,
    pub label_type: LabelType,
    pub stroke: Stroke,
    /// Marker at the source end (`<-->`, `o--o`, `x--x`).
    pub start: Arrow,
    /// Marker at the target end.
    pub end: Arrow,
    /// Minimum length in ranks (`-->` is 1, `--->` is 2, ... at most 10).
    pub length: usize,
    /// Properties from `linkStyle`.
    pub styles: Vec<StyleProp>,
    /// The same `linkStyle` declarations as written (`color:red`, ` stroke: red`),
    /// which Mermaid copies into the path's `style` attribute.
    pub style_text: Vec<String>,
    /// Curve from `linkStyle ... interpolate` or `@{ curve: ... }`.
    pub curve: Option<String>,
    /// `@{ animate: true }`.
    pub animate: bool,
    /// `@{ animation: fast | slow }`.
    pub animation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Subgraph {
    pub id: String,
    pub title: String,
    pub label_type: LabelType,
    pub parent: Option<usize>,
    /// `direction` statement inside the subgraph.
    pub direction: Option<Direction>,
    pub classes: Vec<String>,
    pub styles: Vec<StyleProp>,
    /// `id@{ algorithm: ... }`: the ELK algorithm laying out the subgraph.
    pub algorithm: Option<String>,
    /// `id@{ view: collapsed }`: drawn as one compact node.
    pub collapsed: bool,
    /// The layout keys of the subgraph's `id@{ ... }` data (`row`, `column`,
    /// `horizontalAlign`, `verticalAlign`), as a map; `None` without any.
    pub layout_metadata: Option<crate::config::Value>,
}

/// A `classDef` statement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassDef {
    pub name: String,
    pub styles: Vec<StyleProp>,
    /// The declarations as written, trimmed (`stroke-dasharray: 5 5`).
    pub style_text: Vec<String>,
}

impl ClassDef {
    /// Mermaid's `textStyles`: the declarations mentioning `color`, with
    /// their first `fill` renamed `bgFill`.
    fn text_styles(&self) -> impl Iterator<Item = String> + '_ {
        self.style_text
            .iter()
            .filter(|d| d.contains("color"))
            .map(|d| d.replacen("fill", "bgFill", 1))
    }
}

/// `getCompiledStyles` of an edge: the declarations of its classes, then
/// their text styles, class by class.
pub(crate) fn edge_class_styles(chart: &Flowchart, edge: &Edge) -> Vec<String> {
    let mut out = Vec::new();
    for class in &edge.classes {
        if let Some(def) = chart.class_defs.iter().find(|c| &c.name == class) {
            out.extend(def.style_text.iter().cloned());
            out.extend(def.text_styles());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Flowchart {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Subgraph>,
    pub class_defs: Vec<ClassDef>,
    /// `title` from the front matter.
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `linkStyle default ...`.
    pub default_link_styles: Vec<StyleProp>,
    /// `linkStyle default ...` declarations as written.
    pub default_link_style_text: Vec<String>,
    /// `linkStyle default interpolate ...`.
    pub default_curve: Option<String>,
    /// Theme, look and layout from the front matter or an `init` directive.
    pub config: crate::config::DiagramConfig,
}

impl Flowchart {
    /// Members of each subgraph and its descendants, in node definition order.
    fn subgraph_members(&self) -> Vec<Vec<usize>> {
        crate::elk::cluster_members(
            self.subgraphs.len(),
            self.nodes.iter().map(|node| node.subgraph),
            |s| self.subgraphs[s].parent,
        )
    }

    /// Finds a node by its id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Finds a node index by its id.
    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// Id of an edge end (node or subgraph id).
    pub fn end_id(&self, end: EdgeEnd) -> &str {
        match end {
            EdgeEnd::Node(i) => &self.nodes[i].id,
            EdgeEnd::Subgraph(i) => &self.subgraphs[i].id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subgraph_members_follow_parent_order_without_duplicates() {
        let chart = Flowchart {
            subgraphs: [Some(1), Some(0), None]
                .into_iter()
                .map(|parent| Subgraph {
                    parent,
                    ..Subgraph::default()
                })
                .collect(),
            nodes: [Some(0), Some(1), Some(2), None]
                .into_iter()
                .map(|subgraph| Node {
                    subgraph,
                    ..Node::default()
                })
                .collect(),
            ..Flowchart::default()
        };
        let ancestors = crate::elk::cluster_ancestors(chart.subgraphs.len(), Some(0), |s| {
            chart.subgraphs[s].parent
        });
        assert_eq!(ancestors.count(), 3);
        assert_eq!(chart.subgraph_members(), [vec![0, 1], vec![0, 1], vec![2]]);
    }
}
