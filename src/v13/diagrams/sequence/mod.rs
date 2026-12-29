//! Sequence diagrams.
//!
//! Ports `@mermaid-js/diagram-sequence` : `src/model.ts`, `src/plugin.ts` and
//! `src/theme/table.ts` here, the parser (`src/parser/*.ts`) in [`view`], [`lexer`],
//! [`parser`] and [`normalise`], the layout (`src/layout/*.ts`) in [`layout`], the render
//! (`src/render/*.ts`) in [`render`], [`symbols`] and [`arrows`]. The text output is in
//! [`ascii`](mod@ascii). The language facet and the editor support are not ported.

mod arrows;
mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod normalise;
mod parser;
mod render;
mod symbols;
mod view;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The sequence theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::SEQUENCE_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::SEQUENCE_SECTION,
    defaults: Some(generated::sequence_config_defaults),
    layout: generated::SEQUENCE_LAYOUT,
};

/// `ParticipantKind`: v12's participant types (`PARTICIPANT_KINDS`), in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParticipantKind {
    Participant,
    Actor,
    Boundary,
    Control,
    Entity,
    Database,
    Collections,
    Queue,
}

impl ParticipantKind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "participant" => Self::Participant,
            "actor" => Self::Actor,
            "boundary" => Self::Boundary,
            "control" => Self::Control,
            "entity" => Self::Entity,
            "database" => Self::Database,
            "collections" => Self::Collections,
            "queue" => Self::Queue,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Participant => "participant",
            Self::Actor => "actor",
            Self::Boundary => "boundary",
            Self::Control => "control",
            Self::Entity => "entity",
            Self::Database => "database",
            Self::Collections => "collections",
            Self::Queue => "queue",
        }
    }
}

/// `SequenceParticipant`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Participant {
    pub id: String,
    /// `p:<id>`.
    pub ast: String,
    /// The alias when one was given, else the id.
    pub label: String,
    pub kind: ParticipantKind,
    /// `wrap:`/`nowrap:` as written; `None` follows `sequence.wrap`.
    pub wrap: Option<bool>,
    /// Index into [`SequenceModel::boxes`].
    pub boxed: Option<usize>,
    /// AST id of the message that creates it.
    pub created_by: Option<String>,
    /// AST id of the message that destroys it.
    pub destroyed_by: Option<String>,
}

/// `SequenceBox`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SeqBox {
    /// `box:<ordinal>`.
    pub ast: String,
    pub label: String,
    /// The colour as written; `None` is transparent.
    pub color: Option<String>,
    pub wrap: Option<bool>,
    /// Member ids in declaration order.
    pub participants: Vec<String>,
}

/// `ArrowKind`: v12's message line types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrow {
    Solid,
    Dotted,
    SolidCross,
    DottedCross,
    SolidOpen,
    DottedOpen,
    SolidPoint,
    DottedPoint,
    BidirectionalSolid,
    BidirectionalDotted,
    SolidTop,
    SolidBottom,
    StickTop,
    StickBottom,
    SolidArrowTopReverse,
    SolidArrowBottomReverse,
    StickArrowTopReverse,
    StickArrowBottomReverse,
    SolidTopDotted,
    SolidBottomDotted,
    StickTopDotted,
    StickBottomDotted,
    SolidArrowTopReverseDotted,
    SolidArrowBottomReverseDotted,
    StickArrowTopReverseDotted,
    StickArrowBottomReverseDotted,
}

/// `ArrowHead`: a head v12 drew with a marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Head {
    Arrow,
    Open,
    Cross,
    SolidTop,
    SolidBottom,
    StickTop,
    StickBottom,
}

impl Arrow {
    /// `ARROW_HEADS`: the start and end heads.
    pub(crate) fn heads(self) -> (Option<Head>, Option<Head>) {
        use Arrow::*;
        match self {
            Solid | Dotted => (None, Some(Head::Arrow)),
            SolidCross | DottedCross => (None, Some(Head::Cross)),
            SolidOpen | DottedOpen => (None, None),
            SolidPoint | DottedPoint => (None, Some(Head::Open)),
            BidirectionalSolid | BidirectionalDotted => (Some(Head::Arrow), Some(Head::Arrow)),
            SolidTop | SolidTopDotted => (None, Some(Head::SolidTop)),
            SolidBottom | SolidBottomDotted => (None, Some(Head::SolidBottom)),
            StickTop | StickTopDotted => (None, Some(Head::StickTop)),
            StickBottom | StickBottomDotted => (None, Some(Head::StickBottom)),
            SolidArrowTopReverse | SolidArrowTopReverseDotted => (Some(Head::SolidBottom), None),
            SolidArrowBottomReverse | SolidArrowBottomReverseDotted => (Some(Head::SolidTop), None),
            StickArrowTopReverse | StickArrowTopReverseDotted => (Some(Head::StickBottom), None),
            StickArrowBottomReverse | StickArrowBottomReverseDotted => (Some(Head::StickTop), None),
        }
    }

    /// The arrow's name holds `dotted`.
    pub(crate) fn is_dotted(self) -> bool {
        use Arrow::*;
        matches!(
            self,
            Dotted
                | DottedCross
                | DottedOpen
                | DottedPoint
                | BidirectionalDotted
                | SolidTopDotted
                | SolidBottomDotted
                | StickTopDotted
                | StickBottomDotted
                | SolidArrowTopReverseDotted
                | SolidArrowBottomReverseDotted
                | StickArrowTopReverseDotted
                | StickArrowBottomReverseDotted
        )
    }

    pub(crate) fn is_bidirectional(self) -> bool {
        matches!(self, Arrow::BidirectionalSolid | Arrow::BidirectionalDotted)
    }

    /// `NO_HEAD_GAP`: no end head, or a stick one.
    pub(crate) fn no_head_gap(self) -> bool {
        self.heads().1.is_none_or(Head::is_stick)
    }

    /// `START_GAP`: a start head other than a stick one.
    pub(crate) fn start_gap(self) -> bool {
        self.heads().0.is_some_and(|h| !h.is_stick())
    }

    /// `REVERSE_ARROWS`: a start head and no end head.
    pub(crate) fn is_reverse(self) -> bool {
        let (s, e) = self.heads();
        s.is_some() && e.is_none()
    }
}

impl Head {
    fn is_stick(self) -> bool {
        matches!(self, Head::StickTop | Head::StickBottom)
    }
}

/// `SequenceMessage['central']`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Central {
    To,
    From,
    Both,
}

/// `SequenceMessage`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Message {
    pub ast: String,
    pub from: String,
    pub to: String,
    pub text: String,
    pub wrap: Option<bool>,
    pub arrow: Arrow,
    /// `Some(true)` for `+`, `Some(false)` for `-`.
    pub activation: Option<bool>,
    pub central: Option<Central>,
    /// The message's ordinal in the diagram (the layout's maps key on it).
    pub index: usize,
}

/// Where a note sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    Left,
    Right,
    Over,
}

impl Placement {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Placement::Left => "left",
            Placement::Right => "right",
            Placement::Over => "over",
        }
    }
}

/// `SequenceNote`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Note {
    pub ast: String,
    pub placement: Placement,
    /// One participant, or two for `over A,B`.
    pub participants: Vec<String>,
    pub text: String,
    pub wrap: Option<bool>,
    /// The note's ordinal in the diagram.
    pub index: usize,
}

/// `FragmentKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FragmentKind {
    Loop,
    Alt,
    Opt,
    Par,
    ParOver,
    Critical,
    Break,
}

impl FragmentKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            FragmentKind::Loop => "loop",
            FragmentKind::Alt => "alt",
            FragmentKind::Opt => "opt",
            FragmentKind::Par => "par",
            FragmentKind::ParOver => "par_over",
            FragmentKind::Critical => "critical",
            FragmentKind::Break => "break",
        }
    }

    /// The frame tab's keyword.
    pub(crate) fn tab(self) -> &'static str {
        match self {
            FragmentKind::ParOver => "par",
            k => k.name(),
        }
    }
}

/// `FragmentSection`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Section {
    pub ast: Option<String>,
    pub label: String,
    pub wrap: Option<bool>,
    pub statements: Vec<Statement>,
}

/// `SequenceFragment`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fragment {
    pub ast: String,
    pub fragment: FragmentKind,
    pub sections: Vec<Section>,
    /// The fragment's ordinal in the diagram.
    pub index: usize,
}

/// `SequenceRect`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SeqRect {
    pub ast: String,
    pub color: String,
    pub statements: Vec<Statement>,
}

/// `SequenceStatement`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Statement {
    Message(Message),
    Note(Note),
    Activation {
        ast: String,
        participant: String,
        active: bool,
    },
    Fragment(Fragment),
    Rect(SeqRect),
    Autonumber {
        start: Option<f64>,
        step: Option<f64>,
        visible: bool,
    },
}

/// `SequenceModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SequenceModel {
    /// First-mention order, which is the column order.
    pub participants: Vec<Participant>,
    pub boxes: Vec<SeqBox>,
    pub statements: Vec<Statement>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    /// Counts, for the layout's tables.
    pub messages: usize,
    pub notes: usize,
    pub fragments: usize,
}

/// Each statement, depth first, in source order (`walk`).
pub(crate) fn walk(list: &[Statement], f: &mut impl FnMut(&Statement)) {
    for s in list {
        f(s);
        match s {
            Statement::Fragment(fr) => {
                for section in &fr.sections {
                    walk(&section.statements, f);
                }
            }
            Statement::Rect(r) => walk(&r.statements, f),
            _ => {}
        }
    }
}
