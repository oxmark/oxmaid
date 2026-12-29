//! `\begin` and `\end`: the environments of `base`, `ams`, `amscd` and `mathtools`.

use super::items::{ArrayItem, Item, ItemKind, Table};
use super::*;

/// The pairs of columns `alignat` may ask for.
const MAX_PAIRS: usize = 2_000;

fn is_true(args: &[&'static str], at: usize) -> bool {
    arg(args, at) == Some("true")
}

impl Parser<'_> {
    /// `BeginEnd`.
    pub(super) fn begin_end(&mut self, name: &str) -> Res {
        let env = self.argument()?;
        let entry = look_up(ENVIRONMENTS, &env).ok_or(Refused)?;
        if name == "\\end" {
            if entry.1 != F::SpreadLines {
                return self.push(Item::new(ItemKind::End(entry.0)));
            }
            self.env_mut().closing = true;
        }
        self.check_macros()?;
        if let Some(item) = self.environment(entry)? {
            self.push(item)?;
        }
        Ok(())
    }

    fn begin(&mut self, name: &'static str) -> Res {
        self.push(Item::new(ItemKind::Begin { name, spread: None }))
    }

    /// The item an environment opens.
    fn environment(&mut self, entry: &'static Entry) -> Res<Option<Item>> {
        let &(name, f, args) = entry;
        let item = match f {
            F::Array => {
                let align = arg(args, 2).map(str::to_owned);
                self.array(
                    name,
                    arg(args, 0),
                    arg(args, 1),
                    align,
                    &args[3.min(args.len())..],
                )?
            }
            F::AlignedArray => {
                let align = self.brackets()?;
                let style: &'static [&'static str] = if arg(args, 0) == Some("D") {
                    &["~", "~", "D"]
                } else {
                    &[]
                };
                let mut item = self.array(name, None, None, None, style)?;
                set_align(
                    &mut item,
                    text::trim_spaces(&align.unwrap_or_default()).as_ref(),
                );
                item
            }
            F::MtMatrix => {
                let align = self.brackets_or("c")?;
                self.array(name, arg(args, 0), arg(args, 1), Some(align), &[])?
            }
            F::MtSmallMatrix => {
                let align = match arg(args, 2) {
                    Some(align) => align.to_owned(),
                    None => self.brackets_or("c")?,
                };
                let rest = &["0.333em", ".2em", "S", "1"];
                self.array(name, arg(args, 0), arg(args, 1), Some(align), rest)?
            }
            F::Cases => {
                self.begin(name)?;
                let mut array = ArrayItem {
                    cases_env: Some(name),
                    open: arg(args, 0).map(str::to_owned),
                    close: arg(args, 1).map(str::to_owned),
                    ..ArrayItem::default()
                };
                array.set("rowspacing", ".2em");
                array.set("columnspacing", "1em");
                array.set("columnalign", "left");
                if arg(args, 2) == Some("D") {
                    array.set("displaystyle", true);
                }
                array
            }
            F::MtMultlined => self.multlined(name)?,
            F::Multline => {
                self.check_nesting(true)?;
                self.begin(name)?;
                let mut array = ArrayItem {
                    kind: Table::Multline,
                    ..ArrayItem::default()
                };
                array.set("displaystyle", true);
                array.set("rowspacing", ".5em");
                array.set("columnspacing", "100%");
                array.set("width", "100%");
                array.set("side", "right");
                array.set("minlabelspacing", "0.8em");
                array.set("data-array-padding", "1em 1em");
                array.set("data-width-includes-label", true);
                array
            }
            F::EqnArray => self.equations(name, is_true(args, 1), args)?,
            F::AmsEqnArray => {
                let align = self.brackets()?.filter(|a| !a.is_empty());
                let mut item = self.equations(name, false, args)?;
                self.ams_align(&mut item, align)?;
                item
            }
            F::AlignAt => {
                let taggable = is_true(args, 1);
                let align = if taggable { None } else { self.brackets()? };
                let pairs = self.pairs()?;
                let mut item = self.eqnarray(
                    name,
                    taggable,
                    &"rl".repeat(pairs),
                    &"bt".repeat(pairs),
                    Some(vec!["0em 0em"; pairs].join(" ")),
                )?;
                self.ams_align(&mut item, align.filter(|a| !a.is_empty()))?;
                item
            }
            F::FlalignArray => self.flalign(
                name,
                is_true(args, 1),
                is_true(args, 2),
                args[3],
                args[4],
                args[5],
            )?,
            F::XalignAt => {
                let pairs = self.pairs()?;
                let padded = is_true(args, 1);
                let (align, breaks, width) = if padded {
                    ("crl", "mbt", "fit auto auto")
                } else {
                    ("rlc", "btm", "auto auto fit")
                };
                let mut item = self.flalign(name, padded, false, align, breaks, width)?;
                item.xalignat = Some(2 * pairs).filter(|n| *n > 0);
                item.set("minlabelspacing", "0");
                item
            }
            F::Cd => {
                self.begin(name)?;
                let env = self.env();
                let or = |size: &Option<String>, default: &str| {
                    size.clone().unwrap_or_else(|| default.to_owned())
                };
                let mut array = ArrayItem {
                    arrow_width: or(&env.cd_width, "2.75em"),
                    arrow_height: or(&env.cd_height, "1.75em"),
                    ..ArrayItem::default()
                };
                array.set("columnalign", "center");
                array.set("columnspacing", "5pt");
                array.set("rowspacing", "5pt");
                array.set("displaystyle", true);
                array
            }
            F::Equation => {
                self.cfg.inline = arg(args, 1) == Some("false");
                self.check_nesting(true)?;
                self.begin(name)?;
                return Ok(Some(Item::new(ItemKind::Equation)));
            }
            F::IndentAlign => return self.indent_align().map(Some),
            F::SpreadLines => return self.spread(name).map(|()| None),
            _ => return Err(Refused),
        };
        Ok(Some(Item::array(item)))
    }

    /// `Array`. The rest are the spaces of columns and rows, the style and `raggedHeight`.
    fn array(
        &mut self,
        name: &'static str,
        open: Option<&'static str>,
        close: Option<&'static str>,
        align: Option<String>,
        rest: &[&'static str],
    ) -> Res<ArrayItem> {
        let align = match align.filter(|a| !a.is_empty()) {
            Some(align) => align,
            None => self.argument()?,
        };
        let some = |at: usize| arg(rest, at).filter(|a| !a.is_empty());
        let mut array = ArrayItem {
            padding: (name == "array").then_some(".5em .125em"),
            ..ArrayItem::default()
        };
        array.set("columnspacing", some(0).unwrap_or("1em"));
        array.set("rowspacing", some(1).unwrap_or("4pt"));
        columns::process(&align, &mut array)?;
        let fence = |name: Option<&'static str>| {
            name.filter(|n| !n.is_empty())
                .and_then(delimiter)
                .map(str::to_owned)
        };
        array.open = fence(open);
        array.close = fence(close);
        let mut style = some(2).unwrap_or("");
        if let Some(plain) = style.strip_suffix('\'') {
            array.set("data-cramped", true);
            style = plain;
        }
        if !style.is_empty() {
            array.set("displaystyle", style == "D");
        }
        array.set("scriptlevel", if style == "S" { 1.0 } else { 0.0 });
        if some(3).is_some() {
            array.set("useHeight", false);
        }
        self.begin(name)?;
        self.start_entry(&mut array)?;
        Ok(array)
    }

    fn equations(
        &mut self,
        name: &'static str,
        taggable: bool,
        args: &'static [&'static str],
    ) -> Res<ArrayItem> {
        let spacing = arg(args, 4).map(str::to_owned);
        self.eqnarray(name, taggable, args[2], args[3], spacing)
    }

    /// `EqnArray`.
    fn eqnarray(
        &mut self,
        name: &'static str,
        taggable: bool,
        align: &str,
        breaks: &str,
        spacing: Option<String>,
    ) -> Res<ArrayItem> {
        let gather = matches!(name, "gather" | "gather*");
        if taggable {
            self.check_nesting(!gather)?;
        }
        self.begin(name)?;
        let mut array = ArrayItem {
            kind: Table::EqnArray,
            nestable: gather,
            ..ArrayItem::default()
        };
        array.set("displaystyle", true);
        array.set("columnalign", text::columns(align));
        let spacing = spacing.filter(|s| !s.is_empty());
        array.set("columnspacing", spacing.unwrap_or_else(|| "1em".to_owned()));
        array.set("rowspacing", "3pt");
        array.set("data-break-align", text::align_names(breaks)?.join(" "));
        array.set("side", "right");
        array.set("minlabelspacing", "0.8em");
        Ok(array)
    }

    /// `setArrayAlign` with a parser: what is not an alignment is put back.
    fn ams_align(&mut self, array: &mut ArrayItem, align: Option<String>) -> Res {
        let Some(align) = align else { return Ok(()) };
        if matches!(&*align, "t" | "b" | "c") {
            set_align(array, &align);
            return Ok(());
        }
        self.s = format!("[{align}]{}", self.rest());
        self.i = 0;
        self.check_macros()
    }

    fn flalign(
        &mut self,
        name: &'static str,
        padded: bool,
        center: bool,
        align: &str,
        breaks: &str,
        width: &'static str,
    ) -> Res<ArrayItem> {
        self.check_nesting(true)?;
        self.begin(name)?;
        let mut array = ArrayItem {
            kind: Table::Flalign { padded, center },
            ..ArrayItem::default()
        };
        array.set("width", "100%");
        array.set("displaystyle", true);
        array.set("columnalign", text::columns(align));
        array.set("columnspacing", "0em");
        array.set("columnwidth", width);
        array.set("rowspacing", "3pt");
        array.set("data-break-align", text::align_names(breaks)?.join(" "));
        array.set("side", "right");
        array.set("minlabelspacing", "0.8em");
        array.set("data-width-includes-label", true);
        Ok(array)
    }

    /// The number of column pairs of `alignat`.
    fn pairs(&mut self) -> Res<usize> {
        let count = self.argument()?;
        if !count.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Refused);
        }
        if count.is_empty() {
            return Ok(0);
        }
        let count: usize = count.parse().map_err(|_| Refused)?;
        if count > MAX_PAIRS {
            return Err(Refused);
        }
        Ok(count)
    }

    fn multlined(&mut self, name: &'static str) -> Res<ArrayItem> {
        let (mut position, mut width) = ("c".to_owned(), String::new());
        let is_space_next = |this: &Self| this.peek().is_some_and(is_space);
        if !is_space_next(self) {
            let given = self.brackets_or("c")?;
            if matches!(&*given, "c" | "t" | "b") {
                position = given;
                if !is_space_next(self) {
                    width = self.brackets_or("")?;
                }
            } else {
                width = given;
            }
            if !width.is_empty() {
                text::match_dimen(&width, false).ok_or(Refused)?;
            }
        }
        self.begin(name)?;
        let mut array = ArrayItem {
            kind: Table::Multlined,
            ..ArrayItem::default()
        };
        array.set("displaystyle", true);
        array.set("rowspacing", ".5em");
        if width.is_empty() {
            width.push_str("auto");
        }
        array.set("width", width);
        array.set("columnwidth", "100%");
        set_align(&mut array, &position);
        Ok(array)
    }

    fn indent_align(&mut self) -> Res<Item> {
        let mut shifts = Vec::new();
        for _ in 0..3 {
            let shift = self.brackets()?.filter(|s| !s.is_empty());
            if let Some(shift) = &shift {
                text::match_dimen(shift, false).ok_or(Refused)?;
            }
            shifts.push(shift);
        }
        let letters = self.argument()?;
        if letters.len() > 3 || !letters.bytes().all(|b| matches!(b, b'l' | b'c' | b'r')) {
            return Err(Refused);
        }
        let names = text::columns(&letters);
        let mut align: Vec<&str> = names.split(' ').filter(|a| !a.is_empty()).collect();
        if let [only] = align[..] {
            align.push(only);
        }
        let align = |at: usize| align.get(at).map(|a| owned(a));
        let shift = |at: usize| shifts[at].as_deref().map(owned);
        let def = [
            ("indentshiftfirst", shift(0)),
            ("indentshift", shift(1).or_else(|| shift(0))),
            ("indentshiftlast", shift(2)),
            ("indentalignfirst", align(0)),
            ("indentalign", align(1)),
            ("indentalignlast", align(2)),
        ];
        let def = def
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)))
            .collect();
        Ok(Item::new(ItemKind::Mstyle(def)))
    }

    /// `SpreadLines`: more space between the rows of the tables inside.
    fn spread(&mut self, name: &'static str) -> Res {
        if !std::mem::take(&mut self.env_mut().closing) {
            let spread = Some(self.dimen()?);
            self.check_nesting(true)?;
            return self.push(Item::new(ItemKind::Begin { name, spread }));
        }
        let Some(Item {
            kind:
                ItemKind::Begin {
                    spread: Some(spread),
                    ..
                },
            nodes,
            ..
        }) = self.pop()
        else {
            return Err(Refused);
        };
        for &node in &nodes {
            self.spread_lines(node, &spread);
        }
        let node = self.row(Kind::Inferred, &nodes);
        self.push_node(node)
    }

    /// `checkEqnEnv`: equations stand alone, or in what may hold them.
    fn check_nesting(&self, nestable: bool) -> Res {
        let top = self.top()?;
        let empty = top.nodes.is_empty();
        let holds = match &top.kind {
            ItemKind::Begin { spread, .. } => spread.is_some(),
            ItemKind::Array(array) => array.nestable && nestable && empty,
            ItemKind::Start => empty,
            _ => false,
        };
        holds.then_some(()).ok_or(Refused)
    }
}

/// `setArrayAlign`.
fn set_align(array: &mut ArrayItem, align: &str) {
    match align {
        "" => {}
        "t" => array.set("align", "baseline 1"),
        "b" => array.set("align", "baseline -1"),
        "c" => array.set("align", "axis"),
        align => array.set("align", owned(align)),
    }
}
