//! MathJax's TeX input: `input/tex/**`, with the packages Mermaid loads (`base`, `ams`,
//! `amscd`, `boldsymbol`, `cancel`, `color`, `enclose`, `mathtools`, `verb` and its own
//! KaTeX aliases).

mod columns;
mod commands;
mod environments;
mod filters;
mod items;
mod tables;
mod text;

use super::mml::{class, is_letter, range, Id, Kind, Tree, Val};
use super::{Cost, Refused};
use items::{ArrayItem, Item, ItemKind};
use std::borrow::Cow;
use tables::{Entry, CHARACTERS, DELIMITERS, ENVIRONMENTS, F, MACROS};
use text::is_space;

type Res<T = ()> = Result<T, Refused>;
/// Attributes and properties given to a new element.
type Def<'a> = &'a [(&'static str, Val)];

/// `maxBuffer`, in UTF-16 units.
const MAX_BUFFER: usize = 5 * 1024;
/// `maxMacros`, for each piece of TeX.
const MAX_MACROS: usize = 1000;
/// How deep arguments, groups and environments may nest, all together.
const MAX_DEPTH: usize = 60;
/// The bytes of TeX one formula can make the parser read, copy or expand: MathJax sets no limit,
/// and `\overbracket` doubles its argument at each level.
const MAX_WORK: usize = 20_000_000;

/// The pattern an identifier of several letters follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Letters {
    #[default]
    Single,
    /// `identifierPattern`.
    Word,
    /// `operatornamePattern`.
    Operator,
}

/// `stack.env`: what a group hands to the TeX inside it.
#[derive(Debug, Clone, Default)]
struct Env {
    font: Option<&'static str>,
    italic: Option<&'static str>,
    letters: Letters,
    no_auto_op: bool,
    operator_letters: bool,
    color: Option<String>,
    bold: bool,
    in_root: bool,
    hsize: Option<String>,
    cd_width: Option<String>,
    cd_height: Option<String>,
    /// `spreadlines`, while its `\end` is read.
    closing: bool,
}

/// What the pieces of one formula share: `ParseOptions`.
#[derive(Debug, Default)]
struct Config {
    tree: Tree,
    depth: usize,
    work: usize,
    labelled: bool,
    inline: bool,
}

/// `TexParser`: reads one piece of TeX.
struct Parser<'c> {
    cfg: &'c mut Config,
    s: String,
    i: usize,
    macros: usize,
    stack: Vec<Item>,
    envs: Vec<Env>,
    env: usize,
    left_root: Option<String>,
    up_root: Option<String>,
}

/// What reading a piece of TeX gives.
struct Piece {
    node: Id,
    hsize: Option<String>,
    left_root: Option<String>,
    up_root: Option<String>,
}

/// Reads `tex` in display mode into a `math` element.
pub(super) fn parse(tex: &str, cost: &Cost) -> Res<(Tree, Id)> {
    let mut cfg = Config::default();
    let root = parse_into(&mut cfg, tex);
    cost.add(cfg.work / 16 + cfg.tree.cost());
    let root = root?;
    if cfg.tree.failed {
        return Err(Refused);
    }
    Ok((cfg.tree, root))
}

fn parse_into(cfg: &mut Config, tex: &str) -> Res<Id> {
    let piece = read(cfg, tex.to_owned(), Env::default())?;
    let root = cfg.tree.node(Kind::Math, &[piece.node]);
    if !cfg.inline {
        cfg.tree.set(root, "display", "block");
    }
    filters::run(&mut cfg.tree, root, !cfg.inline)?;
    if let Some(width) = piece.hsize {
        cfg.tree.set(root, "maxwidth", width);
        cfg.tree.set(root, "overflow", "linebreak");
    }
    Ok(root)
}

fn read(cfg: &mut Config, tex: String, env: Env) -> Res<Piece> {
    cfg.depth += 1;
    cfg.work += tex.len() + 64;
    if cfg.depth > MAX_DEPTH || cfg.work > MAX_WORK || cfg.tree.is_full() {
        return Err(Refused);
    }
    let mut parser = Parser {
        cfg,
        s: tex,
        i: 0,
        macros: 0,
        stack: vec![Item::new(ItemKind::Start)],
        envs: vec![env],
        env: 0,
        left_root: None,
        up_root: None,
    };
    while parser.i < parser.s.len() {
        parser.character()?;
    }
    parser.push(Item::new(ItemKind::Stop))?;
    let node = parser
        .stack
        .last()
        .and_then(|top| top.nodes.last().copied());
    let piece = Piece {
        node: node.ok_or(Refused)?,
        hsize: parser.envs[0].hsize.take(),
        left_root: parser.left_root.take(),
        up_root: parser.up_root.take(),
    };
    parser.cfg.depth -= 1;
    Ok(piece)
}

fn look_up(table: &'static [Entry], name: &str) -> Option<&'static Entry> {
    let at = table.binary_search_by(|entry| entry.0.cmp(name)).ok()?;
    Some(&table[at])
}

/// An argument of a command's entry, unless it is `null` or missing.
fn arg(args: &[&'static str], at: usize) -> Option<&'static str> {
    args.get(at).copied().filter(|a| *a != "~")
}

/// The character a delimiter stands for, empty for `.`.
fn delimiter(name: &str) -> Option<&'static str> {
    look_up(DELIMITERS, name).and_then(|entry| entry.2.first().copied())
}

/// The attributes of a symbol's entry, after its character.
fn attributes(args: &'static [&'static str]) -> Vec<(&'static str, Val)> {
    args.get(1..)
        .unwrap_or_default()
        .chunks_exact(2)
        .map(|pair| {
            let value = match pair[1] {
                "true" => true.into(),
                "false" => false.into(),
                text if pair[0] == "texClass" => text.parse().unwrap_or(0.0).into(),
                text => text.into(),
            };
            (pair[0], value)
        })
        .collect()
}

impl Parser<'_> {
    // Text.

    fn env(&self) -> &Env {
        &self.envs[self.env]
    }

    fn env_mut(&mut self) -> &mut Env {
        &mut self.envs[self.env]
    }

    /// The text still to read.
    fn rest(&self) -> &str {
        self.s.get(self.i..).unwrap_or("")
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Steps over one character, if there is one.
    fn step(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += c.len_utf8();
        Some(c)
    }

    /// `GetNext`: the next character that is not a space, which is not taken.
    fn next(&mut self) -> Option<char> {
        while let Some(c) = self.peek() {
            if !is_space(c) {
                return Some(c);
            }
            self.i += c.len_utf8();
        }
        None
    }

    /// `parser.string = head + rest`: reads `head` before what is left.
    fn rewrite(&mut self, head: &str, tail: usize) -> Res {
        let s = self.join(head, self.s.get(tail..).unwrap_or(""))?;
        self.s = s;
        self.i = 0;
        Ok(())
    }

    /// `ParseUtil.addArgs`.
    fn join(&self, a: &str, b: &str) -> Res<String> {
        text::join(a, b)
    }

    fn check_macros(&mut self) -> Res {
        self.macros += 1;
        self.cfg.work += self.s.len();
        if self.macros > MAX_MACROS || self.cfg.work > MAX_WORK {
            return Err(Refused);
        }
        Ok(())
    }

    /// `GetCS`: the name of a command, its backslash read.
    fn control(&mut self) -> String {
        let rest = self.rest();
        let letters = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        if letters > 0 {
            let name = rest[..letters].to_owned();
            self.i += letters;
            if self.rest().starts_with(' ') {
                self.i += 1;
            }
            return name;
        }
        match self.step() {
            Some(c) if !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') => c.to_string(),
            _ => " ".to_owned(),
        }
    }

    /// `GetArgument`.
    fn argument(&mut self) -> Res<String> {
        match self.next() {
            None | Some('}') => Err(Refused),
            Some('\\') => {
                self.i += 1;
                Ok(format!("\\{}", self.control()))
            }
            Some('{') => {
                self.i += 1;
                let start = self.i;
                let mut depth = 1;
                while let Some(c) = self.step() {
                    match c {
                        '\\' => {
                            self.step();
                        }
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                return Ok(self.s[start..self.i - 1].to_owned());
                            }
                        }
                        _ => {}
                    }
                }
                Err(Refused)
            }
            Some(c) => {
                self.i += c.len_utf8();
                Ok(c.to_string())
            }
        }
    }

    /// `GetBrackets`: an optional argument.
    fn brackets(&mut self) -> Res<Option<String>> {
        if self.next() != Some('[') {
            return Ok(None);
        }
        self.i += 1;
        let start = self.i;
        let mut depth = 0;
        while let Some(c) = self.step() {
            match c {
                '{' => depth += 1,
                '\\' => {
                    self.step();
                }
                '}' if depth == 0 => return Err(Refused),
                '}' => depth -= 1,
                ']' if depth == 0 => return Ok(Some(self.s[start..self.i - 1].to_owned())),
                _ => {}
            }
        }
        Err(Refused)
    }

    fn brackets_or(&mut self, default: &str) -> Res<String> {
        Ok(self.brackets()?.unwrap_or_else(|| default.to_owned()))
    }

    /// `GetDelimiter`: the character of a delimiter.
    fn get_delimiter(&mut self, braces: bool) -> Res<&'static str> {
        let name = match self.next() {
            None => return Err(Refused),
            Some('\\') => {
                self.i += 1;
                format!("\\{}", self.control())
            }
            Some('{') if braces => text::trim(&self.argument()?).to_owned(),
            Some(c) => {
                self.i += c.len_utf8();
                c.to_string()
            }
        };
        delimiter(&name).ok_or(Refused)
    }

    /// `GetDelimiterArg`: a delimiter as it is written, or nothing.
    fn delimiter_argument(&mut self) -> Res<Option<String>> {
        let name = text::trim_spaces(&self.argument()?).into_owned();
        if name.is_empty() {
            return Ok(None);
        }
        delimiter(&name).ok_or(Refused)?;
        Ok(Some(name))
    }

    /// `GetDimen`.
    fn dimen(&mut self) -> Res<String> {
        if self.next() == Some('{') {
            let dimen = self.argument()?;
            let (value, unit, _) = text::match_dimen(&dimen, false).ok_or(Refused)?;
            return Ok(value + unit);
        }
        let (value, unit, len) = text::match_dimen(self.rest(), true).ok_or(Refused)?;
        self.i += len;
        Ok(value + unit)
    }

    /// `GetUpTo`: what is written before `token`.
    fn up_to(&mut self, token: &str) -> Res<String> {
        self.next();
        let start = self.i;
        let mut depth = 0;
        while self.i < self.s.len() {
            let at = self.i;
            let found = match self.next() {
                None => break,
                Some('\\') => {
                    self.i += 1;
                    format!("\\{}", self.control())
                }
                Some(c) => {
                    self.i += c.len_utf8();
                    match c {
                        '{' => depth += 1,
                        '}' if depth == 0 => return Err(Refused),
                        '}' => depth -= 1,
                        _ => {}
                    }
                    c.to_string()
                }
            };
            if depth == 0 && found == token {
                return Ok(self.s[start..at].to_owned());
            }
        }
        Err(Refused)
    }

    /// `GetStar`.
    fn star(&mut self) -> bool {
        let star = self.next() == Some('*');
        if star {
            self.i += 1;
        }
        star
    }

    // Pieces.

    /// Reads `tex` on its own.
    fn read(&mut self, tex: impl Into<String>, env: Env) -> Res<Piece> {
        read(self.cfg, tex.into(), env)
    }

    /// Reads `tex` as if it stood here.
    fn inner(&mut self, tex: impl Into<String>) -> Res<Id> {
        let env = self.env().clone();
        Ok(self.read(tex, env)?.node)
    }

    /// `ParseArg`.
    fn parse_argument(&mut self) -> Res<Id> {
        let tex = self.argument()?;
        self.inner(tex)
    }

    // Elements.

    /// `NodeUtil.setProperties`.
    fn define(&mut self, id: Id, def: Def<'_>) {
        for (name, value) in def {
            let tree = &mut self.cfg.tree;
            match *name {
                "texClass" => {
                    if let Val::Num(n) = value {
                        tree.set_class(id, *n as i8);
                    }
                }
                "movablelimits" => {
                    tree.set_prop(id, name, value.clone());
                    if matches!(tree[id].kind, Kind::Mo | Kind::Mstyle) {
                        tree.set(id, name, value.clone());
                    }
                }
                "autoOP" | "movesupsub" | "useHeight" | "variantForm" | "mathaccent" | "open"
                | "close" => tree.set_prop(id, name, value.clone()),
                _ => tree.set(id, name, value.clone()),
            }
        }
    }

    /// `create('node', …)`.
    fn node(&mut self, kind: Kind, children: &[Id], def: Def<'_>) -> Id {
        let id = self.cfg.tree.node(kind, children);
        self.define(id, def);
        id
    }

    /// `create('token', …)`: `\boldsymbol` makes it bold, except for text.
    fn token(&mut self, kind: Kind, text: impl Into<String>, def: Def<'_>) -> Id {
        let id = self.cfg.tree.token(kind, text);
        self.define(id, def);
        if kind != Kind::Mtext && self.env().bold {
            self.cfg.tree.set_prop(id, "fixBold", true);
        }
        id
    }

    /// A row of `nodes`, unless there is just one.
    fn row(&mut self, kind: Kind, nodes: &[Id]) -> Id {
        match nodes {
            [node] => *node,
            _ => self.cfg.tree.node(kind, nodes),
        }
    }

    fn font_def(&self) -> Vec<(&'static str, Val)> {
        match self.env().font {
            Some(font) if !font.is_empty() => vec![("mathvariant", font.into())],
            _ => Vec::new(),
        }
    }

    // Stack.

    /// `Push`: an inferred row gives its children.
    fn push_node(&mut self, id: Id) -> Res {
        if self.cfg.tree[id].kind == Kind::Inferred {
            for child in self.cfg.tree[id].children.clone().into_iter().flatten() {
                self.push(Item::node(child))?;
            }
            return Ok(());
        }
        self.push(Item::node(id))
    }

    fn push_all(&mut self, ids: &[Id]) -> Res {
        ids.iter().try_for_each(|&id| self.push(Item::node(id)))
    }

    /// `parser.create(…)` of a token, then `Push`.
    fn push_token(&mut self, kind: Kind, text: impl Into<String>, def: Def<'_>) -> Res {
        let id = self.token(kind, text, def);
        self.push_node(id)
    }

    fn top(&self) -> Res<&Item> {
        self.stack.last().ok_or(Refused)
    }

    fn top_mut(&mut self) -> Res<&mut Item> {
        self.stack.last_mut().ok_or(Refused)
    }

    /// The table being read, if the last item is one.
    fn table(&mut self) -> Option<(&mut Vec<Id>, &mut ArrayItem)> {
        match self.stack.last_mut() {
            Some(Item {
                nodes,
                kind: ItemKind::Array(array),
                ..
            }) => Some((nodes, array)),
            _ => None,
        }
    }

    /// `stack.Pop`.
    fn pop(&mut self) -> Option<Item> {
        let item = self.stack.pop();
        self.leave();
        item
    }

    /// Goes back to the environment of the last item.
    fn leave(&mut self) {
        self.env = match self.stack.last() {
            Some(top) => top.env,
            None => {
                self.envs.push(Env::default());
                self.envs.len() - 1
            }
        };
    }

    // Characters.

    fn character(&mut self) -> Res {
        let Some(c) = self.step() else { return Ok(()) };
        if c == '\\' {
            return self.command();
        }
        if c.is_ascii_alphabetic() {
            return self.variable(c);
        }
        if matches!(c, '0'..='9' | '.' | ',') && self.digit()? {
            return Ok(());
        }
        if matches!(c, '-' | '*') && self.env().operator_letters {
            return self.variable(c);
        }
        let name = c.encode_utf8(&mut [0; 4]).to_owned();
        match look_up(CHARACTERS, &name) {
            Some(entry) => self.run(entry, &name),
            None => self.other(c),
        }
    }

    fn command(&mut self) -> Res {
        let name = self.control();
        let entry = look_up(MACROS, &name).ok_or(Refused)?;
        self.run(entry, &format!("\\{}", entry.0))
    }

    /// `ParseMethods.variable`.
    fn variable(&mut self, c: char) -> Res {
        let mut def = self.font_def();
        let env = self.env();
        let mut name = c.to_string();
        if env.letters != Letters::Single && env.font != Some("") {
            let operator = env.letters == Letters::Operator;
            let start = self.i - c.len_utf8();
            let word = &self.s[start..];
            let end = word
                .find(|c: char| {
                    !(c.is_ascii_alphabetic()
                        || operator && (c.is_ascii_digit() || matches!(c, '-' | '*')))
                })
                .unwrap_or(word.len());
            if end > 0 {
                name = word[..end].to_owned();
                if env.font == Some("normal") && env.no_auto_op && end > 1 {
                    def.push(("autoOP", false.into()));
                }
                self.i = start + end;
            }
        }
        self.push_token(Kind::Mi, name, &def)
    }

    /// `ParseMethods.digit`.
    fn digit(&mut self) -> Res<bool> {
        let start = self.i - 1;
        let Some(len) = text::number(&self.s[start..]) else {
            return Ok(false);
        };
        let number = self.s[start..start + len].replace(['{', '}'], "");
        self.i = start + len;
        let def = self.font_def();
        self.push_token(Kind::Mn, number, &def)?;
        Ok(true)
    }

    /// `Other`: a character no table has.
    fn other(&mut self, c: char) -> Res {
        let mut def = self.font_def();
        let text = match c {
            '-' => '\u{2212}',
            '*' => '\u{2217}',
            '`' => '\u{2018}',
            c => c,
        };
        let (_, kind, upright) = range(c.encode_utf8(&mut [0; 4]));
        let style = if !is_letter(c) {
            ""
        } else if matches!(c, '\u{391}'..='\u{3A9}' | '\u{3F4}') {
            "normal"
        } else {
            self.env().italic.unwrap_or("")
        };
        let variant = match style {
            _ if upright => "normal",
            "normal" if !def.is_empty() => "",
            style => style,
        };
        if !variant.is_empty() {
            def.clear();
            def.push(("mathvariant", variant.into()));
        }
        let id = self.token(kind, text, &def);
        if kind == Kind::Mo {
            self.cfg.tree.set_prop(id, "fixStretchy", true);
        }
        self.push_node(id)
    }

    /// The letters, symbols and fences of the tables.
    fn symbol(&mut self, f: F, args: &'static [&'static str]) -> Res {
        let text = args.first().copied().unwrap_or("");
        let font = self.env().font.filter(|f| !f.is_empty());
        let mut def = attributes(args);
        let plain = def.is_empty();
        let kind = match f {
            F::LcGreek => {
                def = vec![("mathvariant", "italic".into())];
                Kind::Mi
            }
            F::UcGreek => {
                def = vec![("mathvariant", font.unwrap_or("normal").into())];
                Kind::Mi
            }
            F::Mathchar0mi => {
                if plain {
                    def.push(("mathvariant", "italic".into()));
                }
                Kind::Mi
            }
            F::Mathchar7 => {
                if plain {
                    def.push(("mathvariant", "normal".into()));
                }
                if let Some(font) = font {
                    def.push(("mathvariant", font.into()));
                }
                Kind::Mi
            }
            F::Mathchar0mo => {
                def.push(("stretchy", false.into()));
                Kind::Mo
            }
            _ => {
                def.push(("fence", false.into()));
                def.push(("stretchy", false.into()));
                Kind::Mo
            }
        };
        let id = self.token(kind, text, &def);
        if f == F::Mathchar0mo {
            self.cfg.tree.set_prop(id, "fixStretchy", true);
        } else if f == F::Delimiter && text == "|" {
            self.cfg.tree.set_prop(id, "keep-attrs", "stretchy");
        }
        self.push_node(id)
    }

    // Shared by the commands and the items: `ParseUtil`.

    /// `fenced`.
    fn fenced(&mut self, open: Option<&str>, inner: Id, close: Option<&str>) -> Id {
        let row = self.cfg.tree.bare(Kind::Mrow);
        for (name, fence) in [("open", open), ("close", close)] {
            if let Some(fence) = fence {
                self.cfg.tree.set_prop(row, name, fence.to_owned());
            }
        }
        self.cfg.tree.set_class(row, class::INNER);
        let mut fence = |text: Option<&str>, class: i8| {
            let mo = self.cfg.tree.token(Kind::Mo, text.unwrap_or(""));
            for name in ["fence", "stretchy", "symmetric"] {
                self.cfg.tree.set(mo, name, true);
            }
            self.cfg.tree.set_class(mo, class);
            mo
        };
        let (left, right) = (fence(open, class::OPEN), fence(close, class::CLOSE));
        for child in [left, inner, right] {
            self.cfg.tree.append(row, child);
        }
        row
    }

    /// `fixedFence`: delimiters whose size follows the style.
    fn fixed_fence(&mut self, open: Option<&str>, inner: Id, close: Option<&str>) -> Res<Id> {
        let row = self.cfg.tree.bare(Kind::Mrow);
        for (name, fence) in [("open", open), ("close", close)] {
            if let Some(fence) = fence {
                self.cfg.tree.set_prop(row, name, fence.to_owned());
            }
        }
        self.cfg.tree.set_class(row, class::ORD);
        if let Some(open) = open.filter(|f| !f.is_empty()) {
            let fence = self.palette(open, 'l')?;
            self.cfg.tree.append(row, fence);
        }
        if self.cfg.tree[inner].kind.is_row() {
            for child in self.cfg.tree[inner].children.clone().into_iter().flatten() {
                self.cfg.tree.append(row, child);
            }
        } else {
            self.cfg.tree.append(row, inner);
        }
        if let Some(close) = close.filter(|f| !f.is_empty()) {
            let fence = self.palette(close, 'r')?;
            self.cfg.tree.append(row, fence);
        }
        Ok(row)
    }

    /// `mathPalette`.
    fn palette(&mut self, fence: &str, side: char) -> Res<Id> {
        let escape = if matches!(fence, "{" | "}") { "\\" } else { "" };
        let small = format!("{{\\big{side} {escape}{fence}}}");
        let tex = format!("\\mathchoice{{\\bigg{side} {escape}{fence}}}{small}{small}{small}");
        Ok(self.read(tex, Env::default())?.node)
    }

    /// `fixInitialMO`: an operator that starts a cell keeps its space.
    fn fix_initial(&mut self, nodes: &mut Vec<Id>) {
        let tree = &mut self.cfg.tree;
        for &child in nodes.iter() {
            let kind = tree[child].kind;
            let empty = kind == Kind::TexAtom && tree[tree.holder(child)].children.is_empty();
            if kind == Kind::Mspace || empty {
                continue;
            }
            if tree.is_embellished(child)
                || kind == Kind::TexAtom && tree.class(child) == Some(class::REL)
            {
                let mi = tree.bare(Kind::Mi);
                nodes.insert(0, mi);
            }
            break;
        }
    }

    /// `checkMovableLimits`.
    fn fix_limits(&mut self, base: Id) {
        if self.cfg.tree.prop_true(base, "movablelimits")
            || self
                .cfg
                .tree
                .form(base)
                .is_some_and(|op| super::mml::operator_flag(op, "movablelimits"))
        {
            self.define(base, &[("movablelimits", false.into())]);
        }
    }

    /// `underOver`.
    fn under_over(&mut self, base: Id, script: Id, over: bool, stack: bool) -> Id {
        self.fix_limits(base);
        let mut base = base;
        if self.cfg.tree[base].kind.is_limits() && self.cfg.tree.is_embellished(base) {
            let core = self.cfg.tree.core_mo(base);
            self.define(core, &[("lspace", 0.0.into()), ("rspace", 0.0.into())]);
            let mo = self.node(Kind::Mo, &[], &[("rspace", 0.0.into())]);
            base = self.node(Kind::Mrow, &[mo, base], &[]);
        }
        let mut node = self.node(Kind::Munderover, &[base], &[]);
        self.cfg
            .tree
            .set_child(node, if over { 2 } else { 1 }, Some(script));
        if stack {
            let style = self.node(
                Kind::Mstyle,
                &[node],
                &[("displaystyle", true.into()), ("scriptlevel", 0.0.into())],
            );
            node = self.node(
                Kind::TexAtom,
                &[style],
                &[
                    ("texClass", f64::from(class::OP).into()),
                    ("movesupsub", true.into()),
                ],
            );
        }
        self.cfg.tree.set_prop(node, "subsupOK", true);
        node
    }

    /// `internalMath`: text with formulas between dollars.
    fn internal_math(
        &mut self,
        source: &str,
        level: Option<f64>,
        font: Option<&'static str>,
    ) -> Res<Vec<Id>> {
        let mut source: String = {
            let mut last = false;
            source
                .chars()
                .filter(|&c| {
                    let space = c == ' ';
                    !std::mem::replace(&mut last, space) || !space
                })
                .collect()
        };
        let font = font.or(self.env().font).filter(|f| !f.is_empty());
        let mut out = Vec::new();
        let (mut i, mut k, mut depth) = (0, 0, 0usize);
        let mut until: Option<char> = None;
        let char_at = |s: &str, i: usize| s.get(i..).and_then(|s| s.chars().next());
        while let Some(c) = char_at(&source, i) {
            i += c.len_utf8();
            match c {
                '$' if until == Some('$') && depth == 0 => {
                    out.push(self.internal_piece(&source[k..i - 1])?);
                    until = None;
                    k = i;
                }
                '$' if until.is_none() => {
                    if k < i - 1 {
                        out.push(self.internal_text(&source[k..i - 1], font));
                    }
                    until = Some('$');
                    k = i;
                }
                '{' if until.is_some() => depth += 1,
                '}' if until.is_some() => depth = depth.saturating_sub(1),
                '\\' => {
                    if until.is_none() && text::is_reference(&source[i..]) {
                        return Err(Refused);
                    }
                    let Some(c) = char_at(&source, i) else { break };
                    i += c.len_utf8();
                    match c {
                        '(' if until.is_none() => {
                            if k < i - 2 {
                                out.push(self.internal_text(&source[k..i - 2], font));
                            }
                            until = Some(')');
                            k = i;
                        }
                        ')' if until == Some(')') && depth == 0 => {
                            out.push(self.internal_piece(&source[k..i - 2])?);
                            until = None;
                            k = i;
                        }
                        '$' | '{' | '}' | '\\' if until.is_none() => {
                            i -= 1;
                            source.remove(i - 1);
                        }
                        'U' => {
                            let (c, len) = text::raw_unicode(&source[i..]).ok_or(Refused)?;
                            source.replace_range(i - 2..i + len, c.encode_utf8(&mut [0; 4]));
                            i = i - 2 + c.len_utf8();
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if self.cfg.tree.is_full() {
                return Err(Refused);
            }
        }
        if until.is_some() {
            return Err(Refused);
        }
        if k < source.len() {
            out.push(self.internal_text(&source[k..], font));
        }
        if let Some(level) = level {
            let def = [
                ("displaystyle", false.into()),
                ("scriptlevel", level.into()),
            ];
            return Ok(vec![self.node(Kind::Mstyle, &out, &def)]);
        }
        if out.len() > 1 {
            return Ok(vec![self.node(Kind::Mrow, &out, &[])]);
        }
        Ok(out)
    }

    fn internal_piece(&mut self, tex: &str) -> Res<Id> {
        let node = self.read(tex, Env::default())?.node;
        Ok(self.node(Kind::TexAtom, &[node], &[]))
    }

    fn internal_text(&mut self, source: &str, font: Option<&'static str>) -> Id {
        let id = self.cfg.tree.token(Kind::Mtext, text::fix_spaces(source));
        if let Some(font) = font {
            self.cfg.tree.set(id, "mathvariant", font);
        }
        id
    }
}

/// A length as MathJax writes it in attributes, `0em` for next to nothing.
fn em(value: f64) -> Val {
    text::em(value).into()
}

/// `util/lengths.em`.
fn plain_em(value: f64) -> Val {
    if value.abs() < 0.001 {
        return "0".into();
    }
    em(value)
}

fn owned(text: &str) -> Val {
    Val::Str(Cow::Owned(text.to_owned()))
}
