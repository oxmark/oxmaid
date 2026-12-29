//! Boxes and their sizes: `output/common/Wrapper.ts` and the wrappers of `output/common/Wrappers`.
//!
//! MathJax hands one box from an element to another and changes it on the way, so boxes and lines
//! are in arenas and passed by their places.

use super::bbox::{BBox, Indent, Line};
use super::enclose::Enclose;
use super::font::{self, params, Delim, Direction, Draw, LARGE_OP, NORMAL, SMALL_OP, TEX_VARIANT};
use super::svg::{Drawing, El};
use super::table::Table;
use crate::v13::core::svg::escape::js_max;
use crate::v13::plugins::jsnum::string_to_number;
use crate::v13::plugins::math::lengths::to_em;
use crate::v13::plugins::math::mml::{class, Id, Kind, Tree, Val};
use crate::v13::plugins::math::Refused;
use std::borrow::Cow;
use std::rc::Rc;

/// A box around an element.
pub(super) type W = usize;
/// The place of a size.
pub(super) type B = usize;
/// The place of a line's size.
pub(super) type L = usize;

/// The boxes one formula can make: `\enclose{radical}` makes those of its content twice.
const MAX_BOXES: usize = 100_000;
/// The sizes, lines and elements one formula can make.
const MAX_WORK: usize = 2_000_000;

/// `linebreaks.lineleading`.
pub(super) const LEADING: f64 = 0.2;

/// How a formula is measured.
pub(super) struct Metrics<'a> {
    /// The pixels in an em of the math font, `pxPerEm`.
    pub(super) em: f64,
    /// The size of the characters the math font lacks, in thousandths of an em.
    pub(super) text_size: f64,
    /// The width of such characters in pixels, italic and bold.
    pub(super) measure: &'a dyn Fn(&str, bool, bool) -> f64,
}

/// `stretch`: how an operator stretches.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Stretch {
    pub(super) delim: Option<&'static Delim>,
    /// The character to draw, where it is not the operator's own.
    pub(super) char: u32,
}

impl Stretch {
    pub(super) fn dir(&self) -> Option<Direction> {
        self.delim.map(|d| d.dir)
    }
}

/// Where a line breaks at an operator: `linebreakstyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Break {
    #[default]
    No,
    Before,
    After,
    Duplicate,
    Other,
}

impl Break {
    fn read(text: &str) -> Self {
        match text {
            "" => Self::No,
            "before" => Self::Before,
            "after" => Self::After,
            "duplicate" => Self::Duplicate,
            _ => Self::Other,
        }
    }

    fn or(self, other: Self) -> Self {
        if self == Self::No {
            other
        } else {
            self
        }
    }
}

/// What `ScriptbaseMixin` keeps of an element with scripts.
#[derive(Debug, Clone)]
pub(super) struct Scripts {
    pub(super) core: W,
    pub(super) scale: f64,
    pub(super) ic: f64,
    pub(super) remove_ic: bool,
    pub(super) is_char: bool,
    pub(super) accent_over: Option<bool>,
    pub(super) accent_under: Option<bool>,
    pub(super) line_above: bool,
    pub(super) line_below: bool,
    pub(super) math_accent: bool,
    /// The shifts of what is over and under it, once known.
    pub(super) uv: Option<[f64; 2]>,
}

impl Scripts {
    pub(super) const NONE: Self = Self {
        core: 0,
        scale: 1.0,
        ic: 0.0,
        remove_ic: false,
        is_char: false,
        accent_over: None,
        accent_under: None,
        line_above: false,
        line_below: false,
        math_accent: false,
        uv: None,
    };
}

/// `scriptData` of an element with scripts on both sides.
#[derive(Debug, Clone)]
pub(super) struct Prescripts {
    pub(super) base: B,
    pub(super) sub: BBox,
    pub(super) sup: BBox,
    pub(super) psub: BBox,
    pub(super) psup: BBox,
    pub(super) scripts: usize,
    pub(super) prescripts: usize,
    pub(super) first_prescript: usize,
}

#[derive(Debug, Default)]
pub(super) enum Extra {
    #[default]
    Nothing,
    Mo {
        /// `null`, the size used, or -1 for one made of pieces.
        size: Option<i32>,
        accent: bool,
        /// `multChar`: what an invisible product is where a line breaks at it.
        product: Option<W>,
    },
    Row {
        dh: f64,
        stack: bool,
    },
    Frac {
        bevel: Option<W>,
        pad: f64,
    },
    Root {
        surd: W,
        height: f64,
    },
    Scripts(Box<(Scripts, Option<Prescripts>)>),
    Enclose(Box<Enclose>),
    Table(Box<Table>),
}

/// `styleData.border`: top, right, bottom and left.
#[derive(Debug, Clone)]
pub(super) struct Border {
    pub(super) width: [f64; 4],
    pub(super) color: Option<String>,
}

#[derive(Debug)]
pub(super) struct Wrap {
    pub(super) node: Id,
    pub(super) kind: Kind,
    pub(super) parent: Option<W>,
    pub(super) children: Vec<W>,
    pub(super) bbox: B,
    pub(super) computed: bool,
    breaks: Option<usize>,
    pub(super) lines: Vec<Option<L>>,
    pub(super) stretch: Stretch,
    pub(super) variant: u8,
    pub(super) border: Option<Box<Border>>,
    pub(super) dom: Vec<Option<El>>,
    pub(super) dx: f64,
    /// The size of a token's text.
    pub(super) text: B,
    pub(super) text_computed: bool,
    pub(super) break_style: Break,
    /// `breakPoints` of a text: the words lines start with.
    pub(super) break_points: Vec<(usize, usize)>,
    pub(super) extra: Extra,
}

pub(super) struct Layout<'a> {
    pub(super) tree: Tree,
    /// `nodeMap`.
    map: Vec<Option<W>>,
    pub(super) wraps: Vec<Wrap>,
    pub(super) sizes: Vec<BBox>,
    pub(super) lines: Vec<Line>,
    pub(super) svg: Drawing,
    pub(super) metrics: Metrics<'a>,
    /// `containerWidth`, when lines break.
    pub(super) width: f64,
    /// Whether the formula was put inline, by `\begin{math}`.
    pub(super) inline: bool,
    pub(super) root: Id,
    /// Set where MathJax would throw.
    pub(super) failed: bool,
}

/// `Math.max(...)` of a list.
pub(super) fn max_of(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(f64::NEG_INFINITY, js_max)
}

/// A truthy number.
pub(super) fn some(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

impl<'a> Layout<'a> {
    pub(super) fn new(mut tree: Tree, root: Id, metrics: Metrics<'a>) -> Self {
        // Mermaid's `displayOverflow`.
        tree[root].attrs.set_inherited("overflow", "overflow");
        let mut width = f64::NAN;
        let attrs = &tree[root].attrs;
        let inline = !attrs.is("display", "block");
        if attrs.is("overflow", "linebreak") {
            let container = 1e6 / metrics.em;
            let max = attrs.text("maxwidth");
            let max = if max.is_empty() { "100%" } else { &max };
            width = to_em(max, container, 1.0, metrics.em);
        }
        Self {
            map: Vec::new(),
            wraps: Vec::new(),
            sizes: Vec::new(),
            lines: Vec::new(),
            svg: Drawing::default(),
            metrics,
            width,
            inline,
            root,
            failed: false,
            tree,
        }
    }

    pub(super) fn cost(&self) -> usize {
        self.sizes.len() + self.lines.len() + self.svg.len()
    }

    pub(super) fn check(&self) -> Result<(), Refused> {
        if self.failed || self.tree.failed || self.cost() > MAX_WORK || self.wraps.len() > MAX_BOXES
        {
            return Err(Refused);
        }
        Ok(())
    }

    // Shorthands.

    pub(super) fn size(&self, w: W) -> &BBox {
        &self.sizes[self.wraps[w].bbox]
    }

    pub(super) fn size_mut(&mut self, w: W) -> &mut BBox {
        let at = self.wraps[w].bbox;
        &mut self.sizes[at]
    }

    pub(super) fn push_size(&mut self, b: BBox) -> B {
        self.sizes.push(b);
        self.sizes.len() - 1
    }

    pub(super) fn push_line(&mut self, line: Line) -> L {
        self.lines.push(line);
        self.lines.len() - 1
    }

    pub(super) fn attr(&self, w: W, name: &str) -> Cow<'_, str> {
        self.tree[self.wraps[w].node].attrs.text(name)
    }

    pub(super) fn attr_is(&self, w: W, name: &str, value: &str) -> bool {
        self.tree[self.wraps[w].node].attrs.is(name, value)
    }

    pub(super) fn flag(&self, w: W, name: &str) -> bool {
        self.tree[self.wraps[w].node].attrs.truthy(name)
    }

    pub(super) fn level(&self, w: W) -> f64 {
        self.number(w, "scriptlevel")
    }

    fn number(&self, w: W, name: &str) -> f64 {
        match self.tree[self.wraps[w].node].attrs.get(name) {
            Some(Val::Num(n)) => *n,
            Some(value) => string_to_number(&value.text()),
            None => f64::NAN,
        }
    }

    pub(super) fn is_embellished(&self, w: W) -> bool {
        self.tree.is_embellished(self.wraps[w].node)
    }

    /// Whether the box is of an embellished element that is not the operator itself.
    pub(super) fn is_around_operator(&self, w: W) -> bool {
        self.wraps[w].kind != Kind::Mo && self.is_embellished(w)
    }

    /// `length2em` at a scale.
    pub(super) fn length_at(&self, length: &str, size: f64, scale: f64) -> f64 {
        match length {
            "medium" => params::RULE_THICKNESS,
            "thin" => 2.0 / 3.0 * params::RULE_THICKNESS,
            "thick" => 5.0 / 3.0 * params::RULE_THICKNESS,
            _ => to_em(length, size, scale, self.metrics.em),
        }
    }

    pub(super) fn length(&self, w: W, length: &str, size: f64) -> f64 {
        self.length_at(length, size, self.size(w).scale)
    }

    pub(super) fn attr_length(&self, w: W, name: &str, size: f64) -> f64 {
        self.length(w, &self.attr(w, name), size)
    }

    fn mapped(&self, node: Id) -> Option<W> {
        self.map.get(node).copied().flatten()
    }

    /// `core`.
    fn core(&self, w: W) -> W {
        self.mapped(self.tree.core(self.wraps[w].node)).unwrap_or(w)
    }

    /// `coreMO`.
    pub(super) fn core_mo(&self, w: W) -> W {
        self.mapped(self.tree.core_mo(self.wraps[w].node))
            .unwrap_or(w)
    }

    pub(super) fn core_rscale(&self, w: W) -> f64 {
        let mut rscale = self.size(w).rscale;
        let mut at = Some(self.core_mo(w));
        while let Some(node) = at.filter(|&node| node != w) {
            rscale *= self.size(node).rscale;
            at = self.wraps[node].parent;
        }
        rscale
    }

    pub(super) fn text_of(&self, w: W) -> &str {
        &self.tree[self.wraps[w].node].text
    }

    // Making boxes.

    /// `factory.wrap`.
    pub(super) fn wrap(&mut self, node: Id, parent: Option<W>) -> Result<W, Refused> {
        self.check()?;
        let kind = self.tree[node].kind;
        if matches!(kind, Kind::MathChoice) {
            return Err(Refused);
        }
        let bbox = self.push_size(BBox::ZERO);
        let text = if kind.is_token() {
            self.push_size(BBox::ZERO)
        } else {
            bbox
        };
        let w = self.wraps.len();
        self.wraps.push(Wrap {
            node,
            kind,
            parent,
            children: Vec::new(),
            bbox,
            computed: false,
            breaks: None,
            lines: Vec::new(),
            stretch: Stretch::default(),
            variant: NORMAL,
            border: None,
            dom: Vec::new(),
            dx: 0.0,
            text,
            text_computed: false,
            break_style: Break::No,
            break_points: Vec::new(),
            extra: Extra::Nothing,
        });
        if kind.is_token() {
            self.wraps[w].variant = self.find_variant(w)?;
        }
        self.find_scale(w);
        // Borders are measured at the scale before that of the element.
        let scale = std::mem::replace(&mut self.size_mut(w).scale, 1.0);
        self.wraps[w].border = self.find_border(w)?;
        self.size_mut(w).scale = scale;
        self.find_space(w);
        let children = self.tree[node].children.clone();
        let least = match kind {
            Kind::Msubsup | Kind::Munderover => 3,
            Kind::Mfrac | Kind::Mroot | Kind::Msub | Kind::Msup | Kind::Munder | Kind::Mover => 2,
            Kind::Math
            | Kind::Msqrt
            | Kind::Mpadded
            | Kind::Menclose
            | Kind::Mtd
            | Kind::Mmultiscripts => 1,
            _ => 0,
        };
        let is_cell = |child: &Option<Id>| {
            let kind = child.map(|child| self.tree[child].kind);
            match self.tree[node].kind {
                Kind::Mtable => kind == Some(Kind::Mtr),
                Kind::Mtr => kind == Some(Kind::Mtd),
                _ => true,
            }
        };
        if children.len() < least || !children.iter().all(is_cell) {
            return Err(Refused);
        }
        self.wraps[w].children.reserve_exact(children.len());
        for child in children {
            let child = self.wrap(child.ok_or(Refused)?, Some(w))?;
            self.wraps[w].children.push(child);
            if self.size(child).percent && (self.tree.not_parent(node) || kind == Kind::Math) {
                self.size_mut(w).percent = true;
            }
        }
        match kind {
            Kind::Mrow | Kind::Inferred => self.make_row(w),
            Kind::Mo => {
                let char = self.attr(w, "linebreakmultchar").into_owned();
                let shown = !char.is_empty() && char != "\u{2062}";
                let product = if shown && self.text_of(w) == "\u{2062}" {
                    Some(self.make_operator(w, &char)?)
                } else {
                    None
                };
                self.wraps[w].extra = Extra::Mo {
                    size: None,
                    accent: self.tree.is_accent(node),
                    product,
                };
                self.set_break_style(w, Break::No);
            }
            Kind::Mspace => self.set_break_style(w, Break::No),
            Kind::Mfrac => self.make_fraction(w)?,
            Kind::Msqrt | Kind::Mroot => {
                let surd = self.make_operator(w, "\u{221A}")?;
                self.wraps[w].extra = Extra::Root { surd, height: 0.0 };
                self.can_stretch(surd, font::V);
                self.stretch_surd(w);
            }
            Kind::Menclose => self.make_enclose(w)?,
            Kind::Mtable => self.make_table(w)?,
            _ if kind.is_scripts() || kind.is_limits() => self.make_scripts(w)?,
            _ => {}
        }
        if self.map.len() <= node {
            self.map.resize(self.tree.len().max(node + 1), None);
        }
        self.map[node] = Some(w);
        Ok(w)
    }

    /// `createMo`.
    pub(super) fn make_operator(&mut self, w: W, text: &str) -> Result<W, Refused> {
        let node = self.wraps[w].node;
        let mo = self.tree.token(Kind::Mo, text);
        self.tree.set(mo, "stretchy", true);
        self.tree.inherit_from(mo, node)?;
        self.tree[mo].parent = self.tree[node].parent;
        self.wrap(mo, Some(w))
    }

    fn find_variant(&mut self, w: W) -> Result<u8, Refused> {
        let node = self.wraps[w].node;
        let attrs = &self.tree[node].attrs;
        if self.wraps[w].kind == Kind::Mo {
            if attrs.truthy("largeop") {
                return Ok(if attrs.truthy("displaystyle") {
                    LARGE_OP
                } else {
                    SMALL_OP
                });
            }
            if !attrs.has("mathvariant")
                && self.tree.prop(node, "pseudoscript") == Some(&Val::Bool(false))
            {
                return Ok(TEX_VARIANT);
            }
        }
        let variant = attrs.text("mathvariant");
        if attrs.has("mathvariant") {
            return Ok(font::variant(&variant).unwrap_or(NORMAL));
        }
        let weight = attrs.text("fontweight");
        let digits = !weight.is_empty() && weight.bytes().all(|b| b.is_ascii_digit());
        let weight = if digits {
            if string_to_number(&weight) > 600.0 {
                "bold"
            } else {
                "normal"
            }
        } else {
            &weight
        };
        let variant = if self.tree.prop_true(node, "variantForm") {
            "-tex-variant"
        } else {
            &variant
        };
        let variant = match (weight, variant) {
            ("bold", "normal") => "bold",
            ("bold", "italic") => "bold-italic",
            ("bold", "fraktur") => "bold-fraktur",
            ("bold", "script") => "bold-script",
            ("bold", "sans-serif") => "bold-sans-serif",
            ("bold", "sans-serif-italic") => "sans-serif-bold-italic",
            ("normal", "bold") => "normal",
            ("normal", "bold-italic") => "italic",
            ("normal", "bold-fraktur") => "fraktur",
            ("normal", "bold-script") => "script",
            ("normal", "bold-sans-serif") => "sans-serif",
            ("normal", "sans-serif-bold-italic") => "sans-serif-italic",
            _ => variant,
        };
        let variant = match (&*attrs.text("fontstyle"), variant) {
            ("italic", "normal") => "italic",
            ("italic", "bold") => "bold-italic",
            ("italic", "sans-serif") => "sans-serif-italic",
            ("italic", "bold-sans-serif") => "sans-serif-bold-italic",
            ("normal", "italic") => "normal",
            ("normal", "bold-italic") => "bold",
            ("normal", "sans-serif-italic") => "sans-serif",
            ("normal", "sans-serif-bold-italic") => "bold-sans-serif",
            _ => variant,
        };
        font::variant(variant).ok_or(Refused)
    }

    fn find_scale(&mut self, w: W) {
        let kind = self.wraps[w].kind;
        let outer = match self.wraps[w].parent {
            Some(parent) => self.size(parent).scale,
            None => 1.0,
        };
        if kind == Kind::Inferred {
            self.size_mut(w).scale = outer;
            return;
        }
        let attrs = &self.tree[self.wraps[w].node].attrs;
        let level = crate::v13::core::svg::escape::js_min(self.level(w), 2.0);
        let mut scale = 1.0;
        if level != 0.0 {
            let factor = self.number(w, "scriptsizemultiplier");
            scale = crate::jsmath::pow(factor, level);
        }
        let size = if attrs.truthy("fontsize") && !attrs.has("mathsize") {
            attrs.get("fontsize")
        } else if kind.is_token() || kind == Kind::Mstyle {
            attrs.get("mathsize")
        } else {
            attrs.inherited("mathsize")
        };
        let size = size.map_or(Cow::Borrowed(""), Val::text);
        if size != "1" {
            scale *= self.length_at(&size, 1.0, 1.0);
        }
        if level != 0.0 {
            let min = self.length_at(&attrs.text("scriptminsize"), 0.4, 1.0);
            if scale < min {
                scale = min;
            }
        }
        let b = self.size_mut(w);
        b.scale = scale;
        b.rscale = scale / outer;
    }

    fn find_space(&mut self, w: W) {
        let node = self.wraps[w].node;
        if !self.tree.has_spacing_attributes(node) {
            if let Some(space) = self.tree.tex_spacing(node) {
                self.size_mut(w).l = space / 18.0;
            }
            return;
        }
        let top = self.is_embellished(w)
            && !self.tree[node]
                .parent
                .is_some_and(|p| self.tree.is_embellished(p));
        if !top {
            return;
        }
        // `getMathMLSpacing`.
        let mo = self.tree.core_mo(node);
        let child = self.tree.core_parent(mo);
        let Some(parent) = self.tree[child].parent else {
            return;
        };
        let siblings = &self.tree[parent].children;
        if !self.tree[parent].kind.is_row() || siblings.len() == 1 {
            return;
        }
        let Some(n) = siblings.iter().position(|c| *c == Some(child)) else {
            return;
        };
        let prev = n.checked_sub(1).and_then(|n| siblings[n]);
        let attrs = &self.tree[mo].attrs;
        let script = match attrs.get("scriptlevel") {
            Some(Val::Num(level)) => *level > 0.0,
            Some(level) => string_to_number(&level.text()) > 0.0,
            None => false,
        };
        let unknown = self.tree.prop_true(mo, "noDictDef");
        let side = |name: &str, size: f64| {
            if attrs.is_set(name) {
                return js_max(0.0, self.length(w, &attrs.text(name), 1.0));
            }
            match (unknown, script) {
                (true, true) => 2.0 / 18.0,
                (true, false) => 5.0 / 18.0,
                (false, true) if size < 2.0 / 18.0 => 0.0,
                (false, true) => 2.0 / 18.0,
                (false, false) => size,
            }
        };
        let left = side("lspace", self.tree[mo].lspace);
        let right = side("rspace", self.tree[mo].rspace);
        let b = self.size_mut(w);
        (b.l, b.r) = (left, right);
        let Some(prev) = prev.filter(|&p| self.tree.is_embellished(p)) else {
            return;
        };
        if let Some(prev) = self.mapped(prev) {
            let prev = self.bbox(prev);
            let space = self.sizes[prev].r;
            if some(space) {
                let b = self.size_mut(w);
                b.l = js_max(0.0, b.l - space);
            }
        }
    }

    /// `getStyleData`, for the borders MathJax's TeX makes.
    fn find_border(&mut self, w: W) -> Result<Option<Box<Border>>, Refused> {
        let attrs = &self.tree[self.wraps[w].node].attrs;
        let mut border = Border {
            width: [0.0; 4],
            color: None,
        };
        if self.wraps[w].kind == Kind::Mtable && attrs.truthy("data-frame-styles") {
            for (i, style) in attrs
                .text("data-frame-styles")
                .split(' ')
                .enumerate()
                .take(4)
            {
                match style {
                    "none" => {}
                    "solid" => border.width[i] = 0.07,
                    // Mermaid takes no broken line.
                    _ => return Err(Refused),
                }
            }
            let any = border.width != [0.0; 4];
            return Ok(any.then(|| Box::new(border)));
        }
        let Some(style) = attrs.explicit("style") else {
            return Ok(None);
        };
        let style = style.text();
        let mut parts = style.split("; ");
        let all = parts.next().and_then(|s| s.strip_prefix("border: "));
        let (width, color) = all.and_then(|s| s.split_once(" solid")).ok_or(Refused)?;
        let is_width = |s: &str| {
            let digits = s.trim_end_matches(|c: char| c.is_ascii_lowercase());
            digits.len() < s.len()
                && !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        };
        if !is_width(width) || !["px", "em", "ex"].iter().any(|unit| width.ends_with(unit)) {
            return Err(Refused);
        }
        border.width = [js_max(0.0, self.length(w, width, 1.0)); 4];
        if let Some(none) = parts.next() {
            let side = ["top", "right", "bottom", "left"].iter().position(|side| {
                none.strip_prefix("border-")
                    .and_then(|s| s.strip_prefix(side))
                    .is_some_and(|s| s == ": none")
            });
            border.width[side.ok_or(Refused)?] = 0.0;
        }
        let color = color.trim();
        if !color.is_empty() {
            // The last word is the colour; a comma holds what follows it.
            let mut start = 0;
            for (i, _) in color.match_indices(' ') {
                if !color[..i].ends_with(',') {
                    start = i + 1;
                }
            }
            border.color = Some(color[start..].to_owned());
        }
        Ok(Some(Box::new(border)))
    }

    // Sizes.

    /// `getBBox`.
    pub(super) fn bbox(&mut self, w: W) -> B {
        let b = self.wraps[w].bbox;
        if !self.wraps[w].computed {
            self.compute(w, b, false);
            self.wraps[w].computed = true;
        }
        b
    }

    /// `getBBox(false)`: a size that is not kept.
    pub(super) fn bbox_unsaved(&mut self, w: W) -> B {
        if self.wraps[w].computed {
            return self.wraps[w].bbox;
        }
        let b = self.push_size(BBox::ZERO);
        self.compute(w, b, false);
        b
    }

    /// `getOuterBBox`.
    pub(super) fn outer(&mut self, w: W) -> B {
        let b = self.bbox(w);
        self.with_border(w, b)
    }

    pub(super) fn outer_unsaved(&mut self, w: W) -> B {
        let b = self.bbox_unsaved(w);
        self.with_border(w, b)
    }

    fn with_border(&mut self, w: W, b: B) -> B {
        let Some(border) = &self.wraps[w].border else {
            return b;
        };
        let [top, right, bottom, left] = border.width;
        let mut size = self.sizes[b];
        size.h += top;
        size.w += right;
        size.d += bottom;
        size.w += left;
        self.push_size(size)
    }

    /// The outer size itself.
    pub(super) fn outer_size(&mut self, w: W) -> BBox {
        let b = self.outer(w);
        self.sizes[b]
    }

    /// `getUnbrokenHD`.
    pub(super) fn unbroken(&mut self, w: W) -> (f64, f64) {
        let (mut h, mut d) = (0.0, 0.0);
        for i in 0..=self.break_count(w) {
            let line = self.line(w, i);
            let b = &self.lines[line].b;
            if b.h > h {
                h = b.h;
            }
            if b.d > d {
                d = b.d;
            }
        }
        (h, d)
    }

    /// `computeBBox`.
    fn compute(&mut self, w: W, b: B, recompute: bool) {
        if self.check().is_err() {
            self.failed = true;
            return;
        }
        match self.wraps[w].kind {
            Kind::Math => {
                self.compute_base(w, b, recompute);
                if self.attr_is(w, "overflow", "linebreak") {
                    let row = self.wraps[w].children[0];
                    if self.sizes[b].w > self.width {
                        self.break_to_width(row, self.width);
                    }
                    let inner = self.bbox(row);
                    self.update(b, inner);
                }
            }
            Kind::Mrow | Kind::Inferred => self.compute_row(w, b),
            Kind::Mi => {
                self.compute_token(w, b);
                self.copy_skew(w, b);
            }
            Kind::Mo => self.compute_operator(w, b),
            Kind::Mn | Kind::Mtext => self.compute_token(w, b),
            Kind::Mspace => {
                let width = self.attr_length(w, "width", 0.0);
                let height = self.attr_length(w, "height", 0.0);
                let depth = self.attr_length(w, "depth", 0.0);
                let b = &mut self.sizes[b];
                (b.w, b.h, b.d) = (width, height, depth);
            }
            Kind::TexAtom => {
                self.compute_base(w, b, recompute);
                if let Some(&first) = self.wraps[w].children.first() {
                    let ic = self.size(first).ic;
                    if some(ic) {
                        self.sizes[b].ic = ic;
                    }
                }
            }
            Kind::Mfrac => self.compute_fraction(w, b, recompute),
            Kind::Msqrt | Kind::Mroot => self.compute_root(w, b, recompute),
            Kind::Mpadded => self.compute_padded(w, b, recompute),
            Kind::Menclose => self.compute_enclose(w, b, recompute),
            Kind::Mtable => self.compute_table(w, b),
            kind if kind.is_scripts() || kind.is_limits() => self.compute_scripts(w, b, recompute),
            _ => self.compute_base(w, b, recompute),
        }
    }

    /// `updateFrom`.
    fn update(&mut self, b: B, from: B) {
        let from = self.sizes[from];
        let b = &mut self.sizes[b];
        (b.w, b.h, b.d) = (from.w, from.h, from.d);
        b.percent |= from.percent;
    }

    fn compute_base(&mut self, w: W, b: B, recompute: bool) {
        self.sizes[b].empty();
        for i in 0..self.wraps[w].children.len() {
            let child = self.wraps[w].children[i];
            let child = self.outer_size(child);
            self.sizes[b].append(&child);
        }
        self.sizes[b].clean();
        let fixes = !self.tree.not_parent(self.wraps[w].node)
            && !matches!(self.wraps[w].kind, Kind::Mtr | Kind::Mtd);
        if fixes && self.set_percent(w, recompute, None, true) {
            self.compute(w, b, true);
        }
    }

    /// `setChildPWidths`: gives a width to what fills a part of it.
    pub(super) fn set_percent(
        &mut self,
        w: W,
        recompute: bool,
        width: Option<f64>,
        clear: bool,
    ) -> bool {
        let kind = self.wraps[w].kind;
        if kind == Kind::Mtable {
            return self.set_table_width(w, width.unwrap_or(0.0));
        }
        let (width, clear) = if kind == Kind::Math {
            (Some(1e6 / self.metrics.em), false)
        } else {
            (width, clear)
        };
        if recompute {
            return false;
        }
        if kind.is_row() && self.break_count(w) > 0 {
            if let Some(width) = width.filter(|&width| self.size(w).w != width) {
                self.size_mut(w).w = width;
                let b = self.wraps[w].bbox;
                self.shift_lines(w, b);
            }
            return true;
        }
        if clear {
            self.size_mut(w).percent = false;
        }
        let mut changed = false;
        for i in 0..self.wraps[w].children.len() {
            let child = self.wraps[w].children[i];
            let b = self.bbox(child);
            let size = self.sizes[b];
            if size.percent
                && self.set_percent(child, recompute, Some(width.unwrap_or(size.w)), clear)
            {
                changed = true;
            }
        }
        changed
    }

    /// `invalidateBBox`.
    pub(super) fn invalidate(&mut self, w: W) {
        let mut at = Some(w);
        while let Some(w) = at {
            let wrap = &mut self.wraps[w];
            if wrap.kind == Kind::Mtd {
                wrap.computed = false;
                wrap.lines.clear();
                return;
            }
            at = None;
            if wrap.computed || wrap.breaks.is_some() {
                wrap.computed = false;
                wrap.lines.clear();
                wrap.breaks = None;
                at = wrap.parent;
            }
            if let Extra::Root { surd, .. } = wrap.extra {
                // The surd bubbles to its root, which has nothing left to forget.
                self.forget_text(surd);
            }
        }
    }

    /// `invalidateBBox` of the text of a token.
    fn forget_text(&mut self, w: W) {
        if std::mem::take(&mut self.wraps[w].text_computed) {
            self.invalidate(w);
        }
    }

    // Tokens.

    /// `unicodeChars`: the characters of a text, those of a variant in their own places.
    pub(super) fn characters(text: &str, variant: u8) -> Vec<u32> {
        text.chars()
            .map(|c| match font::glyph(variant, c as u32).map(|g| g.draw) {
                Some(Draw::Other(other)) => other,
                _ => c as u32,
            })
            .collect()
    }

    /// `remappedText`: the characters a token draws.
    pub(super) fn drawn(&self, w: W) -> Vec<u32> {
        let wrap = &self.wraps[w];
        if wrap.stretch.char != 0 {
            return vec![wrap.stretch.char];
        }
        let mut chars = Self::characters(self.text_of(w), wrap.variant);
        let other = |c: u32| {
            char::from_u32(c).map_or(Vec::new(), |c| {
                Self::characters(c.encode_utf8(&mut [0; 4]), wrap.variant)
            })
        };
        match wrap.kind {
            Kind::Mo => {
                if let Some(primes) = self.tree.prop(wrap.node, "primes") {
                    return primes.text().chars().map(|c| c as u32).collect();
                }
                if let [c] = chars[..] {
                    let is_accent = matches!(wrap.extra, Extra::Mo { accent: true, .. });
                    let outer = self.tree[self.tree.core_parent(wrap.node)].parent;
                    let in_row = outer.is_some_and(|p| self.tree[p].kind.is_row());
                    let to = if is_accent && !in_row {
                        font::accent(c)
                    } else {
                        (c == 0x2D).then_some(0x2212)
                    };
                    if let Some(to) = to {
                        chars = other(to);
                    }
                }
            }
            Kind::Mn if chars.first() == Some(&0x2D) => {
                chars.splice(0..1, other(0x2212));
            }
            _ => {}
        }
        chars
    }

    /// Whether characters the font lacks are drawn italic and bold.
    pub(super) fn text_style(text: &str, variant: u8) -> (bool, bool) {
        let mut chars = text.chars();
        if let (Some('\u{1D400}'..='\u{1D7FF}'), None) = (chars.next(), chars.next()) {
            return (false, false);
        }
        super::font_tables::VARIANTS
            .get(usize::from(variant))
            .map_or((false, false), |v| (v.italic, v.bold))
    }

    /// `measureText`: the width of characters the font lacks.
    pub(super) fn text_width(&self, text: &str, variant: u8) -> f64 {
        let (italic, bold) = Self::text_style(text, variant);
        (self.metrics.measure)(text, italic, bold) / self.metrics.em
    }

    fn add_unknown(&self, b: &mut BBox, unknown: &mut String, variant: u8) {
        if !unknown.is_empty() {
            b.w += self.text_width(unknown, variant);
            b.grow(0.75, 0.2);
            unknown.clear();
        }
    }

    /// `computeBBox` of characters.
    fn compute_characters(&self, b: &mut BBox, chars: &[u32], variant: u8) -> f64 {
        let mut unknown = String::new();
        let mut oc = 0.0;
        b.empty();
        for &c in chars {
            oc = 0.0;
            match font::glyph(variant, c) {
                None => unknown.extend(char::from_u32(c)),
                Some(glyph) => {
                    self.add_unknown(b, &mut unknown, variant);
                    b.w += glyph.w;
                    b.grow(glyph.h, glyph.d);
                    (b.ic, b.sk, b.dx) = (glyph.ic, glyph.sk, glyph.dx);
                    oc = glyph.oc;
                }
            }
        }
        self.add_unknown(b, &mut unknown, variant);
        if chars.len() > 1 {
            b.sk = 0.0;
        }
        b.clean();
        oc
    }

    /// `textWidth`: the width of some words of a text.
    pub(super) fn words_width(&self, w: W, text: &str) -> f64 {
        let variant = self.wraps[w].variant;
        let mut b = BBox::ZERO;
        self.compute_characters(&mut b, &Self::characters(text, variant), variant);
        b.w
    }

    fn compute_token(&mut self, w: W, b: B) {
        let text = self.wraps[w].text;
        if !self.wraps[w].text_computed {
            let variant = self.wraps[w].variant;
            let mut size = self.sizes[text];
            let oc = self.compute_characters(&mut size, &self.drawn(w), variant);
            if some(oc) {
                if self.joins_next(w, variant) {
                    size.oc = oc;
                } else {
                    size.ic = oc;
                }
            }
            self.sizes[text] = size;
            self.wraps[w].text_computed = true;
        }
        let size = self.sizes[text];
        let b = &mut self.sizes[b];
        b.empty();
        b.append(&size);
        b.clean();
    }

    /// Whether what follows a slanted character is in the same variant.
    fn joins_next(&self, w: W, variant: u8) -> bool {
        let node = self.wraps[w].node;
        let Some(parent) = self.wraps[w].parent.map(|p| self.wraps[p].node) else {
            return false;
        };
        if !self.tree[parent].kind.is_row() {
            return false;
        }
        let siblings = &self.tree[parent].children;
        let Some(at) = siblings.iter().position(|c| *c == Some(node)) else {
            return false;
        };
        let get = |at: usize| siblings.get(at).copied().flatten();
        let mut next = get(at + 1);
        if next.is_some_and(|n| self.tree[n].kind == Kind::Mo && self.tree[n].text == "\u{2062}") {
            next = get(at + 2);
        }
        let name = super::font_tables::VARIANTS[usize::from(variant)].name;
        next.is_some_and(|n| self.tree[n].attrs.is("mathvariant", name))
    }

    /// `copySkewIC`.
    fn copy_skew(&mut self, w: W, b: B) {
        let text = self.sizes[self.wraps[w].text];
        let b = &mut self.sizes[b];
        if some(text.sk) {
            b.sk = text.sk;
        }
        if some(text.dx) {
            b.dx = text.dx;
        }
        if some(text.ic) {
            b.ic = text.ic;
            b.w += b.ic;
        }
    }

    // Operators.

    pub(super) fn mo_size(&self, w: W) -> Option<i32> {
        match self.wraps[w].extra {
            Extra::Mo { size, .. } => size,
            _ => None,
        }
    }

    fn set_mo_size(&mut self, w: W, to: Option<i32>) {
        if let Extra::Mo { size, .. } = &mut self.wraps[w].extra {
            *size = to;
        }
    }

    pub(super) fn is_assembled(&self, w: W) -> bool {
        self.mo_size(w).is_some_and(|size| size < 0)
    }

    /// `protoBBox`.
    fn compute_plain(&mut self, w: W, b: B) {
        let stretches = self.wraps[w].stretch.delim.is_some();
        if stretches && self.mo_size(w).is_none() {
            self.stretch(w, &[0.0], false);
        }
        if stretches && self.is_assembled(w) {
            return;
        }
        self.compute_token(w, b);
        let node = self.wraps[w].node;
        if self.sizes[b].w == 0.0
            && self.tree[node].attrs.has("fence")
            && self.tree[node].text.is_empty()
            && matches!(self.tree.class(node), Some(class::OPEN | class::CLOSE))
        {
            self.sizes[b].r = params::NULL_DELIMITER_SPACE;
        }
        self.copy_skew(w, b);
    }

    fn compute_operator(&mut self, w: W, b: B) {
        self.compute_plain(w, b);
        let dir = self.wraps[w].stretch.dir();
        if self.flag(w, "symmetric") && dir != Some(Direction::Horizontal) {
            let d = Self::center_offset(&self.sizes[b]);
            self.sizes[b].h += d;
            self.sizes[b].d -= d;
        }
        if self.tree.prop_true(self.wraps[w].node, "mathaccent")
            && (dir.is_none() || self.mo_size(w).is_none_or(|size| size >= 0))
        {
            self.sizes[b].w = 0.0;
        }
    }

    fn center_offset(b: &BBox) -> f64 {
        (b.h + b.d) / 2.0 + params::AXIS_HEIGHT - b.h
    }

    /// `getCenterOffset`, of the operator before it is centred.
    pub(super) fn own_center_offset(&mut self, w: W) -> f64 {
        let b = self.push_size(BBox::EMPTY);
        self.compute_token(w, b);
        Self::center_offset(&self.sizes[b])
    }

    /// `getAccentOffset`.
    pub(super) fn accent_offset(&mut self, w: W) -> f64 {
        let b = self.push_size(BBox::EMPTY);
        self.compute_plain(w, b);
        -self.sizes[b].w / 2.0
    }

    /// `getStretchedVariant`.
    pub(super) fn stretch(&mut self, w: W, to: &[f64], exact: bool) {
        let Some(mut delim) = self.wraps[w].stretch.delim else {
            return;
        };
        let size = match *to {
            [] => 0.0,
            [size] => size,
            [h, d, ..] => {
                if self.flag(w, "symmetric") {
                    2.0 * js_max(h - params::AXIS_HEIGHT, d + params::AXIS_HEIGHT)
                } else {
                    h + d
                }
            }
        };
        let bound = |name: &str, default: f64| {
            let attrs = &self.tree[self.wraps[w].node].attrs;
            if attrs.is_set(name) {
                self.length_at(&attrs.text(name), 1.0, 1.0)
            } else {
                default
            }
        };
        let (min, max) = (bound("minsize", 0.0), bound("maxsize", f64::INFINITY));
        let size = js_max(min, crate::v13::core::svg::escape::js_min(max, size));
        let accent = self.tree.prop_true(self.wraps[w].node, "mathaccent");
        let factor = params::DELIMITER_FACTOR / 1000.0;
        let short = params::DELIMITER_SHORTFALL;
        let enough = if some(min) || exact {
            size
        } else if accent {
            crate::v13::core::svg::escape::js_min(size / factor, size + short)
        } else {
            js_max(size * factor, size - short)
        };
        let own = self.text_of(w).chars().next().map_or(0, u32::from);
        let mut char = self.wraps[w].stretch.char;
        if self.mo_size(w).is_some_and(|size| size != 0) {
            let Some(found) = font::delimiter(own) else {
                self.failed = true;
                return;
            };
            delim = found;
            char = found.char;
            self.wraps[w].stretch = Stretch {
                delim: Some(found),
                char,
            };
            self.set_mo_size(w, None);
        }
        let char = if char == 0 { own } else { char };
        for (i, &d) in delim.sizes.iter().enumerate() {
            if d >= enough {
                let i = if accent { i.saturating_sub(1) } else { i };
                self.set_delimiter(w, char, i);
                return;
            }
        }
        if delim.stretch.is_empty() {
            self.set_delimiter(w, char, delim.sizes.len().saturating_sub(1));
            return;
        }
        self.set_mo_size(w, Some(-1));
        self.invalidate(w);
        let full = match delim.ext {
            Some([ext, end]) => end + (js_max(0.0, size - end) / ext).ceil() * ext,
            None => size,
        };
        self.assembled_size(w, to, full, delim);
    }

    /// `setDelimSize`.
    fn set_delimiter(&mut self, w: W, char: u32, size: usize) {
        self.wraps[w].variant = font::SIZES.get(size).copied().unwrap_or(NORMAL);
        self.set_mo_size(w, Some(size as i32));
        self.wraps[w].stretch.char = char;
        self.forget_text(w);
    }

    /// `getStretchBBox`.
    fn assembled_size(&mut self, w: W, to: &[f64], size: f64, delim: &Delim) {
        let size = if delim.min > size { delim.min } else { size };
        let [mut h, mut d, mut width] = delim.hdw;
        if delim.dir == Direction::Vertical {
            (h, d) = self.assembled_height(w, to, size, delim);
        } else {
            width = size;
            if let Some([hh, hd]) = delim.hd {
                let t = params::EXTENDER_FACTOR;
                h = h * (1.0 - t) + hh * t;
                d = d * (1.0 - t) + hd * t;
            }
        }
        let b = self.size_mut(w);
        (b.w, b.h, b.d) = (width, h, d);
    }

    /// `getBaseline`.
    fn assembled_height(&self, w: W, to: &[f64], size: f64, delim: &Delim) -> (f64, f64) {
        let around = match *to {
            [h, d] if h + d == size => Some((h, d)),
            _ => None,
        };
        let (above, below) = around.unwrap_or((size, 0.0));
        let mut h = above + below;
        let d = if self.flag(w, "symmetric") {
            let a = params::AXIS_HEIGHT;
            if around.is_some() {
                h = 2.0 * js_max(above - a, below + a);
            }
            h / 2.0 - a
        } else if around.is_some() {
            below
        } else {
            let [ch, cd, _] = delim.hdw;
            cd * (h / (ch + cd))
        };
        (h - d, d)
    }

    /// `canStretch`.
    pub(super) fn can_stretch(&mut self, w: W, dir: Direction) -> bool {
        match self.wraps[w].kind {
            Kind::Mo => {
                if let Some(now) = self.wraps[w].stretch.dir() {
                    return now == dir;
                }
                if !self.flag(w, "stretchy") {
                    return false;
                }
                let mut chars = self.text_of(w).chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    return false;
                };
                let delim = font::delimiter(c as u32).filter(|d| d.dir == dir);
                self.wraps[w].stretch = Stretch {
                    delim,
                    char: delim.map_or(0, |d| d.char),
                };
                delim.is_some()
            }
            Kind::Mfrac => false,
            _ => {
                self.wraps[w].stretch = Stretch::default();
                if self.is_embellished(w) {
                    let core = self.core(w);
                    if self.wraps[core].node != self.wraps[w].node && self.can_stretch(core, dir) {
                        self.wraps[w].stretch = self.wraps[core].stretch;
                    }
                }
                self.wraps[w].stretch.delim.is_some()
            }
        }
    }

    // Lines.

    /// `breakCount`.
    pub(super) fn break_count(&mut self, w: W) -> usize {
        let kind = self.wraps[w].kind;
        match kind {
            Kind::Mo | Kind::Mspace => return usize::from(self.wraps[w].break_style != Break::No),
            Kind::Mtext => return self.wraps[w].break_points.len(),
            _ => {}
        }
        if let Some(count) = self.wraps[w].breaks {
            return count;
        }
        let first = self.wraps[w].children.first().copied();
        let count = if kind.is_row() {
            let mut count = 0;
            for i in 0..self.wraps[w].children.len() {
                let child = self.wraps[w].children[i];
                count += self.break_count(child);
            }
            count
        } else if self.is_embellished(w) {
            let mo = self.core_mo(w);
            usize::from(self.operator_break(mo) != Break::No)
        } else if kind.is_scripts() || (kind.has_row() && !kind.breaks_lines()) {
            match first {
                Some(first) if kind.is_scripts() || self.is_stack(first) => self.break_count(first),
                _ => 0,
            }
        } else {
            0
        };
        self.wraps[w].breaks = Some(count);
        count
    }

    /// `embellishedBreakStyle`.
    pub(super) fn operator_break(&self, mo: W) -> Break {
        self.wraps[mo]
            .break_style
            .or(self.asked_break(mo, Break::No))
    }

    /// `getBreakStyle`.
    pub(super) fn asked_break(&self, mo: W, style: Break) -> Break {
        if style != Break::No {
            return style;
        }
        if self.attr_is(mo, "linebreak", "newline") {
            return self.own_break(mo);
        }
        Break::No
    }

    /// `linebreakstyle`.
    pub(super) fn own_break(&self, mo: W) -> Break {
        let style = self.attr(mo, "linebreakstyle");
        if style == "infixlinebreakstyle" {
            return Break::read(&self.attr(mo, "infixlinebreakstyle"));
        }
        Break::read(&style)
    }

    /// `setBreakStyle`.
    pub(super) fn set_break_style(&mut self, w: W, style: Break) {
        let node = self.wraps[w].node;
        let style = if self.wraps[w].kind == Kind::Mspace {
            style.or(if self.tree.has_newline(node) {
                Break::Before
            } else {
                Break::No
            })
        } else {
            let inside = self.tree[node]
                .parent
                .is_some_and(|p| self.tree.is_embellished(p));
            if inside && style == Break::No {
                Break::No
            } else {
                self.asked_break(w, style)
            }
        };
        self.wraps[w].break_style = style;
        if let Some(product) = self.product(w).filter(|_| style != Break::No) {
            // What comes next has the product before it.
            let next = self.tree[node].parent.and_then(|parent| {
                let children = &self.tree[parent].children;
                let at = children.iter().position(|c| *c == Some(node))?;
                children.get(at + 1).copied().flatten()
            });
            if let Some(next) = next {
                self.tree.set_classes(next, Some(self.wraps[product].node));
            }
        }
    }

    pub(super) fn product(&self, w: W) -> Option<W> {
        match self.wraps[w].extra {
            Extra::Mo { product, .. } => product,
            _ => None,
        }
    }

    /// `getLineBBox`.
    pub(super) fn line(&mut self, w: W, i: usize) -> L {
        if self.wraps[w].kind.is_row() {
            self.bbox(w);
            if !self.is_stack(w) {
                let b = self.outer_size(w);
                return self.push_line(Line::from(b, LEADING));
            }
        }
        if let Some(line) = self.wraps[w].lines.get(i).copied().flatten() {
            return line;
        }
        let n = self.break_count(w);
        let around = self.is_around_operator(w);
        let line = if n == 0 {
            let b = self.outer_size(w);
            self.push_line(Line::from(b, LEADING))
        } else if around {
            let mo = self.core_mo(w);
            let b = self.outer(w);
            self.operator_line(mo, i, self.operator_break(mo), Some(b))
        } else {
            self.compute_line(w, i)
        };
        let lines = &mut self.wraps[w].lines;
        if lines.len() <= i {
            lines.resize(i + 1, None);
        }
        lines[i] = Some(line);
        if n > 0 {
            let b = self.bbox(w);
            if i == 0 && !around {
                self.lines[line].b.l = self.sizes[b].l;
            }
            if i == n {
                self.lines[line].b.r = self.sizes[b].r;
            }
        }
        line
    }

    fn compute_line(&mut self, w: W, i: usize) -> L {
        let kind = self.wraps[w].kind;
        match kind {
            Kind::Mo => self.operator_line(w, i, self.wraps[w].break_style, None),
            Kind::Mspace => {
                let leading = self.attr_length(w, "data-lineleading", LEADING);
                let mut line = Line::from(BBox::ZERO, leading);
                if i == 1 {
                    line.indent = Some(self.indent(w));
                    let b = self.bbox(w);
                    line.b.w = self.sizes[b].w;
                    line.first = line.b.w == 0.0;
                }
                self.push_line(line)
            }
            Kind::Mtext => self.text_line(w, i),
            Kind::Mmultiscripts => self.multiscripts_line(w, i),
            _ if kind.is_scripts() => self.scripts_line(w, i),
            _ => match self.wraps[w].children.first() {
                Some(&child) => self.child_line(w, child, i),
                None => {
                    self.failed = true;
                    self.push_line(Line::from(BBox::ZERO, LEADING))
                }
            },
        }
    }

    /// `moLineBBox`.
    fn operator_line(&mut self, mo: W, i: usize, style: Break, outer: Option<B>) -> L {
        let leading = self.attr_length(mo, "lineleading", LEADING);
        if i == 0 && style == Break::Before {
            self.size_mut(mo).l = 0.0;
            return self.push_line(Line::from(BBox::ZERO, leading));
        }
        let b = match outer {
            Some(b) => b,
            None => self.outer(mo),
        };
        let mut line = Line::from(self.sizes[b], leading);
        if i == 1 {
            if style == Break::After {
                (line.b.w, line.b.h, line.b.d) = (0.0, 0.0, 0.0);
                line.first = true;
                self.size_mut(mo).r = 0.0;
            } else if style == Break::Duplicate {
                line.b.l = 0.0;
            } else if let Some(product) = self.product(mo) {
                line.b = self.outer_size(product);
            }
            line.indent = Some(self.indent(mo));
        }
        self.push_line(line)
    }

    /// `getIndentData`.
    pub(super) fn indent(&self, w: W) -> Indent {
        let attrs = &self.tree[self.wraps[w].node].attrs;
        let get = |name: &str| attrs.text(name).into_owned();
        let own = |name: &str| {
            attrs
                .inherited(name)
                .map_or(String::new(), |v| v.text().into_owned())
        };
        let (align, shift) = (get("indentalign"), get("indentshift"));
        let pick = |value: String, name: &str, other: String| {
            if value == name {
                other
            } else {
                value
            }
        };
        Rc::new([
            (
                pick(get("indentalignfirst"), "indentalign", own("indentalign")),
                pick(get("indentshiftfirst"), "indentshift", own("indentshift")),
            ),
            (align.clone(), shift.clone()),
            (
                pick(get("indentalignlast"), "indentalign", align),
                pick(get("indentshiftlast"), "indentshift", shift),
            ),
        ])
    }

    /// `processIndent`.
    pub(super) fn process_indent(
        &self,
        w: W,
        (align, shift): (&str, &str),
        (default_align, default_shift): (&str, &str),
        width: f64,
    ) -> (String, f64) {
        let or = |value: &str, other: &str| {
            if value.is_empty() || value == "auto" {
                other.to_owned()
            } else {
                value.to_owned()
            }
        };
        let align = if align == "auto" {
            or(default_align, "center")
        } else {
            align.to_owned()
        };
        let shift = if shift == "auto" {
            let shift = or(default_shift, "0");
            let zero = shift
                .trim()
                .strip_prefix('0')
                .is_some_and(|unit| unit.bytes().all(|b| b.is_ascii_lowercase()));
            if align == "right" && !zero {
                match shift.trim().strip_prefix('-') {
                    Some(rest) => rest.to_owned(),
                    None => format!("-{}", shift.trim()),
                }
            } else {
                shift
            }
        } else {
            shift.to_owned()
        };
        let shift = self.length(w, &shift, width);
        (align, shift)
    }

    /// `getAlignX`.
    pub(super) fn align_x(width: f64, b: &BBox, align: &str) -> f64 {
        match align {
            "right" => width - (b.w + b.r) * b.rscale,
            "left" => b.l * b.rscale,
            _ => (width - b.w * b.rscale) / 2.0,
        }
    }

    /// The size of the border on one side.
    pub(super) fn side(&self, w: W, side: usize) -> f64 {
        self.wraps[w].border.as_ref().map_or(0.0, |b| b.width[side])
    }

    pub(super) fn add_left_border(&mut self, w: W, line: L) {
        self.lines[line].b.w += self.side(w, 3);
    }

    pub(super) fn add_right_border(&mut self, w: W, line: L) {
        self.lines[line].b.w += self.side(w, 1);
    }

    pub(super) fn add_middle_borders(&mut self, w: W, line: L) {
        self.lines[line].b.h += self.side(w, 0);
        self.lines[line].b.d += self.side(w, 2);
    }

    /// `getChildLineBBox`.
    fn child_line(&mut self, w: W, child: W, i: usize) -> L {
        let n = self.break_count(w);
        let mut line = self.line(child, i);
        let own = *self.size(w);
        if self.wraps[w].border.is_some() || some(own.l) || some(own.r) {
            line = self.push_line(self.lines[line].clone());
        }
        self.add_middle_borders(w, line);
        if i == 0 {
            self.lines[line].b.l += own.l;
            self.add_left_border(w, line);
        } else if i == n {
            self.lines[line].b.r += own.r;
            self.add_right_border(w, line);
        }
        line
    }

    /// `append` of a line, which takes the space before what starts it.
    pub(super) fn append_line(&mut self, to: L, line: L) {
        if self.lines[to].first {
            self.lines[line].b.l = 0.0;
        }
        let line = self.lines[line].clone();
        let to = &mut self.lines[to];
        if line.indent.is_some() {
            to.indent = line.indent;
        }
        to.leading = line.leading;
        to.b.append(&line.b);
        to.first = line.first;
    }

    fn text_line(&mut self, w: W, i: usize) -> L {
        let b = self.outer_size(w);
        let line = self.push_line(Line::from(b, LEADING));
        let count = self.break_count(w);
        if count == 0 {
            return line;
        }
        let words = self.line_words(w, i);
        self.lines[line].b.w = self.words_width(w, &words);
        if i == 0 {
            self.lines[line].b.r = 0.0;
            self.add_left_border(w, line);
        } else {
            self.lines[line].b.l = 0.0;
            let left = || ("left".to_owned(), "0".to_owned());
            self.lines[line].indent = Some(Rc::new([left(), left(), left()]));
            if i == count {
                self.add_right_border(w, line);
            }
        }
        line
    }

    /// The words of a text in one of its lines.
    pub(super) fn line_words(&self, w: W, i: usize) -> String {
        let points = &self.wraps[w].break_points;
        let start = match i {
            0 => 0,
            _ => points.get(i - 1).map_or(0, |p| p.1),
        };
        let end = points.get(i).map_or(usize::MAX, |p| p.1);
        let words: Vec<&str> = self
            .text_of(w)
            .split(' ')
            .skip(start)
            .take(end.saturating_sub(start))
            .collect();
        words.join(" ")
    }
}
