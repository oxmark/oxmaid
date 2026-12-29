//! What each command does: `base/BaseMethods.ts`, `ams/AmsMethods.ts`,
//! `mathtools/MathtoolsMethods.ts` and the smaller packages.

use super::items::{ArrayItem, Item, ItemKind, Table};
use super::tables::{Entry, COLORS, F};
use super::*;

/// The height of a big delimiter: `P_HEIGHT`.
const BIG: f64 = 1.2 / 0.85;

const LENGTH_ZERO: Val = Val::Num(0.0);

fn class_def(class: i8) -> (&'static str, Val) {
    ("texClass", f64::from(class).into())
}

/// The character of a hexadecimal code.
fn entity(code: &str) -> String {
    u32::from_str_radix(code, 16)
        .ok()
        .and_then(char::from_u32)
        .map_or(String::new(), String::from)
}

fn number(args: &[&'static str], at: usize) -> f64 {
    arg(args, at).and_then(|a| a.parse().ok()).unwrap_or(0.0)
}

impl Parser<'_> {
    /// Runs the entry of a command or a character, called `name`.
    pub(super) fn run(&mut self, entry: &'static Entry, name: &str) -> Res {
        let args = entry.2;
        match entry.1 {
            F::LcGreek
            | F::UcGreek
            | F::Mathchar0mi
            | F::Mathchar0mo
            | F::Mathchar7
            | F::Delimiter => self.symbol(entry.1, args),
            F::Space => Ok(()),
            F::Hash | F::Refuse | F::HandleTag | F::HandleRef => Err(Refused),
            F::Open => self.push(Item::new(ItemKind::Open)),
            F::Close => self.push(Item::new(ItemKind::Close)),
            F::Superscript => self.script(true),
            F::Subscript => self.script(false),
            F::Macro => self.expand(args),
            F::BeginEnd => self.begin_end(name),
            F::Entry => self.end_cell(),
            F::Genfrac => self.genfrac(args),
            F::HBox => self.text_box(args),
            F::MathFont => self.math_font(args),
            F::CrLaTeX => self.line_end(args),
            F::Sqrt => self.square_root(),
            _ => self.run_base(entry.1, args, name),
        }
    }

    #[inline(never)]
    fn run_base(&mut self, f: F, args: &'static [&'static str], name: &str) -> Res {
        let first = arg(args, 0);
        match f {
            F::Bar => {
                let def = [("stretchy", false.into()), class_def(class::ORD)];
                let mo = self.token(Kind::Mo, name, &def);
                self.cfg.tree.set_prop(mo, "keep-attrs", "stretchy");
                self.push_node(mo)
            }
            F::Tilde => self.push_token(Kind::Mtext, "\u{A0}", &[]),
            F::Prime => self.prime(),
            F::Comment => {
                let end = self.rest().find('\n').unwrap_or(self.rest().len());
                self.i += end;
                Ok(())
            }
            F::SetFont => {
                self.env_mut().font = first;
                self.push(Item::new(ItemKind::Null))
            }
            F::SetStyle => {
                let def = vec![
                    ("displaystyle", (args[1] == "true").into()),
                    ("scriptlevel", number(args, 2).into()),
                ];
                self.push(Item::new(ItemKind::Style(def)))
            }
            F::SetSize => {
                let def = vec![("mathsize", plain_em(number(args, 0)))];
                self.push(Item::new(ItemKind::Style(def)))
            }
            F::Spacer => {
                let def = [("width", plain_em(number(args, 0)))];
                let space = self.node(Kind::Mspace, &[], &def);
                let def = [("scriptlevel", LENGTH_ZERO)];
                let style = self.node(Kind::Mstyle, &[space], &def);
                self.push_node(style)
            }
            F::DiscretionaryTimes => {
                let def = [("linebreakmultchar", "\u{D7}".into())];
                self.push_token(Kind::Mo, "\u{2062}", &def)
            }
            F::AllowBreak => self.push_token(Kind::Mspace, "", &[]),
            F::Break => self.push_token(Kind::Mspace, "", &[("linebreak", "newline".into())]),
            F::Linebreak => {
                let linebreak = first.unwrap_or("");
                let tree = &mut self.cfg.tree;
                let prev = self.stack.last().and_then(Item::first);
                let mut insert = true;
                if let Some(mo) = prev.filter(|&p| tree[p].kind == Kind::Mo) {
                    let after =
                        operator_after(tree, mo) || !tree[mo].attrs.is("linebreakstyle", "before");
                    if after {
                        tree.set(mo, "linebreak", linebreak);
                        insert = false;
                    }
                }
                self.push(Item::new(ItemKind::Break { linebreak, insert }))
            }
            F::LeftRight => {
                let fence = self.get_delimiter(false)?;
                let color = self.env().color.clone();
                self.push(Item::new(match name {
                    "\\left" => ItemKind::Left(fence),
                    "\\right" => ItemKind::Right(fence, color),
                    _ => ItemKind::Middle(fence, color),
                }))
            }
            F::NamedFn => {
                let text = first.unwrap_or(&name[1..]).replace("&thinsp;", "\u{2006}");
                let mi = self.token(Kind::Mi, text, &[class_def(class::OP)]);
                self.push(Item::with(ItemKind::Function, mi))
            }
            F::NamedOp => {
                let text = first
                    .unwrap_or(&name[1..])
                    .replacen("&thinsp;", "\u{2006}", 1);
                let def = [
                    ("movablelimits", true.into()),
                    ("movesupsub", true.into()),
                    ("form", "prefix".into()),
                    class_def(class::OP),
                ];
                self.push_token(Kind::Mo, text, &def)
            }
            F::Limits => self.limits(first == Some("true")),
            F::Over => self.over(name, first, arg(args, 1)),
            F::Root => {
                let index = self.up_to("\\of")?;
                let base = self.parse_argument()?;
                let index = self.root_index(index)?;
                let node = self.node(Kind::Mroot, &[base, index], &[]);
                self.push_node(node)
            }
            F::MoveRoot => self.move_root(first == Some("leftRoot")),
            F::Accent => self.accent(args),
            F::UnderOver => {
                let over = name[1..].starts_with('o');
                self.stretched(args, over, first_true(args, 1))
            }
            F::OverUnder => self.stretched(args, args[1] == "over", first_true(args, 2)),
            F::Overset => {
                let (above, base) = (self.parse_argument()?, self.parse_argument()?);
                let def = [("accent", self.is_accent(above))];
                self.fix_limits(base);
                let node = self.node(Kind::Mover, &[base, above], &def);
                self.push_node(node)
            }
            F::Underset => {
                let (below, base) = (self.parse_argument()?, self.parse_argument()?);
                let def = [("accentunder", self.is_accent(below))];
                self.fix_limits(base);
                let node = self.node(Kind::Munder, &[base, below], &def);
                self.push_node(node)
            }
            F::Overunderset => {
                let (above, below) = (self.parse_argument()?, self.parse_argument()?);
                let base = self.parse_argument()?;
                let def = [
                    ("accent", self.is_accent(above)),
                    ("accentunder", self.is_accent(below)),
                ];
                self.fix_limits(base);
                let node = self.node(Kind::Munderover, &[base, below, above], &def);
                self.push_node(node)
            }
            F::TeXAtom => self.atom(number(args, 0) as i8),
            F::VBox => {
                let align = first.unwrap_or("");
                let tex = self.argument()?;
                let env = self.env().clone();
                let piece = self.read(tex, env)?;
                let mut def = vec![("data-vertical-align", align.into()), class_def(class::ORD)];
                if let Some(width) = piece.hsize {
                    def.push(("width", width.into()));
                    def.push(("data-overflow", "linebreak".into()));
                }
                let node = self.node(Kind::Mpadded, &[piece.node], &def);
                self.cfg.tree.set_prop(node, "vbox", align);
                self.push_node(node)
            }
            F::Hsize => {
                if self.next() == Some('=') {
                    self.i += 1;
                }
                self.env_mut().hsize = Some(self.dimen()?);
                self.push(Item::new(ItemKind::Null))
            }
            F::ParBox => {
                let align = self.brackets_or("c")?;
                let width = self.dimen()?;
                let tex = self.argument()?;
                let inner = self.internal_math(&tex, None, None)?;
                let [align] = text::align_names(&align)?[..] else {
                    return Err(Refused);
                };
                let def = [
                    ("width", width.into()),
                    ("data-overflow", "linebreak".into()),
                    ("data-vertical-align", align.into()),
                ];
                let node = self.node(Kind::Mpadded, &inner, &def);
                self.cfg.tree.set_prop(node, "vbox", align);
                self.push_node(node)
            }
            F::BreakAlign => self.break_align(),
            F::MmlToken => self.mml_token(),
            F::Strut => {
                let row = self.node(Kind::Mrow, &[], &[]);
                let def = [
                    ("height", "8.6pt".into()),
                    ("depth", "3pt".into()),
                    ("width", LENGTH_ZERO),
                ];
                let node = self.node(Kind::Mpadded, &[row], &def);
                self.push_node(node)
            }
            F::Phantom => {
                let (v, h) = (first == Some("1"), arg(args, 1) == Some("1"));
                let inner = self.parse_argument()?;
                let mut node = self.node(Kind::Mphantom, &[inner], &[]);
                if v || h {
                    let mut def = Vec::new();
                    if h {
                        def.push(("height", LENGTH_ZERO));
                        def.push(("depth", LENGTH_ZERO));
                    }
                    if v {
                        def.push(("width", LENGTH_ZERO));
                    }
                    node = self.node(Kind::Mpadded, &[node], &def);
                }
                self.push_atom(node)
            }
            F::Smash => {
                let sides = self.brackets_or("")?;
                let inner = self.parse_argument()?;
                let def: Def<'_> = match &*text::trim_spaces(&sides) {
                    "b" => &[("depth", LENGTH_ZERO)],
                    "t" => &[("height", LENGTH_ZERO)],
                    _ => &[("height", LENGTH_ZERO), ("depth", LENGTH_ZERO)],
                };
                let node = self.node(Kind::Mpadded, &[inner], def);
                self.push_atom(node)
            }
            F::Lap => {
                let inner = self.parse_argument()?;
                let mut def = vec![("width", LENGTH_ZERO)];
                if name == "\\llap" {
                    def.push(("lspace", "-1width".into()));
                }
                let node = self.node(Kind::Mpadded, &[inner], &def);
                self.push_atom(node)
            }
            F::RaiseLower => {
                let height = self.dimen()?;
                let (size, down) = match height.strip_prefix('-') {
                    Some(size) => (size, name == "\\raise"),
                    None => (&*height, name == "\\lower"),
                };
                let signs = if down { ['-', '+'] } else { ['+', '-'] };
                let [height, depth] = signs.map(|sign| format!("{sign}{size}"));
                self.push(Item::new(ItemKind::Raise { height, depth }))
            }
            F::MoveLeftRight => {
                let by = self.dimen()?;
                let back = match by.strip_prefix('-') {
                    Some(by) => by.to_owned(),
                    None => format!("-{by}"),
                };
                let (by, back) = if name == "\\moveleft" {
                    (back, by)
                } else {
                    (by, back)
                };
                let left = self.node(Kind::Mspace, &[], &[("width", by.into())]);
                let right = self.node(Kind::Mspace, &[], &[("width", back.into())]);
                self.push(Item::new(ItemKind::Move { left, right }))
            }
            F::Hskip => {
                let mut def = vec![("width", self.dimen()?.into())];
                if first == Some("true") {
                    def.push(("linebreak", "nobreak".into()));
                }
                let node = self.node(Kind::Mspace, &[], &def);
                self.push_node(node)
            }
            F::Nonscript => self.push(Item::new(ItemKind::Nonscript)),
            F::Rule => {
                let mut def = Vec::new();
                for name in ["width", "height", "depth"] {
                    def.push((name, self.dimen()?.into()));
                }
                if first != Some("blank") {
                    def.push(("mathbackground", self.ink()));
                }
                let node = self.node(Kind::Mspace, &[], &def);
                self.push_node(node)
            }
            F::RuleLatex => self.latex_rule(),
            F::MakeBig => {
                let size = number(args, 1) * BIG;
                let mut size = crate::v13::core::svg::escape::js_number(size);
                if let Some(point) = size.find('.') {
                    size.truncate(point + 4);
                }
                let size: Val = (size + "em").into();
                let fence = self.get_delimiter(true)?;
                let def = [
                    ("minsize", size.clone()),
                    ("maxsize", size),
                    ("fence", true.into()),
                    ("stretchy", true.into()),
                    ("symmetric", true.into()),
                ];
                let mo = self.token(Kind::Mo, fence, &def);
                let node = self.node(Kind::TexAtom, &[mo], &[class_def(number(args, 0) as i8)]);
                self.push_node(node)
            }
            F::BuildRel => {
                let above = self.up_to("\\over")?;
                let above = self.inner(above)?;
                let base = self.parse_argument()?;
                let node = self.node(Kind::Munderover, &[], &[]);
                self.cfg.tree.set_child(node, 0, Some(base));
                self.cfg.tree.set_child(node, 2, Some(above));
                let atom = self.node(Kind::TexAtom, &[node], &[class_def(class::REL)]);
                self.push_node(atom)
            }
            F::Not => self.push(Item::new(ItemKind::Not)),
            F::Dots => {
                let def = [("stretchy", false.into())];
                let low = self.token(Kind::Mo, "\u{2026}", &def);
                let middle = self.token(Kind::Mo, "\u{22EF}", &def);
                self.push(Item::new(ItemKind::Dots { low, middle }))
            }
            F::Matrix => self.matrix(args),
            F::Cr => self.push(Item::new(ItemKind::Cell {
                row: true,
                linebreak: false,
            })),
            F::HLine => self.line(first.unwrap_or("solid")),
            F::HFill => {
                let (nodes, array) = self.table().ok_or(Refused)?;
                array.hfill.push(nodes.len());
                Ok(())
            }
            F::HandleLabel => {
                if self.argument()?.is_empty() {
                    return Ok(());
                }
                if std::mem::replace(&mut self.cfg.labelled, true) {
                    return Err(Refused);
                }
                Ok(())
            }
            F::MathChoice => {
                let mut children = [0; 4];
                for child in &mut children {
                    *child = self.parse_argument()?;
                }
                let node = self.node(Kind::MathChoice, &children, &[]);
                self.push_node(node)
            }
            F::FBox | F::FrameBox | F::MakeBox | F::MathMakeBox => self.boxed(f),
            F::Boldsymbol => {
                let tex = self.argument()?;
                let env = Env {
                    bold: true,
                    ..self.env().clone()
                };
                let node = self.read(tex, env)?.node;
                self.push_node(node)
            }
            F::Verb => {
                let end = self.next().ok_or(Refused)?;
                self.i += end.len_utf8();
                let len = self.rest().find(end).ok_or(Refused)?;
                let text = self.rest()[..len].replace(' ', "\u{A0}");
                self.i += len + end.len_utf8();
                self.push_token(Kind::Mtext, text, &[("mathvariant", "monospace".into())])
            }
            _ => self.run_ams(f, args, name),
        }
    }

    #[inline(never)]
    fn run_ams(&mut self, f: F, args: &'static [&'static str], name: &str) -> Res {
        let first = arg(args, 0);
        match f {
            F::HandleOperatorName => self.operator_name(),
            F::SideSet => self.side_set(),
            F::MultiIntegral => {
                let mut integral = first.unwrap_or("").to_owned();
                if self.next() == Some('\\') {
                    let i = self.i;
                    let next = self.argument()?;
                    self.i = i;
                    if next == "\\limits" {
                        integral = format!("\\!\\!\\mathop{{\\,\\,{integral}}}");
                    }
                }
                self.s = format!("{integral} {}", self.rest());
                self.i = 0;
                self.check_macros()
            }
            F::XArrow => self.arrow(args),
            F::HandleShove => self.shove(first.unwrap_or("")),
            F::CFrac => {
                let align = self.brackets_or("")?;
                let mut parts = [0; 2];
                let texts = [self.argument()?, self.argument()?];
                for (part, tex) in parts.iter_mut().zip(texts) {
                    *part = self.inner(format!("\\strut\\textstyle{{{tex}}}"))?;
                }
                let node = self.node(Kind::Mfrac, &parts, &[]);
                let align = match &*text::trim_spaces(&align) {
                    "" => None,
                    "l" => Some("left"),
                    "r" => Some("right"),
                    _ => return Err(Refused),
                };
                if let Some(align) = align {
                    let def = [("numalign", align.into()), ("denomalign", align.into())];
                    self.define(node, &def);
                }
                self.push_node(node)
            }
            F::Cancel | F::Enclose => {
                let notation = match first {
                    Some(notation) => notation.to_owned(),
                    None => self.argument()?.replace(',', " "),
                };
                let mut def = self.enclose_options()?;
                let inner = self.parse_argument()?;
                def.push(("notation", notation.into()));
                let node = self.node(Kind::Menclose, &[inner], &def);
                self.push_node(node)
            }
            F::CancelTo => {
                let mut def = self.enclose_options()?;
                let (value, inner) = (self.parse_argument()?, self.parse_argument()?);
                def.push((
                    "notation",
                    "updiagonalstrike updiagonalarrow northeastarrow".into(),
                ));
                let raise = [
                    ("depth", "-.1em".into()),
                    ("height", "+.1em".into()),
                    ("voffset", ".1em".into()),
                ];
                let value = self.node(Kind::Mpadded, &[value], &raise);
                let inner = self.node(Kind::Menclose, &[inner], &def);
                let node = self.node(Kind::Msup, &[inner, value], &[]);
                self.push_node(node)
            }
            F::Color => {
                let color = self.color(None)?;
                self.env_mut().color = Some(color.clone());
                self.push(Item::new(ItemKind::Style(vec![(
                    "mathcolor",
                    color.into(),
                )])))
            }
            F::TextColor => {
                let color = self.color(None)?;
                let tex = self.argument()?;
                let env = Env {
                    color: Some(color.clone()),
                    ..self.env().clone()
                };
                let inner = self.read(tex, env)?.node;
                let node = self.node(Kind::Mstyle, &[inner], &[("mathcolor", color.into())]);
                self.push_node(node)
            }
            F::ColorBox => {
                let color = self.color(None)?;
                self.color_box(color, None)
            }
            F::FColorBox => {
                let model = self.brackets_or("")?;
                let border = self.argument()?;
                let border = color(&model, &border)?;
                let fill = self.color(Some(&model))?;
                self.color_box(fill, Some(border))
            }
            F::CdArrow => self.cd_arrow(),
            F::CdMinWidth => {
                self.env_mut().cd_width = Some(self.dimen()?);
                Ok(())
            }
            F::CdMinHeight => {
                self.env_mut().cd_height = Some(self.dimen()?);
                Ok(())
            }
            _ => self.run_mathtools(f, args, name),
        }
    }

    #[inline(never)]
    fn run_mathtools(&mut self, f: F, args: &'static [&'static str], name: &str) -> Res {
        let first = arg(args, 0);
        match f {
            F::MathLap => {
                let style = self.brackets_or("")?;
                let inner = self.parse_argument()?;
                let padded = self.node(Kind::Mpadded, &[inner], &lap(first));
                let def = [("data-cramped", first_true(args, 1).into())];
                let node = self.node(Kind::Mstyle, &[padded], &def);
                self.display_level(node, &style);
                self.push_atom(node)
            }
            F::Cramped => {
                let style = self.brackets_or("")?;
                let inner = self.parse_argument()?;
                let def = [("data-cramped", true.into())];
                let node = self.node(Kind::Mstyle, &[inner], &def);
                self.display_level(node, &style);
                self.push_node(node)
            }
            F::MtLap => {
                let tex = self.argument()?;
                let inner = self.internal_math(&tex, Some(0.0), None)?;
                let node = self.node(Kind::Mpadded, &inner, &lap(first));
                self.push_node(node)
            }
            F::MathMBox => {
                let inner = self.parse_argument()?;
                let node = self.node(Kind::Mrow, &[inner], &[]);
                self.push_node(node)
            }
            F::UnderOverBracket => self.bracket(name[1..].starts_with('o')),
            F::Aboxed => self.boxed_equation(),
            F::ArrowBetweenLines => {
                self.alignment()?;
                let (nodes, array) = self.table().ok_or(Refused)?;
                if !nodes.is_empty() || !array.row.is_empty() {
                    return Err(Refused);
                }
                let star = self.star();
                let symbol = self.brackets_or("\\Updownarrow")?;
                if star {
                    self.with_table(Self::end_entry)?;
                    self.with_table(Self::end_entry)?;
                }
                let node = self.inner(if star {
                    format!("\\quad{symbol}")
                } else {
                    format!("{symbol}\\quad")
                })?;
                self.push_node(node)?;
                self.with_table(Self::end_entry)?;
                self.with_table(|this, array, _| this.end_row(array))
            }
            F::VDotsWithin => self.dots_within(),
            F::ShortVDotsWithin => {
                let star = self.star();
                let table = self.table().is_some();
                if table {
                    self.flush_above()?;
                    if !star {
                        self.with_table(Self::end_entry)?;
                    }
                }
                self.dots_within()?;
                if table {
                    if star {
                        self.with_table(Self::end_entry)?;
                    }
                    self.flush_below()?;
                }
                Ok(())
            }
            F::FlushSpaceAbove => self.flush_above(),
            F::FlushSpaceBelow => self.flush_below(),
            F::CenterColon => {
                let mut node = self.token(Kind::Mo, ":", &[]);
                if first_true(args, 0) && first_true(args, 1) {
                    let mut def = vec![
                        ("voffset", ".04em".into()),
                        ("height", "+.04em".into()),
                        ("depth", "-.04em".into()),
                    ];
                    if first_true(args, 2) {
                        def.push(("width", "-.08em".into()));
                        def.push(("lspace", "-.04em".into()));
                    }
                    node = self.node(Kind::Mpadded, &[node], &def);
                }
                self.push_node(node)
            }
            F::Relation => {
                let tex = first
                    .unwrap_or("")
                    .replace(':', "\\MTThinColon")
                    .replace('-', "\\mathrel{-}");
                self.rewrite(&format!("\\mathrel{{{tex}}}"), self.i)?;
                self.check_macros()
            }
            F::NArrow => self.negated_arrow(first.unwrap_or(""), args[1]),
            F::SplitFrac => {
                let (above, below) = (self.parse_argument()?, self.parse_argument()?);
                let mut gap = || {
                    let mi = self.token(Kind::Mi, "", &[]);
                    let space = self.token(Kind::Mspace, "", &[("width", "1em".into())]);
                    (mi, space)
                };
                let ((mi1, space1), (mi2, space2)) = (gap(), gap());
                let zero = [("scriptlevel", LENGTH_ZERO)];
                let above = self.node(Kind::Mstyle, &[above, mi1, space1], &zero);
                let below = self.node(Kind::Mstyle, &[space2, mi2, below], &zero);
                let def = [
                    ("linethickness", LENGTH_ZERO),
                    ("numalign", "left".into()),
                    ("denomalign", "right".into()),
                ];
                let node = self.node(Kind::Mfrac, &[above, below], &def);
                let def = [
                    ("displaystyle", first_true(args, 0).into()),
                    ("scriptlevel", LENGTH_ZERO),
                ];
                let node = self.node(Kind::Mstyle, &[node], &def);
                self.push_node(node)
            }
            F::XMathStrut => {
                let depth = self.brackets()?;
                let height = signed(&self.argument()?)?;
                let depth = match depth.filter(|d| !d.is_empty()) {
                    Some(depth) => signed(&depth)?,
                    None => height.clone(),
                };
                let mo = self.token(Kind::Mo, "(", &[("stretchy", false.into())]);
                let phantom = self.node(Kind::Mphantom, &[mo], &[]);
                let def = [
                    ("width", LENGTH_ZERO),
                    ("height", (height + "height").into()),
                    ("depth", (depth + "depth").into()),
                ];
                let node = self.node(Kind::Mpadded, &[phantom], &def);
                let atom = self.node(Kind::TexAtom, &[node], &[class_def(class::ORD)]);
                self.push_node(atom)
            }
            F::Prescript => {
                let (sup, sub) = (self.script_argument()?, self.script_argument()?);
                let base = self.script_argument()?;
                let is_none = |this: &Self, id: Id| this.cfg.tree[id].kind == Kind::None;
                if is_none(self, sup) && is_none(self, sub) {
                    return self.push_node(base);
                }
                let node = self.node(Kind::Mmultiscripts, &[base], &[]);
                self.cfg.tree[node].children.extend([None, None]);
                let mark = self.node(Kind::Mprescripts, &[], &[]);
                for child in [mark, sub, sup] {
                    self.cfg.tree.append(node, child);
                }
                self.cfg.tree.set_prop(node, "fixPrescript", true);
                self.push_node(node)
            }
            F::MacroWithTemplate => self.adjust_limits(first.unwrap_or("")),
            _ => Err(Refused),
        }
    }

    fn push_atom(&mut self, node: Id) -> Res {
        let atom = self.node(Kind::TexAtom, &[node], &[]);
        self.push_node(atom)
    }

    /// The colour of rules.
    fn ink(&self) -> Val {
        match &self.env().color {
            Some(color) if !color.is_empty() => owned(color),
            _ => "black".into(),
        }
    }

    // Scripts.

    fn script(&mut self, sup: bool) -> Res {
        if self.next().is_some_and(|c| c.is_ascii_digit()) {
            self.s.insert(self.i + 1, ' ');
            self.cfg.work += self.s.len();
            if self.cfg.work > MAX_WORK {
                return Err(Refused);
            }
        }
        let mut primes = None;
        let base = if let ItemKind::Prime = self.top()?.kind {
            let nodes = self.pop().map(|item| item.nodes).unwrap_or_default();
            primes = nodes.get(1).copied();
            nodes.first().copied()
        } else {
            self.top_mut()?.nodes.pop()
        };
        let mut base = match base {
            Some(base) => base,
            None => self.token(Kind::Mi, "", &[]),
        };
        let tree = &self.cfg.tree;
        let movesupsub = tree.prop(base, "movesupsub").cloned();
        let kind = tree[base].kind;
        let mut position = if sup {
            tree.above(base)
        } else if matches!(kind, Kind::Msup | Kind::Mover) {
            2
        } else {
            1
        };
        let taken = tree.child(base, position).is_some();
        let scripts = kind.is_scripts() && kind != Kind::Msup;
        let limits = kind.is_limits() && kind != Kind::Mover;
        if taken && (scripts || limits && !tree.prop_true(base, "subsupOK")) {
            return Err(Refused);
        }
        if !scripts {
            if movesupsub.as_ref().is_some_and(Val::truthy) {
                if !limits || taken {
                    let def = [("movesupsub", true.into())];
                    base = self.node(Kind::Munderover, &[base], &def);
                }
            } else {
                base = self.node(Kind::Msubsup, &[base], &[]);
            }
            position = if sup { 2 } else { 1 };
        }
        self.push(Item::with(
            ItemKind::Subsup {
                position,
                primes,
                movesupsub,
            },
            base,
        ))
    }

    fn prime(&mut self) -> Res {
        let base = match self.top_mut()?.nodes.pop() {
            Some(base) => base,
            None => self.token(Kind::Mi, "", &[]),
        };
        let tree = &self.cfg.tree;
        let kind = tree[base].kind;
        let scripts = kind.is_scripts() && kind != Kind::Msup;
        let limits = kind.is_limits() && kind != Kind::Mover;
        if tree.child(base, 2).is_some() && (scripts || limits && !tree.prop_true(base, "subsupOK"))
        {
            return Err(Refused);
        }
        let mut count = 1;
        while let Some(c @ ('\'' | '\u{2019}')) = self.next() {
            self.i += c.len_utf8();
            count += 1;
        }
        let text = match count {
            1 => "\u{2032}".to_owned(),
            2 => "\u{2033}".to_owned(),
            3 => "\u{2034}".to_owned(),
            4 => "\u{2057}".to_owned(),
            _ => "\u{2032}".repeat(count),
        };
        let mo = self.token(Kind::Mo, text, &[("variantForm", true.into())]);
        let mut item = Item::with(ItemKind::Prime, base);
        item.nodes.push(mo);
        self.push(item)
    }

    /// `Limits`: `\limits` and `\nolimits`.
    fn limits(&mut self, limits: bool) -> Res {
        let mut op = self.top()?.first().ok_or(Refused)?;
        let tree = &mut self.cfg.tree;
        let core = tree.core_mo(op);
        if tree.class(core) != Some(class::OP) && tree.prop(op, "movesupsub").is_none() {
            return Err(Refused);
        }
        let kind = tree[op].kind;
        let other = match limits {
            false if kind.is_limits() => Some(Kind::Msubsup),
            true if kind.is_scripts() => Some(Kind::Munderover),
            _ => None,
        };
        if let Some(other) = other {
            let node = tree.bare(other);
            for (at, child) in tree[op].children.clone().into_iter().enumerate() {
                tree.set_child(node, at, child);
            }
            op = node;
            if let Some(last) = self.top_mut()?.nodes.last_mut() {
                *last = node;
            }
        }
        let tree = &mut self.cfg.tree;
        tree.set_prop(op, "movesupsub", limits);
        let core = tree.core_mo(op);
        let off = [("movablelimits", false.into())];
        self.define(core, &off);
        let tree = &self.cfg.tree;
        if tree[op].kind != Kind::Mo && tree[op].attrs.truthy("movablelimits")
            || tree.prop_true(op, "movablelimits")
        {
            self.define(op, &off);
        }
        Ok(())
    }

    fn script_argument(&mut self) -> Res<Id> {
        let tex = self.argument()?;
        let tex = text::trim_spaces(&tex);
        if tex.is_empty() {
            return Ok(self.node(Kind::None, &[], &[]));
        }
        let node = self.inner(tex)?;
        let tree = &self.cfg.tree;
        if tree[node].kind == Kind::TexAtom && tree.is_empty(node) {
            return Ok(self.node(Kind::None, &[], &[]));
        }
        Ok(node)
    }

    // Fractions and roots.

    fn over(&mut self, name: &str, open: Option<&'static str>, close: Option<&'static str>) -> Res {
        let (mut left, mut right, mut thickness) = (open, close, None);
        let fenced = open.is_some() || close.is_some();
        if !fenced && name.ends_with("withdelims") {
            left = Some(self.get_delimiter(false)?);
            right = Some(self.get_delimiter(false)?);
        }
        if name.starts_with("\\above") {
            thickness = Some(self.dimen()?.into());
        } else if name.starts_with("\\atop") || fenced {
            thickness = Some(LENGTH_ZERO);
        }
        self.push(Item::new(ItemKind::Over {
            numerator: None,
            thickness,
            left,
            right,
        }))
    }

    fn genfrac(&mut self, args: &'static [&'static str]) -> Res {
        let known = |at: usize| arg(args, at).map(str::to_owned);
        let left = match known(0) {
            None => self.delimiter_argument()?,
            left => left,
        };
        let right = match known(1) {
            None => self.delimiter_argument()?,
            right => right,
        };
        let thickness = match known(2) {
            None => self.argument()?,
            Some(thickness) => thickness,
        };
        let style = match known(3) {
            None => text::trim_spaces(&self.argument()?).into_owned(),
            Some(style) => style,
        };
        let (above, below) = (self.parse_argument()?, self.parse_argument()?);
        let mut node = self.node(Kind::Mfrac, &[above, below], &[]);
        if !thickness.is_empty() {
            self.cfg.tree.set(node, "linethickness", thickness);
        }
        let some = |f: &Option<String>| f.as_ref().is_some_and(|f| !f.is_empty());
        if some(&left) || some(&right) {
            self.cfg.tree.set_prop(node, "withDelims", true);
            node = self.fixed_fence(left.as_deref(), node, right.as_deref())?;
        }
        if !style.is_empty() {
            let style = super::super::mml::parse_int(&style)
                .filter(|s| (0..4).contains(s))
                .ok_or(Refused)?;
            let def = [
                ("displaystyle", (style == 0).into()),
                ("scriptlevel", f64::from((style - 1).max(0)).into()),
            ];
            node = self.node(Kind::Mstyle, &[node], &def);
        }
        self.push_node(node)
    }

    fn square_root(&mut self) -> Res {
        let index = self.brackets()?;
        let mut tex = self.argument()?;
        if tex == "\\frac" {
            tex = format!("\\frac{{{}}}{{{}}}", self.argument()?, self.argument()?);
        }
        let base = self.inner(tex)?;
        let node = match index.filter(|n| !n.is_empty()) {
            None => self.node(Kind::Msqrt, &[base], &[]),
            Some(index) => {
                let index = self.root_index(index)?;
                self.node(Kind::Mroot, &[base, index], &[])
            }
        };
        self.push_node(node)
    }

    /// `parseRoot`.
    fn root_index(&mut self, tex: String) -> Res<Id> {
        let env = Env {
            in_root: true,
            ..self.env().clone()
        };
        let piece = self.read(tex, env)?;
        let mut def = Vec::new();
        if let Some(left) = piece.left_root {
            def.push(("width", left.into()));
        }
        if let Some(up) = piece.up_root {
            def.push(("voffset", owned(&up)));
            def.push(("height", up.into()));
        }
        if def.is_empty() {
            return Ok(piece.node);
        }
        Ok(self.node(Kind::Mpadded, &[piece.node], &def))
    }

    fn move_root(&mut self, left: bool) -> Res {
        let slot = if left { &self.left_root } else { &self.up_root };
        if !self.env().in_root || slot.is_some() {
            return Err(Refused);
        }
        let by = self.argument()?;
        if !by.contains(|c: char| c.is_ascii_digit()) {
            return Err(Refused);
        }
        let by = f64::from(super::super::mml::parse_int(&by).ok_or(Refused)?) / 15.0;
        let mut by = crate::v13::core::svg::escape::js_number(by) + "em";
        if !by.starts_with('-') {
            by.insert(0, '+');
        }
        if left {
            self.left_root = Some(by);
        } else {
            self.up_root = Some(by);
        }
        Ok(())
    }

    // Accents.

    fn is_accent(&self, script: Id) -> Val {
        let tree = &self.cfg.tree;
        let mo = tree.core_mo(script);
        (tree[mo].kind == Kind::Mo && tree.mo_flag(mo, "accent")).into()
    }

    fn accent(&mut self, args: &'static [&'static str]) -> Res {
        let base = self.parse_argument()?;
        let stretchy = arg(args, 1).map(|a| a == "true");
        let mut def = self.font_def();
        def.push(("accent", true.into()));
        def.push(("mathaccent", stretchy.unwrap_or(true).into()));
        def.push(("stretchy", stretchy.unwrap_or(false).into()));
        let mark = self.token(Kind::Mo, entity(args[0]), &def);
        let tree = &self.cfg.tree;
        let core = if tree.is_embellished(base) {
            tree.core_mo(base)
        } else {
            base
        };
        if tree[core].kind == Kind::Mo || tree.prop_true(core, "movablelimits") {
            self.define(core, &[("movablelimits", false.into())]);
        }
        let node = self.node(Kind::Munderover, &[], &[]);
        self.cfg.tree.set_child(node, 0, Some(base));
        self.cfg.tree.set_child(node, 2, Some(mark));
        self.push_atom(node)
    }

    /// `UnderOver`: a stretched symbol over or under the argument.
    fn stretched(&mut self, args: &'static [&'static str], over: bool, stack: bool) -> Res {
        let text = entity(args[0]);
        let wide = matches!(
            &*text,
            "\u{2190}"
                | "\u{2192}"
                | "\u{2194}"
                | "\u{23DC}"
                | "\u{23DD}"
                | "\u{23DE}"
                | "\u{23DF}"
        );
        let def = [("stretchy", true.into()), ("accent", true.into())];
        let mo = self.token(Kind::Mo, text, &def);
        if wide {
            self.cfg.tree.set_prop(mo, "mathaccent", false);
        }
        let base = self.parse_argument()?;
        let node = self.under_over(base, mo, over, stack);
        self.push_node(node)
    }

    fn arrow(&mut self, args: &'static [&'static str]) -> Res {
        let (left, right) = (number(args, 1), number(args, 2));
        let below = self.brackets()?.filter(|b| !b.is_empty());
        let above = self.parse_argument()?;
        let code = char::from_u32(number(args, 0) as u32).unwrap_or(' ');
        let mut def = vec![("stretchy", true.into()), class_def(class::ORD)];
        if number(args, 3) > 0.0 {
            def.push(("minsize", em(number(args, 3))));
        }
        let strut = self.node(Kind::Mspace, &[], &[("depth", ".2em".into())]);
        let mo = self.token(Kind::Mo, code, &def);
        let mo = self.node(Kind::Mstyle, &[mo], &[("scriptlevel", LENGTH_ZERO)]);
        let node = self.node(Kind::Munderover, &[mo], &[]);
        let width = format!("+{}", text::em((left + right) / 18.0));
        let pad = |shift: &'static str, name: &'static str, by: &'static str| {
            [
                ("width", owned(&width)),
                ("lspace", em(left / 18.0)),
                ("voffset", shift.into()),
                (name, by.into()),
            ]
        };
        let label = self.node(
            Kind::Mpadded,
            &[above, strut],
            &pad("-.2em", "height", "-.2em"),
        );
        self.cfg.tree.set_child(node, 2, Some(label));
        if let Some(below) = below {
            let below = self.inner(below)?;
            let strut = self.node(Kind::Mspace, &[], &[("height", ".75em".into())]);
            let label = self.node(
                Kind::Mpadded,
                &[below, strut],
                &pad(".15em", "depth", "-.15em"),
            );
            self.cfg.tree.set_child(node, 1, Some(label));
        }
        self.cfg.tree.set_prop(node, "subsupOK", true);
        let none = self.node(Kind::TexAtom, &[], &[class_def(class::NONE)]);
        let atom = self.node(Kind::TexAtom, &[none, node], &[class_def(class::REL)]);
        self.push_node(atom)
    }

    /// `UnderOverBracket`.
    fn bracket(&mut self, over: bool) -> Res {
        let thickness = self.brackets_or(".1em")?;
        let thickness = super::super::lengths::to_em(&thickness, 0.1, 1.0, 16.0);
        let height = self.brackets_or(".2em")?;
        let tex = self.argument()?;
        let base = self.inner(&*tex)?;
        let copy = self.inner(&*tex)?;
        let phantom = self.node(Kind::Mphantom, &[copy], &[]);
        let side = if over { "bottom" } else { "top" };
        let def = [
            (
                "style",
                format!(
                    "border: {} solid; border-{side}: none",
                    plain_em(thickness).text()
                )
                .into(),
            ),
            ("height", height.into()),
            ("depth", LENGTH_ZERO),
        ];
        let script = self.node(Kind::Mpadded, &[phantom], &def);
        let node = self.under_over(base, script, over, true);
        let tree = &mut self.cfg.tree;
        let style = tree.child(tree.holder(node), 0).ok_or(Refused)?;
        tree.set(style, if over { "accent" } else { "accentunder" }, true);
        self.push_node(node)
    }

    // Atoms.

    fn math_font(&mut self, args: &'static [&'static str]) -> Res {
        let tex = self.argument()?;
        let mut env = self.env().clone();
        env.font = Some(arg(args, 0).unwrap_or(""));
        env.italic = Some(arg(args, 1).unwrap_or(""));
        env.no_auto_op = true;
        if env.letters == Letters::Single {
            env.letters = Letters::Word;
        }
        let node = self.read(tex, env)?.node;
        self.push_atom(node)
    }

    fn atom(&mut self, class: i8) -> Res {
        let mut def = vec![class_def(class)];
        if class != class::OP {
            let inner = self.parse_argument()?;
            let node = self.node(Kind::TexAtom, &[inner], &def);
            return self.push_node(node);
        }
        def.push(("movesupsub", true.into()));
        def.push(("movablelimits", true.into()));
        let tex = self.argument()?;
        let roman = tex
            .trim_start_matches(is_space)
            .strip_prefix("\\rm")
            .filter(|rest| rest.starts_with(is_space))
            .map(|rest| rest.trim_start_matches(is_space))
            .filter(|rest| {
                !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
            });
        let node = match roman {
            Some(name) => {
                def.push(("mathvariant", "normal".into()));
                self.token(Kind::Mi, name, &def)
            }
            None => {
                let inner = self.inner(tex)?;
                self.node(Kind::TexAtom, &[inner], &def)
            }
        };
        self.push(Item::with(ItemKind::Function, node))
    }

    fn operator_name(&mut self) -> Res {
        let star = self.star();
        let tex = self.argument()?;
        let mut env = self.env().clone();
        env.font = Some("normal");
        env.letters = Letters::Operator;
        env.operator_letters = true;
        env.no_auto_op = true;
        let mut node = self.read(text::trim_spaces(&tex), env)?.node;
        if self.cfg.tree[node].kind == Kind::Mi {
            self.cfg.tree.remove_prop(node, "autoOP");
        } else {
            node = self.node(Kind::TexAtom, &[node], &[]);
        }
        let def = [
            ("movesupsub", star.into()),
            ("movablelimits", true.into()),
            class_def(class::OP),
        ];
        self.define(node, &def);
        if !star && self.next() == Some('\\') {
            let i = self.i;
            self.i += 1;
            if self.control() != "limits" {
                self.i = i;
            }
        }
        self.push(Item::with(ItemKind::Function, node))
    }

    /// `\sideset`.
    fn side_set(&mut self) -> Res {
        let (before, before_rest) = self.side()?;
        let (after, after_rest) = self.side()?;
        let base = self.parse_argument()?;
        let mut node = base;
        if let Some(before) = before {
            if before_rest.is_some() {
                let copy = self.cfg.tree.copy(base, MAX_DEPTH * 4)?;
                let def = [("width", LENGTH_ZERO)];
                let padded = self.node(Kind::Mpadded, &[copy], &def);
                let phantom = self.node(Kind::Mphantom, &[padded], &[]);
                self.cfg.tree.set_child(before, 0, Some(phantom));
            } else {
                node = self.node(Kind::Mmultiscripts, &[base], &[]);
                let mut scripts = Vec::new();
                for (from, mark) in [(after, false), (Some(before), true)] {
                    let Some(from) = from else { continue };
                    if mark {
                        scripts.push(self.node(Kind::Mprescripts, &[], &[]));
                    }
                    for at in 1..=2 {
                        scripts.push(match self.cfg.tree.child(from, at) {
                            Some(script) => script,
                            None => self.node(Kind::None, &[], &[]),
                        });
                    }
                }
                self.cfg.tree.set_prop(node, "scriptalign", "left");
                for script in scripts {
                    self.cfg.tree.append(node, script);
                }
            }
        }
        if let Some(after) = after.filter(|_| node == base) {
            self.cfg.tree.set_child(after, 0, Some(base));
            node = after;
        }
        let def = [
            class_def(class::OP),
            ("movesupsub", true.into()),
            ("movablelimits", true.into()),
        ];
        let atom = self.node(Kind::TexAtom, &[], &def);
        let first = before.filter(|_| before_rest.is_some());
        for child in [first, before_rest, Some(node), after_rest]
            .into_iter()
            .flatten()
        {
            self.cfg.tree.append(atom, child);
        }
        self.push_node(atom)
    }

    /// `splitSideSet`: scripts without a base, and what follows them.
    fn side(&mut self) -> Res<(Option<Id>, Option<Id>)> {
        let node = self.parse_argument()?;
        let tree = &mut self.cfg.tree;
        let bare = |tree: &Tree, id: Id| {
            tree.child(id, 0)
                .is_some_and(|b| tree[b].kind == Kind::Mi && tree[b].text.is_empty())
        };
        let inferred = tree[node].kind == Kind::Inferred;
        if inferred && tree[node].children.is_empty() {
            return Ok((None, None));
        }
        if tree[node].kind.is_scripts() && bare(tree, node) {
            return Ok((Some(node), None));
        }
        match tree.child(node, 0) {
            Some(first) if inferred && bare(tree, first) => {
                tree[node].children.remove(0);
                Ok((Some(first), Some(node)))
            }
            _ => Ok((None, Some(node))),
        }
    }

    fn mml_token(&mut self) -> Res {
        let kind = match &*self.argument()? {
            "mi" => Kind::Mi,
            "mn" => Kind::Mn,
            "mo" => Kind::Mo,
            "mtext" => Kind::Mtext,
            "mspace" => Kind::Mspace,
            _ => return Err(Refused),
        };
        let attributes = self.brackets_or("")?;
        let source = self.argument()?;
        let node = self.node(kind, &[], &[]);
        let mut rest = attributes.trim_start_matches(is_space);
        let (mut def, mut keep) = (Vec::new(), Vec::new());
        while !rest.is_empty() {
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .ok_or(Refused)?;
            let name = &rest[..end];
            rest = rest[end..].trim_start_matches(is_space);
            rest = rest.strip_prefix('=').filter(|_| end > 0).ok_or(Refused)?;
            rest = rest.trim_start_matches(is_space);
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
            let quoted = quote.and_then(|q| {
                let end = rest[1..].find([q, '\n'])?;
                rest[1 + end..].starts_with(q).then_some(end)
            });
            let value = match quoted {
                Some(len) => {
                    let value = &rest[1..=len];
                    rest = &rest[len + 2..];
                    value
                }
                None => {
                    let len = rest.find([' ', ',', '\n']).unwrap_or(rest.len());
                    let value = &rest[..len];
                    rest = &rest[len..];
                    value
                }
            };
            rest = rest.trim_start_matches(is_space);
            rest = rest.strip_prefix(',').unwrap_or(rest);
            rest = rest.trim_start_matches(is_space);
            let name = match (kind.attribute(name), name) {
                (Some(name), _) => name,
                (None, "fontsize") => "fontsize",
                (None, "fontweight") => "fontweight",
                (None, "fontstyle") => "fontstyle",
                (None, "color") => "color",
                (None, "background") => "background",
                (None, "class") => continue,
                // Mermaid takes no ids, links or styles.
                (None, "fontfamily" | "id" | "href" | "style") if value.is_empty() => continue,
                _ => return Err(Refused),
            };
            if value.is_empty() {
                continue;
            }
            def.push((
                name,
                match () {
                    () if value.eq_ignore_ascii_case("true") => true.into(),
                    () if value.eq_ignore_ascii_case("false") => false.into(),
                    () => owned(value),
                },
            ));
            keep.push(name);
        }
        if !keep.is_empty() {
            self.cfg.tree.set_prop(node, "keep-attrs", keep.join(" "));
        }
        let text = text::replace_unicode(&source)?;
        if kind != Kind::Mspace {
            self.cfg.tree[node].text = text;
        }
        self.define(node, &def);
        self.push_node(node)
    }

    // Boxes.

    fn text_box(&mut self, args: &'static [&'static str]) -> Res {
        let tex = self.argument()?;
        let level = arg(args, 0).and_then(|level| level.parse().ok());
        let nodes = self.internal_math(&tex, level, arg(args, 1))?;
        self.push_all(&nodes)
    }

    fn boxed(&mut self, f: F) -> Res {
        let boxed = [("notation", "box".into())];
        if f == F::FBox {
            let tex = self.argument()?;
            let inner = self.internal_math(&tex, None, None)?;
            let node = self.node(Kind::Menclose, &inner, &boxed);
            return self.push_node(node);
        }
        let width = self.brackets()?.filter(|w| !w.is_empty());
        let position = self.brackets()?;
        if f == F::FrameBox {
            let tex = self.argument()?;
            let mut inner = self.internal_math(&tex, None, None)?;
            if let Some(width) = width {
                let align = match position.as_deref() {
                    Some("l") => "left",
                    Some("r") => "right",
                    _ => "center",
                };
                let def = [("width", width.into()), ("data-align", align.into())];
                inner = vec![self.node(Kind::Mpadded, &inner, &def)];
            }
            let node = self.node(Kind::Menclose, &inner, &boxed);
            let atom = self.node(Kind::TexAtom, &[node], &[class_def(class::ORD)]);
            return self.push_node(atom);
        }
        let position = position.unwrap_or_else(|| "c".to_owned());
        let inner = if f == F::MathMakeBox {
            vec![self.parse_argument()?]
        } else {
            let tex = self.argument()?;
            self.internal_math(&tex, None, None)?
        };
        let mut def = Vec::new();
        if let Some(width) = width {
            def.push(("width", width.into()));
        }
        match &*position.to_lowercase() {
            "c" => def.push(("data-align", "center".into())),
            "r" => def.push(("data-align", "right".into())),
            _ => {}
        }
        if position.to_lowercase() != position {
            def.push(("data-overflow", "linebreak".into()));
        }
        let node = self.node(Kind::Mpadded, &inner, &def);
        self.push_node(node)
    }

    /// LaTeX's `\rule`.
    fn latex_rule(&mut self) -> Res {
        let raise = self.brackets()?;
        let (width, height) = (self.dimen()?, self.dimen()?);
        let def = [
            ("width", width.into()),
            ("height", height.into()),
            ("mathbackground", self.ink()),
        ];
        let mut node = self.node(Kind::Mspace, &[], &def);
        if let Some(raise) = raise.filter(|r| !r.is_empty()) {
            let mut def = vec![("voffset", owned(&raise))];
            if let Some(down) = raise.strip_prefix('-') {
                def.push(("depth", format!("+{down}").into()));
                def.push(("height", raise.into()));
            } else {
                def.push(("height", format!("+{raise}").into()));
            }
            node = self.node(Kind::Mpadded, &[node], &def);
        }
        self.push_node(node)
    }

    /// The color a model and a definition name, the model written before it.
    fn color(&mut self, default: Option<&str>) -> Res<String> {
        let model = self.brackets_or(default.unwrap_or(""))?;
        let def = self.argument()?;
        color(&model, &def)
    }

    fn color_box(&mut self, fill: String, border: Option<String>) -> Res {
        let tex = self.argument()?;
        let inner = self.internal_math(&tex, None, None)?;
        let mut def = vec![("mathbackground", fill.into())];
        if let Some(border) = border {
            def.push(("style", format!("border: 2px solid {border}").into()));
        }
        def.extend([
            ("width", "+10px".into()),
            ("height", "+5px".into()),
            ("depth", "+5px".into()),
            ("lspace", "5px".into()),
        ]);
        let node = self.node(Kind::Mpadded, &inner, &def);
        self.push_node(node)
    }

    /// The options of `\enclose` and `\cancel`.
    fn enclose_options(&mut self) -> Res<Vec<(&'static str, Val)>> {
        let options = self.brackets_or("")?;
        let mut def: Vec<(&'static str, Val)> = Vec::new();
        for (key, value) in text::key_values(&options)? {
            let name = [
                "data-arrowhead",
                "color",
                "mathcolor",
                "background",
                "mathbackground",
                "data-padding",
                "data-thickness",
            ]
            .into_iter()
            .find(|name| *name == key);
            let value = match value.as_deref() {
                None | Some("true") => true.into(),
                Some("false") => false.into(),
                Some(value) => owned(value),
            };
            if let Some(name) = name {
                def.retain(|(n, _)| *n != name);
                def.push((name, value));
            }
        }
        Ok(def)
    }

    // Macros.

    fn expand(&mut self, args: &'static [&'static str]) -> Res {
        let source = args[0];
        let count = number(args, 1) as usize;
        if count == 0 {
            self.rewrite(source, self.i)?;
            return self.check_macros();
        }
        let mut given = Vec::new();
        if let Some(default) = arg(args, 2) {
            given.push(self.brackets_or(default)?);
        }
        while given.len() < count {
            given.push(self.argument()?);
        }
        let source = text::substitute(&given, source)?;
        self.rewrite(&source, self.i)?;
        self.check_macros()
    }

    /// `\adjustlimits`: two operators, each followed by `_` and what is under it.
    fn adjust_limits(&mut self, source: &str) -> Res {
        self.next();
        let mut given = Vec::new();
        for _ in 0..2 {
            // `GetParameter`: the operator goes up to `_`.
            let mut start = self.i;
            let mut braces = false;
            let end = loop {
                match self.peek().ok_or(Refused)? {
                    '_' => break self.i,
                    '{' => {
                        braces = self.i == start;
                        self.argument()?;
                    }
                    '\\' => {
                        braces = false;
                        self.i += 1;
                        let rest = self.rest();
                        let len = rest
                            .find(|c: char| !c.is_ascii_alphabetic())
                            .unwrap_or(rest.len());
                        if len > 0 {
                            self.i += len;
                        } else {
                            self.step();
                        }
                    }
                    _ => {
                        braces = false;
                        self.step();
                    }
                }
            };
            self.i += 1;
            let mut stop = end;
            if braces {
                start += 1;
                stop -= 1;
            }
            given.push(self.s.get(start..stop).unwrap_or("").to_owned());
            given.push(self.argument()?);
        }
        let source = text::substitute(&given, source)?;
        self.rewrite(&source, self.i)?;
        self.check_macros()
    }

    // Tables.

    /// Runs `f` on the table being read.
    pub(super) fn with_table(
        &mut self,
        f: impl FnOnce(&mut Self, &mut ArrayItem, &mut Vec<Id>) -> Res,
    ) -> Res {
        let mut item = self.stack.pop().ok_or(Refused)?;
        let ItemKind::Array(array) = &mut item.kind else {
            return Err(Refused);
        };
        f(self, array, &mut item.nodes)?;
        self.stack.push(item);
        Ok(())
    }

    /// `checkAlignment`: only within `align` and the like.
    fn alignment(&mut self) -> Res {
        match self.table() {
            Some((_, array)) if array.kind == Table::EqnArray => Ok(()),
            _ => Err(Refused),
        }
    }

    fn flush_above(&mut self) -> Res {
        self.alignment()?;
        self.with_table(|_, array, _| {
            array.add_row_spacing("-.2em");
            Ok(())
        })
    }

    fn flush_below(&mut self) -> Res {
        self.alignment()?;
        self.with_table(|this, array, nodes| {
            if !nodes.is_empty() {
                this.end_entry(array, nodes)?;
            }
            this.end_row(array)?;
            array.add_row_spacing("-.2em");
            Ok(())
        })
    }

    fn dots_within(&mut self) -> Res {
        let tex = format!(
            "\\mmlToken{{mi}}{{}}{}\\mmlToken{{mi}}{{}}",
            self.argument()?
        );
        let base = self.inner(tex)?;
        let dots = self.cfg.tree.token(Kind::Mo, "\u{22EE}");
        let def = [("width", LENGTH_ZERO), ("lspace", "-.5width".into())];
        let dots = self.node(Kind::Mpadded, &[dots], &def);
        let phantom = self.node(Kind::Mphantom, &[base], &[]);
        let def = [("lspace", ".5width".into())];
        let node = self.node(Kind::Mpadded, &[dots, phantom], &def);
        self.push_node(node)
    }

    fn boxed_equation(&mut self) -> Res {
        self.alignment()?;
        if self
            .table()
            .is_some_and(|(_, array)| array.row.len() % 2 == 1)
        {
            let cell = self.cfg.tree.bare(Kind::Mtd);
            if let Some((_, array)) = self.table() {
                array.row.push(cell);
            }
        }
        let tex = self.argument()?;
        let rest = self.rest().to_owned();
        self.s = tex + "&&\\endAboxed";
        self.i = 0;
        let sides = [self.up_to("&")?, self.up_to("&")?];
        self.up_to("\\endAboxed")?;
        let tex = text::substitute(
            &sides,
            "\\rlap{\\boxed{#1{}#2}}\\kern.267em\\phantom{#1}&\\phantom{{}#2}\\kern.267em",
        )?;
        self.s = tex + &rest;
        self.i = 0;
        self.check_macros()
    }

    fn shove(&mut self, side: &'static str) -> Res {
        match self.table() {
            Some((nodes, array))
                if nodes.is_empty() && matches!(array.kind, Table::Multline | Table::Multlined) =>
            {
                array.shove = Some(side);
            }
            _ => return Err(Refused),
        }
        let shift = self.brackets()?.filter(|s| !s.is_empty());
        let mut node = self.parse_argument()?;
        if let Some(shift) = shift {
            let space = self.node(Kind::Mspace, &[], &[("width", shift.into())]);
            let children = if side == "left" {
                [space, node]
            } else {
                [node, space]
            };
            node = self.node(Kind::Mrow, &children, &[]);
        }
        self.push_node(node)
    }

    fn break_align(&mut self) -> Res {
        let (nodes, array) = self.table().ok_or(Refused)?;
        let blank = (
            nodes.is_empty(),
            array.row.is_empty(),
            array.table.is_empty(),
        );
        let level = self.argument()?;
        let names = |this: &mut Self| text::align_names(&this.argument()?);
        match (text::trim(&level), blank) {
            ("c", (true, ..)) => {
                let names = names(self)?;
                let (_, array) = self.table().ok_or(Refused)?;
                array.break_cell = match names[..] {
                    [] => None,
                    [name] => Some(name),
                    _ => return Err(Refused),
                };
            }
            ("r", (true, true, _)) => {
                let names = names(self)?.join(" ");
                let (_, array) = self.table().ok_or(Refused)?;
                array.break_row = Some(names).filter(|n| !n.is_empty());
            }
            ("t", (true, true, true)) => {
                let names = names(self)?.join(" ");
                let (_, array) = self.table().ok_or(Refused)?;
                array.break_table = Some(names).filter(|n| !n.is_empty());
            }
            _ => return Err(Refused),
        }
        Ok(())
    }

    fn matrix(&mut self, args: &'static [&'static str]) -> Res {
        let c = self.next().ok_or(Refused)?;
        if c == '{' {
            self.i += 1;
        } else {
            self.s = format!("{c}}}{}", &self.s[self.i + c.len_utf8()..]);
            self.i = 0;
        }
        let some = |at: usize| arg(args, at).filter(|a| !a.is_empty());
        let mut array = ArrayItem {
            require_close: true,
            cases: arg(args, 6) == Some("true"),
            numbered: some(7).is_some(),
            ..ArrayItem::default()
        };
        if some(0).is_some() || some(2).is_none() {
            array.padding = Some(".2em .125em");
        }
        array.set("rowspacing", some(4).unwrap_or("4pt"));
        array.set("columnspacing", some(3).unwrap_or("1em"));
        if let Some(side) = some(7) {
            array.set("side", side);
        }
        if some(0).is_some() || some(1).is_some() {
            array.open = arg(args, 0).map(str::to_owned);
            array.close = arg(args, 1).map(str::to_owned);
        }
        if arg(args, 5) == Some("D") {
            array.set("displaystyle", true);
        }
        if let Some(align) = arg(args, 2) {
            array.set("columnalign", align);
        }
        self.push(Item::array(array))
    }

    /// `Entry`: `&`, after which `cases` reads text.
    fn end_cell(&mut self) -> Res {
        self.push(Item::new(ItemKind::Cell {
            row: false,
            linebreak: false,
        }))?;
        let Some((_, array)) = self.table() else {
            return Ok(());
        };
        let env = array.cases_env;
        if !array.cases && env.is_none() {
            return Ok(());
        }
        let source = self.rest();
        let (mut depth, mut close, mut i) = (0usize, None, 0);
        while let Some(c) = source[i..].chars().next() {
            match c {
                '{' => depth += 1,
                '}' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    if depth == 0 && close.is_none() {
                        close = Some(i);
                    }
                }
                '&' if depth == 0 => return Err(Refused),
                '\\' => {
                    let rest = &source[i + 1..];
                    let row = rest.starts_with('\\')
                        || rest.strip_prefix("cr").is_some_and(|rest| {
                            rest.starts_with(|c: char| !c.is_ascii_alphabetic())
                        });
                    let end = env.is_some_and(|env| {
                        rest.strip_prefix("end")
                            .and_then(|rest| rest.trim_start_matches(is_space).strip_prefix('{'))
                            .and_then(|rest| rest.strip_prefix(env))
                            .is_some_and(|rest| rest.starts_with('}'))
                    });
                    if row || end {
                        break;
                    }
                    i += rest.chars().next().map_or(0, char::len_utf8);
                }
                _ => {}
            }
            i += c.len_utf8();
        }
        let source = source[..i.min(source.len())].to_owned();
        let is_text = source
            .trim_start_matches(is_space)
            .strip_prefix("\\text")
            .is_some_and(|rest| rest.starts_with(|c: char| !c.is_ascii_alphabetic()));
        let len = source.trim_end_matches(is_space).len();
        if !is_text || close.map(|c| c + 1) != Some(len) {
            let nodes = self.internal_math(&text::trim_spaces(&source), Some(0.0), None)?;
            self.push_all(&nodes)?;
            self.i += source.len();
        }
        Ok(())
    }

    /// `CrLaTeX`: `\\` with its optional length.
    fn line_end(&mut self, args: &'static [&'static str]) -> Res {
        let mut spacing = None;
        if !first_true(args, 0) {
            if self.rest().starts_with('*') {
                self.i += 1;
            }
            if self.rest().starts_with('[') {
                let dimen = self.brackets_or("")?;
                spacing = text::match_dimen(&dimen, false).map(|(value, unit, _)| value + unit);
                if spacing.is_none() && !dimen.is_empty() {
                    return Err(Refused);
                }
            }
        }
        self.push(Item::new(ItemKind::Cell {
            row: true,
            linebreak: true,
        }))?;
        if let Some((_, array)) = self.table() {
            if let Some(spacing) = spacing {
                array.add_row_spacing(&spacing);
            }
            return Ok(());
        }
        let mut def = vec![("linebreak", "newline".into())];
        if let Some(spacing) = spacing {
            def.push(("data-lineleading", spacing.into()));
        }
        let node = self.node(Kind::Mspace, &[], &def);
        self.push_node(node)
    }

    fn line(&mut self, style: &'static str) -> Res {
        let (nodes, array) = self.table().ok_or(Refused)?;
        if !nodes.is_empty() {
            return Err(Refused);
        }
        let rows = array.table.len();
        if rows == 0 {
            array.frame.push(("top", style.to_owned()));
            return Ok(());
        }
        let lines = array
            .def("rowlines")
            .map_or(String::new(), |v| v.text().into_owned());
        let mut lines: Vec<&str> = if lines.is_empty() {
            Vec::new()
        } else {
            lines.split(' ').collect()
        };
        while lines.len() < rows {
            lines.push("none");
        }
        lines[rows - 1] = style;
        array.set("rowlines", lines.join(" "));
        Ok(())
    }

    /// The arrows of `CD`: `@>>>` and the like.
    fn cd_arrow(&mut self) -> Res {
        let i = self.i;
        let c = match self.next() {
            Some(c @ ('>' | '<' | 'V' | 'A' | '.' | '|' | '=')) => c,
            _ => {
                self.i = i;
                return self.other('@');
            }
        };
        self.i += 1;
        let is_ready = self
            .table()
            .is_some_and(|(nodes, array)| array.kind == Table::Array && nodes.is_empty());
        if !is_ready {
            self.cd_cell()?;
        }
        let (_, array) = self.table().ok_or(Refused)?;
        let odd = array.table.len() % 2;
        let (width, height) = (array.arrow_width.clone(), array.arrow_height.clone());
        if (array.row.len() + 1 - odd) % 2 == 1 {
            self.cd_cell()?;
        }
        let mut across = vec![("stretchy", true.into())];
        let mut down = vec![
            ("stretchy", true.into()),
            ("symmetric", true.into()),
            ("lspace", LENGTH_ZERO),
            ("rspace", LENGTH_ZERO),
        ];
        // Outside `CD` there is no size, and MathJax reads `undefined` as one.
        let size = |size: &str| owned(if size.is_empty() { "undefined" } else { size });
        across.push(("minsize", size(&width)));
        down.push(("minsize", size(&height)));
        let node = match c {
            '|' => Some(self.token(Kind::Mo, "\u{2225}", &down)),
            '=' => Some(self.token(Kind::Mo, "=", &across)),
            '.' => None,
            _ => {
                let end = c.to_string();
                let (above, below) = (self.up_to(&end)?, self.up_to(&end)?);
                Some(match c {
                    '>' => self.cd_across("\u{2192}", &across, above, below, &width)?,
                    '<' => self.cd_across("\u{2190}", &across, above, below, &width)?,
                    'V' => self.cd_down("\u{2193}", &down, &above, &below)?,
                    _ => self.cd_down("\u{2191}", &down, &above, &below)?,
                })
            }
        };
        if let Some(node) = node {
            self.push_node(node)?;
        }
        self.cd_cell()
    }

    fn cd_across(
        &mut self,
        arrow: &str,
        def: Def<'_>,
        above: String,
        below: String,
        width: &str,
    ) -> Res<Id> {
        let mo = self.token(Kind::Mo, arrow, def);
        let above = if above.is_empty() {
            format!("\\kern {width}")
        } else {
            above
        };
        let node = self.node(Kind::Munderover, &[mo], &[]);
        let above = self.inner(above)?;
        let pad = [
            ("width", "+.67em".into()),
            ("lspace", ".33em".into()),
            ("voffset", ".1em".into()),
        ];
        let above = self.node(Kind::Mpadded, &[above], &pad);
        self.cfg.tree.set_child(node, 2, Some(above));
        if !below.is_empty() {
            let below = self.inner(below)?;
            let below = self.node(Kind::Mpadded, &[below], &pad[..2]);
            self.cfg.tree.set_child(node, 1, Some(below));
        }
        Ok(node)
    }

    fn cd_down(&mut self, arrow: &str, def: Def<'_>, left: &str, right: &str) -> Res<Id> {
        let mo = self.token(Kind::Mo, arrow, def);
        if left.is_empty() && right.is_empty() {
            return Ok(mo);
        }
        let row = self.node(Kind::Mrow, &[], &[]);
        let label = |lap: &str, tex: &str| {
            format!("\\scriptstyle\\raise.125em{{\\vcenter{{\\{lap}{{{tex}}}}}}}")
        };
        if !left.is_empty() {
            let label = self.inner(label("llap", left))?;
            self.cfg.tree.append(row, label);
        }
        self.cfg.tree[mo].class = Some(class::ORD);
        self.cfg.tree.append(row, mo);
        if !right.is_empty() {
            let label = self.inner(label("rlap", right))?;
            self.cfg.tree.append(row, label);
        }
        Ok(row)
    }

    fn cd_cell(&mut self) -> Res {
        let start = self
            .table()
            .is_none_or(|(_, array)| array.table.len() % 2 == 0 && array.row.is_empty());
        if start {
            let def = [("height", "8.5pt".into()), ("depth", "2pt".into())];
            let strut = self.node(Kind::Mpadded, &[], &def);
            self.push_node(strut)?;
        }
        self.push(Item::new(ItemKind::Cell {
            row: false,
            linebreak: false,
        }))
    }

    fn negated_arrow(&mut self, arrow: &'static str, raise: &'static str) -> Res {
        let shown = self.token(Kind::Mtext, arrow, &[]);
        let def = [
            ("height", ".2em".into()),
            ("depth", LENGTH_ZERO),
            ("width", ".4em".into()),
        ];
        let space = self.node(Kind::Mspace, &[], &def);
        let def = [
            ("notation", "updiagonalstrike".into()),
            ("data-thickness", ".05em".into()),
            ("data-padding", LENGTH_ZERO),
        ];
        let strike = self.node(Kind::Menclose, &[space], &def);
        let lap = [
            ("width", LENGTH_ZERO),
            ("lspace", "-.5width".into()),
            ("voffset", raise.into()),
        ];
        let strike = self.node(Kind::Mpadded, &[strike], &lap);
        let hidden = self.token(Kind::Mtext, arrow, &[]);
        let hidden = self.node(Kind::Mphantom, &[hidden], &[]);
        let over = self.node(Kind::Mpadded, &[strike, hidden], &lap[..2]);
        let atom = self.node(Kind::TexAtom, &[shown, over], &[class_def(class::REL)]);
        self.push_node(atom)
    }

    /// `setDisplayLevel`.
    fn display_level(&mut self, node: Id, style: &str) {
        let (display, level) = match text::trim(style) {
            "\\displaystyle" => (true, 0.0),
            "\\textstyle" => (false, 0.0),
            "\\scriptstyle" => (false, 1.0),
            "\\scriptscriptstyle" => (false, 2.0),
            _ => return,
        };
        self.cfg.tree.set(node, "displaystyle", display);
        self.cfg.tree.set(node, "scriptlevel", level);
    }
}

fn first_true(args: &[&'static str], at: usize) -> bool {
    arg(args, at) == Some("true")
}

/// Whether an operator breaks lines after it.
fn operator_after(tree: &Tree, mo: Id) -> bool {
    use super::super::mml::{operator, AFTER};
    let node = &tree[mo];
    !node.attrs.is_set("linebreakstyle")
        && ["infix", "postfix", "prefix"]
            .iter()
            .any(|form| operator(form, &node.text).is_some_and(|op| op.4 & AFTER != 0))
}

/// A box without width, to the left, to the right or centred.
fn lap(side: Option<&str>) -> Vec<(&'static str, Val)> {
    let mut def = vec![("width", LENGTH_ZERO)];
    match side {
        Some("r") => {}
        Some("l") => def.push(("lspace", "-1width".into())),
        _ => def.push(("lspace", "-.5width".into())),
    }
    def
}

/// `plusOrMinus`: a number with its sign.
fn signed(number: &str) -> Res<String> {
    let number = text::trim(number);
    let digits = number.strip_prefix(['-', '+']).unwrap_or(number);
    if !is_decimal(digits) {
        return Err(Refused);
    }
    Ok(if digits.len() < number.len() {
        number.to_owned()
    } else {
        format!("+{number}")
    })
}

/// `\d+(\.\d*)?|\.\d+`.
fn is_decimal(text: &str) -> bool {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    (!whole.is_empty() || !part.is_empty())
        && whole
            .bytes()
            .chain(part.bytes())
            .all(|b| b.is_ascii_digit())
}

/// `ColorModel.getColor`.
fn color(model: &str, def: &str) -> Res<String> {
    let hex = |share: &str| {
        let share = text::trim(share);
        let value: f64 = share.parse().map_err(|_| Refused)?;
        if !is_decimal(share) || value > 1.0 {
            return Err(Refused);
        }
        Ok(format!("{:02x}", (value * 255.0).floor() as u8))
    };
    match model {
        "" | "named" => {
            if let Ok(at) = COLORS.binary_search_by(|(name, _)| (*name).cmp(def)) {
                return Ok(COLORS[at].1.to_owned());
            }
            if def.contains(';') {
                return Err(Refused);
            }
            Ok(def.to_owned())
        }
        "rgb" | "RGB" => {
            let parts: Vec<&str> = text::trim(def).split(',').map(text::trim).collect();
            if parts.len() != 3 {
                return Err(Refused);
            }
            let mut out = "#".to_owned();
            for part in parts {
                if model == "rgb" {
                    out += &hex(part)?;
                } else {
                    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(Refused);
                    }
                    let value: u8 = part.parse().map_err(|_| Refused)?;
                    out += &format!("{value:02x}");
                }
            }
            Ok(out)
        }
        "gray" => Ok(format!("#{}", hex(def)?.repeat(3))),
        _ => Err(Refused),
    }
}
