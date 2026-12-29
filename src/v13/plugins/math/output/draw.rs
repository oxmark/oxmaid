//! The elements of each box: `output/svg/Wrapper.ts` and the wrappers of `output/svg/Wrappers`.

use super::bbox::BBox;
use super::font::{self, params, Direction, Draw};
use super::layout::{Break, Extra, Layout, W};
use super::path::{scale, translate, Point};
use super::svg::{fixed, fixed_to, El, Shape};
use crate::v13::core::svg::escape::js_max;
use crate::v13::plugins::math::mml::{split, Kind};
use crate::v13::plugins::math::Refused;

/// `VFUZZ` and `HFUZZ`.
const FUZZ: f64 = 0.07;
/// `borderFuzz`.
const BORDER_FUZZ: f64 = 0.005;

/// Attributes MathJax copies to the element and Mermaid takes no notice of.
static KNOWN: [&str; 7] = [
    "class",
    "role",
    "focusable",
    "accent",
    "accentunder",
    "preserveAspectRatio",
    "xmlns",
];
/// `skipAttributes`.
static SKIPPED: [&str; 8] = [
    "fontfamily",
    "fontsize",
    "fontweight",
    "fontstyle",
    "color",
    "background",
    "href",
    "style",
];

/// The size of a piece of a stretched operator.
type Piece = (u32, u8);

impl Layout<'_> {
    pub(super) fn draw(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        self.check()?;
        match self.wraps[w].kind {
            Kind::Mrow | Kind::Inferred => self.draw_row(w, parents),
            Kind::Mo => self.draw_operator(w, parents),
            Kind::Mphantom => self.standard_nodes(w, parents).map(drop),
            Kind::Msqrt | Kind::Mroot => self.draw_root(w, parents),
            Kind::Menclose => self.draw_enclose(w, parents),
            Kind::Mtable => self.draw_table(w, parents),
            // Rows and cells are drawn by their table.
            Kind::Mtext if !self.wraps[w].break_points.is_empty() => {
                let svg = self.standard_nodes(w, parents)?;
                for (i, line) in svg.into_iter().enumerate() {
                    let words = self.line_words(w, i);
                    let variant = self.wraps[w].variant;
                    self.draw_text(line, &Self::characters(&words, variant), variant)?;
                }
                Ok(())
            }
            kind => {
                if self.draw_embellished(w, parents)? {
                    return Ok(());
                }
                let svg = self.standard_nodes(w, parents)?;
                match kind {
                    Kind::Mfrac => self.draw_fraction(w, &svg),
                    Kind::Mpadded => self.draw_padded(w, svg),
                    Kind::Mmultiscripts => self.draw_multiscripts(w, &svg),
                    _ if kind.is_limits() && !self.moves_limits(w) => self.draw_limits(w, &svg),
                    _ if kind.is_scripts() || kind.is_limits() => self.draw_scripts(w, &svg),
                    _ if kind.is_token() => {
                        let variant = self.wraps[w].variant;
                        self.draw_text(svg[0], &self.drawn(w), variant)
                    }
                    _ => self.add_children(w, &svg),
                }
            }
        }
    }

    /// `toEmbellishedSVG`: a line ends before an operator or after it.
    fn draw_embellished(&mut self, w: W, parents: &[El]) -> Result<bool, Refused> {
        let outer = self.tree[self.wraps[w].node].parent;
        if parents.len() <= 1
            || !self.is_embellished(w)
            || outer.is_some_and(|outer| self.tree.is_embellished(outer))
        {
            return Ok(false);
        }
        let style = self.operator_break(self.core_mo(w));
        let mut dom = Vec::new();
        for (&parent, side) in parents.iter().zip([Break::Before, Break::After]) {
            if style == side {
                let node = self.svg.append(parent, Shape::Group);
                dom.push(Some(node));
            } else {
                self.draw(w, &[parent])?;
                dom.push(self.wraps[w].dom.first().copied().flatten());
                self.place(w, 0.0, 0.0)?;
            }
        }
        self.wraps[w].dom = dom;
        Ok(true)
    }

    /// `addChildren`.
    fn add_children(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        let mut x = 0.0;
        for i in 0..self.wraps[w].children.len() {
            let child = self.kid(w, i);
            self.draw(child, parents)?;
            let b = self.outer_size(child);
            self.place(child, x + b.l * b.rscale, 0.0)?;
            x += (b.l + b.w + b.r) * b.rscale;
        }
        Ok(())
    }

    /// `standardSvgNodes`: an element in each parent, with the box's scale, border and colours.
    pub(super) fn standard_nodes(&mut self, w: W, parents: &[El]) -> Result<Vec<El>, Refused> {
        let breaks = if self.wraps[w].kind.is_row() && !self.is_stack(w) {
            self.break_count(w)
        } else {
            0
        };
        let parents = if breaks > 0 { &parents[..1] } else { parents };
        let mut dom = Vec::with_capacity(parents.len());
        for &parent in parents {
            dom.push(self.svg.append(parent, Shape::Group));
        }
        self.wraps[w].dom = dom.iter().copied().map(Some).collect();
        let nodes = if breaks > 0 {
            (0..=breaks)
                .map(|_| self.svg.append(dom[0], Shape::Group))
                .collect()
        } else {
            dom.clone()
        };
        if self.wraps[w].border.is_some() {
            self.wraps[w].dx = self.side(w, 3);
        }
        let rscale = self.size(w).rscale;
        if rscale != 1.0 {
            // `scale(…)` of the scale, in thousandths of thousandths.
            let factor = fixed_to(rscale, 3);
            for &node in &dom {
                self.svg[node].transform = vec![scale(factor, factor)];
            }
        }
        let first_children = breaks > 0;
        self.draw_border(w, &dom, first_children);
        self.color(w, &dom)?;
        Ok(nodes)
    }

    /// `handleBorder`.
    fn draw_border(&mut self, w: W, dom: &[El], lines_first: bool) {
        let Some(border) = self.wraps[w].border.clone() else {
            return;
        };
        let around = self.is_around_operator(w);
        let own = self.wraps[w].dx;
        for (k, &node) in dom.iter().enumerate() {
            let first = k == 0;
            let last = k == dom.len() - 1;
            let b = self.part_size(w, k, around);
            let f = BORDER_FUZZ;
            let (h, d, width) = (b.h + f, b.d + f, b.w + f);
            let [top, right, bottom, left] = border.width;
            let (right_in, left_in) = (
                width - if last { right } else { 0.0 },
                -f + if first { left } else { 0.0 },
            );
            let outer = [(width, h), (-f, h), (width, -d), (-f, -d)];
            let inner = [
                (right_in, h - top),
                (left_in, h - top),
                (right_in, -d + bottom),
                (left_in, -d + bottom),
            ];
            let ([ort, olt, orb, olb], [irt, ilt, irb, ilb]) = (outer, inner);
            let paths = [
                [olt, ort, irt, ilt],
                [orb, ort, irt, irb],
                [olb, orb, irb, ilb],
                [olb, olt, ilt, ilb],
            ];
            let dx = if first { own } else { 0.0 };
            let mut sides = Vec::new();
            for (i, path) in paths.into_iter().enumerate() {
                let thick = border.width[i];
                if thick == 0.0 || thick.is_nan() || (i == 3 && !first) || (i == 1 && !last) {
                    continue;
                }
                let points = path.map(|(x, y): Point| (fixed(x - dx), fixed(y)));
                let side = self.svg.add(Shape::Polygon(points));
                self.svg[side].stroke = Some("none".to_owned());
                self.svg[side].fill = border.color.clone();
                sides.push(side);
            }
            let children = &mut self.svg[node].children;
            let at = if lines_first { 0 } else { children.len() };
            children.splice(at..at, sides);
        }
    }

    /// The size of a part of a box: the whole box around an operator, else one of its lines.
    fn part_size(&mut self, w: W, k: usize, around: bool) -> BBox {
        if around {
            return self.outer_size(w);
        }
        let line = self.line(w, k);
        self.lines[line].b
    }

    /// `handleColor` and `handleAttributes`.
    fn color(&mut self, w: W, dom: &[El]) -> Result<(), Refused> {
        let kind = self.wraps[w].kind;
        let attrs = &self.tree[self.wraps[w].node].attrs;
        for name in attrs.explicit_names() {
            let known = kind.attribute(name).is_some()
                || name.starts_with("data-")
                || SKIPPED.contains(&name)
                || KNOWN.contains(&name);
            if !known {
                return Err(Refused);
            }
        }
        let either = |one: &str, other: &str| {
            [one, other]
                .iter()
                .filter_map(|name| attrs.explicit(name))
                .find(|value| value.truthy())
                .map(|value| value.text().into_owned())
        };
        let color = either("mathcolor", "color");
        let background = either("mathbackground", "background");
        if let Some(color) = color {
            for &node in dom {
                self.svg[node].fill = Some(color.clone());
                self.svg[node].stroke = Some(color.clone());
            }
        }
        let Some(background) = background else {
            return Ok(());
        };
        if matches!(kind, Kind::Mtable | Kind::Mtr | Kind::Mtd) {
            return Err(Refused);
        }
        let around = self.is_around_operator(w);
        for (k, &node) in dom.iter().enumerate() {
            let b = self.part_size(w, k, around);
            let x = if k == 0 || around {
                fixed(-self.wraps[w].dx)
            } else {
                0.0
            };
            let rect = [x, fixed(-b.d), fixed(b.w), fixed(b.h + b.d)];
            let rect = self.svg.add(Shape::Rect(rect));
            self.svg[rect].fill = Some(background.clone());
            self.svg[node].children.insert(0, rect);
        }
        Ok(())
    }

    /// `place`.
    pub(super) fn place(&mut self, w: W, x: f64, y: f64) -> Result<(), Refused> {
        let x = x + self.wraps[w].dx * self.size(w).rscale;
        if (x == 0.0 || x.is_nan()) && (y == 0.0 || y.is_nan()) {
            return Ok(());
        }
        let node = self.wraps[w].dom.first().copied().flatten();
        self.svg.place(node.ok_or(Refused)?, x, y);
        Ok(())
    }

    // Characters.

    /// `TextNode.toSVG`.
    fn draw_text(&mut self, parent: El, chars: &[u32], variant: u8) -> Result<(), Refused> {
        let mut x = 0.0;
        let mut unknown = String::new();
        for &c in chars {
            if font::glyph(variant, c).is_none() {
                unknown.extend(char::from_u32(c));
                continue;
            }
            x += self.draw_unknown(parent, &mut unknown, (x, 0.0), variant);
            x += self.draw_character(parent, c, (x, 0.0), variant);
        }
        self.draw_unknown(parent, &mut unknown, (x, 0.0), variant);
        self.check()
    }

    /// `addUtext`.
    fn draw_unknown(&mut self, parent: El, text: &mut String, (x, y): Point, variant: u8) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        let text = std::mem::take(text);
        let (italic, bold) = Self::text_style(&text, variant);
        let width = self.text_width(&text, variant);
        let size = fixed_to(self.metrics.text_size, 1);
        let node = self
            .svg
            .append(parent, Shape::Text(text, size, italic, bold));
        self.svg[node].transform.push(scale(1.0, -1.0));
        self.svg.place(node, x, y);
        width
    }

    /// `placeChar`: draws a character and returns its width.
    fn draw_character(&mut self, parent: El, c: u32, (x, y): Point, variant: u8) -> f64 {
        let Some(glyph) = font::glyph(variant, c) else {
            let mut text: String = char::from_u32(c).into_iter().collect();
            return self.draw_unknown(parent, &mut text, (x, y), variant);
        };
        match glyph.draw {
            Draw::Outline(place) => {
                let node = self.svg.append(parent, Shape::Outline(place));
                self.svg.place(node, x, y);
                glyph.w
            }
            Draw::Characters(place) => {
                let group = self.svg.append(parent, Shape::Group);
                self.svg.place(group, x, y);
                let mut x = 0.0;
                for c in Self::characters(font::characters(place), variant) {
                    // One made of itself would never end.
                    let whole = font::glyph(variant, c)
                        .is_some_and(|glyph| matches!(glyph.draw, Draw::Characters(_)));
                    if whole {
                        self.failed = true;
                        break;
                    }
                    x += self.draw_character(group, c, (x, y), variant);
                }
                x
            }
            Draw::Nothing | Draw::Other(_) => glyph.w,
        }
    }

    // Operators.

    fn draw_operator(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        let dir = self.wraps[w].stretch.dir();
        if dir.is_some() && self.mo_size(w).is_none() {
            self.stretch(w, &[], false);
        }
        self.standard_nodes(w, parents)?;
        let style = self.wraps[w].break_style;
        if parents.len() > 1 && style != Break::Duplicate {
            let i = usize::from(style == Break::After);
            if let Some(node) = self.wraps[w].dom[i].take() {
                self.svg.remove(parents[i], node);
            }
        }
        let dom = self.wraps[w].dom.iter().take(2).enumerate();
        let dom: Vec<(usize, El)> = dom.filter_map(|(i, node)| Some((i, (*node)?))).collect();
        if dir.is_some() && self.is_assembled(w) {
            let dom: Vec<El> = dom.into_iter().map(|(_, node)| node).collect();
            return self.draw_assembled(w, &dom);
        }
        let symmetric = self.flag(w, "symmetric") && dir != Some(Direction::Horizontal);
        let u = if symmetric || self.flag(w, "largeop") {
            fixed(self.own_center_offset(w))
        } else {
            0.0
        };
        let v = if self.tree.prop_true(self.wraps[w].node, "mathaccent") {
            fixed(self.accent_offset(w))
        } else {
            0.0
        };
        // `'-0'` is not `'0'`.
        let is_zero = |v: f64| v == 0.0 && v.is_sign_positive();
        let variant = self.wraps[w].variant;
        let chars = self.drawn(w);
        for (i, node) in dom {
            if !is_zero(u) || !is_zero(v) {
                self.svg[node].transform = vec![translate(v, u)];
            }
            match self.product(w).filter(|_| i == 1) {
                Some(product) => {
                    let variant = self.wraps[product].variant;
                    self.draw_text(node, &self.drawn(product), variant)?;
                }
                None => self.draw_text(node, &chars, variant)?,
            }
        }
        Ok(())
    }

    /// `stretchSvg`.
    fn draw_assembled(&mut self, w: W, dom: &[El]) -> Result<(), Refused> {
        let Some(delim) = self.wraps[w].stretch.delim else {
            return Ok(());
        };
        let b = self.bbox(w);
        let b = self.sizes[b];
        let piece = |i: usize| delim.stretch.get(i).copied().filter(|piece| piece.0 != 0);
        let size = |(c, v): Piece| font::glyph(v, c).map_or((0.0, 0.0, 0.0), |g| (g.h, g.d, g.w));
        let middle = delim.stretch.len() == 4;
        let extender = piece(1);
        if delim.dir == Direction::Vertical {
            let mut top = 0.0;
            if let Some(piece) = piece(0) {
                let (h, d, width) = size(piece);
                self.draw_piece(dom, piece, ((b.w - width) / 2.0, b.h - h));
                top = h + d;
            }
            let mut bottom = 0.0;
            if let Some(piece) = piece(2) {
                let (h, d, width) = size(piece);
                self.draw_piece(dom, piece, ((b.w - width) / 2.0, d - b.d));
                bottom = h + d;
            }
            let Some(extender) = extender else {
                return Ok(());
            };
            let extend = |layout: &mut Self, h: f64, d: f64, top: f64, bottom: f64| {
                let (top, bottom) = (js_max(0.0, top - FUZZ), js_max(0.0, bottom - FUZZ));
                let (eh, ed, width) = size(extender);
                let y = h + d - top - bottom;
                let s = 1.5 * y / (eh + ed);
                if y <= 0.0 {
                    return;
                }
                let corner = (0.0, fixed((s * (eh - ed) - y) / 2.0));
                let place = [(b.w - width) / 2.0, bottom - d, width, y].map(fixed);
                layout.draw_extender(dom, extender, (place, corner), (1.0, fixed_to(s, 3)));
            };
            if middle {
                let (mut above, mut below) = (0.0, 0.0);
                if let Some(piece) = piece(3) {
                    let (h, d, width) = size(piece);
                    let y = (d - h) / 2.0 + params::AXIS_HEIGHT;
                    self.draw_piece(dom, piece, ((b.w - width) / 2.0, y));
                    (above, below) = (h + y, d - y);
                }
                extend(self, b.h, -above, top, 0.0);
                extend(self, -below, b.d, 0.0, bottom);
            } else {
                extend(self, b.h, b.d, top, bottom);
            }
            return Ok(());
        }
        let mut left = 0.0;
        if let Some(piece) = piece(0) {
            left = self.draw_piece(dom, piece, (0.0, 0.0));
        }
        let mut right = 0.0;
        if let Some(piece) = piece(2) {
            right = self.draw_piece(dom, piece, (b.w - size(piece).2, 0.0));
        }
        let Some(extender) = extender else {
            return Ok(());
        };
        let extend = |layout: &mut Self, full: f64, left: f64, right: f64, x: f64| {
            let (right, left) = (js_max(0.0, right - FUZZ), js_max(0.0, left - FUZZ));
            let (h, d, width) = size(extender);
            let across = full - left - right;
            let s = 1.5 * (across / width);
            if across <= 0.0 {
                return;
            }
            let low = -(d + FUZZ);
            let corner = (fixed((s * width - across) / 2.0), fixed(low));
            let place = [x + left, low, across, h + d + 2.0 * FUZZ].map(fixed);
            layout.draw_extender(dom, extender, (place, corner), (fixed_to(s, 3), 1.0));
        };
        if middle {
            let half = b.w / 2.0;
            let (mut start, mut end) = (0.0, 0.0);
            if let Some(piece) = piece(3) {
                let width = size(piece).2;
                self.draw_piece(dom, piece, ((b.w - width) / 2.0, 0.0));
                (start, end) = ((b.w - width) / 2.0, (b.w + width) / 2.0);
            }
            extend(self, half, left, half - start, 0.0);
            extend(self, half, end - half, right, half);
        } else {
            extend(self, b.w, left, right, 0.0);
        }
        Ok(())
    }

    /// `addGlyph`.
    fn draw_piece(&mut self, dom: &[El], (c, variant): Piece, at: Point) -> f64 {
        let mut width = 0.0;
        for &node in dom {
            width = self.draw_character(node, c, at, variant);
        }
        width
    }

    /// The nested `<svg>` that cuts an extender.
    fn draw_extender(
        &mut self,
        dom: &[El],
        (c, variant): Piece,
        (place, corner): ([f64; 4], Point),
        (sx, sy): Point,
    ) {
        for &node in dom {
            let view = self.svg.append(node, Shape::View(place, corner));
            self.draw_character(view, c, (0.0, 0.0), variant);
            if let Some(&glyph) = self.svg[view].children.last() {
                self.svg[glyph].transform = vec![scale(sx, sy)];
            }
        }
    }

    // Rows.

    fn draw_row(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        self.bbox(w);
        let breaks = if self.is_stack(w) {
            0
        } else {
            self.break_count(w)
        };
        let shift = self.row_shift(w);
        let parents = if breaks > 0 || self.wraps[w].kind != Kind::Inferred {
            self.standard_nodes(w, parents)?
        } else {
            let mut nodes = parents.to_vec();
            if shift != 0.0 && !shift.is_nan() {
                let group = self.svg.append(parents[0], Shape::Group);
                self.svg[group].transform.push(translate(0.0, fixed(shift)));
                nodes = vec![group];
            }
            self.wraps[w].dom = nodes.iter().copied().map(Some).collect();
            nodes
        };
        let embellished = self.is_embellished(w);
        let mut x = 0.0;
        let mut i = 0;
        for at in 0..self.wraps[w].children.len() {
            let child = self.kid(w, at);
            let n = if embellished {
                0
            } else {
                self.break_count(child)
            };
            let end = parents.len().min(i + n + 1);
            self.draw(child, &parents[i.min(end)..end])?;
            let mut k = 0;
            for node in self.wraps[child].dom.clone() {
                if let Some(node) = node {
                    let dx = if k > 0 { 0.0 } else { self.wraps[child].dx };
                    let line = self.line(child, k);
                    let b = self.lines[line].b;
                    k += 1;
                    x += (b.l + dx) * b.rscale;
                    self.svg.place(node, x, 0.0);
                    x += (b.w + b.r - dx) * b.rscale;
                }
                if n > 0 {
                    x = 0.0;
                }
            }
            if n > 0 {
                let line = self.line(child, n);
                let b = self.lines[line].b;
                x += (b.w + b.r) * b.rscale;
            }
            i += n;
        }
        if breaks > 0 {
            // `placeLines`.
            let mut y = shift;
            for (k, &node) in parents.iter().enumerate() {
                let line = self.wraps[w].lines.get(k).copied().flatten();
                let left = self.lines[line.ok_or(Refused)?].b.l;
                self.svg
                    .place(node, if left.is_nan() { 0.0 } else { left }, y);
                y -= self.line_step(w, k);
            }
        }
        Ok(())
    }

    // Fractions, roots and padded boxes.

    fn draw_fraction(&mut self, w: W, svg: &[El]) -> Result<(), Refused> {
        let (num, den) = (self.kid(w, 0), self.kid(w, 1));
        let (n, d) = self.halves(w);
        let display = self.is_display(w);
        let full = |b: &BBox| (b.l + b.w + b.r) * b.rscale;
        let Extra::Frac { bevel, pad } = self.wraps[w].extra else {
            return Ok(());
        };
        if let Some(bevel) = bevel {
            let data = self.bevel_data(w);
            let width = full(&n);
            self.draw(num, svg)?;
            self.draw(bevel, svg)?;
            self.draw(den, svg)?;
            self.place(num, n.l * n.rscale, data.u)?;
            self.place(bevel, width - data.delta / 2.0, 0.0)?;
            let slash = self.outer_size(bevel).w;
            return self.place(den, width + slash + d.l * d.rscale - data.delta, data.v);
        }
        let t = self.attr_length(w, "linethickness", 0.06);
        let width = js_max(full(&n), full(&d));
        let side = if t == 0.0 { 0.0 } else { 0.1 };
        let nx = Self::align_x(width, &n, &self.attr(w, "numalign")) + side + pad;
        let dx = Self::align_x(width, &d, &self.attr(w, "denomalign")) + side + pad;
        let (u, v) = if t == 0.0 {
            let (u, v) = self.atop_shifts(w, display);
            (u, -v)
        } else {
            let a = params::AXIS_HEIGHT;
            let [gap, u, v] = Self::fraction_shifts(display, t);
            (
                a + gap + js_max(n.d * n.rscale, u),
                a - gap - js_max(d.h * d.rscale, v),
            )
        };
        self.draw(num, svg)?;
        self.place(num, nx, u)?;
        self.draw(den, svg)?;
        self.place(den, dx, v)?;
        if t != 0.0 {
            let y = params::AXIS_HEIGHT - t / 2.0;
            let rule = [pad, y, width + 2.0 * side, t].map(fixed);
            self.svg.append(svg[0], Shape::Rect(rule));
        }
        Ok(())
    }

    fn draw_root(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        let surd = self.surd(w);
        let base = self.kid(w, 0);
        let s = self.bbox(surd);
        let s = self.sizes[s];
        let b = self.outer_size(base);
        let q = self.root_gap(w, &s);
        let t = params::SURD_HEIGHT * self.size(w).scale;
        let height = b.h + q + t;
        let svg = self.standard_nodes(w, parents)?;
        self.draw(surd, &svg)?;
        let mut dx = 0.0;
        if self.wraps[w].kind == Kind::Mroot {
            let root = self.kid(w, 1);
            self.draw(root, &svg)?;
            let [x, h, shift] = self.root_place(w, &s, height);
            let rscale = self.outer_size(root).rscale;
            self.place(root, shift * rscale, h)?;
            dx = x;
        }
        let inner = self.svg.append(svg[0], Shape::Group);
        self.draw(base, &[inner])?;
        self.place(surd, dx, height - s.h)?;
        self.place(base, dx + s.w, 0.0)?;
        let rule = [dx + s.w, height - t, b.w, t].map(fixed);
        let last = *svg.last().ok_or(Refused)?;
        self.svg.append(last, Shape::Rect(rule));
        Ok(())
    }

    fn draw_padded(&mut self, w: W, mut svg: Vec<El>) -> Result<(), Refused> {
        let [.., dw, x, y, dx] = self.padding(w);
        let shift = match &*self.attr(w, "data-align") {
            "" | "left" => 0.0,
            _ if dw >= 0.0 => 0.0,
            "center" => dw / 2.0,
            _ => dw,
        };
        let x = x + dx - shift;
        if x != 0.0 || y != 0.0 {
            let inner = self.svg.append(svg[0], Shape::Group);
            self.svg.place(inner, x, y);
            svg = vec![inner];
        }
        self.add_children(w, &svg)
    }

    // Scripts.

    fn draw_scripts(&mut self, w: W, svg: &[El]) -> Result<(), Refused> {
        let base = self.kid(w, 0);
        let last = [*svg.last().ok_or(Refused)?];
        let width = self.base_width(w);
        if !matches!(self.wraps[w].kind, Kind::Msubsup | Kind::Munderover) {
            let (x, y) = self.script_offset(w);
            self.draw(base, svg)?;
            self.place(base, 0.0, 0.0)?;
            let script = self.script_child(w);
            self.draw(script, &last)?;
            return self.place(script, width + x, y);
        }
        let (sub, sup) = (self.kid(w, 1), self.kid(w, 2));
        let x = self.adjusted_ic(w);
        let [u, v] = self.script_shifts(w);
        self.draw(base, svg)?;
        self.draw(sup, &last)?;
        self.draw(sub, &last)?;
        self.place(base, 0.0, 0.0)?;
        let sub_x = if self.scripts(w).is_char { 0.0 } else { x };
        self.place(sub, width + sub_x, v)?;
        self.place(sup, width + x, u)
    }

    fn draw_limits(&mut self, w: W, svg: &[El]) -> Result<(), Refused> {
        let kind = self.wraps[w].kind;
        let base = self.kid(w, 0);
        let b = self.outer_size(base);
        self.draw(base, svg)?;
        let under = (kind != Kind::Mover).then(|| self.kid(w, 1));
        let over = (kind != Kind::Munder).then(|| self.script_child(w));
        for script in [under, over].into_iter().flatten() {
            self.draw(script, svg)?;
        }
        let places = self.limit_places(w, b);
        for (child, (x, y)) in [Some(base), under, over].into_iter().zip(places) {
            if let Some(child) = child {
                self.place(child, x, y)?;
            }
        }
        Ok(())
    }

    fn draw_multiscripts(&mut self, w: W, svg: &[El]) -> Result<(), Refused> {
        let node = self.wraps[w].node;
        let align = self
            .tree
            .prop(node, "scriptalign")
            .filter(|align| align.truthy())
            .map_or("right left".to_owned(), |align| align.text().into_owned());
        let align = format!("{align} {align}");
        let mut align = split(&align);
        let (before, after) = (align.next().unwrap_or(""), align.next().unwrap_or(""));
        let [u, v] = self.combined_shifts(w);
        let data = self.prescripts(w).ok_or(Refused)?;
        let (scripts, prescripts, first) = (data.scripts, data.prescripts, data.first_prescript);
        let mut x = 0.0;
        if prescripts > 0 {
            let at = (params::SCRIPT_SPACE, u, v);
            x = self.draw_script_list(w, svg[0], at, (first, prescripts), before)?;
        }
        let base = self.kid(w, 0);
        self.draw(base, svg)?;
        self.place(base, x, 0.0)?;
        if self.break_count(w) > 0 {
            x = 0.0;
        }
        x += self.last_line(base).w;
        if scripts > 0 {
            let last = *svg.last().ok_or(Refused)?;
            self.draw_script_list(w, last, (x, u, v), (1, scripts), after)?;
        }
        Ok(())
    }

    /// `addScripts`.
    fn draw_script_list(
        &mut self,
        w: W,
        svg: El,
        (x, u, v): (f64, f64, f64),
        (first, count): (usize, usize),
        align: &str,
    ) -> Result<f64, Refused> {
        let above = self.svg.append(svg, Shape::Group);
        let below = self.svg.append(svg, Shape::Group);
        self.svg.place(above, x, u);
        self.svg.place(below, x, v);
        let shift = |own: f64, full: f64| match align {
            "center" => (full - own) / 2.0,
            "right" => full - own,
            _ => 0.0,
        };
        let mut dx = 0.0;
        for i in 0..count {
            let at = first + 2 * i;
            let pair = self.wraps[w].children.get(at..at + 2).ok_or(Refused)?;
            let (sub, sup) = (pair[0], pair[1]);
            let (b, p) = (self.outer_size(sub), self.outer_size(sup));
            let (sub_w, sup_w) = (b.w * b.rscale, p.w * p.rscale);
            let full = js_max(sub_w, sup_w);
            self.draw(sub, &[below])?;
            self.draw(sup, &[above])?;
            self.place(sub, dx + shift(sub_w, full), 0.0)?;
            self.place(sup, dx + shift(sup_w, full), 0.0)?;
            dx += full;
        }
        Ok(x + dx)
    }

    // Tables.

    fn draw_table(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        let svg = self.standard_nodes(w, parents)?[0];
        let equal = self.flag(w, "equalrows");
        let full = self.row_height(w);
        let data = self.table_data(w).clone();
        let space = self.half_row_space(w);
        let between = self.half_column_space(w);
        let widths = self.computed_widths(w);
        let b = self.bbox(w);
        let b = self.sizes[b];
        let table = self.table(w);
        let (line, frame) = (table.line, table.frame);
        let lines = |list: &[f64]| {
            let mut lines = vec![line];
            lines.extend(list);
            lines.push(line);
            lines
        };
        let (row_lines, column_lines) = (lines(&table.row_lines), lines(&table.column_lines));
        let mut y = b.h - row_lines[0];
        for j in 0..self.wraps[w].children.len() {
            let row = self.kid(w, j);
            let (h, d) = if equal {
                (
                    (full + data.h[j] - data.d[j]) / 2.0,
                    (full - data.h[j] + data.d[j]) / 2.0,
                )
            } else {
                (data.h[j], data.d[j])
            };
            let nodes = self.standard_nodes(row, &[svg])?;
            let own = self.bbox(row);
            let scale = 1.0 / self.sizes[own].rscale;
            let mut x = column_lines[0];
            for i in 0..self.wraps[row].children.len() {
                let cell = self.kid(row, i);
                let nodes = self.standard_nodes(cell, &nodes)?;
                self.add_children(cell, &nodes)?;
                let (left, right) = (between[i] * scale, between[i + 1] * scale);
                let width = widths[i] * scale;
                self.place_cell(cell, (x + left, width), (h * scale, d * scale))?;
                x += left + width + right + column_lines[i + 1] * scale;
            }
            self.place(row, 0.0, y - space[j] - h)?;
            y -= space[j] + h + d + space[j + 1] + row_lines[j + 1];
        }
        // The lines between cells have no width once out of MathJax's style sheet, and the frame
        // is filled.
        if frame && line != 0.0 {
            let place = [line / 2.0, line / 2.0 - b.d, b.w - line, b.h + b.d - line];
            self.svg.append(svg, Shape::Rect(place.map(fixed)));
        }
        // `handlePWidth`.
        let table = self.table(w);
        let (width, top) = (table.full_width, table.top);
        if width != 0.0 && !width.is_nan() {
            let least = if top { b.l + width + b.r } else { 0.0 };
            let room = js_max(least, self.room(w)) - b.l - b.r;
            let dw = b.w - if width > room { room } else { width };
            let dx = match &*self.table_align(w) {
                "left" => 0.0,
                "right" => dw,
                _ => dw / 2.0,
            };
            if dx != 0.0 && !dx.is_nan() {
                let group = self.svg.add(Shape::Group);
                self.svg[group].children = std::mem::take(&mut self.svg[svg].children);
                self.svg.place(group, dx, 0.0);
                self.svg[svg].children.push(group);
            }
        }
        Ok(())
    }

    /// `placeCell`.
    fn place_cell(
        &mut self,
        cell: W,
        (x, width): (f64, f64),
        (row_h, row_d): (f64, f64),
    ) -> Result<(), Refused> {
        let b = self.bbox(cell);
        let b = self.sizes[b];
        let (h, d) = (js_max(b.h, 0.75), js_max(b.d, 0.25));
        let dx = Self::align_x(width, &b, &self.attr(cell, "columnalign"));
        let dy = match &*self.attr(cell, "rowalign") {
            "top" => row_h - h,
            "bottom" => d - row_d,
            "center" => (row_h - h - (row_d - d)) / 2.0,
            _ => 0.0,
        };
        self.place(cell, x + dx, dy)
    }
}
