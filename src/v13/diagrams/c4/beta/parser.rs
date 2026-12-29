//! The c4-beta parser and model builder (`beta/parser.ts`, `beta/build.ts`): recursive descent
//! over the tokens, bodies on a stack. The first error rejects the text, so the recovery paths
//! are not ported; a `style` line whose value cannot be read is dropped, as in Mermaid.

use std::collections::HashMap;

use super::lexer::{lex, Tok, K};
use super::{Element, Kind, Model, Relation, Style};
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::{Error, Result};

const ONE_PER_LINE: &str = "put each statement on a line of its own";
const IN_BODY: &str =
    "a body holds elements only; relations, styles and the rest go outside, and `}` ends it";
const ARROW: &str = "expected an arrow such as `-->`: a relation is `a --> b`";

/// Why a statement stopped: an error, or a `style` line to drop (`DROP`).
enum Stop {
    Error(Error),
    Drop,
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        Stop::Error(e)
    }
}

struct Parser<'s> {
    src: &'s str,
    toks: Vec<Tok>,
    i: usize,
    limits: &'s Limits,
    model: Model,
    /// The elements whose bodies are open, innermost last.
    open: Vec<usize>,
    by_id: HashMap<&'s str, usize>,
    mentions: HashMap<String, usize>,
    /// Each relation's ends in the source, resolved after the whole text.
    ends: Vec<[(&'s str, usize); 2]>,
}

/// `parseC4Beta`.
pub(super) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<Model> {
    let directives = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let mut p = Parser {
        src,
        toks: lex(src, pre.body_start, directives),
        i: 0,
        limits,
        model: Model::default(),
        open: Vec::new(),
        by_id: HashMap::new(),
        mentions: HashMap::new(),
        ends: Vec::new(),
    };
    p.header()?;
    p.document()?;
    p.resolve()?;
    Ok(p.model)
}

impl<'s> Parser<'s> {
    fn tok(&self, j: usize) -> Tok {
        // The last token is `Eof`.
        self.toks[j.min(self.toks.len() - 1)]
    }

    fn kind(&self) -> K {
        self.tok(self.i).k
    }

    fn raw(&self, j: usize) -> &'s str {
        let t = self.tok(j);
        self.src.get(t.s..t.e).unwrap_or("")
    }

    fn error_at(&self, at: usize, message: &str) -> Error {
        syntax_error(self.src, at, message)
    }

    /// `fail`: what was found where `want` was expected.
    fn fail(&self, want: &str) -> Error {
        let t = self.tok(self.i);
        let text = self.raw(self.i);
        if t.k == K::Error {
            let message = match text.chars().next() {
                Some(q @ ('"' | '\'')) => format!("unclosed text: the `{q}` has no closing `{q}`"),
                _ if text.starts_with("accDescr") => {
                    "`accDescr` needs a `:` and a line, or a `{` and a closing `}`".to_string()
                }
                _ if text.starts_with("accTitle") => "expected `:` after `accTitle`".to_string(),
                _ => format!("unexpected character `{text}`"),
            };
            return self.error_at(t.s, &message);
        }
        self.error_at(t.s, want)
    }

    fn expect(&mut self, k: K, want: &str) -> Result<usize> {
        if self.kind() != k {
            return Err(self.fail(want));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn id(&mut self) -> Result<&'s str> {
        let j = self.expect(K::Id, "expected an id, which a statement's word cannot be")?;
        Ok(self.raw(j))
    }

    fn eol(&mut self, hint: &str) -> Result<()> {
        match self.kind() {
            K::Eof => {}
            K::Newline => self.i += 1,
            _ => return Err(self.fail(hint)),
        }
        Ok(())
    }

    /// The text inside a string token's quotes, `\n` a line break and any other `\x` an `x`.
    fn quoted(&mut self, hint: &str) -> Result<String> {
        let j = self.expect(K::Str, hint)?;
        let raw = self.raw(j);
        let inner = &raw[1..raw.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            }
        }
        Ok(out)
    }

    fn mention(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{n}")
        }
    }

    fn header(&mut self) -> Result<()> {
        while self.kind() == K::Newline {
            self.i += 1;
        }
        if self.kind() != K::Id || self.raw(self.i) != "c4-beta" {
            return Err(self.fail("expected `c4-beta`"));
        }
        self.i += 1;
        if self.kind() == K::Id {
            match self.raw(self.i) {
                "context" | "container" | "component" | "deployment" => {}
                "dynamic" => self.model.dynamic = true,
                other => {
                    return Err(self.error_at(
                        self.tok(self.i).s,
                        &format!(
                            "unknown diagram kind `{other}`: use `context`, `container`, `component`, `dynamic` or `deployment`"
                        ),
                    ))
                }
            }
            self.i += 1;
        }
        self.eol(ONE_PER_LINE)
    }

    fn document(&mut self) -> Result<()> {
        loop {
            let k = self.kind();
            if k == K::Eof {
                break;
            }
            if k == K::Newline {
                self.i += 1;
                continue;
            }
            let done = if self.open.is_empty() {
                self.top(k)
            } else {
                self.in_body(k).map_err(Stop::from)
            };
            match done {
                Ok(()) => {}
                Err(Stop::Error(e)) => return Err(e),
                Err(Stop::Drop) => {
                    while !matches!(self.kind(), K::Newline | K::Eof) {
                        self.i += 1;
                    }
                }
            }
        }
        match self.open.last() {
            None => Ok(()),
            Some(&e) => Err(self.error_at(
                self.src.len(),
                &format!(
                    "unclosed body: the `{{` of `{}` has no closing `}}`",
                    self.model.elements[e].id
                ),
            )),
        }
    }

    fn top(&mut self, k: K) -> std::result::Result<(), Stop> {
        let next = self.tok(self.i + 1).k;
        match k {
            K::Id if next.is_arrow() => self.relation()?,
            K::Step => self.relation()?,
            K::Id => match Kind::of(self.raw(self.i)) {
                Some(kind) => self.element(kind)?,
                None if next == K::Id => {
                    return Err(self
                        .error_at(
                            self.tok(self.i).s,
                            &format!("unknown element kind `{}`: use `person`, `softwareSystem`, `container`, `component`, `group`, `deploymentNode` or `infrastructureNode`", self.raw(self.i)),
                        )
                        .into())
                }
                None => {
                    self.i += 1;
                    return Err(self.fail(ARROW).into());
                }
            },
            K::Title | K::AccTitle | K::AccDescr => self.text(k)?,
            K::Direction => self.direction()?,
            K::Legend => self.legend()?,
            K::Style => self.style()?,
            K::Rbrace => return Err(self.fail("no `{` is open to close").into()),
            K::Lbrace => {
                return Err(self
                    .fail("a body starts with `{` at the end of its element line")
                    .into())
            }
            _ => return Err(self.fail("expected a statement").into()),
        }
        Ok(())
    }

    fn in_body(&mut self, k: K) -> Result<()> {
        if k == K::Rbrace {
            self.open.pop();
            self.i += 1;
            return self.eol("put the `}` on a line of its own, with nothing after it");
        }
        match (k == K::Id).then(|| Kind::of(self.raw(self.i))).flatten() {
            Some(kind) if !self.tok(self.i + 1).k.is_arrow() => self.element(kind),
            _ => Err(self.fail(IN_BODY)),
        }
    }

    fn element(&mut self, kind: Kind) -> Result<()> {
        self.i += 1;
        let at = self.tok(self.i).s;
        let id = self.id()?;
        let name = self.quoted("an element has a name in quotes, as in `person user \"User\"`")?;
        let mut e = Element {
            id: id.to_string(),
            kind,
            name,
            description: String::new(),
            technology: String::new(),
            instances: None,
            markdown: Vec::new(),
            tags: Vec::new(),
            parent: self.open.last().copied(),
            boundary: matches!(kind, Kind::Group | Kind::DeploymentNode),
            ast: self.mention(format!("element:{id}")),
        };
        mark(&mut e.markdown, "name", &e.name);
        if self.kind() == K::Str {
            e.description = self.quoted("")?;
            mark(&mut e.markdown, "description", &e.description);
            if self.kind() == K::Str {
                let technology = self.quoted("")?;
                mark(&mut e.markdown, "technology", &technology);
                // `C4BETA_TECHNOLOGY_DROPPED`: a person and a software system have none.
                if !matches!(kind, Kind::Person | Kind::SoftwareSystem) {
                    e.technology = technology;
                }
            }
        }
        if self.kind() == K::Id && self.raw(self.i) == "instances" {
            self.i += 1;
            let n = self.quoted("`instances` takes a number in quotes, as in `instances \"3\"`")?;
            mark(&mut e.markdown, "instances", &n);
            // `C4BETA_INSTANCES_DROPPED`: only a deployment node has instances.
            if kind == Kind::DeploymentNode {
                e.instances = Some(n);
            }
        }
        self.tags(&mut e.tags);
        let index = self.model.elements.len();
        if self.by_id.insert(id, index).is_some() {
            return Err(self.error_at(
                at,
                &format!("the id `{id}` is already declared: every element needs its own id"),
            ));
        }
        if let Some(p) = e.parent {
            self.model.elements[p].boundary = true;
        }
        self.model.elements.push(e);
        if index + 1 > self.limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} elements, the limit.",
                self.limits.max_nodes
            )));
        }
        if self.open.len() > self.limits.max_depth {
            return Err(limit_error(format!(
                "Elements nest deeper than {} levels, the limit.",
                self.limits.max_depth
            )));
        }
        if self.kind() != K::Lbrace {
            return self.eol(
                "an element is `kind id \"name\" \"description\" \"technology\" instances \"n\" :::tag`",
            );
        }
        self.i += 1;
        if self.kind() == K::Rbrace {
            self.i += 1;
            return self.eol(ONE_PER_LINE);
        }
        if self.kind() != K::Eof {
            self.expect(K::Newline, "start the body on the next line")?;
        }
        self.open.push(index);
        Ok(())
    }

    fn tags(&mut self, out: &mut Vec<String>) {
        while self.kind() == K::Tag {
            out.push(self.raw(self.i)[3..].to_string());
            self.i += 1;
        }
    }

    fn relation(&mut self) -> Result<()> {
        let mut step = None;
        if self.kind() == K::Step {
            step = self.raw(self.i).parse::<f64>().ok();
            self.i += 1;
            self.expect(K::Colon, "expected `:` after a step number")?;
        }
        let left_at = self.tok(self.i).s;
        let left = self.id()?;
        let arrow = self.kind();
        if !arrow.is_arrow() {
            return Err(self.fail(ARROW));
        }
        self.i += 1;
        let right_at = self.tok(self.i).s;
        let right = self.id()?;
        let (from, to) = if arrow == K::ArrowLeft {
            ((right, right_at), (left, left_at))
        } else {
            ((left, left_at), (right, right_at))
        };
        let mut r = Relation {
            from: from.0.to_string(),
            to: to.0.to_string(),
            start: arrow == K::ArrowBoth,
            end: arrow != K::ArrowUndirected,
            description: String::new(),
            technology: String::new(),
            // `C4BETA_STEP_IGNORED`: a step counts in a `dynamic` diagram.
            step: step.filter(|_| self.model.dynamic),
            markdown: Vec::new(),
            tags: Vec::new(),
            ast: self.mention(format!("rel:{}->{}", from.0, to.0)),
        };
        if self.kind() == K::Colon {
            self.i += 1;
            r.description =
                self.quoted("a relation label is quoted, as in `a --> b : \"Uses\"`")?;
            mark(&mut r.markdown, "description", &r.description);
            if self.kind() == K::Str {
                r.technology = self.quoted("")?;
                mark(&mut r.markdown, "technology", &r.technology);
            }
        }
        self.tags(&mut r.tags);
        self.model.relations.push(r);
        self.ends.push([from, to]);
        if self.model.relations.len() > self.limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} relations, the limit.",
                self.limits.max_edges
            )));
        }
        self.eol(ONE_PER_LINE)
    }

    fn text(&mut self, k: K) -> Result<()> {
        let raw = self.raw(self.i);
        self.i += 1;
        if k == K::Title {
            self.model.title = Some(js_trim(&raw["title".len()..]).to_string());
        } else {
            let rest = raw.find([':', '{']).map_or("", |i| &raw[i..]);
            let text = match rest.strip_prefix('{') {
                Some(block) => {
                    let block = block.strip_suffix('}').unwrap_or(block);
                    let lines: Vec<String> = block
                        .replace("\r\n", "\n")
                        .split(['\n', '\r'])
                        .map(|l| js_trim(l).to_string())
                        .collect();
                    js_trim(&lines.join("\n")).to_string()
                }
                None => js_trim(rest.get(1..).unwrap_or("")).to_string(),
            };
            if k == K::AccTitle {
                self.model.acc_title = text;
            } else {
                self.model.acc_descr = text;
            }
        }
        self.eol(ONE_PER_LINE)
    }

    fn direction(&mut self) -> Result<()> {
        self.i += 1;
        self.model.direction = match (self.kind(), self.raw(self.i)) {
            (K::Id, "TB") => Dir::TB,
            (K::Id, "BT") => Dir::BT,
            (K::Id, "LR") => Dir::LR,
            (K::Id, "RL") => Dir::RL,
            _ => return Err(self.fail("write `direction TB`, `BT`, `LR` or `RL`")),
        };
        self.i += 1;
        self.eol(ONE_PER_LINE)
    }

    fn legend(&mut self) -> Result<()> {
        self.i += 1;
        self.model.legend = match (self.kind(), self.raw(self.i)) {
            (K::Id, "on") => true,
            (K::Id, "off") => false,
            _ => return Err(self.fail("write `legend on` or `legend off`")),
        };
        self.i += 1;
        self.eol(ONE_PER_LINE)
    }

    /// `style id entry ("," entry)*`; the entries the renderer has no use for are dropped.
    fn style(&mut self) -> std::result::Result<(), Stop> {
        self.i += 1;
        let target = self.id()?.to_string();
        let mut entries = Vec::new();
        loop {
            let key = self.id()?;
            self.expect(
                K::Colon,
                "a style entry is `key:value`, as in `fill:#1f2937`",
            )?;
            if self.stray(self.i)
                || (self.kind() == K::Id
                    && self.tok(self.i + 1).s == self.tok(self.i).e
                    && self.stray(self.i + 1))
            {
                return Err(Stop::Drop);
            }
            let value = if matches!(self.kind(), K::Hex | K::ColorFunction) {
                self.i += 1;
                self.raw(self.i - 1)
            } else {
                self.id()?
            };
            let kept = match key {
                "fill" | "stroke" | "color" => true,
                "line" => matches!(value, "solid" | "dashed" | "dotted"),
                "shape" => value == "cylinder",
                _ => false,
            };
            if kept {
                entries.push((key.to_string(), value.to_string()));
            }
            if self.kind() != K::Comma {
                break;
            }
            self.i += 1;
        }
        self.model.styles.push(Style { target, entries });
        Ok(self.eol(ONE_PER_LINE)?)
    }

    /// `strayAt`: stray characters, not an unclosed text.
    fn stray(&self, j: usize) -> bool {
        self.tok(j).k == K::Error && !self.raw(j).starts_with(['"', '\''])
    }

    /// `C4_UNKNOWN_END`: every relation end names an element.
    fn resolve(&self) -> Result<()> {
        for &(id, at) in self.ends.iter().flatten() {
            if !self.by_id.contains_key(id) {
                return Err(self.error_at(
                    at,
                    &format!("the relation names `{id}`, which is no element: declare it with a statement such as `person {id} \"Name\"`"),
                ));
            }
        }
        Ok(())
    }
}

/// `marked`: notes `field` when its value is a quoted markdown string (`isMarkdownString`).
fn mark(list: &mut Vec<String>, field: &str, v: &str) {
    if v.len() >= 2 && v.starts_with('`') && v.ends_with('`') && !v[1..v.len() - 1].contains('`') {
        list.push(field.to_string());
    }
}
