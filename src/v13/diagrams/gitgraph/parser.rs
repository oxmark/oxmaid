//! The gitGraph parser and model builder.
//!
//! Ports `src/parser/lexer.ts` and `src/parser/tokens.ts` (the token rules, in Chevrotain's
//! order), `src/parser/parser.ts` (the recursive descent over them) and `src/parser/build.ts`
//! (`GitBuilder`, v12's DB) of `@mermaid-js/diagram-gitgraph`. Every error diagnostic of the
//! TypeScript rejects the source here; warnings (`GIT_DUPLICATE_ID`) are dropped.

use std::collections::{HashMap, HashSet};

use super::{CommitType, Direction, GitBranch, GitCommit, GitModel};
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::shared::parser::common_values::unquote;
use crate::v13::shared::parser::rule::{
    self, escape_id, Scanner, TextValues, Tokens, ACC_DESCR, ACC_TITLE, EOF, FIRST_DIAGRAM_KIND,
    NEWLINE, TITLE,
};
use crate::Result;

const F: u16 = FIRST_DIAGRAM_KIND;
const CHERRY_PICK: u16 = F;
const GIT_GRAPH_COLON: u16 = F + 1;
const HIGHLIGHT: u16 = F + 2;
const GIT_GRAPH: u16 = F + 3;
const CHECKOUT: u16 = F + 4;
const REVERSE: u16 = F + 5;
const PARENT: u16 = F + 6;
const COMMIT: u16 = F + 7;
const NORMAL: u16 = F + 8;
const BRANCH: u16 = F + 9;
const ORDER: u16 = F + 10;
const SWITCH: u16 = F + 11;
const TYPE: u16 = F + 12;
const MERGE: u16 = F + 13;
const MSG: u16 = F + 14;
const TAG: u16 = F + 15;
const ID: u16 = F + 16;
const LR: u16 = F + 17;
const TB: u16 = F + 18;
const BT: u16 = F + 19;
const COLON: u16 = F + 20;
const INT: u16 = F + 24;
const STRING: u16 = F + 25;
const REFERENCE: u16 = F + 27;

/// The keyword rules in Chevrotain's order: word, kind, and whether REFERENCE is its longer
/// alternative.
const KEYWORDS: &[(&str, u16, bool)] = &[
    ("cherry-pick", CHERRY_PICK, true),
    ("gitGraph:", GIT_GRAPH_COLON, false),
    ("HIGHLIGHT", HIGHLIGHT, true),
    ("gitGraph", GIT_GRAPH, true),
    ("checkout", CHECKOUT, true),
    ("REVERSE", REVERSE, true),
    ("parent:", PARENT, false),
    ("commit", COMMIT, true),
    ("NORMAL", NORMAL, true),
    ("branch", BRANCH, true),
    ("order:", ORDER, false),
    ("switch", SWITCH, true),
    ("type:", TYPE, false),
    ("merge", MERGE, true),
    ("msg:", MSG, false),
    ("tag:", TAG, false),
    ("id:", ID, false),
    ("LR", LR, true),
    ("TB", TB, true),
    ("BT", BT, true),
];

const STATEMENTS: [u16; 6] = [COMMIT, BRANCH, MERGE, CHECKOUT, SWITCH, CHERRY_PICK];

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// REFERENCE from a `\w` at `p`: `\w([-./\w]*[-\w])?`.
fn reference(text: &[u8], p: usize) -> usize {
    let mut last = p + 1;
    for (j, &c) in text.iter().enumerate().skip(p + 1) {
        if is_word(c) || c == b'-' {
            last = j + 1;
        } else if c != b'.' && c != b'/' {
            break;
        }
    }
    last
}

fn scan(s: &Scanner<'_>, p: usize) -> Option<(u16, usize)> {
    let b = s.text.as_bytes();
    let c = b[p];
    if c.is_ascii_alphabetic() {
        for &(word, kind, longer) in KEYWORDS {
            if word.as_bytes()[0] != c || !s.text[p..].starts_with(word) {
                continue;
            }
            let q = p + word.len();
            if kind == GIT_GRAPH && !s.boundary(q) {
                continue;
            }
            if longer {
                let r = reference(b, p);
                if r > q {
                    return Some((REFERENCE, r));
                }
            }
            return Some((kind, q));
        }
    }
    if c == b':' {
        return Some((COLON, p + 1));
    }
    if let Some(t) = s.accessibility(p) {
        return Some(t);
    }
    if c.is_ascii_digit() {
        if c == b'0' {
            return Some((INT, p + 1));
        }
        let d = s.digits(p);
        if b.get(d) != Some(&b'.') {
            return Some((INT, d));
        }
        if d - p >= 2 {
            return Some((INT, d - 1));
        }
    }
    if c == b'"' || c == b'\'' {
        if let Some(e) = s.string(p) {
            return Some((STRING, e));
        }
    }
    if is_word(c) {
        return Some((REFERENCE, reference(b, p)));
    }
    None
}

/// The parse failed: Mermaid reports an error diagnostic.
struct Fail(usize);

/// `GitBuilder`'s branch state: `heads` and `config` of the TypeScript, in creation order.
struct BranchState {
    name: String,
    order: f64,
    ast_id: Option<String>,
    head: Option<String>,
}

/// `GitBuilder`.
struct Builder<'a> {
    commits: Vec<GitCommit>,
    by_id: HashMap<String, usize>,
    branches: Vec<BranchState>,
    branch_index: HashMap<String, usize>,
    head: Option<String>,
    current: String,
    seq: usize,
    items: usize,
    max_nodes: usize,
    written: &'a HashSet<String>,
    limit_hit: bool,
}

const GOLDEN: u32 = 0x9e37_79b1;

impl Builder<'_> {
    fn next_id(&self) -> String {
        let mut salt = self.seq as u64 + 1;
        loop {
            let h = (salt as u32).wrapping_mul(GOLDEN);
            let hex = format!("{h:08x}");
            let id = format!("{}-{}", self.seq, &hex[..7]);
            if !self.by_id.contains_key(&id) && !self.written.contains(&id) {
                return id;
            }
            salt += u64::from(GOLDEN);
        }
    }

    fn check_nodes(&mut self) {
        self.items += 1;
        if self.items > self.max_nodes {
            self.limit_hit = true;
        }
    }

    fn add(&mut self, commit: GitCommit) {
        self.head = Some(commit.id.clone());
        let at = self.branch_index[&self.current];
        self.branches[at].head = Some(commit.id.clone());
        match self.by_id.get(&commit.id) {
            Some(&i) => self.commits[i] = commit,
            None => {
                self.by_id.insert(commit.id.clone(), self.commits.len());
                self.commits.push(commit);
            }
        }
        self.check_nodes();
    }

    fn head_of(&self, branch: &str) -> Option<&GitCommit> {
        let b = &self.branches[*self.branch_index.get(branch)?];
        let id = b.head.as_ref()?;
        self.by_id.get(id).map(|&i| &self.commits[i])
    }

    fn commit(
        &mut self,
        id: Option<String>,
        message: String,
        kind: Option<CommitType>,
        tags: Vec<String>,
        ast_id: String,
    ) {
        let given = id.filter(|s| !s.is_empty());
        let custom_id = given.is_some();
        let id = given.unwrap_or_else(|| self.next_id());
        let commit = GitCommit {
            id,
            custom_id,
            message,
            seq: self.seq,
            kind: kind.unwrap_or(CommitType::Normal),
            custom_type: None,
            tags,
            parents: self.head.iter().cloned().collect(),
            branch: self.current.clone(),
            ast_id,
        };
        self.seq += 1;
        self.add(commit);
    }

    fn branch(&mut self, name: String, order: f64, ast_id: String) -> bool {
        if self.branch_index.contains_key(&name) {
            return false;
        }
        self.branch_index.insert(name.clone(), self.branches.len());
        self.branches.push(BranchState {
            name: name.clone(),
            order,
            ast_id: Some(ast_id),
            head: self.head.clone(),
        });
        self.check_nodes();
        self.switch_to(name);
        true
    }

    fn checkout(&mut self, name: String) -> bool {
        if !self.branch_index.contains_key(&name) {
            return false;
        }
        self.switch_to(name);
        true
    }

    fn switch_to(&mut self, name: String) {
        self.head = self.head_of(&name).map(|c| c.id.clone());
        self.current = name;
    }

    fn merge(
        &mut self,
        other: String,
        id: Option<String>,
        kind: Option<CommitType>,
        tags: Vec<String>,
        ast_id: String,
    ) -> bool {
        let current = self.current.clone();
        let current_commit = self
            .head_of(&current)
            .map(|c| (c.id.clone(), c.branch.clone()));
        let other_head = self
            .branch_index
            .get(&other)
            .and_then(|&i| self.branches[i].head.clone());
        let other_commit = self.head_of(&other).map(|c| c.id.clone());
        if let (Some((_, branch)), Some(_)) = (&current_commit, &other_commit) {
            if *branch == other {
                return false;
            }
        }
        if current == other {
            return false;
        }
        let Some((current_id, _)) = current_commit else {
            return false;
        };
        if !self.branch_index.contains_key(&other) {
            return false;
        }
        let Some(other_id) = other_commit else {
            return false;
        };
        if current_id == other_id {
            return false;
        }
        let custom = id.filter(|s| !s.is_empty());
        if let Some(c) = &custom {
            if self.by_id.contains_key(c) {
                return false;
            }
        }
        let parents = match &self.head {
            Some(h) => vec![h.clone(), other_head.unwrap_or_default()],
            None => Vec::new(),
        };
        let commit = GitCommit {
            custom_id: custom.is_some(),
            id: custom.unwrap_or_else(|| self.next_id()),
            message: format!("merged branch {other} into {current}"),
            seq: self.seq,
            kind: CommitType::Merge,
            custom_type: kind,
            tags,
            parents,
            branch: current,
            ast_id,
        };
        self.seq += 1;
        self.add(commit);
        true
    }

    fn cherry_pick(
        &mut self,
        id: Option<String>,
        parent: Option<String>,
        tags: Option<Vec<String>>,
        ast_id: String,
    ) -> bool {
        let source = id
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| self.by_id.get(s))
            .map(|&i| self.commits[i].clone());
        let Some(source) = source else { return false };
        let parent = parent.filter(|p| !p.is_empty());
        if let Some(p) = &parent {
            if !source.parents.contains(p) {
                return false;
            }
        }
        if source.kind == CommitType::Merge && parent.is_none() {
            return false;
        }
        if source.branch == self.current {
            return false;
        }
        if self.head_of(&self.current.clone()).is_none() {
            return false;
        }
        let tag = if source.kind == CommitType::Merge {
            format!(
                "cherry-pick:{}|parent:{}",
                source.id,
                parent.as_deref().unwrap_or("")
            )
        } else {
            format!("cherry-pick:{}", source.id)
        };
        let parents = match &self.head {
            Some(h) => vec![h.clone(), source.id.clone()],
            None => Vec::new(),
        };
        let commit = GitCommit {
            id: self.next_id(),
            custom_id: false,
            message: format!("cherry-picked {} into {}", source.message, self.current),
            seq: self.seq,
            kind: CommitType::CherryPick,
            custom_type: None,
            tags: match tags {
                Some(t) => t.into_iter().filter(|s| !s.is_empty()).collect(),
                None => vec![tag],
            },
            parents,
            branch: self.current.clone(),
            ast_id,
        };
        self.seq += 1;
        self.add(commit);
        true
    }
}

/// `parseGitGraph`, with the plugin's options read from `config`.
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    config: &Map,
    limits: &Limits,
) -> Result<GitModel> {
    let tokens = rule::lex(src, pre.body_start, scan)
        .map_err(|at| syntax_error(src, at, "Unexpected text in a git graph"))?;
    let mut t = Tokens::new(src, tokens);
    let main = config
        .str("gitGraph.mainBranchName")
        .unwrap_or("main")
        .to_string();
    let main_order = config.num("gitGraph.mainBranchOrder").unwrap_or(0.0);
    let written = written_ids(&t);
    let mut b = Builder {
        commits: Vec::new(),
        by_id: HashMap::new(),
        branches: vec![BranchState {
            name: main.clone(),
            order: main_order,
            ast_id: None,
            head: None,
        }],
        branch_index: HashMap::from([(main.clone(), 0)]),
        head: None,
        current: main,
        seq: 0,
        items: 1,
        max_nodes: limits.max_nodes,
        written: &written,
        limit_hit: false,
    };
    let mut texts = TextValues::default();
    let mut ordinals: HashMap<String, u32> = HashMap::new();
    let parsed = document(&mut t, &mut b, &mut texts, &mut ordinals);
    if let Err(Fail(at)) = parsed {
        return Err(syntax_error(src, at, "Unexpected token in a git graph"));
    }
    if b.limit_hit {
        return Err(limit_error(format!(
            "The diagram has more than {} commits and branches, the limit.",
            limits.max_nodes
        )));
    }
    let Builder {
        mut commits,
        branches,
        ..
    } = b;
    commits.sort_by_key(|c| c.seq);
    let mut branches: Vec<GitBranch> = branches
        .into_iter()
        .map(|s| GitBranch {
            name: s.name,
            order: s.order,
            ast_id: s.ast_id,
        })
        .collect();
    branches.sort_by(|a, b| {
        (a.order - b.order)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(GitModel {
        direction: header_direction(&t),
        commits,
        branches,
        title: texts.title(pre),
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}

/// The header's direction (the parse already checked the header).
fn header_direction(t: &Tokens<'_>) -> Direction {
    let mut i = 0;
    while t.tokens[i].kind == NEWLINE {
        i += 1;
    }
    if t.tokens[i].kind == GIT_GRAPH {
        match t.tokens.get(i + 1).map(|k| k.kind) {
            Some(TB) => return Direction::TB,
            Some(BT) => return Direction::BT,
            _ => {}
        }
    }
    Direction::LR
}

/// `writtenIds`: every `id:` value a `commit` or `merge` writes.
fn written_ids(t: &Tokens<'_>) -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut statement = None;
    for j in 0..t.tokens.len().saturating_sub(1) {
        let k = t.tokens[j].kind;
        if k == NEWLINE {
            statement = None;
        } else if STATEMENTS.contains(&k) {
            statement = Some(k);
        } else if k == ID
            && t.tokens[j + 1].kind == STRING
            && matches!(statement, Some(COMMIT | MERGE))
        {
            ids.insert(unquote(t.raw(j + 1)));
        }
    }
    ids
}

type Step = std::result::Result<(), Fail>;

fn fail(t: &Tokens<'_>) -> Fail {
    Fail(t.token().start)
}

fn expect(t: &mut Tokens<'_>, kind: u16) -> std::result::Result<usize, Fail> {
    t.accept(kind).ok_or_else(|| fail(t))
}

/// `EOL: NEWLINE+ | EOF`.
fn eol(t: &mut Tokens<'_>) -> Step {
    if t.line_end() {
        Ok(())
    } else {
        Err(fail(t))
    }
}

fn string(t: &mut Tokens<'_>) -> std::result::Result<String, Fail> {
    let j = expect(t, STRING)?;
    Ok(unquote(t.raw(j)))
}

/// `REFERENCE | STRING`: a branch name.
fn name(t: &mut Tokens<'_>) -> std::result::Result<String, Fail> {
    match t.kind() {
        REFERENCE => {
            let j = t.i;
            t.i += 1;
            Ok(t.raw(j).to_string())
        }
        STRING => string(t),
        _ => Err(fail(t)),
    }
}

fn commit_type(t: &mut Tokens<'_>) -> std::result::Result<CommitType, Fail> {
    let k = match t.kind() {
        NORMAL => CommitType::Normal,
        REVERSE => CommitType::Reverse,
        HIGHLIGHT => CommitType::Highlight,
        _ => return Err(fail(t)),
    };
    t.i += 1;
    Ok(k)
}

fn ordinal(ordinals: &mut HashMap<String, u32>, base: String) -> String {
    let n = ordinals.entry(base.clone()).or_insert(0);
    *n += 1;
    format!("{base}#{n}")
}

fn document(
    t: &mut Tokens<'_>,
    b: &mut Builder<'_>,
    texts: &mut TextValues,
    ordinals: &mut HashMap<String, u32>,
) -> Step {
    // The header: `NEWLINE* ("gitGraph" | "gitGraph" ":" | "gitGraph:" | "gitGraph" Direction ":")`.
    t.skip_newlines();
    match t.kind() {
        GIT_GRAPH_COLON => t.i += 1,
        GIT_GRAPH => {
            t.i += 1;
            match t.kind() {
                COLON => t.i += 1,
                LR | TB | BT => {
                    t.i += 1;
                    expect(t, COLON)?;
                }
                _ => {}
            }
        }
        _ => return Err(fail(t)),
    }
    loop {
        let k = t.kind();
        match k {
            EOF => return Ok(()),
            NEWLINE => t.i += 1,
            COMMIT => commit(t, b, ordinals)?,
            BRANCH => branch(t, b)?,
            MERGE => merge(t, b, ordinals)?,
            CHECKOUT | SWITCH => {
                t.i += 1;
                let at = t.token().start;
                let n = name(t)?;
                eol(t)?;
                if !b.checkout(n) {
                    return Err(Fail(at));
                }
            }
            CHERRY_PICK => cherry_pick(t, b, ordinals)?,
            TITLE | ACC_TITLE | ACC_DESCR => {
                let j = t.i;
                t.i += 1;
                eol(t)?;
                texts.read(t, j);
            }
            _ => return Err(fail(t)),
        }
    }
}

fn commit(t: &mut Tokens<'_>, b: &mut Builder<'_>, ordinals: &mut HashMap<String, u32>) -> Step {
    t.i += 1;
    let mut id = None;
    let mut message = None;
    let mut kind = None;
    let mut tags = Vec::new();
    loop {
        match t.kind() {
            ID => {
                t.i += 1;
                id = Some(string(t)?);
            }
            MSG => {
                t.i += 1;
                message = Some(string(t)?);
            }
            STRING => message = Some(string(t)?),
            TAG => {
                t.i += 1;
                tags.push(string(t)?);
            }
            TYPE => {
                t.i += 1;
                kind = Some(commit_type(t)?);
            }
            _ => break,
        }
    }
    eol(t)?;
    let ast_id = match id.as_deref() {
        Some(v) if !v.is_empty() => t.id(&format!("c:{}", escape_id(v))),
        _ => ordinal(ordinals, "c".into()),
    };
    b.commit(id, message.unwrap_or_default(), kind, tags, ast_id);
    Ok(())
}

fn branch(t: &mut Tokens<'_>, b: &mut Builder<'_>) -> Step {
    t.i += 1;
    let at = t.token().start;
    let n = name(t)?;
    let mut order = None;
    if t.accept(ORDER).is_some() {
        let j = expect(t, INT)?;
        order = Some(t.raw(j).parse::<f64>().unwrap_or(f64::NAN));
    }
    eol(t)?;
    let id = t.id(&format!("b:{}", escape_id(&n)));
    if b.branch(n, order.unwrap_or(0.0), id) {
        Ok(())
    } else {
        Err(Fail(at))
    }
}

fn merge(t: &mut Tokens<'_>, b: &mut Builder<'_>, ordinals: &mut HashMap<String, u32>) -> Step {
    t.i += 1;
    let at = t.token().start;
    let branch = name(t)?;
    let mut id = None;
    let mut kind = None;
    let mut tags = Vec::new();
    loop {
        match t.kind() {
            ID => {
                t.i += 1;
                id = Some(string(t)?);
            }
            TAG => {
                t.i += 1;
                tags.push(string(t)?);
            }
            TYPE => {
                t.i += 1;
                kind = Some(commit_type(t)?);
            }
            _ => break,
        }
    }
    eol(t)?;
    let ast_id = ordinal(ordinals, format!("m:{}", escape_id(&branch)));
    if b.merge(branch, id, kind, tags, ast_id) {
        Ok(())
    } else {
        Err(Fail(at))
    }
}

fn cherry_pick(
    t: &mut Tokens<'_>,
    b: &mut Builder<'_>,
    ordinals: &mut HashMap<String, u32>,
) -> Step {
    let at = t.token().start;
    t.i += 1;
    let mut id = None;
    let mut parent = None;
    let mut tags = Vec::new();
    loop {
        match t.kind() {
            ID => {
                t.i += 1;
                id = Some(string(t)?);
            }
            PARENT => {
                t.i += 1;
                parent = Some(string(t)?);
            }
            TAG => {
                t.i += 1;
                tags.push(string(t)?);
            }
            _ => break,
        }
    }
    eol(t)?;
    let ast_id = ordinal(
        ordinals,
        format!("cp:{}", escape_id(id.as_deref().unwrap_or(""))),
    );
    let tags = (!tags.is_empty()).then_some(tags);
    if b.cherry_pick(id, parent, tags, ast_id) {
        Ok(())
    } else {
        Err(Fail(at))
    }
}
