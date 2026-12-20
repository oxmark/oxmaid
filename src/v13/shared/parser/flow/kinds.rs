//! `shared/src/parser/flow-kinds.ts`, `flow-dialect.ts` and `flow-shapes.ts`: the token kinds
//! the flow family's lexer and parser share, the lexer's start conditions and character
//! classes, and the `@{ shape }` names.

use crate::v13::core::parser_kit::chars::char_table;

/// A token kind: v12's `flow.jison` terminals every flow dialect has, the parser kit's shared
/// kinds, and `Own(n)`, a dialect's own (flowchart's `subgraph`, its embedded blocks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum K {
    /// The parser kit's `Kind.Newline`: line breaks.
    Newline,
    /// The parser kit's `Kind.Error`: a character no rule matches.
    Error,
    /// The parser kit's `Kind.EOF`: past the last token.
    End,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    ShapeData,
    CallbackName,
    CallbackArgs,
    MdStr,
    Str,
    Style,
    Default,
    LinkStyle,
    Interpolate,
    ClassDef,
    Class,
    Href,
    Click,
    /// The header keyword (jison `GRAPH`).
    Graph,
    /// `end` (jison `end`).
    EndKw,
    LinkTarget,
    NoDir,
    Dir,
    DirectionTB,
    DirectionBT,
    DirectionRL,
    DirectionLR,
    DirectionTD,
    LinkId,
    Num,
    Brkt,
    StyleSeparator,
    Colon,
    Amp,
    Semi,
    Comma,
    Mult,
    Link,
    StartLink,
    EdgeText,
    EllipseEnd,
    Text,
    EllipseStart,
    StadiumEnd,
    StadiumStart,
    SubroutineEnd,
    SubroutineStart,
    VertexWithPropsStart,
    TagEnd,
    CylinderEnd,
    CylinderStart,
    DoubleCircleEnd,
    DoubleCircleStart,
    TrapEnd,
    InvTrapEnd,
    TrapStart,
    InvTrapStart,
    TagStart,
    Up,
    Sep,
    Down,
    NodeString,
    Minus,
    UnicodeText,
    Pipe,
    PE,
    PS,
    Sqe,
    Sqs,
    DiamondStop,
    DiamondStart,
    /// Significant blanks (jison `SPACE`).
    Space,
    /// jison's `EOF` token: the end of the text, reached in the initial state.
    Eof,
    /// The `}` closing shape data.
    ShapeDataEnd,
    /// A dialect's own kind.
    Own(u8),
}

/// `FLOW_STATE`: the start conditions of `flow.jison` the lexer needs.
pub(crate) mod state {
    pub(crate) const INITIAL: u8 = 0;
    pub(crate) const STRING: u8 = 1;
    pub(crate) const MD_STRING: u8 = 2;
    pub(crate) const ACC_TITLE: u8 = 3;
    pub(crate) const ACC_DESCR: u8 = 4;
    pub(crate) const ACC_DESCR_MULTILINE: u8 = 5;
    pub(crate) const DIR: u8 = 6;
    pub(crate) const TEXT: u8 = 7;
    pub(crate) const ELLIPSE_TEXT: u8 = 8;
    pub(crate) const TRAP_TEXT: u8 = 9;
    pub(crate) const EDGE_TEXT: u8 = 10;
    pub(crate) const THICK_EDGE_TEXT: u8 = 11;
    pub(crate) const DOTTED_EDGE_TEXT: u8 = 12;
    pub(crate) const CLICK: u8 = 13;
    pub(crate) const CALLBACKNAME: u8 = 14;
    pub(crate) const CALLBACKARGS: u8 = 15;
    pub(crate) const SHAPE_DATA: u8 = 16;
    pub(crate) const SHAPE_DATA_STR: u8 = 17;
}

/// jison's NODE_STRING (`-` and `=` are handled apart).
pub(crate) const NODE: u8 = 1;
/// Ends a run of `<text>`.
pub(crate) const TEXT_STOP: u8 = 2;
/// Ends a run of `<ellipseText>`.
pub(crate) const ELLIPSE_STOP: u8 = 4;
/// Ends a run of `<trapText>`.
pub(crate) const TRAP_STOP: u8 = 8;
/// Ends a run of `<shapeData>`.
pub(crate) const SHAPE_DATA_STOP: u8 = 16;
/// Also ends a link id's run (`bracketsEndLinkId`).
pub(crate) const LINK_ID_STOP: u8 = 32;
/// Starts a keyword rule.
pub(crate) const KEYWORD_START: u8 = 64;
/// Numbers, punctuation and the links and shapes they open.
pub(crate) const PUNCTUATION_START: u8 = 128;

const NODE_CHARS: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!\"#$%&'*+.`?\\_/";
const PUNCTUATION: &[u8] = b"0123456789#:&;,*^xo.<-=~[(|{>\\v";

/// `flowChars(labelComments, bracketsEndLinkId, keywords)` as a const table: `starts` is
/// `a@c"h_` followed by the first characters of the dialect's keywords.
pub(crate) const fn flow_chars(
    label_comments: bool,
    brackets_end_link_id: bool,
    starts: &[u8],
) -> [u8; 128] {
    char_table(&[
        (NODE, NODE_CHARS),
        (
            TEXT_STOP,
            if label_comments {
                b"[](){}|%"
            } else {
                b"[](){}|"
            },
        ),
        (ELLIPSE_STOP, b"()[]{}"),
        (
            TRAP_STOP,
            if label_comments {
                b"\\[](){}/%"
            } else {
                b"\\[](){}/"
            },
        ),
        (SHAPE_DATA_STOP, b"}^"),
        (
            LINK_ID_STOP,
            if brackets_end_link_id {
                b"[](){}|"
            } else {
                b""
            },
        ),
        (KEYWORD_START, starts),
        (PUNCTUATION_START, PUNCTUATION),
    ])
}

/// What a keyword takes besides its word (`FlowKeyword`'s tail).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tail {
    None,
    /// A header keyword: the first opens the direction state.
    Graph,
    /// `[ \t]*`.
    Blanks,
    /// `\s*`.
    Spaces,
}

/// `FLOW_DIRECTIONS`.
pub(crate) const FLOW_DIRECTIONS: [&str; 5] = ["TB", "BT", "RL", "LR", "TD"];

/// `SHAPE_GROUPS`: v12.2's `shapesDefs`, each shape's short name first, then its aliases.
pub(crate) static SHAPE_GROUPS: &[&[&str]] = &[
    &["rect", "proc", "process", "rectangle", "squareRect", "note"],
    &["rounded", "event", "roundedRect", "state"],
    &["stadium", "terminal", "pill"],
    &[
        "fr-rect",
        "subprocess",
        "subproc",
        "framed-rectangle",
        "subroutine",
    ],
    &["cyl", "db", "database", "cylinder"],
    &["circle", "circ"],
    &["diam", "decision", "diamond", "question"],
    &["hex", "hexagon", "prepare"],
    &["lean-r", "lean-right", "in-out", "lean_right"],
    &["lean-l", "lean-left", "out-in", "lean_left"],
    &["trap-b", "priority", "trapezoid-bottom", "trapezoid"],
    &[
        "trap-t",
        "manual",
        "trapezoid-top",
        "inv-trapezoid",
        "inv_trapezoid",
    ],
    &["dbl-circ", "double-circle", "doublecircle"],
    &["notch-rect", "card", "notched-rectangle"],
    &[
        "lin-rect",
        "lined-rectangle",
        "lined-process",
        "lin-proc",
        "shaded-process",
    ],
    &["sm-circ", "start", "small-circle", "stateStart"],
    &["fr-circ", "stop", "framed-circle", "stateEnd"],
    &["fork", "join", "forkJoin"],
    &["hourglass", "collate"],
    &["brace", "comment", "brace-l"],
    &["bolt", "com-link", "lightning-bolt"],
    &["doc", "document"],
    &["delay", "half-rounded-rectangle"],
    &["h-cyl", "das", "horizontal-cylinder"],
    &["lin-cyl", "disk", "lined-cylinder"],
    &["curv-trap", "curved-trapezoid", "display"],
    &[
        "div-rect",
        "div-proc",
        "divided-rectangle",
        "divided-process",
    ],
    &["tri", "extract", "triangle"],
    &["win-pane", "internal-storage", "window-pane"],
    &["f-circ", "junction", "filled-circle"],
    &["notch-pent", "loop-limit", "notched-pentagon"],
    &["flip-tri", "manual-file", "flipped-triangle"],
    &["sl-rect", "manual-input", "sloped-rectangle"],
    &["docs", "documents", "st-doc", "stacked-document"],
    &["st-rect", "procs", "processes", "stacked-rectangle"],
    &["bow-rect", "stored-data", "bow-tie-rectangle"],
    &["cross-circ", "summary", "crossed-circle"],
    &["tag-doc", "tagged-document"],
    &["tag-rect", "tagged-rectangle", "tag-proc", "tagged-process"],
    &["flag", "paper-tape"],
    &["odd", "rect_left_inv_arrow"],
    &["lin-doc", "lined-document"],
    &["datastore", "data-store"],
    &["folder", "directory"],
];

/// Undocumented shapes v12 accepts by name.
static UNDOCUMENTED: &[&str] = &[
    "bucket",
    "console",
    "browser",
    "person",
    "bang",
    "cloud",
    "text",
    "brace-r",
    "braces",
    "choice",
    "composite",
    "rectWithTitle",
    "labelRect",
    "block_arrow",
    "collapsedGroup",
    "iconSquare",
    "iconCircle",
    "icon",
    "iconRounded",
    "imageSquare",
    "anchor",
    "kanbanItem",
    "mindmapCircle",
    "defaultMindmapNode",
    "classBox",
    "erBox",
    "requirementBox",
    "usecaseActor",
    "usecaseActorHollow",
    "usecaseActorAwesome",
    "usecaseActorIcon",
    "usecaseBusiness",
    "usecaseEllipse",
    "usecaseJsonTable",
    "bpmn-start",
    "bpmn-intermediate",
    "bpmn-boundary",
    "bpmn-end",
    "bpmn-gateway",
    "bpmn-activity",
    "bpmn-data",
    "bpmn-data-store",
    "bpmn-annotation",
];

/// `isValidShape`: whether `@{ shape: name }` names a shape v12 accepts.
pub(crate) fn is_valid_shape(name: &str) -> bool {
    SHAPE_GROUPS.iter().any(|g| g.contains(&name)) || UNDOCUMENTED.contains(&name)
}

/// The first name of the group `name` belongs to (the name drawn), if any.
pub(crate) fn shape_group_head(name: &str) -> Option<&'static str> {
    SHAPE_GROUPS
        .iter()
        .find(|g| g.contains(&name))
        .map(|g| g[0])
}
