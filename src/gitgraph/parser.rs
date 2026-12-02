use std::collections::{HashMap, HashSet};

use super::{Branch, Commit, CommitType, Direction, GitGraph};
use crate::config::{DiagramConfig, Value};
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{purify, Error, ErrorKind, Result};

/// Parses and evaluates a Mermaid 12.3 GitGraph history.
pub fn parse(src: &str) -> Result<GitGraph> {
    let parts = source::split(src);
    let config =
        DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "gitGraph");
    let prepared = Prepared::new(src);
    let mut p = Parser {
        source: &prepared,
        pos: 0,
    };
    p.newlines();
    let direction = p.header()?;

    let title = config.title.as_deref().map(clean);
    let mut commands = Vec::new();
    let mut authored_ids = HashSet::new();
    let mut metadata = [None, None, None];
    loop {
        p.newlines();
        if p.current().is_none() {
            break;
        }
        let start = p.pos;
        if let Some((slot, text)) = p.metadata()? {
            metadata[slot] = text;
            p.end_statement()?;
            continue;
        }
        let keyword = p.word();
        let command = match keyword.as_str() {
            "commit" => Command::Commit(p.fields("commit")?),
            "branch" => {
                let name = p.reference()?;
                let order = if p.eat("order:") {
                    Some(p.order()?)
                } else {
                    None
                };
                p.end_statement()?;
                Command::Branch(name, order)
            }
            "checkout" | "switch" => {
                let name = p.reference()?;
                p.end_statement()?;
                Command::Checkout(name)
            }
            "merge" => Command::Merge(p.reference()?, p.fields("merge")?),
            "cherry-pick" => Command::CherryPick(p.fields("cherry-pick")?),
            _ => {
                return Err(command_error(
                    &prepared,
                    start,
                    "expected a GitGraph statement",
                ))
            }
        };
        if let Command::Commit(fields) | Command::Merge(_, fields) = &command {
            if let Some(id) = &fields.id {
                authored_ids.insert(id.clone());
            }
        }
        commands.push((start, command));
    }
    let mut state = History::new(&config, authored_ids);
    for (start, command) in commands {
        match command {
            Command::Commit(args) => {
                state.commit(args, CommitType::Normal, Vec::new(), None, None);
                Ok(())
            }
            Command::Branch(name, order) => state.branch(name, order),
            Command::Checkout(name) => state.checkout(&name),
            Command::Merge(name, args) => state.merge(&name, args),
            Command::CherryPick(args) => state.cherry_pick(args),
        }
        .map_err(|message| command_error(&prepared, start, message))?;
    }
    let mut commits: Vec<_> = state.commits.into_values().collect();
    commits.sort_unstable_by_key(|commit| commit.sequence);
    let current_branch = state.branches[state.current].name.clone();
    let [body_title, acc_title, acc_descr] = metadata;
    Ok(GitGraph {
        direction,
        title: body_title.or(title),
        acc_title,
        acc_descr,
        branches: state.branches,
        commits,
        current_branch,
        config,
    })
}

fn command_error(source: &Prepared, pos: usize, message: &str) -> Error {
    let (line, column) = source.line_col(pos);
    Error::new(ErrorKind::Syntax, line, column, message)
}

enum Command {
    Commit(Fields),
    Branch(String, Option<f64>),
    Checkout(String),
    Merge(String, Fields),
    CherryPick(Fields),
}

#[derive(Default)]
struct Fields {
    id: Option<String>,
    message: String,
    marker: Option<CommitType>,
    tags: Vec<String>,
    parent: Option<String>,
}

struct History {
    commits: HashMap<String, Commit>,
    branches: Vec<Branch>,
    branch_index: HashMap<String, usize>,
    current: usize,
    next: usize,
    authored_ids: HashSet<String>,
}

impl History {
    fn new(config: &DiagramConfig, authored_ids: HashSet<String>) -> Self {
        let main = config
            .lookup("gitGraph", "mainBranchName")
            .and_then(Value::as_str)
            .unwrap_or("main")
            .to_string();
        let order = config
            .lookup("gitGraph", "mainBranchOrder")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .unwrap_or(0.0);
        Self {
            commits: HashMap::new(),
            branches: vec![Branch {
                name: main.clone(),
                order,
                head: None,
            }],
            branch_index: HashMap::from([(main, 0)]),
            current: 0,
            next: 0,
            authored_ids,
        }
    }

    fn checkout(&mut self, branch: &str) -> std::result::Result<(), &'static str> {
        self.current = *self
            .branch_index
            .get(branch)
            .ok_or("cannot check out an undeclared branch")?;
        Ok(())
    }

    fn branch(
        &mut self,
        name: String,
        order: Option<f64>,
    ) -> std::result::Result<(), &'static str> {
        if self.branch_index.contains_key(&name) {
            return Err("cannot create an existing branch");
        }
        // `getBranchesAsObjArray`: a branch without an order sorts as
        // `parseFloat(`0.${index}`)`.
        let order =
            order.unwrap_or_else(|| format!("0.{}", self.branches.len()).parse().unwrap_or(0.0));
        self.branch_index.insert(name.clone(), self.branches.len());
        let head = self.branches[self.current].head.clone();
        self.current = self.branches.len();
        self.branches.push(Branch { name, order, head });
        Ok(())
    }

    fn commit(
        &mut self,
        fields: Fields,
        kind: CommitType,
        extra_parents: Vec<String>,
        marker: Option<CommitType>,
        cherry_pick_parent: Option<String>,
    ) {
        let sequence = self.next;
        self.next += 1;
        let explicit_id = fields.id.as_ref().is_some_and(|s| !s.is_empty());
        // Upstream displays a random seven-digit suffix. Use a stable suffix for reproducible SVG.
        let id = fields.id.filter(|s| !s.is_empty()).unwrap_or_else(|| {
            (0..)
                .map(|suffix| format!("{sequence}-{suffix:07}"))
                .find(|id| !self.authored_ids.contains(id))
                .expect("a finite set of reserved IDs cannot exhaust all suffixes")
        });
        let mut parents: Vec<_> = self.branches[self.current].head.iter().cloned().collect();
        parents.extend(extra_parents);
        let commit = Commit {
            id: id.clone(),
            explicit_id,
            message: fields.message,
            sequence,
            kind: if kind == CommitType::Normal {
                fields.marker.unwrap_or(kind)
            } else {
                kind
            },
            marker_override: marker,
            tags: fields.tags,
            parents,
            branch: self.branches[self.current].name.clone(),
            cherry_pick_parent,
        };
        self.branches[self.current].head = Some(id.clone());
        self.commits.insert(id, commit);
    }

    fn merge(&mut self, branch: &str, mut fields: Fields) -> std::result::Result<(), &'static str> {
        let current = &self.branches[self.current];
        if current.name == branch {
            return Err("cannot merge a branch into itself");
        }
        let head = current
            .head
            .as_ref()
            .and_then(|id| self.commits.get(id))
            .ok_or("current branch has no commits")?;
        let other = self
            .branch_index
            .get(branch)
            .ok_or("cannot merge an undeclared branch")?;
        let parent = self.branches[*other]
            .head
            .as_ref()
            .ok_or("branch to merge has no commits")?;
        if head.branch == branch {
            return Err("cannot merge a branch into itself");
        }
        if head.id == *parent {
            return Err("cannot merge branches with the same head");
        }
        if fields
            .id
            .as_ref()
            .is_some_and(|id| self.commits.contains_key(id))
        {
            return Err("merge commit identifier already exists");
        }
        let marker = fields.marker;
        fields.message = format!("merged branch {branch} into {}", current.name);
        self.commit(
            fields,
            CommitType::Merge,
            vec![parent.clone()],
            marker,
            None,
        );
        Ok(())
    }

    fn cherry_pick(&mut self, mut fields: Fields) -> std::result::Result<(), &'static str> {
        let source = fields
            .id
            .take()
            .filter(|id| !id.is_empty())
            .ok_or("cherry-pick requires a source commit identifier")?;
        let commit = self
            .commits
            .get(&source)
            .ok_or("cherry-pick source commit does not exist")?;
        let parent = fields.parent.take().filter(|id| !id.is_empty());
        if parent
            .as_ref()
            .is_some_and(|parent| !commit.parents.contains(parent))
        {
            return Err("cherry-pick requires an immediate source parent");
        }
        if commit.kind == CommitType::Merge && parent.is_none() {
            return Err("cherry-picking a merge requires an immediate source parent");
        }
        let current = &self.branches[self.current];
        if commit.branch == current.name {
            return Err("cherry-pick source is already on the current branch");
        }
        if current.head.is_none() {
            return Err("current branch has no commits");
        }
        fields.message = format!("cherry-picked {} into {}", commit.message, current.name);
        if fields.tags.is_empty() {
            let mut tag = format!("cherry-pick:{source}");
            if let Some(parent) = parent.as_ref().filter(|_| commit.kind == CommitType::Merge) {
                tag.push_str("|parent:");
                tag.push_str(parent);
            }
            fields.tags.push(tag);
        } else {
            fields.tags.retain(|s| !s.is_empty());
        }
        self.commit(fields, CommitType::CherryPick, vec![source], None, parent);
        Ok(())
    }
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn starts(&self, s: &str) -> bool {
        let mut input = self.source.text[self.pos..].iter().copied();
        s.chars().all(|c| input.next() == Some(c))
    }

    fn spaces(&mut self) {
        while matches!(self.current(), Some(' ' | '\t')) {
            self.pos += 1;
        }
        if self.starts("%%") {
            self.advance(|c| c != '\n');
        }
    }

    fn newlines(&mut self) {
        self.spaces();
        while self.current() == Some('\n') {
            self.pos += 1;
            self.spaces();
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        self.spaces();
        if self.starts(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn advance(&mut self, keep: impl Fn(char) -> bool) {
        while self.current().is_some_and(&keep) {
            self.pos += 1;
        }
    }

    fn take(&mut self, keep: impl Fn(char) -> bool) -> String {
        let start = self.pos;
        self.advance(keep);
        self.source.text[start..self.pos].iter().collect()
    }

    fn word(&mut self) -> String {
        self.spaces();
        self.take(|c| c.is_ascii_alphanumeric() || "_-./".contains(c))
    }

    fn error(&self, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn header(&mut self) -> Result<Direction> {
        if self.starts("gitGraph:") {
            self.pos += "gitGraph:".len();
            return Ok(Direction::LeftRight);
        }
        if !self.starts("gitGraph") {
            return Err(self.error("expected a GitGraph header"));
        }
        self.pos += "gitGraph".len();
        if !self.starts("%%") && !self.current().is_some_and(char::is_whitespace) {
            return Err(self.error("expected a GitGraph header"));
        }
        self.spaces();
        if self.eat(":") {
            return Ok(Direction::LeftRight);
        }
        let start = self.pos;
        let direction = match self.word().as_str() {
            "LR" => Direction::LeftRight,
            "TB" => Direction::TopBottom,
            "BT" => Direction::BottomTop,
            _ => {
                self.pos = start;
                return Ok(Direction::LeftRight);
            }
        };
        if !self.eat(":") {
            return Err(self.error("expected `:` after the GitGraph direction"));
        }
        Ok(direction)
    }

    fn end_statement(&mut self) -> Result<()> {
        self.spaces();
        if matches!(self.current(), Some('\n') | None) {
            Ok(())
        } else {
            Err(self.error("expected the end of the GitGraph statement"))
        }
    }

    fn reference(&mut self) -> Result<String> {
        self.spaces();
        if matches!(self.current(), Some('"') | Some('\'')) {
            return self.quoted();
        }
        let name = self.word();
        if !name
            .as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
            || name.bytes().all(|b| b.is_ascii_digit())
            || name.ends_with(['/', '.'])
            || name.starts_with("title")
            || matches!(
                name.as_str(),
                "gitGraph"
                    | "commit"
                    | "branch"
                    | "merge"
                    | "checkout"
                    | "switch"
                    | "cherry-pick"
                    | "LR"
                    | "TB"
                    | "BT"
                    | "NORMAL"
                    | "REVERSE"
                    | "HIGHLIGHT"
            )
        {
            return Err(self.error("expected a branch reference or quoted name"));
        }
        Ok(clean(&name))
    }

    fn order(&mut self) -> Result<f64> {
        self.spaces();
        let text = self.take(|c| c.is_ascii_digit());
        if text.starts_with('0') && text.len() > 1 {
            return Err(self.error("branch order must be an integer"));
        }
        text.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| self.error("expected a nonnegative branch order"))
    }

    fn fields(&mut self, command: &str) -> Result<Fields> {
        let mut fields = Fields::default();
        loop {
            self.spaces();
            if matches!(self.current(), Some('\n') | None) {
                return Ok(fields);
            }
            if self.eat("id:") {
                fields.id = Some(self.quoted()?);
            } else if self.eat("tag:") {
                fields.tags.push(self.quoted()?);
            } else if command != "cherry-pick" && self.eat("type:") {
                fields.marker = Some(match self.word().as_str() {
                    "NORMAL" => CommitType::Normal,
                    "REVERSE" => CommitType::Reverse,
                    "HIGHLIGHT" => CommitType::Highlight,
                    _ => return Err(self.error("expected NORMAL, REVERSE or HIGHLIGHT")),
                });
            } else if command == "commit"
                && (self.eat("msg:") || matches!(self.current(), Some('"') | Some('\'')))
            {
                fields.message = self.quoted()?;
            } else if command == "cherry-pick" && self.eat("parent:") {
                fields.parent = Some(self.quoted()?);
            } else {
                return Err(self.error(format!("unexpected {command} field")));
            }
        }
    }

    fn quoted(&mut self) -> Result<String> {
        self.spaces();
        let Some(quote @ ('"' | '\'')) = self.current() else {
            return Err(self.error("expected a quoted string"));
        };
        self.pos += 1;
        let mut out = String::new();
        while let Some(c) = self.current() {
            self.pos += 1;
            if c == quote {
                return Ok(clean(&out));
            }
            if c == '\\' {
                let Some(next) = self
                    .current()
                    .filter(|c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
                else {
                    break;
                };
                self.pos += 1;
                out.push(match next {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '0' => '\0',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'v' => '\u{b}',
                    c => c,
                });
            } else {
                out.push(c);
            }
        }
        Err(self.error("unterminated quoted string"))
    }

    fn metadata(&mut self) -> Result<Option<(usize, Option<String>)>> {
        if self.starts("title") {
            self.pos += 5;
            if !self.starts("%%") && !matches!(self.current(), None | Some(' ' | '\t' | '\n')) {
                return Err(self.error("expected whitespace after title"));
            }
            return Ok(Some((0, self.line_metadata())));
        }
        if self.starts("accTitle") {
            self.pos += 8;
            if !self.eat(":") {
                return Err(self.error("expected `:` after accTitle"));
            }
            return Ok(Some((1, self.line_metadata())));
        }
        if self.starts("accDescr") {
            self.pos += 8;
            if self.eat(":") {
                return Ok(Some((2, self.line_metadata())));
            }
            self.advance(char::is_whitespace);
            if !self.eat("{") {
                return Err(self.error("expected an accessible description"));
            }
            let raw = self.take(|c| c != '}');
            if !self.eat("}") {
                return Err(self.error("unterminated accessible description"));
            }
            let result = raw
                .lines()
                .map(normalize)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(Some((2, (!result.is_empty()).then(|| clean(&result)))));
        }
        Ok(None)
    }

    fn line_metadata(&mut self) -> Option<String> {
        let start = self.pos;
        while !matches!(self.current(), Some('\n') | None) && !self.starts("%%") {
            self.pos += 1;
        }
        let text = normalize(&self.source.text[start..self.pos].iter().collect::<String>());
        (!text.is_empty()).then(|| clean(&text))
    }
}

fn normalize(text: &str) -> String {
    let mut chars = text.trim().chars().peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if matches!(c, ' ' | '\t') && matches!(chars.peek(), Some(' ' | '\t')) {
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

fn clean(s: &str) -> String {
    decode_entity_markers(&purify::sanitize(s)).into_owned()
}
