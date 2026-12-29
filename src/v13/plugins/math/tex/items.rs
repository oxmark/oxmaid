//! What the parser has open: `base/BaseItems.ts`, `ams/AmsItems.ts` and
//! `mathtools/MathtoolsItems.ts`.

use super::super::mml::{class, operator, Id, Kind, Val};
use super::{em, owned, text, Env, Parser, Refused, Res};

/// An item of the stack, with the elements it has gathered.
#[derive(Debug)]
pub(super) struct Item {
    pub(super) kind: ItemKind,
    pub(super) nodes: Vec<Id>,
    /// Where the environment of its content is.
    pub(super) env: usize,
}

#[derive(Debug)]
pub(super) enum ItemKind {
    Start,
    Stop,
    Open,
    Close,
    Null,
    Prime,
    Subsup {
        position: usize,
        primes: Option<Id>,
        movesupsub: Option<Val>,
    },
    Over {
        numerator: Option<Id>,
        thickness: Option<Val>,
        left: Option<&'static str>,
        right: Option<&'static str>,
    },
    Left(&'static str),
    Middle(&'static str, Option<String>),
    Right(&'static str, Option<String>),
    Break {
        linebreak: &'static str,
        insert: bool,
    },
    Begin {
        name: &'static str,
        /// The space `spreadlines` adds.
        spread: Option<String>,
    },
    End(&'static str),
    Style(Vec<(&'static str, Val)>),
    Raise {
        height: String,
        depth: String,
    },
    Move {
        left: Id,
        right: Id,
    },
    /// The end of a cell or of a row; `\\` may stand outside of a table.
    Cell {
        row: bool,
        linebreak: bool,
    },
    Mml,
    Function,
    Not,
    Nonscript,
    Dots {
        low: Id,
        middle: Id,
    },
    Array(Box<ArrayItem>),
    Mstyle(Vec<(&'static str, Val)>),
    Equation,
}

/// The kinds of table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Table {
    #[default]
    Array,
    EqnArray,
    Multline,
    Multlined,
    Flalign {
        padded: bool,
        center: bool,
    },
}

/// `ArrayItem` and what extends it.
#[derive(Debug, Default)]
pub(super) struct ArrayItem {
    pub(super) kind: Table,
    pub(super) table: Vec<Id>,
    pub(super) row: Vec<Id>,
    pub(super) frame: Vec<(&'static str, String)>,
    pub(super) hfill: Vec<usize>,
    pub(super) def: Vec<(&'static str, Val)>,
    pub(super) starts: Vec<Option<String>>,
    pub(super) ends: Vec<Option<String>>,
    pub(super) extra: Vec<bool>,
    /// The vertical alignment, width and alignment of paragraph columns.
    pub(super) boxes: Vec<Option<(&'static str, String, &'static str)>>,
    pub(super) at_end: bool,
    pub(super) break_cell: Option<&'static str>,
    pub(super) break_row: Option<String>,
    pub(super) break_table: Option<String>,
    pub(super) template_subs: usize,
    pub(super) require_close: bool,
    pub(super) padding: Option<&'static str>,
    pub(super) open: Option<String>,
    pub(super) close: Option<String>,
    /// `isNumbered`: a third cell would be a label, which Mermaid refuses.
    pub(super) numbered: bool,
    pub(super) cases: bool,
    pub(super) cases_env: Option<&'static str>,
    pub(super) nestable: bool,
    pub(super) shove: Option<&'static str>,
    pub(super) row_spacing: f64,
    pub(super) xalignat: Option<usize>,
    pub(super) arrow_width: String,
    pub(super) arrow_height: String,
    pub(super) max_row: usize,
}

impl ArrayItem {
    pub(super) fn def(&self, name: &str) -> Option<&Val> {
        self.def.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }

    pub(super) fn set(&mut self, name: &'static str, value: impl Into<Val>) {
        let value = value.into();
        match self.def.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = value,
            None => self.def.push((name, value)),
        }
    }

    fn unset(&mut self, name: &str) {
        self.def.retain(|(n, _)| *n != name);
    }

    /// `addRowSpacing`.
    pub(super) fn add_row_spacing(&mut self, spacing: &str) {
        let Some(rows) = self.def("rowspacing").map(|v| v.text().into_owned()) else {
            return;
        };
        let mut rows: Vec<String> = rows.split(' ').map(str::to_owned).collect();
        if self.row_spacing == 0.0 {
            self.row_spacing = text::to_em(&rows[0]);
        }
        while rows.len() < self.table.len() {
            rows.push(text::em(self.row_spacing));
        }
        if let Some(last) = self.table.len().checked_sub(1) {
            rows[last] = text::em((self.row_spacing + text::to_em(spacing)).max(0.0));
        }
        self.set("rowspacing", rows.join(" "));
    }

    /// `checkLines`.
    fn check_lines(&mut self) {
        if let Some(rows) = self.def("rowlines").map(|v| v.text().into_owned()) {
            let lines: Vec<&str> = rows.split(' ').collect();
            if lines.len() == self.table.len() {
                let (last, head) = lines.split_last().unwrap_or((&"", &[]));
                self.frame.push(("bottom", (*last).to_owned()));
                if head.is_empty() {
                    self.unset("rowlines");
                } else {
                    self.set("rowlines", head.join(" "));
                }
            } else if lines.len() + 1 < self.table.len() {
                self.set("rowlines", rows + " none");
            }
        }
        if self.row_spacing != 0.0 {
            let mut rows = self
                .def("rowspacing")
                .map_or(String::new(), |v| v.text().into_owned());
            let more = crate::v13::core::svg::escape::js_number(self.row_spacing);
            for _ in rows.split(' ').count()..self.table.len() {
                rows += &format!(" {more}em");
            }
            self.set("rowspacing", rows);
        }
    }

    /// `extendArray`: repeats a pattern of columns up to `max`.
    fn extend(&mut self, name: &'static str, max: Option<usize>) {
        let Some(list) = self.def(name).map(|v| v.text().into_owned()) else {
            return;
        };
        let columns: Vec<&str> = list.split(' ').collect();
        if list.is_empty() || columns.len() < 2 {
            return;
        }
        let max = max.unwrap_or(columns.len() - 1);
        let columns: Vec<&str> = columns.iter().copied().cycle().take(max).collect();
        self.set(name, columns.join(" "));
    }
}

/// What an item does with the one that comes after it.
enum Next {
    /// Both stay.
    Keep(Item, Item),
    /// The new one is used up.
    Done(Item),
    /// These take the place of both.
    Replace(Vec<Item>),
}

impl Item {
    pub(super) fn new(kind: ItemKind) -> Self {
        Self {
            kind,
            nodes: Vec::new(),
            env: 0,
        }
    }

    pub(super) fn node(id: Id) -> Self {
        Self::with(ItemKind::Mml, id)
    }

    pub(super) fn with(kind: ItemKind, id: Id) -> Self {
        Self {
            nodes: vec![id],
            ..Self::new(kind)
        }
    }

    pub(super) fn array(array: ArrayItem) -> Self {
        Self::new(ItemKind::Array(Box::new(array)))
    }

    pub(super) fn first(&self) -> Option<Id> {
        self.nodes.last().copied()
    }

    fn is_open(&self) -> bool {
        matches!(
            self.kind,
            ItemKind::Start
                | ItemKind::Open
                | ItemKind::Left(_)
                | ItemKind::Begin { .. }
                | ItemKind::Array(_)
                | ItemKind::Mstyle(_)
                | ItemKind::Equation
        )
    }

    fn is_close(&self) -> bool {
        matches!(
            self.kind,
            ItemKind::Stop
                | ItemKind::Close
                | ItemKind::Over { .. }
                | ItemKind::Middle(..)
                | ItemKind::Right(..)
                | ItemKind::End(_)
                | ItemKind::Cell { .. }
        )
    }
}

/// How many items may be open at once.
const MAX_ITEMS: usize = 250;

impl Parser<'_> {
    /// `Stack.Push`.
    pub(super) fn push(&mut self, item: Item) -> Res {
        let mut todo = vec![item];
        while let Some(mut item) = todo.pop() {
            if let Some(top) = self.stack.pop() {
                match self.check(top, item)? {
                    Next::Keep(top, next) => {
                        self.stack.push(top);
                        item = next;
                    }
                    Next::Done(top) => {
                        self.stack.push(top);
                        continue;
                    }
                    Next::Replace(items) => {
                        self.leave();
                        todo.extend(items.into_iter().rev());
                        continue;
                    }
                }
            }
            if matches!(item.kind, ItemKind::Null) {
                continue;
            }
            if item.is_open() {
                let env = match item.kind {
                    ItemKind::Array(_) => Env::default(),
                    _ => self.env().clone(),
                };
                self.envs.push(env);
                self.env = self.envs.len() - 1;
            }
            item.env = self.env;
            self.stack.push(item);
            if self.stack.len() > MAX_ITEMS || self.cfg.tree.is_full() {
                return Err(Refused);
            }
        }
        Ok(())
    }

    /// `checkItem`.
    fn check(&mut self, mut top: Item, mut item: Item) -> Res<Next> {
        let is_node = matches!(item.kind, ItemKind::Mml);
        match &mut top.kind {
            ItemKind::Start if matches!(item.kind, ItemKind::Stop) => {
                let node = self.row(Kind::Inferred, &top.nodes);
                return Ok(Next::Replace(vec![Item::node(node)]));
            }
            ItemKind::Open if matches!(item.kind, ItemKind::Close) => {
                let node = self.row(Kind::Inferred, &top.nodes);
                let atom = self.node(Kind::TexAtom, &[node], &[]);
                return Ok(Next::Replace(vec![Item::node(atom)]));
            }
            ItemKind::Prime => {
                let (base, primes) = match top.nodes[..] {
                    [base, primes] => (base, primes),
                    _ => return Err(Refused),
                };
                let tree = &mut self.cfg.tree;
                let kind = tree[base].kind;
                let at = tree.above(base);
                let free = tree.child(base, at).is_none();
                let node = if free
                    && (kind.is_scripts() || kind.is_limits() && !tree.prop_true(base, "subsupOK"))
                {
                    tree.set_child(base, at, Some(primes));
                    base
                } else if tree.prop_true(base, "movesupsub") {
                    tree.node(Kind::Mover, &[base, primes])
                } else {
                    tree.node(Kind::Msup, &[base, primes])
                };
                return Ok(Next::Replace(vec![Item::node(node), item]));
            }
            ItemKind::Subsup {
                position,
                primes,
                movesupsub,
            } => {
                if matches!(item.kind, ItemKind::Open | ItemKind::Left(_)) {
                    return Ok(Next::Keep(top, item));
                }
                let (Some(node), Some(mut script), true) =
                    (top.nodes.last().copied(), item.first(), is_node)
                else {
                    return Err(Refused);
                };
                if let Some(primes) = *primes {
                    if *position == 2 {
                        self.cfg.tree.set_prop(primes, "variantForm", true);
                        script = self.cfg.tree.node(Kind::Mrow, &[primes, script]);
                    } else {
                        self.cfg.tree.set_child(node, 2, Some(primes));
                    }
                }
                self.cfg.tree.set_child(node, *position, Some(script));
                if let Some(value) = movesupsub.take() {
                    self.cfg.tree.set_prop(node, "movesupsub", value);
                }
                return Ok(Next::Replace(vec![Item::node(node)]));
            }
            ItemKind::Over {
                numerator,
                thickness,
                left,
                right,
            } => {
                if matches!(item.kind, ItemKind::Over { .. }) {
                    return Err(Refused);
                }
                if item.is_close() {
                    let below = self.row(Kind::Mrow, &top.nodes);
                    let above = numerator.ok_or(Refused)?;
                    let mut node = self.node(Kind::Mfrac, &[above, below], &[]);
                    if let Some(thickness) = thickness.take() {
                        self.cfg.tree.set(node, "linethickness", thickness);
                    }
                    let some = |f: &Option<&str>| f.is_some_and(|f| !f.is_empty());
                    if some(left) || some(right) {
                        self.cfg.tree.set_prop(node, "withDelims", true);
                        node = self.fixed_fence(*left, node, *right)?;
                    }
                    return Ok(Next::Replace(vec![Item::node(node), item]));
                }
            }
            ItemKind::Left(open) => match &item.kind {
                ItemKind::Right(close, color) => {
                    let inner = self.row(Kind::Inferred, &top.nodes);
                    let node = self.fenced(Some(open), inner, Some(close));
                    let tree = &mut self.cfg.tree;
                    if let (Some(color), Some(fence)) =
                        (color, tree[node].children.last().copied().flatten())
                    {
                        tree.set(fence, "mathcolor", owned(color));
                    }
                    return Ok(Next::Replace(vec![Item::node(node)]));
                }
                ItemKind::Middle(fence, color) => {
                    let mut def = vec![("stretchy", true.into()), ("symmetric", true.into())];
                    if let Some(color) = color {
                        def.push(("mathcolor", owned(color)));
                    }
                    let middle = self.token(Kind::Mo, *fence, &def);
                    let atom = |this: &mut Self, class: i8| {
                        this.node(Kind::TexAtom, &[], &[("texClass", f64::from(class).into())])
                    };
                    let (close, open) = (atom(self, class::CLOSE), atom(self, class::OPEN));
                    top.nodes.extend([close, middle, open]);
                    return Ok(Next::Replace(vec![top]));
                }
                ItemKind::Stop => return Err(Refused),
                _ => {}
            },
            ItemKind::Break { linebreak, insert } => {
                if let (Some(node), true) = (item.first(), is_node) {
                    let tree = &mut self.cfg.tree;
                    if tree[node].kind == Kind::Mo {
                        let after = operator("infix", &tree[node].text)
                            .is_some_and(|op| op.4 & super::super::mml::AFTER != 0)
                            || tree[node].attrs.is("linebreakstyle", "after");
                        if !after {
                            tree.set(node, "linebreak", *linebreak);
                            return Ok(Next::Replace(vec![item]));
                        }
                        if !*insert {
                            return Ok(Next::Replace(vec![item]));
                        }
                    }
                }
                let space = self.token(Kind::Mspace, "", &[("linebreak", (*linebreak).into())]);
                return Ok(Next::Replace(vec![Item::node(space), item]));
            }
            ItemKind::Begin { name, .. } => match &item.kind {
                ItemKind::End(end) => {
                    if end != name {
                        return Err(Refused);
                    }
                    let node = self.row(Kind::Inferred, &top.nodes);
                    return Ok(Next::Replace(vec![Item::node(node)]));
                }
                ItemKind::Stop => return Err(Refused),
                _ => {}
            },
            ItemKind::Mstyle(def) => match &item.kind {
                ItemKind::End("indentalign") => {
                    let def = std::mem::take(def);
                    let node = self.row(Kind::Inferred, &top.nodes);
                    let style = self.node(Kind::Mstyle, &[node], &def);
                    return Ok(Next::Replace(vec![Item::node(style)]));
                }
                ItemKind::End(_) | ItemKind::Stop => return Err(Refused),
                _ => {}
            },
            ItemKind::Equation => match &item.kind {
                ItemKind::End(_) => {
                    let node = self.row(Kind::Inferred, &top.nodes);
                    return Ok(Next::Replace(vec![Item::node(node), item]));
                }
                ItemKind::Stop => return Err(Refused),
                _ => {}
            },
            ItemKind::Style(def) => {
                if item.is_close() {
                    let def = std::mem::take(def);
                    let style = self.node(Kind::Mstyle, &top.nodes, &def);
                    return Ok(Next::Replace(vec![Item::node(style), item]));
                }
            }
            ItemKind::Raise { height, depth } => {
                if item.is_close() {
                    return Err(Refused);
                }
                if is_node {
                    let node = self.row(Kind::Inferred, &item.nodes);
                    let def = [
                        ("height", owned(height)),
                        ("depth", owned(depth)),
                        ("voffset", owned(height)),
                    ];
                    let node = self.node(Kind::Mpadded, &[node], &def);
                    return Ok(Next::Replace(vec![Item::node(node)]));
                }
            }
            ItemKind::Move { left, right } => {
                if item.is_close() {
                    return Err(Refused);
                }
                if is_node {
                    let (left, right) = (Item::node(*left), Item::node(*right));
                    return Ok(Next::Replace(vec![left, item, right]));
                }
            }
            ItemKind::Function => {
                if let Some(name) = top.nodes.last().copied() {
                    if item.is_open() {
                        return Ok(Next::Keep(top, item));
                    }
                    let name = Item::node(name);
                    if !matches!(item.kind, ItemKind::Function) && !self.takes_function(&item)? {
                        return Ok(Next::Replace(vec![name, item]));
                    }
                    let tree = &self.cfg.tree;
                    if tree[name.nodes[0]].kind == Kind::TexAtom && tree.is_empty(name.nodes[0]) {
                        return Ok(Next::Replace(vec![name, item]));
                    }
                    let none = [("texClass", f64::from(class::NONE).into())];
                    let apply = self.token(Kind::Mo, "\u{2061}", &none);
                    return Ok(Next::Replace(vec![name, Item::node(apply), item]));
                }
            }
            ItemKind::Not => {
                if matches!(item.kind, ItemKind::Open | ItemKind::Left(_)) {
                    return Ok(Next::Keep(top, item));
                }
                let tree = &mut self.cfg.tree;
                if let Some(node) = item.first().filter(|_| is_node) {
                    let mut chars = tree[node].text.chars();
                    let one = chars
                        .next()
                        .filter(|c| chars.next().is_none() && c.len_utf16() == 1);
                    if let Some(c) = one.filter(|_| {
                        matches!(tree[node].kind, Kind::Mo | Kind::Mi | Kind::Mtext)
                            && !tree.prop_true(node, "movesupsub")
                    }) {
                        match negated(c) {
                            Some(c) => tree[node].text = c.to_string(),
                            None => tree[node].text.push('\u{338}'),
                        }
                        return Ok(Next::Replace(vec![item]));
                    }
                }
                let slash = tree.token(Kind::Mtext, "\u{29F8}");
                let none = [("width", 0.0.into())];
                let padded = self.node(Kind::Mpadded, &[slash], &none);
                let rel = [("texClass", f64::from(class::REL).into())];
                let atom = self.node(Kind::TexAtom, &[padded], &rel);
                return Ok(Next::Replace(vec![Item::node(atom), item]));
            }
            ItemKind::Nonscript => {
                if let (&[node], true) = (&item.nodes[..], is_node) {
                    let tree = &mut self.cfg.tree;
                    let mut space = node;
                    if tree[node].kind == Kind::Mstyle {
                        if let [Some(only)] = tree[tree.holder(node)].children[..] {
                            space = only;
                        }
                    }
                    if tree[space].kind == Kind::Mspace {
                        let mut marked = node;
                        if space != node {
                            marked = tree.node(Kind::Mrow, &[node]);
                            item.nodes[0] = marked;
                        }
                        tree.set_prop(marked, "nonscript", true);
                    }
                }
                return Ok(Next::Replace(vec![item]));
            }
            ItemKind::Dots { low, middle } => {
                if matches!(item.kind, ItemKind::Open | ItemKind::Left(_)) {
                    return Ok(Next::Keep(top, item));
                }
                let mut dots = *low;
                let tree = &mut self.cfg.tree;
                if let Some(node) = item.first().filter(|&n| is_node && tree.is_embellished(n)) {
                    let core = tree.core_mo(node);
                    if matches!(tree.class(core), Some(class::BIN | class::REL)) {
                        dots = *middle;
                    }
                }
                return Ok(Next::Replace(vec![Item::node(dots), item]));
            }
            ItemKind::Array(array)
                if item.is_close() && !matches!(item.kind, ItemKind::Over { .. }) =>
            {
                if let ItemKind::Cell { row, .. } = item.kind {
                    self.end_entry(array, &mut top.nodes)?;
                    if row {
                        self.end_row(array)?;
                    }
                    self.envs[top.env] = Env::default();
                    self.start_entry(array)?;
                    return Ok(Next::Done(top));
                }
                self.end_table(array, &mut top.nodes)?;
                self.envs[top.env] = Env::default();
                let node = Item::node(self.table_node(array));
                if array.require_close {
                    if matches!(item.kind, ItemKind::Close) {
                        return Ok(Next::Replace(vec![node]));
                    }
                    return Err(Refused);
                }
                return Ok(Next::Replace(vec![node, item]));
            }
            _ => {}
        }
        // `BaseItem.checkItem`.
        match &mut item.kind {
            ItemKind::Over { numerator, .. } if top.is_open() => {
                *numerator = Some(self.row(Kind::Mrow, &top.nodes));
                top.nodes.clear();
            }
            ItemKind::Cell { linebreak, .. } if top.is_open() => {
                return if *linebreak {
                    Ok(Next::Done(top))
                } else {
                    Err(Refused)
                };
            }
            ItemKind::End(_) | ItemKind::Close | ItemKind::Right(..) | ItemKind::Middle(..) => {
                return Err(Refused);
            }
            ItemKind::Stop if matches!(top.kind, ItemKind::Open) => return Err(Refused),
            ItemKind::Mml => {
                top.nodes.extend(item.nodes.last());
                return Ok(Next::Done(top));
            }
            _ => {}
        }
        Ok(Next::Keep(top, item))
    }

    /// Whether `item` can be what a named function applies to.
    fn takes_function(&mut self, item: &Item) -> Res<bool> {
        let (ItemKind::Mml, Some(mut node)) = (&item.kind, item.first()) else {
            return Ok(false);
        };
        let tree = &self.cfg.tree;
        let space = match tree[node].kind {
            Kind::Mstyle => tree.child(tree.holder(node), 0).ok_or(Refused)?,
            _ => node,
        };
        if tree[space].kind == Kind::Mspace {
            return Ok(false);
        }
        if tree.is_embellished(node) {
            node = tree.core_mo(node);
        }
        Ok(!tree.form(node).is_some_and(|op| {
            matches!(op.3, class::BIN | class::REL | class::CLOSE | class::PUNCT)
        }))
    }

    // Tables.

    /// `StartEntry`: puts the templates of the column around its next cell.
    pub(super) fn start_entry(&mut self, array: &mut ArrayItem) -> Res {
        let n = array.row.len();
        let at = |list: &[Option<String>]| list.get(n).cloned().flatten().unwrap_or_default();
        let (mut start, mut end) = (at(&array.starts), at(&array.ends));
        let boxed = array.boxes.get(n).is_some_and(Option::is_some);
        let extra = |n: usize| array.extra.get(n).copied().unwrap_or(false);
        if start.is_empty() && end.is_empty() && !boxed && !extra(n) && !extra(n + 1) {
            return Ok(());
        }
        let (prefix, mut entry, term) = self.entry();
        let mut found = term.is_some();
        if extra(n) && (!array.at_end || extra(n + 1)) {
            start.push('&');
        }
        if term != Some('&') {
            found = !text::trim(&entry).is_empty() || n > 0 || term.is_some_and(|t| t != 'e');
            if extra(n + 1) && !extra(n) {
                end.push('&');
                array.at_end = true;
            }
        }
        if !found && prefix.is_empty() {
            return Ok(());
        }
        if found {
            if !start.is_empty() {
                entry = text::join(&start, &entry)?;
            }
            if !end.is_empty() {
                entry = text::join(&entry, &end)?;
            }
            if boxed {
                entry = format!("\\text{{{}}}", text::trim(&entry));
            }
            if !start.is_empty() || !end.is_empty() || boxed {
                array.template_subs += 1;
                self.cfg.work += self.s.len();
                if array.template_subs > 10_000 || self.cfg.work > super::MAX_WORK {
                    return Err(Refused);
                }
            }
        }
        if !prefix.is_empty() {
            entry = text::join(&prefix, &entry)?;
        }
        self.s = text::join(&entry, &self.s)?;
        self.i = 0;
        Ok(())
    }

    /// `getEntry`: takes the text of the next cell, and says what ends it: `e` for the end of
    /// the table, `r` for the end of a row.
    fn entry(&mut self) -> (String, String, Option<char>) {
        let none = (String::new(), String::new(), None);
        let (mut depth, mut tables) = (0usize, 0usize);
        let mut i = self.i;
        loop {
            let rest = self.s.get(i..).unwrap_or("");
            let Some(at) = rest.find(['&', '{', '}', '\\']) else {
                return none;
            };
            i += at;
            let rest = &self.s[i..];
            let start = i;
            let array = |word: &str| {
                let rest = rest.strip_prefix(word)?;
                let rest = rest.trim_start_matches(text::is_space);
                rest.starts_with("{array}")
                    .then(|| self.s.len() - start - rest.len() + "{array}".len())
            };
            let term = if rest.starts_with('&') {
                i += 1;
                '&'
            } else if rest.starts_with('{') {
                i += 1;
                depth += 1;
                continue;
            } else if rest.starts_with('}') {
                i += 1;
                if depth == 0 {
                    return none;
                }
                depth -= 1;
                continue;
            } else if rest.starts_with("\\\\") {
                i += 2;
                'r'
            } else if let Some(len) = array("\\begin") {
                i += len;
                // Only without a space is it known as the start of a table.
                if len == "\\begin{array}".len() {
                    tables += usize::from(depth == 0);
                    continue;
                }
                'r'
            } else if let Some(len) = array("\\end") {
                i += len;
                if len == "\\end{array}".len() && depth == 0 && tables > 0 {
                    tables -= 1;
                    continue;
                }
                'e'
            } else if rest.starts_with("\\cr") {
                i += 3;
                'r'
            } else {
                i += 1;
                i += self.s[i..].chars().next().map_or(0, char::len_utf8);
                continue;
            };
            if depth > 0 || tables > 0 {
                continue;
            }
            let end = i - match term {
                '&' => 1,
                _ if rest.starts_with("\\\\") => 2,
                _ if rest.starts_with("\\cr") => 3,
                'e' => array("\\end").unwrap_or(0),
                _ => array("\\begin").unwrap_or(0),
            };
            let cell = text::trim(&self.s[self.i..end]);
            let head = rules(cell);
            let out = (cell[..head].to_owned(), cell[head..].to_owned(), Some(term));
            self.s = self.s[end..].to_owned();
            self.i = 0;
            return out;
        }
    }

    /// `EndEntry`: makes a cell of `nodes`.
    pub(super) fn end_entry(&mut self, array: &mut ArrayItem, nodes: &mut Vec<Id>) -> Res {
        if matches!(array.kind, Table::Multline | Table::Multlined) {
            if !array.table.is_empty() {
                self.fix_initial(nodes);
            }
            let cell = self.node(Kind::Mtd, nodes, &[]);
            if let Some(shove) = array.shove.take() {
                self.cfg.tree.set(cell, "columnalign", shove);
            }
            array.row.push(cell);
            nodes.clear();
            return Ok(());
        }
        let n = array.row.len();
        if array.kind != Table::Array {
            let align = array.def("columnalign").map(Val::text).unwrap_or_default();
            let count = align.split(' ').count();
            if n > 0 && align.split(' ').nth(n % count) != Some("right") {
                self.fix_initial(nodes);
            }
        }
        let cell = self.node(Kind::Mtd, nodes, &[]);
        if let (Some(first), Some(last)) = (array.hfill.first(), array.hfill.last()) {
            let mut align = None;
            if *first == 0 {
                align = Some("right");
            }
            if *last == nodes.len() {
                align = Some(if align.is_some() { "center" } else { "left" });
            }
            if let Some(align) = align {
                self.cfg.tree.set(cell, "columnalign", align);
            }
        }
        if let Some((valign, width, align)) = array.boxes.get(n).cloned().flatten() {
            let row = self.cfg.tree.holder(cell);
            let inner: Vec<Id> = std::mem::take(&mut self.cfg.tree[row].children)
                .into_iter()
                .flatten()
                .collect();
            let def = [
                ("width", width.into()),
                ("data-overflow", "auto".into()),
                ("data-align", align.into()),
                ("data-vertical-align", valign.into()),
            ];
            let padded = self.node(Kind::Mpadded, &inner, &def);
            self.cfg.tree.set_prop(padded, "vbox", valign);
            self.cfg.tree.append(cell, padded);
        } else if let Some(align) = array.break_cell {
            self.cfg.tree.set(cell, "data-vertical-align", align);
        }
        array.break_cell = None;
        array.row.push(cell);
        nodes.clear();
        array.hfill.clear();
        if array.xalignat.is_some_and(|n| array.row.len() > n) {
            return Err(Refused);
        }
        Ok(())
    }

    /// `EndRow`.
    pub(super) fn end_row(&mut self, array: &mut ArrayItem) -> Res {
        match array.kind {
            Table::Multline | Table::Multlined => {
                if array.row.len() != 1 {
                    return Err(Refused);
                }
            }
            Table::Flalign { padded, .. } => {
                let mut row = std::mem::take(&mut array.row);
                while row.len() < array.xalignat.unwrap_or(0) {
                    row.push(self.cfg.tree.bare(Kind::Mtd));
                }
                if padded {
                    array.row.push(self.cfg.tree.bare(Kind::Mtd));
                }
                let pairs = row.len().div_ceil(2);
                for (i, pair) in row.chunks(2).enumerate() {
                    array.row.extend(pair);
                    if padded || i + 1 < pairs {
                        array.row.push(self.cfg.tree.bare(Kind::Mtd));
                    }
                }
            }
            _ => {}
        }
        if array.numbered && array.row.len() == 3 {
            return Err(Refused);
        }
        array.max_row = array.max_row.max(array.row.len());
        let row = self.node(Kind::Mtr, &array.row, &[]);
        if let Some(align) = array.break_row.take() {
            self.cfg.tree.set(row, "data-break-align", align);
        }
        array.table.push(row);
        array.row.clear();
        array.at_end = false;
        Ok(())
    }

    /// `EndTable`.
    fn end_table(&mut self, array: &mut ArrayItem, nodes: &mut Vec<Id>) -> Res {
        if !nodes.is_empty() || !array.row.is_empty() {
            self.end_entry(array, nodes)?;
            self.end_row(array)?;
        }
        if array.kind == Table::Multlined && array.table.len() > 1 {
            let tree = &mut self.cfg.tree;
            let cell = |row: Option<&Id>| row.and_then(|&row| tree.child(row, 0)).ok_or(Refused);
            let (first, last) = (cell(array.table.first())?, cell(array.table.last())?);
            if !tree[first].attrs.is("columnalign", "right") {
                let space = tree.bare(Kind::Mspace);
                tree.set(space, "width", "1em");
                tree.append(first, space);
            }
            if !tree[last].attrs.is("columnalign", "left") {
                let space = tree.bare(Kind::Mspace);
                tree.set(space, "width", "1em");
                let row = tree.holder(last);
                tree[row].children.insert(0, None);
                tree.set_child(row, 0, Some(space));
            }
        }
        array.check_lines();
        match array.kind {
            Table::Array => {}
            Table::Multline | Table::Multlined => {
                for (row, align) in [(array.table.first(), "left"), (array.table.last(), "right")] {
                    let tree = &mut self.cfg.tree;
                    if let Some(cell) = row.and_then(|&row| tree.child(row, 0)) {
                        if !tree[cell].attrs.truthy("columnalign") {
                            tree.set(cell, "columnalign", align);
                        }
                    }
                }
            }
            Table::EqnArray | Table::Flalign { .. } => {
                let max = array.max_row;
                array.extend("columnalign", Some(max));
                array.extend("columnwidth", Some(max));
                array.extend("columnspacing", max.checked_sub(1));
                array.extend("data-break-align", Some(max));
                self.indent_shift(array);
                if array.kind
                    == (Table::Flalign {
                        padded: false,
                        center: true,
                    })
                    && max <= 2
                {
                    array.unset("width");
                }
            }
        }
        Ok(())
    }

    /// `addIndentshift`: broken lines of a column on the left are indented.
    fn indent_shift(&mut self, array: &ArrayItem) {
        let align = array
            .def("columnalign")
            .map_or(String::new(), |v| v.text().into_owned());
        let mut prev = "";
        for (i, align) in align.split(' ').enumerate() {
            if align == "left" && i > 0 {
                let shift = if prev == "center" { ".7em" } else { "2em" };
                for &row in &array.table {
                    let Some(cell) = self.cfg.tree.child(row, i) else {
                        continue;
                    };
                    let holder = self.cfg.tree.holder(cell);
                    let inner: Vec<Id> = std::mem::take(&mut self.cfg.tree[holder].children)
                        .into_iter()
                        .flatten()
                        .collect();
                    let def = [("indentshift", shift.into())];
                    let style = self.node(Kind::Mstyle, &inner, &def);
                    self.cfg.tree.append(cell, style);
                }
            }
            prev = align;
        }
    }

    /// `createMml`.
    fn table_node(&mut self, array: &mut ArrayItem) -> Id {
        let level = array.def("scriptlevel").cloned();
        array.unset("scriptlevel");
        let mut node = self.node(Kind::Mtable, &array.table, &array.def);
        let tree = &mut self.cfg.tree;
        if level.as_ref().is_some_and(Val::truthy) {
            tree.set_prop(node, "smallmatrix", true);
        }
        if let Some(align) = array.break_table.take() {
            tree.set(node, "data-break-align", align);
        }
        if let Some(padding) = array.padding {
            tree.set(node, "data-frame-styles", "");
            tree.set(node, "framespacing", padding);
        }
        node = self.frame(array, node);
        if let Some(level) = level {
            node = self.node(Kind::Mstyle, &[node], &[("scriptlevel", level)]);
        }
        let some = |f: &Option<String>| f.as_ref().is_some_and(|f| !f.is_empty());
        if some(&array.open) || some(&array.close) {
            node = self.fenced(array.open.as_deref(), node, array.close.as_deref());
        }
        node
    }

    /// `handleFrame`.
    fn frame(&mut self, array: &ArrayItem, node: Id) -> Id {
        let Some((_, first)) = array.frame.first() else {
            return node;
        };
        let side = |name: &str| {
            array
                .frame
                .iter()
                .rev()
                .find(|(side, _)| *side == name)
                .map(|(_, style)| style.as_str())
        };
        let same = array.frame.iter().all(|(_, style)| style == first);
        if same && !first.is_empty() {
            if array.frame.len() == 4 {
                self.cfg.tree.set(node, "frame", owned(first));
                self.cfg.tree[node].attrs.unset("data-frame-styles");
                return node;
            }
            if first == "solid" {
                self.cfg.tree.set(node, "data-frame-styles", "");
                let mut sides: Vec<&str> = Vec::new();
                for (side, _) in &array.frame {
                    if !sides.contains(side) {
                        sides.push(side);
                    }
                }
                let def = [
                    ("notation", sides.join(" ").into()),
                    ("data-padding", 0.0.into()),
                ];
                return self.node(Kind::Menclose, &[node], &def);
            }
        }
        let styles = ["top", "right", "bottom", "left"]
            .map(|name| side(name).filter(|s| !s.is_empty()).unwrap_or("none"));
        self.cfg
            .tree
            .set(node, "data-frame-styles", styles.join(" "));
        node
    }

    /// `spreadLines`.
    pub(super) fn spread_lines(&mut self, table: Id, spread: &str) {
        let tree = &mut self.cfg.tree;
        if tree[table].kind != Kind::Mtable {
            return;
        }
        let more = text::to_em(spread);
        let rows = tree[table].attrs.text("rowspacing").into_owned();
        let rows: Vec<String> = rows
            .split(' ')
            .map(|row| em((text::to_em(row) + more).max(0.0)).text().into_owned())
            .collect();
        tree.set(table, "rowspacing", rows.join(" "));
    }
}

/// The length of the rules and spaces a cell starts with, which stay before its template.
fn rules(cell: &str) -> usize {
    let mut len = 0;
    loop {
        let rest = cell[len..].trim_start_matches(text::is_space);
        let start = cell.len() - rest.len();
        let word = ["\\hdashline", "\\hline", "\\hfilll", "\\hfill", "\\hfil"]
            .iter()
            .find(|word| rest.starts_with(**word));
        match word {
            Some(word) => len = start + word.len(),
            None => return len,
        }
    }
}

/// `not_remap`: the characters that have a negated form.
fn negated(c: char) -> Option<char> {
    const PAIRS: [(char, char); 45] = [
        ('\u{2190}', '\u{219A}'),
        ('\u{2192}', '\u{219B}'),
        ('\u{2194}', '\u{21AE}'),
        ('\u{21D0}', '\u{21CD}'),
        ('\u{21D2}', '\u{21CF}'),
        ('\u{21D4}', '\u{21CE}'),
        ('\u{2208}', '\u{2209}'),
        ('\u{220B}', '\u{220C}'),
        ('\u{2223}', '\u{2224}'),
        ('\u{2225}', '\u{2226}'),
        ('\u{223C}', '\u{2241}'),
        ('~', '\u{2241}'),
        ('\u{2243}', '\u{2244}'),
        ('\u{2245}', '\u{2247}'),
        ('\u{2248}', '\u{2249}'),
        ('\u{224D}', '\u{226D}'),
        ('=', '\u{2260}'),
        ('\u{2261}', '\u{2262}'),
        ('<', '\u{226E}'),
        ('>', '\u{226F}'),
        ('\u{2264}', '\u{2270}'),
        ('\u{2265}', '\u{2271}'),
        ('\u{2272}', '\u{2274}'),
        ('\u{2273}', '\u{2275}'),
        ('\u{2276}', '\u{2278}'),
        ('\u{2277}', '\u{2279}'),
        ('\u{227A}', '\u{2280}'),
        ('\u{227B}', '\u{2281}'),
        ('\u{2282}', '\u{2284}'),
        ('\u{2283}', '\u{2285}'),
        ('\u{2286}', '\u{2288}'),
        ('\u{2287}', '\u{2289}'),
        ('\u{22A2}', '\u{22AC}'),
        ('\u{22A8}', '\u{22AD}'),
        ('\u{22A9}', '\u{22AE}'),
        ('\u{22AB}', '\u{22AF}'),
        ('\u{227C}', '\u{22E0}'),
        ('\u{227D}', '\u{22E1}'),
        ('\u{2291}', '\u{22E2}'),
        ('\u{2292}', '\u{22E3}'),
        ('\u{22B2}', '\u{22EA}'),
        ('\u{22B3}', '\u{22EB}'),
        ('\u{22B4}', '\u{22EC}'),
        ('\u{22B5}', '\u{22ED}'),
        ('\u{2203}', '\u{2204}'),
    ];
    PAIRS.iter().find(|(from, _)| *from == c).map(|(_, to)| *to)
}
