use std::collections::BTreeMap;

use crate::config::DiagramConfig;
use crate::flowchart::Direction;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

use super::{
    Element, NodeStyle, Relationship, RelationshipType, Requirement, RequirementNode,
    RequirementType, Risk, StyleClass, Verification,
};

/// Parses a Mermaid requirement diagram.
pub fn parse(src: &str) -> Result<Requirement> {
    let source = source::split(src);
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "requirement",
    );
    let mut parser = Parser {
        input: Prepared::new(src),
        pos: 0,
    };
    let mut builder = Builder {
        model: Requirement {
            direction: Direction::TopBottom,
            requirements: Vec::new(),
            elements: Vec::new(),
            relationships: Vec::new(),
            classes: Vec::new(),
            title: config.title.clone(),
            acc_title: None,
            acc_descr: None,
            config,
        },
        requirements: BTreeMap::new(),
        elements: BTreeMap::new(),
        classes: BTreeMap::new(),
    };
    while parser.accessibility(&mut builder.model)? {
        parser.skip();
    }
    if !parser.take_keyword("requirementDiagram") {
        return Err(parser.error("expected a requirementDiagram header"));
    }
    parser.end_line()?;
    while parser.skip() {
        if parser.accessibility(&mut builder.model)? {
            continue;
        }
        if let Some(kind) = parser.choice(REQUIREMENTS) {
            let (name, classes) = parser.declaration()?;
            let mut node = RequirementNode {
                name,
                kind,
                id: None,
                text: None,
                risk: None,
                verification: None,
                style: NodeStyle::default(),
            };
            while parser.field()? {
                if parser.take_keyword("id") {
                    parser.colon()?;
                    node.id.get_or_insert(parser.name()?);
                } else if parser.take_keyword("text") {
                    parser.colon()?;
                    node.text.get_or_insert(parser.name()?);
                } else if parser.take_keyword("risk") {
                    parser.colon()?;
                    let risk = parser
                        .choice(RISKS)
                        .ok_or_else(|| parser.error("risk must be Low, Medium or High"))?;
                    node.risk.get_or_insert(risk);
                } else if parser.take_keyword("verifyMethod") {
                    parser.colon()?;
                    let method = parser
                        .choice(VERIFICATIONS)
                        .ok_or_else(|| parser.error("unknown verification method"))?;
                    node.verification.get_or_insert(method);
                } else {
                    return Err(parser.error("unknown requirement field"));
                }
                parser.end_line()?;
            }
            builder.add_requirement(node, &classes);
        } else if parser.take_keyword("element") {
            let (name, classes) = parser.declaration()?;
            let mut node = Element {
                name,
                kind: None,
                doc_ref: None,
                style: NodeStyle::default(),
            };
            while parser.field()? {
                if parser.take_keyword("type") {
                    parser.colon()?;
                    node.kind.get_or_insert(parser.name()?);
                } else if parser.take_keyword("docref") {
                    parser.colon()?;
                    node.doc_ref.get_or_insert(parser.name()?);
                } else {
                    return Err(parser.error("unknown element field"));
                }
                parser.end_line()?;
            }
            builder.add_element(node, &classes);
        } else if parser.take_keyword("direction") {
            parser.space();
            builder.model.direction = parser
                .choice(DIRECTIONS)
                .ok_or_else(|| parser.error("direction must be TB, BT, LR or RL"))?;
            parser.line();
        } else if parser.take_keyword("classDef") {
            let ids = parser.ids()?;
            let declarations = parser.declarations()?;
            builder.define_classes(ids, &declarations);
        } else if parser.take_keyword("style") {
            let ids = parser.ids()?;
            let declarations = parser.declarations()?;
            for id in ids {
                let Some(style) = builder.style_mut(&id) else {
                    break;
                };
                style.declarations.extend(declarations.iter().cloned());
            }
        } else if parser.take_keyword("class") {
            let names = parser.ids()?;
            let classes = parser.ids()?;
            for name in names {
                builder.assign_classes(&name, &classes);
            }
        } else if parser.take_keyword("title") {
            return Err(parser.error("use front matter to supply a requirement diagram title"));
        } else {
            let source = parser.name()?;
            parser.space();
            if parser.take(":::") {
                let classes = parser.ids()?;
                builder.assign_classes(&source, &classes);
            } else {
                let reversed = parser.take("<-");
                if !reversed && !parser.take("-") {
                    return Err(parser.error("expected a requirement relationship or class"));
                }
                parser.space();
                let kind = parser
                    .choice(RELATIONSHIPS)
                    .ok_or_else(|| parser.error("unknown requirement relationship"))?;
                parser.space();
                if !parser.take(if reversed { "-" } else { "->" }) {
                    return Err(parser.error("relationship requires a single arrow"));
                }
                let target = parser.name()?;
                let (source, target) = if reversed {
                    (target, source)
                } else {
                    (source, target)
                };
                builder.model.relationships.push(Relationship {
                    source,
                    target,
                    kind,
                });
            }
        }
    }
    Ok(builder.model)
}

const REQUIREMENTS: &[(&str, RequirementType)] = &[
    ("requirement", RequirementType::Requirement),
    ("functionalRequirement", RequirementType::Functional),
    ("interfaceRequirement", RequirementType::Interface),
    ("performanceRequirement", RequirementType::Performance),
    ("physicalRequirement", RequirementType::Physical),
    ("designConstraint", RequirementType::DesignConstraint),
];
const DIRECTIONS: &[(&str, Direction)] = &[
    ("TB", Direction::TopBottom),
    ("BT", Direction::BottomTop),
    ("LR", Direction::LeftRight),
    ("RL", Direction::RightLeft),
];
const RISKS: &[(&str, Risk)] = &[
    ("low", Risk::Low),
    ("medium", Risk::Medium),
    ("high", Risk::High),
];
const VERIFICATIONS: &[(&str, Verification)] = &[
    ("analysis", Verification::Analysis),
    ("demonstration", Verification::Demonstration),
    ("inspection", Verification::Inspection),
    ("test", Verification::Test),
];
const RELATIONSHIPS: &[(&str, RelationshipType)] = &[
    ("contains", RelationshipType::Contains),
    ("copies", RelationshipType::Copies),
    ("derives", RelationshipType::Derives),
    ("satisfies", RelationshipType::Satisfies),
    ("verifies", RelationshipType::Verifies),
    ("refines", RelationshipType::Refines),
    ("traces", RelationshipType::Traces),
];

struct Builder {
    model: Requirement,
    requirements: BTreeMap<String, usize>,
    elements: BTreeMap<String, usize>,
    classes: BTreeMap<String, usize>,
}

impl Builder {
    fn add_requirement(&mut self, node: RequirementNode, classes: &[String]) {
        let name = node.name.clone();
        self.requirements.entry(name.clone()).or_insert_with(|| {
            let i = self.model.requirements.len();
            self.model.requirements.push(node);
            i
        });
        self.assign_classes(&name, classes);
    }

    fn add_element(&mut self, node: Element, classes: &[String]) {
        let name = node.name.clone();
        self.elements.entry(name.clone()).or_insert_with(|| {
            let i = self.model.elements.len();
            self.model.elements.push(node);
            i
        });
        self.assign_classes(&name, classes);
    }

    fn style_mut(&mut self, id: &str) -> Option<&mut NodeStyle> {
        if let Some(&i) = self.requirements.get(id) {
            Some(&mut self.model.requirements[i].style)
        } else {
            let i = *self.elements.get(id)?;
            Some(&mut self.model.elements[i].style)
        }
    }

    fn assign_classes(&mut self, name: &str, classes: &[String]) {
        for class in classes {
            let declarations = self
                .classes
                .get(class)
                .map(|&idx| self.model.classes[idx].declarations.clone());
            if let Some(style) = self.style_mut(name) {
                style.classes.push(class.clone());
                if let Some(declarations) = declarations {
                    style.declarations.extend(declarations);
                }
            }
        }
    }

    fn define_classes(&mut self, names: Vec<String>, declarations: &[String]) {
        for name in names {
            let index = *self.classes.entry(name.clone()).or_insert_with(|| {
                let i = self.model.classes.len();
                self.model.classes.push(StyleClass {
                    name: name.clone(),
                    declarations: Vec::new(),
                });
                i
            });
            self.model.classes[index]
                .declarations
                .extend(declarations.iter().cloned());
            let styles = self
                .model
                .requirements
                .iter_mut()
                .map(|node| &mut node.style)
                .chain(self.model.elements.iter_mut().map(|node| &mut node.style));
            for style in styles.filter(|style| style.classes.contains(&name)) {
                style.declarations.extend(declarations.iter().cloned());
            }
        }
    }
}

struct Parser {
    input: Prepared,
    pos: usize,
}

impl Parser {
    fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }

    fn at(&self, text: &str) -> bool {
        let mut remaining = self.input.text[self.pos..].iter();
        text.chars().all(|c| {
            remaining
                .next()
                .is_some_and(|next| next.eq_ignore_ascii_case(&c))
        })
    }

    fn take(&mut self, text: &str) -> bool {
        if self.at(text) {
            self.pos += text.len();
            true
        } else {
            false
        }
    }

    fn take_keyword(&mut self, text: &str) -> bool {
        if self
            .input
            .text
            .get(self.pos + text.len())
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            return false;
        }
        self.take(text)
    }

    fn choice<T: Copy>(&mut self, values: &[(&str, T)]) -> Option<T> {
        values
            .iter()
            .find_map(|&(text, value)| self.take_keyword(text).then_some(value))
    }

    fn error(&self, message: &str) -> Error {
        let (line, column) = self.input.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn advance(&mut self, accept: impl Fn(char) -> bool) {
        self.pos += self.input.text[self.pos..]
            .iter()
            .take_while(|&&c| accept(c))
            .count();
    }

    fn text(&self, start: usize) -> String {
        self.input.text[start..self.pos].iter().collect()
    }

    fn space(&mut self) {
        self.advance(|c| c.is_whitespace() && c != '\n');
    }

    fn line(&mut self) {
        self.advance(|c| c != '\n');
    }

    fn skip(&mut self) -> bool {
        loop {
            self.advance(char::is_whitespace);
            if self.at("%%") || self.at("#") {
                self.line();
            } else {
                return self.current().is_some();
            }
        }
    }

    fn end_line(&mut self) -> Result<()> {
        self.space();
        if self.at("%%") || self.at("#") {
            self.line();
        }
        if self.take("\n") {
            Ok(())
        } else {
            Err(self.error("expected a newline"))
        }
    }

    fn accessibility(&mut self, model: &mut Requirement) -> Result<bool> {
        let is_title = self.take_keyword("accTitle");
        if !is_title && !self.take_keyword("accDescr") {
            return Ok(false);
        }
        self.advance(char::is_whitespace);
        if !is_title && self.take("{") {
            let start = self.pos;
            self.advance(|c| c != '}');
            let text = self.text(start);
            if !self.take("}") {
                return Err(self.error("unclosed accDescr block"));
            }
            model.acc_descr = Some(
                text.trim()
                    .lines()
                    .map(str::trim_start)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        } else {
            self.colon()?;
            self.advance(char::is_whitespace);
            let start = self.pos;
            self.line();
            let value = self.text(start).trim().to_owned();
            if is_title {
                model.acc_title = Some(value);
            } else {
                model.acc_descr = Some(value);
            }
        }
        Ok(true)
    }

    fn colon(&mut self) -> Result<()> {
        self.space();
        if !self.take(":") {
            return Err(self.error("expected ':'"));
        }
        self.space();
        Ok(())
    }

    fn quoted(&mut self) -> Result<String> {
        self.pos += 1;
        let start = self.pos;
        self.advance(|c| c != '"');
        let text = self.text(start);
        if self.take("\"") && !text.is_empty() {
            Ok(text)
        } else {
            Err(self.error("expected a nonempty quoted value"))
        }
    }

    fn name(&mut self) -> Result<String> {
        self.space();
        if self.at("\"") {
            return self.quoted();
        }
        let start = self.pos;
        if !self
            .current()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(self.error("expected a requirement name or value"));
        }
        self.advance(|c| !matches!(c, ':' | ',' | '\n' | '{' | '<' | '>' | '-' | '='));
        Ok(self.text(start).trim_end().to_owned())
    }

    fn ids(&mut self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        loop {
            self.space();
            let id = if self.at("\"") {
                self.quoted()?
            } else {
                let start = self.pos;
                self.advance(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
                if self.pos == start {
                    return Err(self.error("expected a node or class name"));
                }
                self.text(start)
            };
            ids.push(id);
            self.space();
            if !self.take(",") {
                return Ok(ids);
            }
        }
    }

    fn declarations(&mut self) -> Result<Vec<String>> {
        let start = self.pos;
        self.line();
        let text = self.text(start);
        let mut start = 0;
        let mut parentheses = 0usize;
        let mut declarations = Vec::new();
        for (at, c) in text.char_indices() {
            match c {
                '(' => parentheses += 1,
                ')' => parentheses = parentheses.saturating_sub(1),
                ',' | ';' if parentheses == 0 => {
                    if let Some(style) = declaration(&text[start..at]) {
                        declarations.push(style);
                    }
                    start = at + 1;
                }
                _ => {}
            }
        }
        declarations.extend(declaration(&text[start..]));
        if declarations.is_empty() {
            Err(self.error("expected CSS declarations"))
        } else {
            Ok(declarations)
        }
    }

    fn declaration(&mut self) -> Result<(String, Vec<String>)> {
        let name = self.name()?;
        self.space();
        let classes = if self.take(":::") {
            self.ids()?
        } else {
            Vec::new()
        };
        self.space();
        if !self.take("{") {
            return Err(self.error("expected '{' to open a requirement or element"));
        }
        self.end_line()?;
        Ok((name, classes))
    }

    fn field(&mut self) -> Result<bool> {
        if !self.skip() {
            return Err(self.error("unclosed requirement or element"));
        }
        Ok(!self.take("}"))
    }
}

fn declaration(input: &str) -> Option<String> {
    let (property, value) = input.split_once(':')?;
    Some(format!("{}:{}", property.trim(), value.trim()))
}
