//! MathJax's MathML tree: `core/MmlTree/**`.

use super::operators::{Op, INFIX, LETTERS, POSTFIX, PREFIX, RANGES};
use super::Refused;
use std::borrow::Cow;

/// The kinds of node a formula is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Math,
    Mi,
    Mn,
    Mo,
    Mtext,
    Mspace,
    Mrow,
    Inferred,
    TexAtom,
    Mstyle,
    Mfrac,
    Msqrt,
    Mroot,
    Msub,
    Msup,
    Msubsup,
    Munder,
    Mover,
    Munderover,
    Mmultiscripts,
    Mprescripts,
    None,
    Mpadded,
    Mphantom,
    Menclose,
    Mtable,
    Mtr,
    Mtd,
    MathChoice,
}

impl Kind {
    pub(super) fn is_token(self) -> bool {
        matches!(
            self,
            Self::Mi | Self::Mn | Self::Mo | Self::Mtext | Self::Mspace
        )
    }

    /// `isKind('mrow')`: inferred rows count.
    pub(super) fn is_row(self) -> bool {
        matches!(self, Self::Mrow | Self::Inferred)
    }

    /// `isKind('msubsup')`: every element with scripts extends it.
    pub(super) fn is_scripts(self) -> bool {
        matches!(
            self,
            Self::Msub | Self::Msup | Self::Msubsup | Self::Mmultiscripts
        )
    }

    /// `isKind('munderover')`.
    pub(super) fn is_limits(self) -> bool {
        matches!(self, Self::Munder | Self::Mover | Self::Munderover)
    }

    pub(super) fn is_table_row(self) -> bool {
        self == Self::Mtr
    }

    /// `AbstractMmlLayoutNode`.
    fn is_layout(self) -> bool {
        matches!(
            self,
            Self::Math | Self::Mstyle | Self::Mpadded | Self::Mphantom
        )
    }

    /// `AbstractMmlBaseNode`.
    fn is_base(self) -> bool {
        matches!(
            self,
            Self::TexAtom | Self::Mfrac | Self::Mtd | Self::MathChoice
        ) || self.is_scripts()
            || self.is_limits()
    }

    /// An arity below 0: the children live in one inferred row.
    pub(super) fn has_row(self) -> bool {
        self.is_layout()
            || matches!(
                self,
                Self::TexAtom | Self::Msqrt | Self::Menclose | Self::Mtd
            )
    }

    /// The number of children, for the kinds that fix it.
    fn arity(self) -> Option<usize> {
        match self {
            Self::Mspace | Self::Mprescripts | Self::None => Some(0),
            Self::Mmultiscripts => Some(1),
            Self::Mfrac | Self::Mroot | Self::Msub | Self::Msup | Self::Munder | Self::Mover => {
                Some(2)
            }
            Self::Msubsup | Self::Munderover => Some(3),
            Self::MathChoice => Some(4),
            _ => None,
        }
    }

    /// `linebreakContainer`, with `linebreakAlign`.
    fn break_align(self) -> Option<&'static str> {
        match self {
            Self::Msqrt | Self::Mroot | Self::Mpadded | Self::Menclose => Some("data-align"),
            Self::Mtd => Some("columnalign"),
            _ if self.is_limits() => Some("data-align"),
            _ => None,
        }
    }

    /// `linebreakContainer`.
    pub(super) fn breaks_lines(self) -> bool {
        self.break_align().is_some()
            || matches!(self, Self::Math | Self::Mfrac | Self::Mtable)
            || self.is_table_row()
    }

    fn defaults(self) -> &'static [&'static [(&'static str, Val)]] {
        match self {
            Self::Math => &MATH_ALL,
            Self::Mi | Self::Mn | Self::Mtext => &NODE_TOKEN_ALL,
            Self::Mo => &NODE_TOKEN_MO_ALL,
            Self::Mspace => &NODE_TOKEN_MSPACE_ALL,
            Self::Mstyle => &NODE_MSTYLE_ALL,
            Self::Mfrac => &NODE_MFRAC_ALL,
            Self::Msqrt | Self::Mroot => &NODE_MSQRT_ALL,
            Self::Msub | Self::Msup | Self::Msubsup | Self::Mmultiscripts => &NODE_MSUBSUP_ALL,
            Self::Munder | Self::Mover | Self::Munderover => &NODE_MUNDEROVER_ALL,
            Self::Mpadded => &NODE_MPADDED_ALL,
            Self::Menclose => &NODE_MENCLOSE_ALL,
            Self::Mtable => &NODE_MTABLE_ALL,
            Self::Mtr => &NODE_MTR_ALL,
            Self::Mtd => &NODE_MTD_ALL,
            _ => &NODE_ALL,
        }
    }

    /// The value of `name` among the element's own defaults.
    fn default(self, name: &str) -> Option<&'static Val> {
        self.defaults()
            .iter()
            .rev()
            .find_map(|list| list.iter().find(|(n, _)| *n == name).map(|(_, v)| v))
    }

    /// The name of an attribute the element knows, `math`'s own included.
    pub(super) fn attribute(self, name: &str) -> Option<&'static str> {
        self.defaults()
            .iter()
            .copied()
            .chain([MATH])
            .flatten()
            .map(|(n, _)| *n)
            .find(|n| *n == name)
    }
}

static MATH_ALL: [&[(&str, Val)]; 1] = [MATH];
static NODE_TOKEN_ALL: [&[(&str, Val)]; 2] = [NODE, TOKEN];
static NODE_TOKEN_MO_ALL: [&[(&str, Val)]; 3] = [NODE, TOKEN, MO];
static NODE_TOKEN_MSPACE_ALL: [&[(&str, Val)]; 3] = [NODE, TOKEN, MSPACE];
static NODE_MSTYLE_ALL: [&[(&str, Val)]; 2] = [NODE, MSTYLE];
static NODE_MFRAC_ALL: [&[(&str, Val)]; 2] = [NODE, MFRAC];
static NODE_MSQRT_ALL: [&[(&str, Val)]; 2] = [NODE, MSQRT];
static NODE_MSUBSUP_ALL: [&[(&str, Val)]; 2] = [NODE, MSUBSUP];
static NODE_MUNDEROVER_ALL: [&[(&str, Val)]; 2] = [NODE, MUNDEROVER];
static NODE_MPADDED_ALL: [&[(&str, Val)]; 2] = [NODE, MPADDED];
static NODE_MENCLOSE_ALL: [&[(&str, Val)]; 2] = [NODE, MENCLOSE];
static NODE_MTABLE_ALL: [&[(&str, Val)]; 2] = [NODE, MTABLE];
static NODE_MTR_ALL: [&[(&str, Val)]; 2] = [NODE, MTR];
static NODE_MTD_ALL: [&[(&str, Val)]; 2] = [NODE, MTD];
static NODE_ALL: [&[(&str, Val)]; 1] = [NODE];

/// The value of an attribute or a property.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Val {
    Str(Cow<'static, str>),
    Num(f64),
    Bool(bool),
    /// `INHERIT`: the default of `math`.
    Inherit,
}

impl Val {
    pub(super) const fn str(text: &'static str) -> Self {
        Self::Str(Cow::Borrowed(text))
    }

    pub(super) fn truthy(&self) -> bool {
        match self {
            Self::Str(s) => !s.is_empty(),
            Self::Num(n) => *n != 0.0 && !n.is_nan(),
            Self::Bool(b) => *b,
            Self::Inherit => true,
        }
    }

    pub(super) fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Str(s) => Cow::Borrowed(s),
            Self::Num(n) => Cow::Owned(crate::v13::core::svg::escape::js_number(*n)),
            Self::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Self::Inherit => Cow::Borrowed("_inherit_"),
        }
    }

    pub(super) fn is(&self, text: &str) -> bool {
        matches!(self, Self::Str(s) if s == text)
    }
}

impl From<&'static str> for Val {
    fn from(text: &'static str) -> Self {
        Self::str(text)
    }
}

impl From<String> for Val {
    fn from(text: String) -> Self {
        Self::Str(Cow::Owned(text))
    }
}

impl From<bool> for Val {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<f64> for Val {
    fn from(value: f64) -> Self {
        Self::Num(value)
    }
}

const fn s(text: &'static str) -> Val {
    Val::str(text)
}

const NO: Val = Val::Bool(false);

static NODE: &[(&str, Val)] = &[
    ("mathbackground", Val::Inherit),
    ("mathcolor", Val::Inherit),
    ("mathsize", Val::Inherit),
    ("dir", Val::Inherit),
];
static TOKEN: &[(&str, Val)] = &[("mathvariant", s("normal"))];
static MO: &[(&str, Val)] = &[
    ("form", s("infix")),
    ("fence", NO),
    ("separator", NO),
    ("lspace", s("thickmathspace")),
    ("rspace", s("thickmathspace")),
    ("stretchy", NO),
    ("symmetric", NO),
    ("maxsize", s("infinity")),
    ("minsize", s("0em")),
    ("largeop", NO),
    ("movablelimits", NO),
    ("accent", NO),
    ("linebreak", s("auto")),
    ("lineleading", s("100%")),
    ("linebreakstyle", s("before")),
    ("indentalign", s("auto")),
    ("indentshift", s("0")),
    ("indenttarget", s("")),
    ("indentalignfirst", s("indentalign")),
    ("indentshiftfirst", s("indentshift")),
    ("indentalignlast", s("indentalign")),
    ("indentshiftlast", s("indentshift")),
];
static MSPACE: &[(&str, Val)] = &[
    ("width", s("0em")),
    ("height", s("0ex")),
    ("depth", s("0ex")),
    ("linebreak", s("auto")),
    ("indentshift", s("auto")),
    ("indentalign", s("auto")),
    ("indenttarget", s("")),
    ("indentalignfirst", s("indentalign")),
    ("indentshiftfirst", s("indentshift")),
    ("indentalignlast", s("indentalign")),
    ("indentshiftlast", s("indentshift")),
];
static MSTYLE: &[(&str, Val)] = &[
    ("scriptlevel", Val::Inherit),
    ("displaystyle", Val::Inherit),
    (
        "scriptsizemultiplier",
        Val::Num(1.0 / std::f64::consts::SQRT_2),
    ),
    ("scriptminsize", s(".4em")),
    ("infixlinebreakstyle", s("before")),
];
static MATH: &[(&str, Val)] = &[
    ("mathvariant", s("normal")),
    ("mathsize", s("normal")),
    ("mathcolor", s("")),
    ("mathbackground", s("transparent")),
    ("dir", s("ltr")),
    ("scriptlevel", Val::Num(0.0)),
    ("displaystyle", NO),
    ("display", s("inline")),
    ("maxwidth", s("")),
    ("overflow", s("linebreak")),
    (
        "scriptsizemultiplier",
        Val::Num(1.0 / std::f64::consts::SQRT_2),
    ),
    ("scriptminsize", s(".4em")),
    ("infixlinebreakstyle", s("before")),
    ("lineleading", s("100%")),
    ("linebreakmultchar", s("\u{2062}")),
    ("indentshift", s("auto")),
    ("indentalign", s("auto")),
    ("indenttarget", s("")),
    ("indentalignfirst", s("indentalign")),
    ("indentshiftfirst", s("indentshift")),
    ("indentalignlast", s("indentalign")),
    ("indentshiftlast", s("indentshift")),
];
static MFRAC: &[(&str, Val)] = &[
    ("linethickness", s("medium")),
    ("numalign", s("center")),
    ("denomalign", s("center")),
    ("bevelled", NO),
];
static MSQRT: &[(&str, Val)] = &[("data-vertical-align", s("bottom"))];
static MSUBSUP: &[(&str, Val)] = &[("subscriptshift", s("")), ("superscriptshift", s(""))];
static MUNDEROVER: &[(&str, Val)] = &[("accent", NO), ("accentunder", NO), ("align", s("center"))];
static MPADDED: &[(&str, Val)] = &[
    ("width", s("")),
    ("height", s("")),
    ("depth", s("")),
    ("lspace", Val::Num(0.0)),
    ("voffset", Val::Num(0.0)),
];
static MENCLOSE: &[(&str, Val)] = &[("notation", s("longdiv"))];
static MTABLE: &[(&str, Val)] = &[
    ("align", s("axis")),
    ("rowalign", s("baseline")),
    ("columnalign", s("center")),
    ("groupalign", s("{left}")),
    ("alignmentscope", Val::Bool(true)),
    ("columnwidth", s("auto")),
    ("width", s("auto")),
    ("rowspacing", s("1ex")),
    ("columnspacing", s(".8em")),
    ("rowlines", s("none")),
    ("columnlines", s("none")),
    ("frame", s("none")),
    ("framespacing", s("0.4em 0.5ex")),
    ("equalrows", NO),
    ("equalcolumns", NO),
    ("displaystyle", NO),
    ("side", s("right")),
    ("minlabelspacing", s("0.8em")),
    ("data-break-align", s("top")),
];
static MTR: &[(&str, Val)] = &[
    ("rowalign", Val::Inherit),
    ("columnalign", Val::Inherit),
    ("groupalign", Val::Inherit),
    ("data-break-align", s("top")),
];
static MTD: &[(&str, Val)] = &[
    ("rowspan", Val::Num(1.0)),
    ("columnspan", Val::Num(1.0)),
    ("rowalign", Val::Inherit),
    ("columnalign", Val::Inherit),
    ("groupalign", Val::Inherit),
    ("data-vertical-align", s("top")),
];

/// TeX's classes of atoms.
pub(super) mod class {
    pub(in super::super) const NONE: i8 = -1;
    pub(in super::super) const ORD: i8 = 0;
    pub(in super::super) const OP: i8 = 1;
    pub(in super::super) const BIN: i8 = 2;
    pub(in super::super) const REL: i8 = 3;
    pub(in super::super) const OPEN: i8 = 4;
    pub(in super::super) const CLOSE: i8 = 5;
    pub(in super::super) const PUNCT: i8 = 6;
    pub(in super::super) const INNER: i8 = 7;
}
use class::{BIN, CLOSE, INNER, NONE, OP, OPEN, ORD, PUNCT, REL};

/// `TEXSPACE`: thin, medium and thick spaces between classes; negative ones also hold in scripts.
const TEXSPACE: [[i8; 8]; 8] = [
    [0, -1, 2, 3, 0, 0, 0, 1],
    [-1, -1, 0, 3, 0, 0, 0, 1],
    [2, 2, 0, 0, 2, 0, 0, 2],
    [3, 3, 0, 0, 3, 0, 0, 3],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, -1, 2, 3, 0, 0, 0, 1],
    [1, 1, 0, 1, 1, 1, 1, 1],
    [1, -1, 2, 3, 1, 0, 1, 1],
];

const MMLSPACING: [(u8, u8); 8] = [
    (0, 0),
    (1, 2),
    (3, 3),
    (4, 4),
    (0, 0),
    (0, 0),
    (0, 3),
    (1, 1),
];

const FLAGS: [(&str, u8); 6] = [
    ("fence", 1),
    ("stretchy", 2),
    ("symmetric", 4),
    ("largeop", 8),
    ("movablelimits", 16),
    ("accent", 32),
];
/// `linebreakstyle: 'after'`.
pub(super) const AFTER: u8 = 64;

/// What the operator dictionary says of `text` in one form.
pub(super) fn operator(form: &str, text: &str) -> Option<&'static Op> {
    let table = match form {
        "prefix" => PREFIX,
        "postfix" => POSTFIX,
        "infix" => INFIX,
        _ => return None,
    };
    let at = table.binary_search_by(|op| op.0.cmp(text)).ok()?;
    Some(&table[at])
}

/// One attribute of a dictionary entry.
pub(super) fn operator_flag(op: &Op, name: &str) -> bool {
    FLAGS
        .iter()
        .any(|(flag, bit)| *flag == name && op.4 & bit != 0)
}

/// `getRange`: the class and element of a character.
pub(super) fn range(text: &str) -> (i8, Kind, bool) {
    for form in ["infix", "prefix", "postfix"] {
        if let Some(op) = operator(form, text) {
            return (op.3, Kind::Mo, false);
        }
    }
    let code = text.chars().next().map_or(0, |c| c as u32);
    match RANGES.iter().find(|r| code <= r.1) {
        Some(r) if code >= r.0 => (r.2, r.3, r.4),
        _ => (REL, Kind::Mo, false),
    }
}

/// Whether TeX reads `c` as a letter: Latin or Greek, accents aside.
pub(super) fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    let code = c as u32;
    let at = LETTERS.partition_point(|&(_, last)| last < code);
    LETTERS.get(at).is_some_and(|&(first, _)| first <= code)
}

fn is_combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1ABE}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20EF}')
}

/// `MmlMi.singleCharacter`.
pub(super) fn single_character(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        && chars.all(is_combining)
}

fn is_pseudo_script(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| {
            matches!(c, '"' | '\'' | '*' | '`' | '\u{AA}' | '\u{B0}' | '\u{B2}'..='\u{B4}'
                | '\u{B9}' | '\u{BA}' | '\u{2018}'..='\u{201F}' | '\u{2032}'..='\u{2037}'
                | '\u{2057}' | '\u{2070}' | '\u{2071}' | '\u{2074}'..='\u{207F}'
                | '\u{2080}'..='\u{208E}')
        })
}

/// `remapPrimes`, for a text of quotes only.
fn primes(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    text.chars()
        .map(|c| match c {
            '"' | '\u{201D}' | '\u{201E}' => Some('\u{2033}'),
            '\'' | '\u{2019}' | '\u{201A}' => Some('\u{2032}'),
            '\u{2018}' | '\u{201B}' => Some('\u{2035}'),
            '\u{201C}' | '\u{201F}' => Some('\u{2036}'),
            _ => None,
        })
        .collect()
}

fn math_accent(text: &str) -> Option<bool> {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match c {
        '\u{B4}' | '\u{301}' | '\u{2CA}' | '`' | '\u{300}' | '\u{2CB}' | '\u{A8}' | '\u{308}'
        | '~' | '\u{303}' | '\u{2DC}' | '\u{AF}' | '\u{304}' | '\u{2C9}' | '\u{2D8}'
        | '\u{306}' | '\u{2C7}' | '\u{30C}' | '^' | '\u{302}' | '\u{2C6}' | '\u{20D0}'
        | '\u{20D1}' | '\u{20D6}' | '\u{20D7}' | '\u{20E1}' | '\u{2D9}' | '\u{307}' | '\u{2DA}'
        | '\u{30A}' | '\u{20DB}' | '\u{20DC}' => Some(true),
        '\u{2190}' | '\u{2192}' | '\u{2194}' | '\u{23DC}'..='\u{23DF}' => Some(false),
        _ => None,
    }
}

pub(super) type Id = usize;

/// Attributes handed down the tree, with the kind of the element that set them.
type Inherited = Vec<(&'static str, Kind, Val)>;

fn hand(list: &mut Inherited, name: &'static str, kind: Kind, value: Val) {
    match list.iter_mut().find(|(n, ..)| *n == name) {
        Some(slot) => *slot = (name, kind, value),
        None => list.push((name, kind, value)),
    }
}

fn handed<'a>(list: &'a Inherited, name: &str) -> Option<&'a Val> {
    list.iter().find(|(n, ..)| *n == name).map(|(_, _, v)| v)
}

type Pairs = Vec<(&'static str, Val)>;

fn put(list: &mut Pairs, name: &'static str, value: Val) {
    match list.iter_mut().find(|(n, _)| *n == name) {
        Some(slot) => slot.1 = value,
        None => list.push((name, value)),
    }
}

fn find<'a>(list: &'a Pairs, name: &str) -> Option<&'a Val> {
    list.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
}

/// The explicit and inherited attributes of an element.
#[derive(Debug, Clone)]
pub(super) struct Attributes {
    /// The element whose defaults hold.
    kind: Kind,
    pub(super) explicit: Pairs,
    pub(super) inherited: Pairs,
}

impl Attributes {
    pub(super) fn set(&mut self, name: &'static str, value: impl Into<Val>) {
        put(&mut self.explicit, name, value.into());
    }

    pub(super) fn unset(&mut self, name: &str) {
        self.explicit.retain(|(n, _)| *n != name);
    }

    pub(super) fn get(&self, name: &str) -> Option<&Val> {
        let value = find(&self.explicit, name).or_else(|| self.inherited(name));
        match value {
            Some(Val::Inherit) => Kind::Math.default(name),
            _ => value,
        }
    }

    pub(super) fn explicit(&self, name: &str) -> Option<&Val> {
        find(&self.explicit, name)
    }

    pub(super) fn explicit_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.explicit.iter().map(|(name, _)| *name)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.explicit(name).is_some()
    }

    pub(super) fn is_set(&self, name: &str) -> bool {
        self.has(name) || find(&self.inherited, name).is_some()
    }

    pub(super) fn set_inherited(&mut self, name: &'static str, value: impl Into<Val>) {
        put(&mut self.inherited, name, value.into());
    }

    /// `getInherited`: `INHERIT` is not resolved.
    pub(super) fn inherited(&self, name: &str) -> Option<&Val> {
        find(&self.inherited, name).or_else(|| self.default(name))
    }

    pub(super) fn default(&self, name: &str) -> Option<&'static Val> {
        self.kind.default(name).or_else(|| Kind::Math.default(name))
    }

    /// The attribute as text, `""` when it has no value.
    pub(super) fn text(&self, name: &str) -> Cow<'_, str> {
        self.get(name).map_or(Cow::Borrowed(""), Val::text)
    }

    pub(super) fn truthy(&self, name: &str) -> bool {
        self.get(name).is_some_and(Val::truthy)
    }

    pub(super) fn is(&self, name: &str, text: &str) -> bool {
        self.get(name).is_some_and(|v| v.is(text))
    }
}

#[derive(Debug, Clone)]
pub(super) struct Node {
    pub(super) kind: Kind,
    pub(super) parent: Option<Id>,
    /// `null` children are places a script may still take.
    pub(super) children: Vec<Option<Id>>,
    /// The text of a token.
    pub(super) text: String,
    pub(super) attrs: Attributes,
    pub(super) props: Pairs,
    /// `texclass`, before what `mo` finds by itself.
    pub(super) class: Option<i8>,
    pub(super) prev_class: Option<i8>,
    prev_level: Option<f64>,
    /// The spaces of an operator's dictionary entry, in em.
    pub(super) lspace: f64,
    pub(super) rspace: f64,
}

/// Every node made for one formula.
#[derive(Debug, Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    /// The elements that have inherited attributes so far.
    work: usize,
    /// Set where MathJax would throw outside of its parser.
    pub(super) failed: bool,
}

/// The nodes one formula can make, copies included.
const MAX_NODES: usize = 200_000;
/// The elements attributes can be handed to, one counted each time: an accent hands them again
/// to its scripts, which doubles the work at each level.
const MAX_WORK: usize = 1_000_000;

impl std::ops::Index<Id> for Tree {
    type Output = Node;

    fn index(&self, id: Id) -> &Node {
        &self.nodes[id]
    }
}

impl std::ops::IndexMut<Id> for Tree {
    fn index_mut(&mut self, id: Id) -> &mut Node {
        &mut self.nodes[id]
    }
}

impl Tree {
    pub(super) fn len(&self) -> usize {
        self.nodes.len()
    }

    pub(super) fn is_full(&self) -> bool {
        self.nodes.len() > MAX_NODES
    }

    /// The elements made, and handed attributes to.
    pub(super) fn cost(&self) -> usize {
        self.nodes.len() + self.work
    }

    /// `factory.create(kind)`.
    pub(super) fn bare(&mut self, kind: Kind) -> Id {
        let id = self.nodes.len();
        self.nodes.push(Node {
            kind,
            parent: None,
            children: Vec::new(),
            text: String::new(),
            attrs: Attributes {
                kind,
                explicit: Vec::new(),
                inherited: Vec::new(),
            },
            props: Vec::new(),
            class: match kind {
                Kind::Mi
                | Kind::Mn
                | Kind::Mtext
                | Kind::TexAtom
                | Kind::Msqrt
                | Kind::Mroot
                | Kind::Mphantom
                | Kind::Menclose
                | Kind::Mtable => Some(ORD),
                Kind::Mspace => Some(NONE),
                _ => None,
            },
            prev_class: None,
            prev_level: None,
            lspace: 5.0 / 18.0,
            rspace: 5.0 / 18.0,
        });
        match kind {
            Kind::TexAtom => self.set_prop(id, "texClass", 0.0),
            Kind::Mtable => self.set_prop(id, "useHeight", true),
            _ => {}
        }
        if kind.has_row() {
            let row = self.bare(Kind::Inferred);
            self.nodes[row].parent = Some(id);
            self.nodes[id].children.push(Some(row));
        }
        id
    }

    /// An element holding `children`.
    pub(super) fn node(&mut self, kind: Kind, children: &[Id]) -> Id {
        let id = self.bare(kind);
        for &child in children {
            self.append(id, child);
        }
        id
    }

    pub(super) fn token(&mut self, kind: Kind, text: impl Into<String>) -> Id {
        let id = self.bare(kind);
        self.nodes[id].text = text.into();
        id
    }

    pub(super) fn prop(&self, id: Id, name: &str) -> Option<&Val> {
        find(&self.nodes[id].props, name)
    }

    pub(super) fn prop_true(&self, id: Id, name: &str) -> bool {
        self.prop(id, name).is_some_and(Val::truthy)
    }

    pub(super) fn set_prop(&mut self, id: Id, name: &'static str, value: impl Into<Val>) {
        put(&mut self.nodes[id].props, name, value.into());
    }

    pub(super) fn remove_prop(&mut self, id: Id, name: &str) {
        self.nodes[id].props.retain(|(n, _)| *n != name);
    }

    pub(super) fn set(&mut self, id: Id, name: &'static str, value: impl Into<Val>) {
        self.nodes[id].attrs.set(name, value);
    }

    /// The class given to `texClass`, which is also a property.
    pub(super) fn set_class(&mut self, id: Id, class: i8) {
        self.nodes[id].class = Some(class);
        self.set_prop(id, "texClass", f64::from(class));
    }

    /// The row that really holds the children of `id`.
    pub(super) fn holder(&self, id: Id) -> Id {
        match self.nodes[id].children.first() {
            Some(&Some(row)) if self.nodes[id].kind.has_row() => row,
            _ => id,
        }
    }

    pub(super) fn child(&self, id: Id, at: usize) -> Option<Id> {
        self.nodes[id].children.get(at).copied().flatten()
    }

    pub(super) fn append(&mut self, id: Id, child: Id) {
        let holder = self.holder(id);
        let mut child = child;
        if self.nodes[child].kind == Kind::Inferred {
            let inner = self.nodes[child].children.clone();
            if self.nodes[holder].kind.arity().is_none() {
                for node in inner.into_iter().flatten() {
                    self.push(holder, node);
                }
                return;
            }
            let row = self.bare(Kind::Mrow);
            for node in inner.into_iter().flatten() {
                self.append(row, node);
            }
            self.nodes[row].attrs = self.nodes[child].attrs.clone();
            for (name, value) in self.nodes[child].props.clone() {
                self.set_prop(row, name, value);
            }
            child = row;
        }
        self.push(holder, child);
    }

    fn push(&mut self, id: Id, child: Id) {
        self.nodes[id].children.push(Some(child));
        self.nodes[child].parent = Some(id);
    }

    /// `NodeUtil.setChild`.
    pub(super) fn set_child(&mut self, id: Id, at: usize, child: Option<Id>) {
        let children = &mut self.nodes[id].children;
        if children.len() <= at {
            children.resize(at + 1, None);
        }
        children[at] = child;
        if let Some(child) = child {
            self.nodes[child].parent = Some(id);
        }
    }

    pub(super) fn replace(&mut self, id: Id, new: Id, old: Id) {
        let holder = self.holder(id);
        if let Some(at) = self.position(holder, old) {
            self.nodes[holder].children[at] = Some(new);
            self.nodes[new].parent = Some(holder);
            if self.nodes[old].parent == Some(holder) {
                self.nodes[old].parent = None;
            }
        }
    }

    fn position(&self, id: Id, child: Id) -> Option<usize> {
        self.nodes[id]
            .children
            .iter()
            .position(|c| *c == Some(child))
    }

    /// `copy`: the class given by the parser is not kept, as in MathJax.
    pub(super) fn copy(&mut self, id: Id, depth: usize) -> Result<Id, Refused> {
        if depth == 0 || self.is_full() {
            return Err(Refused);
        }
        let copy = self.bare(self.nodes[id].kind);
        self.nodes[copy].props = self.nodes[id].props.clone();
        self.nodes[copy].text = self.nodes[id].text.clone();
        self.nodes[copy].attrs.explicit = self.nodes[id].attrs.explicit.clone();
        let mut children = self.nodes[id].children.clone();
        if let [Some(row)] = children[..] {
            if self.nodes[row].kind == Kind::Inferred {
                children = self.nodes[row].children.clone();
            }
        }
        for child in children {
            match child {
                Some(child) => {
                    let child = self.copy(child, depth - 1)?;
                    self.append(copy, child);
                }
                None => self.nodes[copy].children.push(None),
            }
        }
        Ok(copy)
    }

    /// The nodes under `id`, parents first.
    pub(super) fn walk(&self, id: Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut todo = vec![id];
        while let Some(id) = todo.pop() {
            out.push(id);
            todo.extend(self.nodes[id].children.iter().rev().flatten());
        }
        out
    }

    pub(super) fn is_empty(&self, id: Id) -> bool {
        let node = &self.nodes[id];
        node.text.is_empty() && node.children.iter().flatten().all(|&c| self.is_empty(c))
    }

    pub(super) fn not_parent(&self, id: Id) -> bool {
        match self.nodes[id].kind {
            Kind::Inferred | Kind::TexAtom | Kind::MathChoice => true,
            Kind::Mstyle => self
                .child(id, 0)
                .is_some_and(|row| self.nodes[row].children.len() == 1),
            _ => false,
        }
    }

    /// `Parent`: the nearest parent that is not a mere wrapper.
    pub(super) fn real_parent(&self, id: Id) -> Option<Id> {
        let mut parent = self.nodes[id].parent;
        while let Some(p) = parent.filter(|&p| self.not_parent(p)) {
            parent = self.nodes[p].parent;
        }
        parent
    }

    pub(super) fn child_position(&self, id: Id) -> Option<usize> {
        let mut child = id;
        let mut parent = self.nodes[id].parent;
        while let Some(p) = parent.filter(|&p| self.not_parent(p)) {
            child = p;
            parent = self.nodes[p].parent;
        }
        self.position(parent?, child)
    }

    pub(super) fn is_spacelike(&self, id: Id) -> bool {
        let node = &self.nodes[id];
        match node.kind {
            Kind::Mtext => {
                node.text
                    .chars()
                    .all(crate::v13::core::svg::style::is_js_space)
                    && !node.attrs.has("mathbackground")
            }
            Kind::Mspace => !node.attrs.has("linebreak") && self.can_break(id),
            Kind::Mrow | Kind::Inferred => node
                .children
                .iter()
                .flatten()
                .all(|&c| self.is_spacelike(c)),
            kind if kind.is_layout() => self.child(id, 0).is_some_and(|c| self.is_spacelike(c)),
            _ => false,
        }
    }

    /// `canBreak` of a space.
    pub(super) fn can_break(&self, id: Id) -> bool {
        let attrs = &self.nodes[id].attrs;
        !["height", "depth", "mathbackground"]
            .iter()
            .any(|name| attrs.has(name))
            && !attrs.text("width").trim().starts_with('-')
    }

    /// `hasNewline` of a space.
    pub(super) fn has_newline(&self, id: Id) -> bool {
        let attrs = &self.nodes[id].attrs;
        self.can_break(id)
            && (attrs.is("linebreak", "newline") || attrs.is("linebreak", "indentingnewline"))
    }

    /// Whether the element has all the children its kind asks for.
    pub(super) fn is_whole(&self, id: Id) -> bool {
        let node = &self.nodes[id];
        let count = match node.kind {
            Kind::Mmultiscripts => None,
            kind => kind.arity(),
        };
        node.children.iter().all(Option::is_some)
            && count.is_none_or(|count| count == node.children.len())
    }

    pub(super) fn is_embellished(&self, id: Id) -> bool {
        let node = &self.nodes[id];
        match node.kind {
            Kind::Mo => true,
            kind if kind.is_row() => self.row_core(id).is_some(),
            kind if kind.is_layout() || kind.is_base() => {
                self.child(id, 0).is_some_and(|c| self.is_embellished(c))
            }
            _ => false,
        }
    }

    /// The only embellished child of a row whose other children are spaces.
    fn row_core(&self, id: Id) -> Option<usize> {
        let mut core = None;
        for (i, child) in self.nodes[id].children.iter().enumerate() {
            let Some(child) = *child else { continue };
            if self.is_embellished(child) {
                if core.is_some() {
                    return None;
                }
                core = Some(i);
            } else if !self.is_spacelike(child) {
                return None;
            }
        }
        core
    }

    /// `core`: the child an embellished operator is in.
    pub(super) fn core(&self, id: Id) -> Id {
        let kind = self.nodes[id].kind;
        let at = if kind.is_row() {
            self.row_core(id)
        } else {
            (kind.is_layout() || kind.is_base()).then_some(0)
        };
        at.and_then(|at| self.child(id, at)).unwrap_or(id)
    }

    /// `coreMO`: the operator an embellished one is made of.
    pub(super) fn core_mo(&self, id: Id) -> Id {
        let mut id = id;
        loop {
            let core = self.core(id);
            if core == id {
                return id;
            }
            id = core;
        }
    }

    fn non_space(&self, id: Id) -> impl DoubleEndedIterator<Item = Id> + '_ {
        self.nodes[id]
            .children
            .iter()
            .flatten()
            .copied()
            .filter(|&c| !self.is_spacelike(c))
    }

    // Classes.

    /// `texClass`, which an operator looks up in the dictionary until it is set.
    pub(super) fn class(&mut self, id: Id) -> Option<i8> {
        let node = &self.nodes[id];
        if node.kind == Kind::Mo && node.class.is_none() {
            return Some(self.operator_def(id).2);
        }
        node.class
    }

    fn level(&self, id: Id) -> Option<f64> {
        match self.nodes[id].attrs.get("scriptlevel") {
            Some(Val::Num(n)) => Some(*n),
            Some(Val::Str(s)) => Some(crate::v13::plugins::jsnum::string_to_number(s)),
            _ => None,
        }
    }

    fn follow(&mut self, id: Id, prev: Option<Id>) {
        if let Some(prev) = prev {
            self.nodes[id].prev_class = self.class(prev);
            self.nodes[id].prev_level = self.level(prev);
        }
    }

    fn update_class(&mut self, id: Id, core: Id) {
        let class = self.class(core);
        self.nodes[id].prev_class = self.nodes[core].prev_class.take();
        self.nodes[id].prev_level = self.nodes[core].prev_level.take();
        self.nodes[id].class = class;
    }

    /// `setTeXclass`: gives the classes TeX would, and returns the last atom.
    pub(super) fn set_classes(&mut self, id: Id, prev: Option<Id>) -> Option<Id> {
        let kind = self.nodes[id].kind;
        match kind {
            Kind::Mo => {
                let attrs = &self.nodes[id].attrs;
                if self.prop(id, "texClass").is_none()
                    && (attrs.is_set("lspace") || attrs.is_set("rspace"))
                {
                    return None;
                }
                if attrs.truthy("fence") && self.class(id) == Some(REL) {
                    let attrs = &self.nodes[id].attrs;
                    let class = match () {
                        () if attrs.is("form", "prefix") => OPEN,
                        () if attrs.is("form", "postfix") => CLOSE,
                        () => REL,
                    };
                    self.nodes[id].class = Some(class);
                }
                self.adjust_class(id, prev)
            }
            Kind::Mi => {
                self.follow(id, prev);
                let node = &self.nodes[id];
                let name = &node.text;
                if name.len() > 1
                    && name.starts_with(|c: char| c.is_ascii_alphabetic())
                    && name.chars().all(|c| c.is_ascii_alphanumeric())
                    && node.attrs.is("mathvariant", "normal")
                    && self.prop(id, "autoOP").is_none()
                    && self.prop(id, "texClass").is_none()
                {
                    self.nodes[id].class = Some(OP);
                    self.set_prop(id, "autoOP", true);
                }
                Some(id)
            }
            Kind::Mspace => prev,
            Kind::Mrow | Kind::Inferred => {
                let children = self.nodes[id].children.clone();
                if self.prop(id, "open").is_some() || self.prop(id, "close").is_some() {
                    self.follow(id, prev);
                    let mut prev = None;
                    for child in children.into_iter().flatten() {
                        prev = self.set_classes(child, prev);
                    }
                    self.nodes[id].class.get_or_insert(INNER);
                    return Some(id);
                }
                let first = children.first().copied().flatten();
                let mut prev = prev;
                for child in children.into_iter().flatten() {
                    prev = self.set_classes(child, prev);
                }
                if let Some(first) = first {
                    self.update_class(id, first);
                }
                prev
            }
            Kind::TexAtom => {
                self.clear_classes(id, 0);
                self.adjust_class(id, prev)
            }
            Kind::Mpadded if self.prop_true(id, "vbox") => {
                self.follow(id, prev);
                self.nodes[id].class = Some(ORD);
                self.clear_classes(id, 0);
                Some(id)
            }
            Kind::Math | Kind::Mstyle | Kind::Mpadded | Kind::Mphantom | Kind::Menclose => {
                let Some(row) = self.child(id, 0) else {
                    return prev;
                };
                let prev = self.set_classes(row, prev);
                self.update_class(id, row);
                prev
            }
            Kind::Mfrac | Kind::Msqrt | Kind::Mroot | Kind::Mtable | Kind::Mtr | Kind::Mtd => {
                self.follow(id, prev);
                self.clear_classes(id, 0);
                Some(id)
            }
            _ if kind.is_base() => {
                self.follow(id, prev);
                self.nodes[id].class = Some(ORD);
                let mut result = None;
                if let Some(base) = self.child(id, 0) {
                    if self.is_embellished(id) || self.nodes[base].kind == Kind::Mi {
                        result = self.set_classes(base, prev);
                        self.update_class(id, base);
                    } else {
                        self.set_classes(base, None);
                        if self.nodes[base].kind == Kind::TexAtom {
                            self.nodes[id].class = self.nodes[base].class;
                        }
                    }
                }
                self.clear_classes(id, 1);
                result.or(Some(id))
            }
            _ => {
                self.follow(id, prev);
                if self.nodes[id].class.is_some() {
                    Some(id)
                } else {
                    prev
                }
            }
        }
    }

    fn clear_classes(&mut self, id: Id, from: usize) {
        for at in from..self.nodes[id].children.len() {
            if let Some(child) = self.child(id, at) {
                self.set_classes(child, None);
            }
        }
    }

    /// `adjustTeXclass`: a binary operator with nothing to join is an ordinary atom.
    fn adjust_class(&mut self, id: Id, prev: Option<Id>) -> Option<Id> {
        let class = self.class(id);
        if class == Some(NONE) {
            return prev;
        }
        let prev_class = if let Some(prev) = prev {
            if self.prop_true(prev, "autoOP") && matches!(class, Some(BIN | REL)) {
                self.nodes[prev].class = Some(ORD);
            }
            let before = self.class(prev).unwrap_or(ORD);
            self.nodes[id].prev_level = match self.nodes[id].attrs.inherited("scriptlevel") {
                Some(Val::Num(n)) => Some(*n),
                _ => None,
            };
            before
        } else {
            NONE
        };
        self.nodes[id].prev_class = Some(prev_class);
        if class == Some(BIN) && matches!(prev_class, NONE | BIN | OP | REL | OPEN | PUNCT) {
            self.nodes[id].class = Some(ORD);
        } else if prev_class == BIN && matches!(class, Some(REL | CLOSE | PUNCT)) {
            if let Some(prev) = prev {
                self.nodes[prev].class = Some(ORD);
            }
            self.nodes[id].prev_class = Some(ORD);
        } else if class == Some(BIN) {
            // MathJax compares the first parent's core with nothing.
            let mut child = None;
            let mut parent = self.nodes[id].parent;
            while let Some(p) = parent {
                let node = &self.nodes[p];
                if node.parent.is_none()
                    || !self.is_embellished(p)
                    || !(node.children.len() == 1
                        || (!node.kind.is_row() && Some(self.core(p)) == child))
                {
                    break;
                }
                child = parent;
                parent = node.parent;
            }
            let child = child.unwrap_or(id);
            if parent.is_some_and(|p| self.nodes[p].children.last() == Some(&Some(child))) {
                self.nodes[id].class = Some(ORD);
            }
        }
        Some(id)
    }

    /// `texSpacing`, in eighteenths of an em.
    pub(super) fn tex_spacing(&mut self, id: Id) -> Option<f64> {
        let prev = self.nodes[id].prev_class.unwrap_or(NONE);
        let class = self.class(id).unwrap_or(ORD);
        if prev == NONE || class == NONE {
            return None;
        }
        let space = TEXSPACE[prev as usize & 7][class as usize & 7];
        let script = self.nodes[id].prev_level.is_some_and(|l| l > 0.0)
            || self.level(id).is_some_and(|l| l > 0.0);
        if (script && space >= 0) || space == 0 {
            return None;
        }
        Some(f64::from(space.unsigned_abs() + 2))
    }

    pub(super) fn has_spacing_attributes(&self, id: Id) -> bool {
        self.is_embellished(id) && {
            let attrs = &self.nodes[self.core_mo(id)].attrs;
            attrs.is_set("lspace") || attrs.is_set("rspace")
        }
    }

    // Operators.

    /// `coreParent`: the largest embellished operator around this one.
    pub(super) fn core_parent(&self, id: Id) -> Id {
        let mut embellished = id;
        let mut parent = Some(id);
        while let Some(p) = parent {
            if self.nodes[p].kind == Kind::Math || !self.is_embellished(p) || self.core_mo(p) != id
            {
                break;
            }
            embellished = p;
            parent = self.nodes[p].parent;
        }
        embellished
    }

    /// `isAccent`.
    pub(super) fn is_accent(&self, id: Id) -> bool {
        let Some(node) = self.nodes[self.core_parent(id)].parent else {
            return false;
        };
        let is = |at| self.child(node, at).is_some_and(|c| self.core_mo(c) == id);
        let key = match self.nodes[node].kind {
            Kind::Mover => "accent",
            Kind::Munder => "accentunder",
            Kind::Munderover if is(2) => "accent",
            Kind::Munderover if is(1) => "accentunder",
            _ => return false,
        };
        !self.nodes[node].attrs.has(key) && self.nodes[id].attrs.truthy("accent")
    }

    /// `getForms`: a fence at one end of a row opens or closes it.
    pub(super) fn forms(&self, id: Id) -> [&'static str; 3] {
        let mut core = None;
        let mut parent = self.nodes[id].parent;
        let mut real = self.real_parent(id);
        while let Some(p) = real.filter(|&p| self.is_embellished(p)) {
            core = parent;
            parent = self.nodes[p].parent;
            real = self.real_parent(p);
        }
        let core = core.unwrap_or(id);
        if let Some(parent) = parent.filter(|&p| self.nodes[p].kind.is_row()) {
            if self.non_space(parent).take(2).count() != 1 {
                if self.non_space(parent).next() == Some(core) {
                    return ["prefix", "infix", "postfix"];
                }
                if self.non_space(parent).next_back() == Some(core) {
                    return ["postfix", "infix", "prefix"];
                }
            }
        }
        ["infix", "prefix", "postfix"]
    }

    /// `NodeUtil.getForm`: the entry of an operator in the dictionary.
    pub(super) fn form(&self, id: Id) -> Option<&'static Op> {
        let node = &self.nodes[id];
        if node.kind != Kind::Mo {
            return None;
        }
        self.forms(id)
            .iter()
            .find_map(|form| operator(form, &node.text))
    }

    /// `getMoAttribute`: a flag, also from the dictionary.
    pub(super) fn mo_flag(&self, id: Id, name: &str) -> bool {
        let node = &self.nodes[id];
        if !node.attrs.is_set(name) {
            let found = ["infix", "postfix", "prefix"]
                .iter()
                .any(|form| operator(form, &node.text).is_some_and(|op| operator_flag(op, name)));
            if found {
                return true;
            }
        }
        node.attrs.get(name) == Some(&Val::Bool(true))
    }

    /// Where the superscript of an element, or what is over it, goes.
    pub(super) fn above(&self, id: Id) -> usize {
        match self.nodes[id].kind {
            Kind::Msup | Kind::Mover => 1,
            _ => 2,
        }
    }

    /// `getOperatorDef`: spaces, class and flags. It fixes the form it finds.
    fn operator_def(&mut self, id: Id) -> (u8, u8, i8, u8) {
        let mut forms = self.forms(id);
        let attrs = &self.nodes[id].attrs;
        if attrs.is_set("form") {
            let form = attrs.text("form");
            match forms.iter().position(|f| *f == form) {
                Some(at) => forms[..=at].rotate_right(1),
                // An unknown form has no dictionary; MathJax fails on it.
                None => {
                    self.failed = true;
                    return (0, 0, REL, 0);
                }
            }
        }
        self.nodes[id].attrs.set_inherited("form", forms[0]);
        let text = &self.nodes[id].text;
        if let Some(op) = forms.iter().find_map(|form| operator(form, text)) {
            return (op.1, op.2, op.3, op.4);
        }
        let class = range(text).0;
        let named = text.len() >= 2 && text.chars().all(|c| c.is_ascii_alphabetic());
        self.set_prop(id, "noDictDef", true);
        if (named || self.nodes[id].attrs.truthy("movablelimits"))
            && self.prop(id, "texClass").is_none()
        {
            return (1, 2, OP, 0);
        }
        let (l, r) = MMLSPACING[class as usize & 7];
        (l, r, class, 0)
    }

    fn look_up(&mut self, id: Id) {
        let (l, r, class, flags) = self.operator_def(id);
        if self.prop(id, "texClass").is_none() {
            self.nodes[id].class = Some(class);
        }
        let node = &mut self.nodes[id];
        for (name, bit) in FLAGS {
            if flags & bit != 0 {
                node.attrs.set_inherited(name, true);
            }
        }
        if flags & AFTER != 0 {
            node.attrs.set_inherited("linebreakstyle", "after");
        }
        if node.text == "\u{2061}" {
            node.attrs.set_inherited("linebreak", "nobreak");
        }
        node.lspace = f64::from(l) / 18.0;
        node.rspace = f64::from(r) / 18.0;

        let text = node.text.clone();
        if is_pseudo_script(&text) {
            let parent = self.real_parent(self.core_parent(id));
            let pseudo = !parent.is_some_and(|p| {
                let kind = self.nodes[p].kind;
                kind.is_scripts() && kind != Kind::Msub
            });
            self.set_prop(id, "pseudoscript", pseudo);
            if pseudo {
                self.nodes[id].attrs.set_inherited("lspace", 0.0);
                self.nodes[id].attrs.set_inherited("rspace", 0.0);
            }
        }
        if let Some(primes) = primes(&text) {
            self.set_prop(id, "primes", primes);
        }
        if self.prop(id, "mathaccent").is_some() {
            return;
        }
        let Some(parent) = self
            .real_parent(id)
            .filter(|&p| self.nodes[p].kind.is_limits())
        else {
            return;
        };
        let is = |at| {
            self.child(parent, at)
                .is_some_and(|c| self.is_embellished(c) && self.core_mo(c) == id)
        };
        // An operator over a base that also has one under it is not an accent, as in MathJax.
        if !is(0) && is(1) {
            if let Some(accent) = math_accent(&text) {
                self.set_prop(id, "mathaccent", accent);
            }
        }
    }

    // Inheritance.

    /// `inheritAttributesFrom`.
    pub(super) fn inherit_from(&mut self, id: Id, node: Id) -> Result<(), Refused> {
        let attrs = &self.nodes[node].attrs;
        let mut from = Inherited::new();
        if attrs.is_set("mathsize") {
            if let Some(size) = attrs.get("mathsize") {
                hand(&mut from, "mathsize", Kind::Math, size.clone());
            }
        }
        let display = attrs.truthy("displaystyle");
        let level = match attrs.get("scriptlevel") {
            Some(Val::Num(level)) => *level as i32,
            _ => 0,
        };
        let prime = self.prop_true(node, "texprimestyle");
        self.inherit(id, &from, display, level, prime)
    }

    /// `setInheritedAttributes`.
    pub(super) fn inherit(
        &mut self,
        id: Id,
        from: &Inherited,
        display: bool,
        level: i32,
        prime: bool,
    ) -> Result<(), Refused> {
        self.work += 1;
        if self.work > MAX_WORK || self.is_full() {
            return Err(Refused);
        }
        let kind = self.nodes[id].kind;
        if kind == Kind::MathChoice {
            let at = if display {
                0
            } else {
                level.clamp(0, 2) as usize + 1
            };
            let child = match self.child(id, at) {
                Some(child) => child,
                None => self.bare(Kind::Mrow),
            };
            let parent = self.nodes[id].parent.ok_or(Refused)?;
            self.replace(parent, child, id);
            return self.inherit(child, from, display, level, prime);
        }
        let attrs = &mut self.nodes[id].attrs;
        if kind == Kind::Mstyle {
            attrs.set_inherited("displaystyle", display);
            attrs.set_inherited("scriptlevel", f64::from(level));
        }
        if kind == Kind::Mtable {
            for name in [
                "indentalign",
                "indentalignfirst",
                "indentshift",
                "indentshiftfirst",
            ] {
                if let Some(value) = handed(from, name) {
                    attrs.set_inherited(name, value.clone());
                }
                attrs.unset(name);
            }
        }
        for (name, by, value) in from {
            let known = attrs.kind.default(name).is_some()
                || matches!(
                    *name,
                    "scriptminsize" | "scriptsizemultiplier" | "infixlinebreakstyle"
                );
            let barred = match (by, kind) {
                (Kind::Mstyle, Kind::Mpadded) => {
                    matches!(*name, "width" | "height" | "depth" | "lspace" | "voffset")
                }
                (Kind::Mstyle, Kind::Mtable) => {
                    matches!(*name, "width" | "height" | "depth" | "align")
                }
                (Kind::Mtr, Kind::Msqrt | Kind::Mroot) => *name == "data-vertical-align",
                _ => false,
            };
            if known && !barred {
                attrs.set_inherited(name, value.clone());
            }
        }
        let upright = !handed(from, "mathvariant").is_some_and(Val::truthy);
        let mut from = Cow::Borrowed(from);
        if kind == Kind::Mtd {
            from.to_mut()
                .retain(|(n, ..)| !matches!(*n, "columnalign" | "rowalign" | "groupalign"));
        }
        if !attrs.has("displaystyle") {
            attrs.set_inherited("displaystyle", display);
        }
        if !attrs.has("scriptlevel") {
            attrs.set_inherited("scriptlevel", f64::from(level));
        }
        if prime {
            self.set_prop(id, "texprimestyle", true);
        }
        if let Some(arity) = kind.arity() {
            let len = self.nodes[id].children.len();
            if if arity == 1 { len == 0 } else { len != arity } {
                self.nodes[id].children.truncate(arity);
                for _ in len..arity {
                    let row = self.bare(Kind::Mrow);
                    self.push(id, row);
                }
            }
        }
        if let Some(align) = kind.break_align().filter(|_| !self.is_embellished(id)) {
            let align = match self.nodes[id].attrs.get(align) {
                Some(value) if value.truthy() => value.clone(),
                _ => s("left"),
            };
            let from = from.to_mut();
            hand(from, "indentalign", kind, align.clone());
            hand(from, "indentshift", kind, s("0"));
            hand(from, "indentalignfirst", kind, align);
            hand(from, "indentshiftfirst", kind, s("0"));
            hand(from, "indentalignlast", kind, s("indentalign"));
            hand(from, "indentshiftlast", kind, s("indentshift"));
        }
        self.hand_down(id, from, display, level, prime)?;
        match kind {
            Kind::Mi => {
                if upright && single_character(&self.nodes[id].text) {
                    self.nodes[id].attrs.set_inherited("mathvariant", "italic");
                }
            }
            Kind::Mo => self.look_up(id),
            _ => {}
        }
        Ok(())
    }

    /// `setChildInheritedAttributes`.
    fn hand_down(
        &mut self,
        id: Id,
        mut from: Cow<'_, Inherited>,
        mut display: bool,
        mut level: i32,
        mut prime: bool,
    ) -> Result<(), Refused> {
        let kind = self.nodes[id].kind;
        if kind.is_token() {
            return Ok(());
        }
        let child = |tree: &Self, at: usize| tree.child(id, at).ok_or(Refused);
        match kind {
            Kind::Math => {
                let attrs = &mut self.nodes[id].attrs;
                display = attrs.truthy("displaystyle") || attrs.is("display", "block");
                hand_all(from.to_mut(), kind, &attrs.explicit);
                attrs.set_inherited("displaystyle", display);
                let row = child(self, 0)?;
                self.inherit(row, &from, display, 0, prime)
            }
            Kind::Mstyle => {
                let attrs = &self.nodes[id].attrs;
                if let Some(value) = attrs.explicit("scriptlevel") {
                    let text = value.text();
                    let number = parse_int(&text).ok_or(Refused)?;
                    if text.trim_start().starts_with(['-', '+']) {
                        level = level.saturating_add(number);
                    } else {
                        level = number;
                    }
                    prime = false;
                }
                if let Some(value) = attrs.explicit("displaystyle") {
                    display = *value == Val::Bool(true);
                    prime = false;
                }
                if let Some(value) = attrs.explicit("data-cramped") {
                    prime = value.truthy();
                }
                if !attrs.explicit.is_empty() {
                    hand_all(from.to_mut(), kind, &attrs.explicit);
                }
                let row = child(self, 0)?;
                self.inherit(row, &from, display, level, prime)
            }
            Kind::Mfrac => {
                if !display || level > 0 {
                    level = level.saturating_add(1);
                }
                let attrs = &self.nodes[id].attrs;
                let aligns = [
                    attrs.get("numalign").cloned().ok_or(Refused)?,
                    attrs.get("denomalign").cloned().ok_or(Refused)?,
                ];
                for (at, align) in aligns.into_iter().enumerate() {
                    let mut from = from.clone().into_owned();
                    if at == 0 {
                        hand(&mut from, "numalign", kind, align.clone());
                    }
                    hand(&mut from, "indentshift", kind, s("0"));
                    hand(&mut from, "indentalignfirst", kind, align);
                    hand(&mut from, "indentshiftfirst", kind, s("0"));
                    hand(&mut from, "indentalignlast", kind, s("indentalign"));
                    hand(&mut from, "indentshiftlast", kind, s("indentshift"));
                    let part = child(self, at)?;
                    self.inherit(part, &from, false, level, prime || at == 1)?;
                }
                Ok(())
            }
            Kind::Msqrt => {
                let row = child(self, 0)?;
                self.inherit(row, &from, display, level, true)
            }
            Kind::Mroot => {
                let (base, root) = (child(self, 0)?, child(self, 1)?);
                self.inherit(base, &from, display, level, true)?;
                self.inherit(root, &from, false, level.saturating_add(2), prime)
            }
            Kind::Msub | Kind::Msup | Kind::Msubsup => {
                let base = child(self, 0)?;
                self.inherit(base, &from, display, level, prime)?;
                level = level.saturating_add(1);
                let first = child(self, 1)?;
                self.inherit(first, &from, false, level, prime || kind != Kind::Msup)?;
                if let Some(second) = self.child(id, 2) {
                    self.inherit(second, &from, false, level, prime)?;
                }
                Ok(())
            }
            Kind::Munder | Kind::Mover | Kind::Munderover => {
                let over = if kind == Kind::Mover { 1 } else { 2 };
                let base = child(self, 0)?;
                let cramped = prime || self.child(id, over).is_some();
                self.inherit(base, &from, display, level, cramped)?;
                // The base may have been a choice, replaced by now.
                let base = child(self, 0)?;
                let force =
                    !display && self.nodes[self.core_mo(base)].attrs.truthy("movablelimits");
                for at in 1..=2 {
                    let Some(script) = self.child(id, at) else {
                        return if at == 1 { Err(Refused) } else { Ok(()) };
                    };
                    let accent = if at == over { "accent" } else { "accentunder" };
                    let inner = self.accent_level(id, accent, force, level);
                    self.inherit(script, &from, false, inner, prime || at != over)?;
                    let script = child(self, at)?;
                    if self.nodes[id].attrs.has(accent) || !self.is_embellished(script) {
                        continue;
                    }
                    let is = self.nodes[self.core_mo(script)].attrs.truthy("accent");
                    self.nodes[id].attrs.set_inherited(accent, is);
                    if is {
                        let level = self.accent_level(id, accent, force, level);
                        self.inherit(script, &Vec::new(), display, level, prime)?;
                    }
                }
                Ok(())
            }
            Kind::Mmultiscripts => {
                let base = child(self, 0)?;
                self.inherit(base, &from, display, level, prime)?;
                level = level.saturating_add(1);
                let (mut prescripts, mut n, mut i) = (false, 0, 1);
                while i < self.nodes[id].children.len() {
                    let script = child(self, i)?;
                    if self.nodes[script].kind == Kind::Mprescripts {
                        if !prescripts {
                            prescripts = true;
                            if i % 2 == 0 {
                                let none = self.bare(Kind::None);
                                self.nodes[none].parent = Some(id);
                                self.nodes[id].children.insert(i, Some(none));
                                i += 1;
                            }
                        }
                    } else {
                        self.inherit(script, &from, false, level, prime || n % 2 == 0)?;
                        n += 1;
                    }
                    i += 1;
                }
                if self.nodes[id].children.len() % 2 == usize::from(prescripts) {
                    let none = self.bare(Kind::None);
                    self.push(id, none);
                    self.inherit(none, &from, false, level, prime)?;
                }
                Ok(())
            }
            Kind::Mtable => {
                self.wrap_children(id, Kind::Mtr);
                let attrs = &self.nodes[id].attrs;
                let display = attrs.explicit("displaystyle").is_some_and(Val::truthy);
                let cramped = attrs.explicit("data-cramped").is_some_and(Val::truthy);
                let align = attrs.get("columnalign").cloned().ok_or(Refused)?;
                let breaks = attrs.get("data-break-align").cloned().ok_or(Refused)?;
                let rows = attrs.text("rowalign").into_owned();
                let mut rows = split(&rows);
                let from = from.to_mut();
                hand(from, "columnalign", kind, align);
                hand(from, "rowalign", kind, s("center"));
                hand(from, "data-break-align", kind, breaks);
                for at in 0..self.nodes[id].children.len() {
                    if let Some(align) = rows.next().filter(|a| !a.is_empty()) {
                        hand(from, "rowalign", kind, align.to_owned().into());
                    }
                    let row = child(self, at)?;
                    self.inherit(row, from, display, level, cramped)?;
                }
                Ok(())
            }
            Kind::Mtr => {
                self.wrap_children(id, Kind::Mtd);
                let attrs = &self.nodes[id].attrs;
                let columns = attrs.text("columnalign").into_owned();
                let breaks = attrs.text("data-break-align").into_owned();
                let (mut columns, mut breaks) = (split(&columns), split(&breaks));
                let align = attrs.get("rowalign").cloned().ok_or(Refused)?;
                let from = from.to_mut();
                hand(from, "rowalign", kind, align);
                hand(from, "columnalign", kind, s("center"));
                hand(from, "data-break-align", kind, s("top"));
                for at in 0..self.nodes[id].children.len() {
                    if let Some(align) = columns.next().filter(|a| !a.is_empty()) {
                        hand(from, "columnalign", kind, align.to_owned().into());
                    }
                    let vertical = match breaks.next().filter(|a| !a.is_empty()) {
                        Some(align) => align.to_owned().into(),
                        None => s("top"),
                    };
                    hand(from, "data-vertical-align", kind, vertical);
                    let cell = child(self, at)?;
                    self.inherit(cell, from, display, level, prime)?;
                }
                Ok(())
            }
            _ => {
                let mut at = 0;
                while at < self.nodes[id].children.len() {
                    let part = child(self, at)?;
                    self.inherit(part, &from, display, level, prime)?;
                    at += 1;
                }
                Ok(())
            }
        }
    }

    fn accent_level(&self, id: Id, accent: &str, force: bool, level: i32) -> i32 {
        if force || !self.nodes[id].attrs.truthy(accent) {
            level.saturating_add(1)
        } else {
            level
        }
    }

    /// Puts the children that are not a `kind` in one.
    fn wrap_children(&mut self, id: Id, kind: Kind) {
        for at in 0..self.nodes[id].children.len() {
            let Some(child) = self.child(id, at) else {
                continue;
            };
            let found = self.nodes[child].kind;
            if found != kind && !(kind == Kind::Mtr && found.is_table_row()) {
                let wrapper = self.bare(kind);
                self.append(wrapper, child);
                self.nodes[wrapper].parent = Some(id);
                self.nodes[id].children[at] = Some(wrapper);
            }
        }
    }
}

/// `addInheritedAttributes` with an element's own attributes.
fn hand_all(list: &mut Inherited, kind: Kind, attrs: &Pairs) {
    for (name, value) in attrs {
        if !matches!(*name, "displaystyle" | "scriptlevel") {
            hand(list, name, kind, value.clone());
        }
    }
}

/// `split`: a list of words, one of them empty for an empty text.
pub(super) fn split(text: &str) -> impl Iterator<Item = &str> {
    let mut words = text.split_whitespace().peekable();
    let empty = words.peek().is_none().then_some("");
    empty.into_iter().chain(words)
}

/// `parseInt` of a short text.
pub(super) fn parse_int(text: &str) -> Option<i32> {
    let text = text.trim_start();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let value: i32 = digits[..end].parse().ok()?;
    Some(if text.starts_with('-') { -value } else { value })
}
