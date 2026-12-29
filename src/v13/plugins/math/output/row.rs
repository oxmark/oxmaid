//! Rows and the breaks of their lines: `mrow.ts` and `LinebreakVisitor.ts` of `output/common`.

use super::bbox::{BBox, Line};
use super::font::{params, V};
use super::layout::{max_of, some, Break, Extra, Layout, B, L, W};
use crate::v13::core::svg::escape::js_max;
use crate::v13::plugins::math::mml::{class, Id, Kind};
use std::collections::VecDeque;

/// The steps breaking the lines of one formula can take.
const MAX_STEPS: usize = 2_000_000;

impl Layout<'_> {
    // Rows.

    /// `isStack`: whether the row's lines are those of a row around it.
    pub(super) fn is_stack(&self, w: W) -> bool {
        matches!(self.wraps[w].extra, Extra::Row { stack: true, .. })
    }

    /// Whether `breakTop` finds another row than this one.
    fn is_in_row(&self, w: W) -> bool {
        let mut child = w;
        while let Some(parent) = self.wraps[child].parent {
            let wrap = &self.wraps[parent];
            if wrap.kind.is_row() {
                return true;
            }
            if wrap.kind.breaks_lines() {
                return false;
            }
            let children = &self.tree[wrap.node].children;
            if (wrap.kind.is_scripts() || wrap.kind.is_limits())
                && children.first() != Some(&Some(self.wraps[child].node))
            {
                return false;
            }
            child = parent;
        }
        false
    }

    pub(super) fn make_row(&mut self, w: W) {
        let stack = match self.wraps[w].parent {
            None => true,
            Some(parent) => self.wraps[parent].kind == Kind::Inferred || self.is_in_row(w),
        };
        self.wraps[w].extra = Extra::Row { dh: 0.0, stack };
        self.stretch_row(w);
        for i in 0..self.wraps[w].children.len() {
            if self.size(self.kid(w, i)).percent {
                self.size_mut(w).percent = true;
                break;
            }
        }
    }

    /// `stretchChildren` of a row.
    fn stretch_row(&mut self, w: W) {
        let children = self.wraps[w].children.clone();
        let stretchy: Vec<W> = children
            .iter()
            .copied()
            .filter(|&child| self.can_stretch(child, V))
            .collect();
        if stretchy.is_empty() || children.len() < 2 {
            return;
        }
        let all = stretchy.len() > 1 && stretchy.len() == children.len();
        let (mut height, mut depth) = (0.0, 0.0);
        for &child in &children {
            if all || self.wraps[child].stretch.dir().is_none() {
                let b = self.bbox(child);
                let rscale = self.sizes[b].rscale;
                let (h, d) = self.unbroken(child);
                if h * rscale > height {
                    height = h * rscale;
                }
                if d * rscale > depth {
                    depth = d * rscale;
                }
            }
        }
        for child in stretchy {
            let rscale = self.core_rscale(child);
            let mo = self.core_mo(child);
            self.stretch(mo, &[height / rscale, depth / rscale], false);
        }
    }

    /// The shift of a row aligned on its height, `dh`.
    pub(super) fn row_shift(&self, w: W) -> f64 {
        match self.wraps[w].extra {
            Extra::Row { dh, .. } => dh,
            _ => 0.0,
        }
    }

    fn row_line(&self, w: W, i: usize) -> Option<L> {
        self.wraps[w].lines.get(i).copied().flatten()
    }

    pub(super) fn compute_row(&mut self, w: W, b: B) {
        let breaks = self.break_count(w);
        self.wraps[w].lines.clear();
        if breaks > 0 {
            let line = self.new_line(false, (0, 0));
            self.wraps[w].lines.push(Some(line));
        }
        self.sizes[b].empty();
        for i in 0..self.wraps[w].children.len() {
            let child = self.kid(w, i);
            let size = self.outer_size(child);
            self.sizes[b].append(&size);
            if breaks > 0 {
                self.add_child_lines(w, child, i);
            }
        }
        self.sizes[b].clean();
        if breaks > 0 && !self.is_embellished(w) {
            self.compute_lines(w, b);
        }
        // `vboxAdjust`.
        let Some(parent) = self.wraps[w].parent else {
            return;
        };
        let align = self.attr(parent, "data-vertical-align");
        let size = self.sizes[b];
        let shift = if breaks > 0 && align == "bottom" {
            let line = self.row_line(w, breaks - 1);
            line.map_or(0.0, |line| size.d - self.lines[line].b.d)
        } else if align == "center" || (breaks > 0 && align == "middle") {
            (size.h + size.d) / 2.0 + params::AXIS_HEIGHT - size.h
        } else {
            0.0
        };
        if let Extra::Row { dh, .. } = &mut self.wraps[w].extra {
            *dh = shift;
        }
        self.sizes[b].h += shift;
        self.sizes[b].d -= shift;
    }

    fn new_line(&mut self, first: bool, start: (usize, usize)) -> L {
        let mut line = Line::from(
            BBox {
                h: 0.75,
                d: 0.25,
                ..BBox::ZERO
            },
            f64::NAN,
        );
        line.first = first;
        line.start = Some(start);
        self.push_line(line)
    }

    /// `computeChildLineBBox`.
    fn add_child_lines(&mut self, w: W, child: W, i: usize) {
        if let Some(Some(last)) = self.wraps[w].lines.last().copied() {
            self.lines[last].end = Some((i, 0));
            let line = self.line(child, 0);
            self.append_line(last, line);
        }
        for j in 1..=self.break_count(child) {
            let line = self.new_line(true, (i, j));
            self.lines[line].end = Some((i, j));
            let own = self.line(child, j);
            self.append_line(line, own);
            self.wraps[w].lines.push(Some(line));
        }
    }

    /// How far under a line the next one is.
    pub(super) fn line_step(&self, w: W, k: usize) -> f64 {
        let Some(line) = self.row_line(w, k) else {
            return 0.0;
        };
        let line = &self.lines[line];
        let next = self.row_line(w, k + 1).map_or(0.0, |next| {
            let h = self.lines[next].b.h;
            if h.is_nan() {
                0.0
            } else {
                h
            }
        });
        js_max(0.25, line.b.d) + line.leading + js_max(0.75, next)
    }

    /// `computeLinebreakBBox`.
    fn compute_lines(&mut self, w: W, b: B) {
        self.sizes[b].empty();
        let stack = self.is_stack(w);
        let lines: Vec<L> = self.wraps[w].lines.iter().copied().flatten().collect();
        let n = lines.len() - 1;
        if stack {
            for (k, &line) in lines.iter().enumerate() {
                self.add_middle_borders(w, line);
                if k == 0 {
                    self.add_left_border(w, line);
                }
                if k == n {
                    self.add_right_border(w, line);
                }
            }
        }
        let mut y = 0.0;
        for (k, &line) in lines.iter().enumerate() {
            let size = self.lines[line].b;
            self.sizes[b].combine(&size, 0.0, y);
            y -= self.line_step(w, k);
        }
        if stack {
            let own = *self.size(w);
            self.lines[lines[0]].b.l = own.l;
            self.lines[lines[n]].b.r = own.r;
        } else {
            self.sizes[b].w = max_of(lines.iter().map(|&line| self.lines[line].b.w));
            self.shift_lines(w, b);
            if self.inline {
                self.sizes[b].percent = true;
                if let Some(parent) = self.wraps[w].parent {
                    if self.wraps[w].kind == Kind::Inferred {
                        self.size_mut(parent).percent = true;
                    }
                }
            }
        }
        self.sizes[b].clean();
    }

    /// `shiftLines`.
    pub(super) fn shift_lines(&mut self, w: W, b: B) {
        let width = self.sizes[b].w;
        let lines: Vec<L> = self.wraps[w].lines.iter().copied().flatten().collect();
        let Some(&second) = lines.get(1) else {
            self.failed = true;
            return;
        };
        let first = self.lines[second].indent.clone();
        let (align_first, shift_first) = match &first {
            Some(indent) => (&*indent[0].0, &*indent[0].1),
            None => ("left", "0"),
        };
        for (i, &line) in lines.iter().enumerate() {
            let own = self.lines[line].indent.clone();
            let (align, shift) = if i == 0 {
                (align_first, shift_first)
            } else {
                match &own {
                    Some(indent) => {
                        let at = if i == lines.len() - 1 { 2 } else { 1 };
                        (&*indent[at].0, &*indent[at].1)
                    }
                    None => ("left", "0"),
                }
            };
            let (align, shift) =
                self.process_indent(w, (align, shift), (align_first, shift_first), width);
            let size = &mut self.lines[line].b;
            size.l = 0.0;
            size.l = Self::align_x(width, size, &align) + shift;
            let full = size.l + size.w;
            if full > self.sizes[b].w {
                self.sizes[b].w = full;
            }
        }
    }

    // Breaking lines.

    /// `breakToWidth`.
    pub(super) fn break_to_width(&mut self, w: W, width: f64) {
        let b = self.bbox(w);
        let mut state = Breaker {
            breaks: Vec::new(),
            potential: VecDeque::new(),
            width,
            w: 0.0,
            prev_width: 0.0,
            prev: None,
            depth: 0.0,
            left: self.sizes[b].w,
            steps: 0,
        };
        for i in 0..=self.break_count(w) {
            let line = self.any_line(w, i);
            if self.lines[line].b.w > width {
                state.potential.clear();
                state.w = 0.0;
                state.prev_width = 0.0;
                state.prev = None;
                state.depth = 0.0;
                self.visit(&mut state, w, i);
            }
        }
        for place in std::mem::take(&mut state.breaks) {
            match place.word {
                None => {
                    let mo = self.core_mo(place.w);
                    let style = match self.own_break(mo) {
                        Break::No => Break::Before,
                        style => style,
                    };
                    self.set_break_style(mo, style);
                }
                Some(word) => self.wraps[place.w].break_points.push(word),
            }
            self.invalidate(place.w);
        }
    }

    /// `wrapper.lineBBox[i] || wrapper.getLineBBox(i)`.
    fn any_line(&mut self, w: W, i: usize) -> L {
        match self.row_line(w, i) {
            Some(line) => line,
            None => self.line(w, i),
        }
    }

    fn visit(&mut self, state: &mut Breaker, w: W, i: usize) {
        state.steps += 1;
        if state.steps > MAX_STEPS || self.check().is_err() {
            self.failed = true;
            return;
        }
        state.depth += 1.0;
        let kind = self.wraps[w].kind;
        match kind {
            _ if self.is_around_operator(w) => self.visit_operator(state, w),
            Kind::Mo => self.visit_operator(state, w),
            Kind::Mspace => self.visit_space(state, w, i),
            Kind::Mtext if self.text_of(w).contains(' ') => self.visit_text(state, w),
            Kind::Mrow => self.visit_row(state, w, i),
            Kind::Inferred => {
                state.depth -= 1.0;
                self.visit_row(state, w, i);
                state.depth += 1.0;
            }
            Kind::Mfrac => {
                if !self.flag(w, "bevelled") && self.outer_size(w).w > state.width {
                    self.break_to_width(self.kid(w, 0), state.width);
                    self.break_to_width(self.kid(w, 1), state.width);
                }
                self.visit_default(state, w, i);
            }
            Kind::Msqrt | Kind::Mroot => {
                if self.outer_size(w).w > state.width {
                    let root = if kind == Kind::Mroot {
                        let root = self.kid(w, 1);
                        let root = self.outer_size(root);
                        0.4 + root.w * root.rscale
                    } else {
                        1.25
                    };
                    self.break_to_width(self.kid(w, 0), state.width - root);
                    self.stretch_surd(w);
                }
                self.visit_default(state, w, i);
            }
            Kind::Msub | Kind::Msup => {
                self.visit_default(state, w, i);
                let (x, _) = self.script_offset(w);
                let script = self.script_child(w);
                let s = self.outer_size(script);
                let width =
                    x + self.side(w, 3) + s.rscale * s.w + params::SCRIPT_SPACE + self.side(w, 1);
                self.add_line_width(state, w, i, width);
            }
            Kind::Msubsup => {
                self.visit_default(state, w, i);
                let (sub, sup) = (self.kid(w, 1), self.kid(w, 2));
                let (sub, sup) = (self.outer_size(sub), self.outer_size(sup));
                let x = self.adjusted_ic(w);
                let width =
                    js_max(sub.rscale * sub.w, x + sup.rscale * sup.w) + params::SCRIPT_SPACE;
                let width = self.side(w, 3) + width + self.side(w, 1);
                self.add_line_width(state, w, i, width);
            }
            Kind::Mmultiscripts => {
                let Some(data) = self.prescripts(w).cloned() else {
                    return;
                };
                if data.prescripts > 0 {
                    let width = js_max(data.psup.w, data.psub.w) + params::SCRIPT_SPACE;
                    self.add_line_width(state, w, i, width);
                }
                self.visit_default(state, w, i);
                if data.scripts > 0 {
                    let width = js_max(data.sup.w, data.sub.w) + params::SCRIPT_SPACE;
                    self.add_line_width(state, w, i, width);
                }
            }
            _ => self.visit_default(state, w, i),
        }
        state.depth -= 1.0;
    }

    fn add_line_width(&mut self, state: &mut Breaker, w: W, i: usize, width: f64) {
        let line = self.line(w, i);
        state.add(self.lines[line].b.rscale, width);
    }

    fn visit_default(&mut self, state: &mut Breaker, w: W, i: usize) {
        let kind = self.wraps[w].kind;
        let line = self.line(w, i);
        let b = self.lines[line].b;
        let child = self.wraps[w].children.first().copied();
        match child.filter(|_| !kind.is_token() && !kind.breaks_lines()) {
            None => state.add(b.rscale, b.l + b.w + b.r),
            Some(child) => {
                let (left, right) = (self.side(w, 3), self.side(w, 1));
                if i == 0 {
                    state.add(b.rscale, b.l + left);
                }
                self.visit(state, child, i);
                if i == self.break_count(w) {
                    let b = self.lines[line].b;
                    state.add(b.rscale, b.r + right);
                }
            }
        }
    }

    fn visit_row(&mut self, state: &mut Breaker, w: W, i: usize) {
        let line = self.any_line(w, i);
        let Line { b, start, end, .. } = self.lines[line].clone();
        let (start, start_line) = start.unwrap_or((0, 0));
        let (left, right) = (self.side(w, 3), self.side(w, 1));
        state.add(b.rscale, b.l + left);
        let count = self.wraps[w].children.len();
        let (end, end_line) = end.unwrap_or((count.wrapping_sub(1), 0));
        if count > 0 {
            for i in start..=end.min(count - 1) {
                let line = if i == start {
                    start_line
                } else if i == end {
                    end_line
                } else {
                    0
                };
                self.visit(state, self.kid(w, i), line);
            }
        }
        let b = self.lines[line].b;
        state.add(b.rscale, b.r + right);
    }

    /// The indent of a line that starts at this box.
    fn break_indent(&self, w: W, width: f64) -> f64 {
        let indent = self.indent(w);
        self.process_indent(w, ("", &indent[1].1), ("", &indent[0].1), width)
            .1
    }

    /// An operator, or an embellished one.
    fn visit_operator(&mut self, state: &mut Breaker, w: W) {
        let mo = self.core_mo(w);
        let b = self.outer_size(w);
        let style = self.asked_break(mo, self.own_break(mo));
        let dw = self.break_indent(mo, state.width);
        let penalty = self.operator_penalty(state, mo);
        let place = Place { w, word: None };
        let full = b.l + b.w + b.r;
        if style == Break::Before {
            state.push(place, penalty, dw - b.l);
            state.add(b.rscale, full);
        } else {
            state.add(b.rscale, full);
            let width = match self.product(mo) {
                _ if style == Break::After => 0.0,
                Some(product) => {
                    let b = self.bbox(product);
                    self.sizes[b].w
                }
                None => b.w,
            };
            state.push(place, penalty, width + dw);
        }
    }

    fn operator_penalty(&mut self, state: &mut Breaker, mo: W) -> f64 {
        let node = self.wraps[mo].node;
        let own = self.tree.class(node);
        let fence = self.flag(mo, "fence");
        let mut penalty = state.tail(state.used(0.0));
        if (fence && self.attr_is(mo, "form", "prefix")) || own == Some(class::OPEN) {
            penalty = self.open_penalty(penalty, node);
            state.depth += 1.0;
        }
        if (fence && self.attr_is(mo, "form", "postfix")) || own == Some(class::CLOSE) {
            penalty = if self.closes_base(node) {
                NO_BREAK
            } else {
                penalty + 500.0
            };
            state.depth -= 1.0;
        }
        penalty -= match own {
            Some(class::BIN) => 250.0,
            Some(class::REL) => 500.0,
            _ => 0.0,
        };
        state.weigh(&self.attr(mo, "linebreak"), penalty + 800.0 * state.depth)
    }

    fn open_penalty(&self, penalty: f64, node: Id) -> f64 {
        let prev = self.tree[node].prev_class;
        if matches!(prev, Some(class::BIN | class::REL | class::OP)) {
            return penalty + 5000.0;
        }
        if let Some(prev) = self.previous_operator(node) {
            let attrs = &self.tree[prev].attrs;
            if !attrs.is("form", "postfix") || attrs.is("linebreak", "nobreak") {
                return penalty + 5000.0;
            }
        }
        if let Some(parent) = self.tree.real_parent(node) {
            if self.tree[parent].kind == Kind::Mmultiscripts
                && self.edge_token(parent, false) == Some(node)
                && self.tree[parent]
                    .children
                    .iter()
                    .flatten()
                    .any(|&child| self.tree[child].kind == Kind::Mprescripts)
            {
                return NO_BREAK;
            }
        }
        penalty - 500.0
    }

    /// Whether an operator ends what has scripts.
    fn closes_base(&self, node: Id) -> bool {
        let Some(parent) = self.tree.real_parent(node) else {
            return false;
        };
        let children = &self.tree[parent].children;
        let kind = |at: usize| {
            children
                .get(at)
                .copied()
                .flatten()
                .map(|c| self.tree[c].kind)
        };
        self.tree[parent].kind.is_scripts()
            && !(self.tree[parent].kind == Kind::Mmultiscripts
                && kind(1) == Some(Kind::Mprescripts))
            && self
                .tree
                .child(parent, 0)
                .is_some_and(|base| self.edge_token(base, true) == Some(node))
    }

    /// `getFirstToken` and `getLastToken`.
    fn edge_token(&self, mut node: Id, last: bool) -> Option<Id> {
        while !self.tree[node].kind.is_token() {
            let children = &self.tree[node].children;
            let child = if last {
                children.last()
            } else {
                children.first()
            };
            node = child.copied().flatten()?;
        }
        Some(node)
    }

    /// `getPrevious`: the operator before this one.
    fn previous_operator(&self, node: Id) -> Option<Id> {
        let mut child = node;
        let mut parent = self.tree[child].parent?;
        let at = |parent: Id, child: Id| {
            let mut children = self.tree[parent].children.iter();
            children.position(|c| *c == Some(child))
        };
        let mut i = at(parent, child)?;
        while i == 0 && (self.tree.not_parent(parent) || self.tree[parent].kind.is_row()) {
            child = parent;
            parent = self.tree[child].parent?;
            i = at(parent, child)?;
        }
        let prev = self.tree.child(parent, i.checked_sub(1)?)?;
        self.tree
            .is_embellished(prev)
            .then(|| self.tree.core_mo(prev))
    }

    fn visit_space(&mut self, state: &mut Breaker, w: W, i: usize) {
        let line = self.line(w, i);
        if self.tree.can_break(self.wraps[w].node) {
            let own = self.bbox(w);
            let width = self.sizes[own].w;
            let penalty = state.tail(state.used(0.0));
            let penalty = if width < 0.0 {
                NO_BREAK
            } else if width < 1.0 {
                penalty
            } else {
                penalty - 100.0 * (width + 4.0)
            };
            let penalty = state.weigh(&self.attr(w, "linebreak"), penalty + 800.0 * state.depth);
            self.lines[line].indent = Some(self.indent(w));
            let dw = self.break_indent(w, state.width);
            let b = self.lines[line].b;
            state.push(Place { w, word: None }, penalty, dw - b.w);
        }
        let b = self.lines[line].b;
        state.add(b.rscale, b.l + b.w + b.r);
    }

    fn visit_text(&mut self, state: &mut Breaker, w: W) {
        self.wraps[w].break_points.clear();
        let space = self.words_width(w, " ");
        let b = self.bbox(w);
        let b = self.sizes[b];
        state.add(b.rscale, b.l + self.side(w, 3));
        let text = self.text_of(w).to_owned();
        for (k, word) in text.split(' ').enumerate() {
            if k > 0 {
                let penalty = state.tail(state.used(0.0)) + 800.0 * state.depth;
                let word = Some((0, k));
                state.push(Place { w, word }, penalty, -space);
                state.add(b.rscale, space);
            }
            state.add(b.rscale, self.words_width(w, word));
        }
        state.add(b.rscale, b.r + self.side(w, 1));
        if state.steps > MAX_STEPS {
            self.failed = true;
        }
    }
}

/// `NOBREAK`.
const NO_BREAK: f64 = 1_000_000.0;

/// Where a line can break: at a box, or before a word of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    w: W,
    word: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy)]
struct Potential {
    place: Place,
    penalty: f64,
    /// The width before the break, that it takes, and that after it.
    before: f64,
    takes: f64,
    after: f64,
}

/// The `state` of the visitor.
struct Breaker {
    breaks: Vec<Place>,
    /// The last one first.
    potential: VecDeque<Potential>,
    width: f64,
    w: f64,
    prev_width: f64,
    prev: Option<Potential>,
    depth: f64,
    left: f64,
    steps: usize,
}

impl Breaker {
    /// `addWidth`.
    fn add(&mut self, rscale: f64, w: f64) {
        if !some(w) {
            return;
        }
        let w = w * rscale;
        self.w += w;
        if let Some(first) = self.potential.front_mut() {
            first.after += w;
        }
        // `processBreak`.
        while self.w > self.width {
            let Some(chosen) = self.potential.pop_back() else {
                break;
            };
            self.steps += self.potential.len();
            if self.steps > MAX_STEPS {
                break;
            }
            self.breaks.push(chosen.place);
            self.w = self
                .potential
                .iter()
                .fold(chosen.takes + chosen.after, |w, place| w + place.after);
            match self.prev {
                Some(prev) if self.prev_width + chosen.before <= self.width => {
                    self.breaks.retain(|place| *place != prev.place);
                    self.prev_width += chosen.before;
                }
                _ => self.prev_width = chosen.before + chosen.takes,
            }
            for place in &mut self.potential {
                place.before -= chosen.before;
            }
            self.prev = Some(chosen);
            self.left -= chosen.before;
        }
    }

    /// `pushBreak`.
    fn push(&mut self, place: Place, penalty: f64, takes: f64) {
        if penalty >= NO_BREAK || (self.w == 0.0 && self.prev_width == 0.0) {
            return;
        }
        while let Some(first) = self.potential.front().copied() {
            if first.penalty <= penalty * 0.99 {
                break;
            }
            self.potential.pop_front();
            if let Some(next) = self.potential.front_mut() {
                next.after += first.after;
            }
        }
        self.potential.push_front(Potential {
            place,
            penalty,
            before: self.w - self.prev.map_or(0.0, |prev| prev.takes),
            takes,
            after: 0.0,
        });
    }

    fn used(&self, penalty: f64) -> f64 {
        penalty + ((self.width - self.w) / self.width * 2500.0).floor()
    }

    fn tail(&self, penalty: f64) -> f64 {
        penalty + (self.width / js_max(0.0001, self.left - self.w) * 500.0).floor()
    }

    /// `PENALTY`.
    fn weigh(&self, linebreak: &str, penalty: f64) -> f64 {
        match linebreak {
            "newline" => 0.0,
            "nobreak" => NO_BREAK,
            "goodbreak" => penalty - 200.0 * self.depth,
            "badbreak" => penalty + 200.0 * self.depth,
            _ => penalty,
        }
    }
}
