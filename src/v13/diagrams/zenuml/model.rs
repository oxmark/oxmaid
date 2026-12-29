//! `model.ts`: the diagram the parser gives the layout.

/// `IMPLICIT_STARTER`: the caller of the top-level messages without a `@Starter`.
pub(super) const IMPLICIT_STARTER: &str = "_STARTER_";

/// `ZenumlParticipantKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Participant,
    Actor,
    Boundary,
    Control,
    Entity,
    Database,
    Collections,
    Queue,
    Starter,
    Cloud,
}

impl Kind {
    /// `annotatorKind`: the shape an annotator names, whatever its case.
    pub(super) fn of_annotator(name: &str) -> Kind {
        match name.to_ascii_lowercase().as_str() {
            "actor" => Kind::Actor,
            "boundary" => Kind::Boundary,
            "control" => Kind::Control,
            "entity" => Kind::Entity,
            "database" => Kind::Database,
            "collections" => Kind::Collections,
            "queue" => Kind::Queue,
            "starter" => Kind::Starter,
            "cloud" => Kind::Cloud,
            _ => Kind::Participant,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Kind::Participant => "participant",
            Kind::Actor => "actor",
            Kind::Boundary => "boundary",
            Kind::Control => "control",
            Kind::Entity => "entity",
            Kind::Database => "database",
            Kind::Collections => "collections",
            Kind::Queue => "queue",
            Kind::Starter => "starter",
            Kind::Cloud => "cloud",
        }
    }

    /// `GLYPH_KINDS`: drawn with an icon beside the label.
    pub(super) fn has_glyph(self) -> bool {
        matches!(
            self,
            Kind::Actor | Kind::Boundary | Kind::Control | Kind::Entity | Kind::Database
        )
    }
}

/// `ZenumlParticipant`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Participant {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    /// The annotator as written, without `@`.
    pub annotator: Option<String>,
    pub stereotype: Option<String>,
    pub color: Option<String>,
    pub emoji: Option<String>,
    pub width: Option<f64>,
    /// Declared, not only named by a message.
    pub explicit: bool,
    /// The AST id of the `new` that creates it.
    pub created_by: Option<String>,
    /// `p:<id>`.
    pub ast: String,
}

impl Participant {
    /// A participant a message names.
    pub(super) fn implied(id: &str, ast: String) -> Participant {
        Participant {
            id: id.to_string(),
            label: id.to_string(),
            kind: Kind::Participant,
            annotator: None,
            stereotype: None,
            color: None,
            emoji: None,
            width: None,
            explicit: false,
            created_by: None,
            ast,
        }
    }
}

/// `ZenumlGroup`: its id and AST id are both `g:<ordinal>`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Group {
    pub id: String,
    pub label: Option<String>,
    pub color: Option<String>,
    pub participants: Vec<String>,
}

/// `ZenumlFragmentKind`, and the `ref` its layout shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FragmentKind {
    Alt,
    Loop,
    Opt,
    Par,
    Try,
    Critical,
    Section,
    Ref,
}

impl FragmentKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            FragmentKind::Alt => "alt",
            FragmentKind::Loop => "loop",
            FragmentKind::Opt => "opt",
            FragmentKind::Par => "par",
            FragmentKind::Try => "try",
            FragmentKind::Critical => "critical",
            FragmentKind::Section => "section",
            FragmentKind::Ref => "ref",
        }
    }
}

/// `ZenumlSyncMessage`, or `ZenumlCreateMessage` with `create` (which has no method).
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Call {
    pub create: bool,
    pub from: String,
    pub to: String,
    /// A top-level call without a target after `@Starter(name)`.
    pub targets_virtual_starter: bool,
    pub method: String,
    pub args: Option<String>,
    pub assignee: Option<String>,
    pub assignee_type: Option<String>,
    /// The source has a body, which may be empty.
    pub has_block: bool,
    pub statements: Vec<Stmt>,
}

impl Call {
    /// Whether the assignee is one the layout draws (`!!stmt.assignee`).
    pub(super) fn assigned(&self) -> bool {
        self.assignee.as_deref().is_some_and(|a| !a.is_empty())
    }
}

/// `ZenumlFragmentSection`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Section {
    /// Its keyword as written: `if`, `else if`, `while`, `catch`, …
    pub kind: String,
    pub label: Option<String>,
    pub statements: Vec<Stmt>,
    pub ast: String,
}

/// `ZenumlStatement`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Stmt {
    pub ast: String,
    pub comment: Option<String>,
    pub what: What,
    /// The empty statements ZenUML Core finds after it, each with its margin (`emptyAfter`).
    pub empty_after: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum What {
    Call(Box<Call>),
    Async {
        from: String,
        to: String,
        label: String,
    },
    Return {
        from: String,
        to: String,
        label: String,
        explicit_arrow: bool,
    },
    Fragment {
        kind: FragmentKind,
        label: Option<String>,
        sections: Vec<Section>,
    },
    Ref {
        participants: Vec<String>,
        label: String,
    },
    Divider {
        label: String,
    },
}

impl Stmt {
    /// The caller and the target of a message.
    pub(super) fn ends(&self) -> Option<(&str, &str)> {
        match &self.what {
            What::Call(c) => Some((&c.from, &c.to)),
            What::Async { from, to, .. } | What::Return { from, to, .. } => Some((from, to)),
            _ => None,
        }
    }

    /// The comment, when it holds text.
    pub(super) fn drawn_comment(&self) -> Option<&str> {
        self.comment.as_deref().filter(|c| !c.is_empty())
    }
}

/// `ZenumlLateAlias`: `A as B` after the first statement.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LateAlias {
    /// The AST id of the statement it follows.
    pub after: String,
    pub ast: String,
    pub name: String,
    pub label: String,
    pub previous: Option<Participant>,
}

/// `ZenumlModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ZenumlModel {
    pub(super) title: Option<String>,
    pub(super) starter: Option<String>,
    pub(super) has_implicit_starter: bool,
    pub(super) participants: Vec<Participant>,
    pub(super) groups: Vec<Group>,
    pub(super) statements: Vec<Stmt>,
    pub(super) acc_title: String,
    pub(super) acc_descr: String,
    pub(super) late_aliases: Vec<LateAlias>,
    /// The labels of the creations that name an emoji, by AST id.
    pub(super) creation_labels: std::collections::HashMap<String, String>,
    pub(crate) edge_count: usize,
    /// Its messages, fragments and references.
    pub(super) size: usize,
}
