//! `layout/core-compatibility.ts`: draws what ZenUML Core reads otherwise than Mermaid as Core
//! draws it. The model keeps what Mermaid reads.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::super::lexer::{lex, T};
use super::super::model::{
    Call, LateAlias, Participant, Section, Stmt, What, ZenumlModel, IMPLICIT_STARTER,
};
use crate::v13::core::parser_kit::chars::is_unicode_letter;
use crate::v13::core::pipeline::limit_error;
use crate::v13::core::svg::style::is_js_space;
use crate::Result;

/// What `NUMERIC_INDEX` finds in the arguments of a call: `name[1]`, `name[1], tail` or
/// `name[1], [emoji] tail`.
struct Index<'a> {
    name: &'a str,
    /// The shortcode, with its brackets, and the name after the comma.
    tail: Option<(Option<&'a str>, &'a str)>,
}

fn is_name_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic() || is_unicode_letter(c as u32)
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || c.is_numeric()
}

/// Splits a name off the start of `text`.
fn split_name(text: &str) -> Option<(&str, &str)> {
    if !text.starts_with(is_name_start) {
        return None;
    }
    Some(text.split_at(text.find(|c| !is_name_char(c)).unwrap_or(text.len())))
}

/// `NUMERIC_INDEX.exec`.
fn match_index(args: &str) -> Option<Index<'_>> {
    let skip = |s: &'_ str| s.len() - s.trim_start_matches(is_js_space).len();
    let (name, rest) = split_name(args)?;
    let rest = rest[skip(rest)..].strip_prefix('[')?;
    let rest = &rest[skip(rest)..];
    let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    if digits.len() == rest.len() {
        return None;
    }
    let rest = digits[skip(digits)..].strip_prefix(']')?;
    if rest.is_empty() {
        return Some(Index { name, tail: None });
    }
    let rest = rest[skip(rest)..].strip_prefix(',')?;
    let mut rest = &rest[skip(rest)..];
    let mut shortcode = None;
    if let Some(inner) = rest.strip_prefix('[') {
        let end = inner.find(']')?;
        let mut chars = inner[..end].chars();
        let ok = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        if !ok {
            return None;
        }
        shortcode = Some(&rest[..end + 2]);
        rest = &inner[end + 1..];
        rest = &rest[skip(rest)..];
    }
    let (tail, after) = split_name(rest)?;
    after.is_empty().then_some(Index {
        name,
        tail: Some((shortcode, tail)),
    })
}

/// `numericIndex`.
fn numeric_index(call: &Call) -> Option<Index<'_>> {
    let assigned = call.assignee.as_deref().is_some_and(|a| !a.is_empty());
    if call.create || assigned || call.has_block || call.from == call.to || call.method.is_empty() {
        return None;
    }
    let index = match_index(call.args.as_deref()?)?;
    let names = [Some(index.name), index.tail.map(|t| t.1)];
    names
        .into_iter()
        .flatten()
        .all(|n| lex(n, 0, &[])[0].kind == T::Ident)
        .then_some(index)
}

fn has_index(statements: &[Stmt]) -> bool {
    statements.iter().any(|s| match &s.what {
        What::Call(c) => numeric_index(c).is_some() || has_index(&c.statements),
        What::Fragment { sections, .. } => sections.iter().any(|s| has_index(&s.statements)),
        _ => false,
    })
}

struct Projection<'m> {
    model: &'m ZenumlModel,
    aliases: HashMap<&'m str, Vec<&'m LateAlias>>,
    removed: HashSet<&'m str>,
    used: HashSet<&'m str>,
    implicit_starter: bool,
    edges: usize,
}

/// `projectCoreCompatibility`: the model to draw. `max_edges` bounds its messages.
pub(super) fn project(model: &ZenumlModel, max_edges: usize) -> Result<Cow<'_, ZenumlModel>> {
    if model.late_aliases.is_empty()
        && model.creation_labels.is_empty()
        && !has_index(&model.statements)
    {
        return Ok(Cow::Borrowed(model));
    }
    let mut p = Projection {
        model,
        aliases: HashMap::new(),
        removed: HashSet::new(),
        used: HashSet::new(),
        implicit_starter: model.has_implicit_starter,
        edges: 0,
    };
    let mut prior: HashMap<&str, Option<&Participant>> = HashMap::new();
    for alias in &model.late_aliases {
        p.aliases.entry(&alias.after).or_default().push(alias);
        prior.entry(&alias.name).or_insert(alias.previous.as_ref());
    }
    let statements = p.statements(&model.statements, None);
    if p.edges > max_edges {
        return Err(limit_error(format!(
            "The diagram has {} messages as ZenUML draws it, over the limit of {max_edges}.",
            p.edges
        )));
    }
    let mut participants = Vec::with_capacity(model.participants.len());
    for part in &model.participants {
        let id = part.id.as_str();
        let used = p.used.contains(id);
        match prior.get(id) {
            Some(Some(previous)) => participants.push((*previous).clone()),
            Some(None) => {
                if used {
                    participants.push(Participant::implied(id, part.ast.clone()));
                }
            }
            None if p.removed.contains(id) && !part.explicit && !used => {}
            None => {
                let mut part = part.clone();
                part.created_by = part
                    .created_by
                    .filter(|ast| !model.creation_labels.contains_key(ast));
                participants.push(part);
            }
        }
    }
    Ok(Cow::Owned(ZenumlModel {
        statements,
        participants,
        has_implicit_starter: p.implicit_starter,
        title: model.title.clone(),
        starter: model.starter.clone(),
        groups: model.groups.clone(),
        ..ZenumlModel::default()
    }))
}

impl<'m> Projection<'m> {
    /// `selfCall`.
    fn self_call(&mut self, ast: &str, method: String, owner: Option<&str>) -> Stmt {
        let starter = self.model.starter.as_deref();
        let from = owner.or(starter).unwrap_or(IMPLICIT_STARTER);
        if from == IMPLICIT_STARTER {
            self.implicit_starter = true;
        }
        self.edges += 1;
        Stmt {
            ast: ast.to_string(),
            comment: None,
            empty_after: 0,
            what: What::Call(Box::new(Call {
                from: from.to_string(),
                to: from.to_string(),
                targets_virtual_starter: owner.is_none() && starter.is_some(),
                method,
                ..Call::default()
            })),
        }
    }

    /// `project`.
    fn statements(&mut self, statements: &'m [Stmt], owner: Option<&'m str>) -> Vec<Stmt> {
        let mut out = Vec::with_capacity(statements.len());
        for stmt in statements {
            self.statement(stmt, owner, &mut out);
            if self.aliases.is_empty() {
                continue;
            }
            for alias in self.aliases.remove(stmt.ast.as_str()).unwrap_or_default() {
                out.push(self.self_call(&alias.ast, alias.name.clone(), owner));
                out.push(self.self_call(&alias.ast, alias.label.clone(), owner));
            }
        }
        out
    }

    fn statement(&mut self, stmt: &'m Stmt, owner: Option<&'m str>, out: &mut Vec<Stmt>) {
        if let (What::Call(call), Some(label)) =
            (&stmt.what, self.model.creation_labels.get(&stmt.ast))
        {
            self.removed.insert(&call.to);
            let mut recovered = self.self_call(&stmt.ast, label.clone(), owner);
            if let What::Call(c) = &mut recovered.what {
                c.args.clone_from(&call.args);
            }
            recovered.comment.clone_from(&stmt.comment);
            out.push(recovered);
            return;
        }
        if let Some((from, to)) = stmt.ends() {
            self.used.insert(from);
            self.used.insert(to);
            self.edges += 1;
        }
        let what = match &stmt.what {
            What::Call(call) => {
                if let Some(index) = numeric_index(call) {
                    self.split_index(stmt, call, &index, owner, out);
                    return;
                }
                let statements = self.statements(&call.statements, Some(&call.to));
                What::Call(Box::new(Call {
                    create: call.create,
                    from: call.from.clone(),
                    to: call.to.clone(),
                    targets_virtual_starter: call.targets_virtual_starter,
                    method: call.method.clone(),
                    args: call.args.clone(),
                    assignee: call.assignee.clone(),
                    assignee_type: call.assignee_type.clone(),
                    has_block: call.has_block,
                    statements,
                }))
            }
            What::Fragment {
                kind,
                label,
                sections,
            } => What::Fragment {
                kind: *kind,
                label: label.clone(),
                sections: sections
                    .iter()
                    .map(|s| Section {
                        kind: s.kind.clone(),
                        label: s.label.clone(),
                        statements: self.statements(&s.statements, owner),
                        ast: s.ast.clone(),
                    })
                    .collect(),
            },
            What::Ref { participants, .. } => {
                self.used.extend(participants.iter().map(String::as_str));
                stmt.what.clone()
            }
            _ => stmt.what.clone(),
        };
        out.push(Stmt {
            ast: stmt.ast.clone(),
            comment: stmt.comment.clone(),
            empty_after: 0,
            what,
        });
    }

    /// `splitNumericIndex`: Core has no index in its expressions, and reads `B.get(a[1])` as
    /// a call of B without a name, then calls of oneself named `get(` and `a`.
    fn split_index(
        &mut self,
        stmt: &Stmt,
        call: &Call,
        index: &Index<'_>,
        owner: Option<&str>,
        out: &mut Vec<Stmt>,
    ) {
        out.push(Stmt {
            ast: stmt.ast.clone(),
            comment: stmt.comment.clone(),
            empty_after: 0,
            what: What::Call(Box::new(Call {
                method: String::new(),
                args: None,
                ..call.clone()
            })),
        });
        out.push(self.self_call(&stmt.ast, format!("{}(", call.method), owner));
        let mut name = self.self_call(&stmt.ast, index.name.to_string(), owner);
        // The failed statement, the opening bracket and the number.
        name.empty_after = 3;
        out.push(name);
        if let Some((shortcode, tail)) = index.tail {
            let label = shortcode.map_or(tail.to_string(), |s| format!("{s} {tail}"));
            out.push(self.self_call(&stmt.ast, label, owner));
        }
    }
}
