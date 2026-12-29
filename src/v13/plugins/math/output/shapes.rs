//! Fractions, roots, scripts and padded boxes: `mfrac.ts`, `msqrt.ts`, `mroot.ts`,
//! `scriptbase.ts`, `msubsup.ts`, `munderover.ts`, `mmultiscripts.ts` and `mpadded.ts` of
//! `output/common/Wrappers`.

use super::bbox::{BBox, Line};
use super::font::{params::*, H, SKEW_IC_FACTOR, V};
use super::layout::{max_of, some, Extra, Layout, Prescripts, Scripts, B, L, LEADING, W};
use crate::v13::core::svg::escape::js_max;
use crate::v13::plugins::math::mml::Kind;
use crate::v13::plugins::math::Refused;

/// `getBevelData`.
pub(super) struct Bevel {
    pub(super) height: f64,
    pub(super) delta: f64,
    pub(super) u: f64,
    pub(super) v: f64,
}

impl Layout<'_> {
    pub(super) fn kid(&self, w: W, i: usize) -> W {
        self.wraps[w].children[i]
    }

    // Fractions.

    /// `isDisplay`.
    pub(super) fn is_display(&self, w: W) -> bool {
        self.flag(w, "displaystyle") && self.level(w) == 0.0
    }

    pub(super) fn make_fraction(&mut self, w: W) -> Result<(), Refused> {
        let with_delims = self.tree.prop_true(self.wraps[w].node, "withDelims");
        let mut bevel = None;
        if self.flag(w, "bevelled") {
            let height = self.bevel_data(w).height;
            let mo = self.make_operator(w, "/")?;
            let node = self.wraps[mo].node;
            self.tree.set(node, "symmetric", true);
            self.can_stretch(mo, V);
            self.stretch(mo, &[height], true);
            bevel = Some(mo);
        }
        self.wraps[w].extra = Extra::Frac {
            bevel,
            pad: if with_delims {
                0.0
            } else {
                NULL_DELIMITER_SPACE
            },
        };
        Ok(())
    }

    /// `getTUV`.
    pub(super) fn fraction_shifts(display: bool, t: f64) -> [f64; 3] {
        let a = AXIS_HEIGHT;
        let gap = if display { 3.5 } else { 1.5 } * t;
        [
            gap,
            if display { NUM1 } else { NUM2 } - a - gap,
            if display { DENOM1 } else { DENOM2 } + a - gap,
        ]
    }

    /// The sizes of the numerator and of the denominator.
    pub(super) fn halves(&mut self, w: W) -> (BBox, BBox) {
        let (num, den) = (self.kid(w, 0), self.kid(w, 1));
        (self.outer_size(num), self.outer_size(den))
    }

    /// `getUVQ` of a fraction without a line.
    pub(super) fn atop_shifts(&mut self, w: W, display: bool) -> (f64, f64) {
        let (n, d) = self.halves(w);
        let (mut u, mut v) = if display {
            (NUM1, DENOM1)
        } else {
            (NUM3, DENOM2)
        };
        let p = if display { 7.0 } else { 3.0 } * RULE_THICKNESS;
        let q = u - n.d * n.scale - (d.h * d.scale - v);
        if q < p {
            u += (p - q) / 2.0;
            v += (p - q) / 2.0;
        }
        (u, v)
    }

    pub(super) fn bevel_data(&mut self, w: W) -> Bevel {
        let (n, d) = self.halves(w);
        let delta = if self.is_display(w) { 0.4 } else { 0.15 };
        let a = AXIS_HEIGHT;
        Bevel {
            height: js_max(n.scale * (n.h + n.d), d.scale * (d.h + d.d)) + 2.0 * delta,
            delta,
            u: (n.scale * (n.d - n.h)) / 2.0 + a + delta,
            v: (d.scale * (d.d - d.h)) / 2.0 + a - delta,
        }
    }

    pub(super) fn compute_fraction(&mut self, w: W, b: B, recompute: bool) {
        self.sizes[b].empty();
        let Extra::Frac { bevel, pad } = self.wraps[w].extra else {
            return;
        };
        let display = self.is_display(w);
        let mut width = None;
        if let Some(bevel) = bevel {
            let data = self.bevel_data(w);
            let (n, d) = self.halves(w);
            let mo = self.outer_size(bevel);
            let b = &mut self.sizes[b];
            b.combine(&n, 0.0, data.u);
            b.combine(&mo, b.w - data.delta / 2.0, 0.0);
            b.combine(&d, b.w - data.delta / 2.0, data.v);
        } else {
            let t = self.attr_length(w, "linethickness", 0.06);
            let mut inner = -2.0 * pad;
            if t == 0.0 {
                let (u, v) = self.atop_shifts(w, display);
                let (n, d) = self.halves(w);
                let b = &mut self.sizes[b];
                b.combine(&n, 0.0, u);
                b.combine(&d, 0.0, -v);
                b.w += 2.0 * pad;
            } else {
                let (n, d) = self.halves(w);
                let a = AXIS_HEIGHT;
                let [gap, u, v] = Self::fraction_shifts(display, t);
                let b = &mut self.sizes[b];
                b.combine(&n, 0.0, a + gap + js_max(n.d * n.rscale, u));
                b.combine(&d, 0.0, a - gap - js_max(d.h * d.rscale, v));
                b.w += 2.0 * pad + 0.2;
                inner -= 0.2;
            }
            width = Some(inner + self.sizes[b].w);
        }
        self.sizes[b].clean();
        self.set_percent(w, recompute, width, true);
    }

    // Roots.

    fn root_extra(&self, w: W) -> f64 {
        if self.flag(w, "displaystyle") {
            X_HEIGHT
        } else {
            RULE_THICKNESS
        }
    }

    pub(super) fn surd(&self, w: W) -> W {
        match self.wraps[w].extra {
            Extra::Root { surd, .. } => surd,
            _ => w,
        }
    }

    /// `getStretchedSurd`.
    pub(super) fn stretch_surd(&mut self, w: W) {
        let p = self.root_extra(w);
        let base = self.kid(w, 0);
        let b = self.outer_size(base);
        let size = b.h + b.d + RULE_THICKNESS + SURD_HEIGHT + p / 4.0;
        if let Extra::Root { surd, height } = &mut self.wraps[w].extra {
            *height = size;
            let surd = *surd;
            self.stretch(surd, &[size - b.d, b.d], true);
        }
    }

    /// The `q` of `getPQ`.
    pub(super) fn root_gap(&self, w: W, surd: &BBox) -> f64 {
        let Extra::Root { height, .. } = self.wraps[w].extra else {
            return 0.0;
        };
        let p = self.root_extra(w);
        if surd.h + surd.d > height {
            (surd.h + surd.d - (height - RULE_THICKNESS - SURD_HEIGHT - p / 2.0)) / 2.0
        } else {
            SURD_HEIGHT + p / 4.0
        }
    }

    /// `getRootDimens`: the place of the surd, and the height and place of the root.
    pub(super) fn root_place(&mut self, w: W, surd: &BBox, height: f64) -> [f64; 3] {
        if self.wraps[w].kind != Kind::Mroot {
            return [0.0; 3];
        }
        let assembled = self.is_assembled(self.surd(w));
        let root = self.kid(w, 1);
        let root = self.outer_size(root);
        let offset = if assembled { 0.5 } else { 0.6 } * surd.w;
        let width = js_max(root.w, offset / root.rscale);
        let dx = js_max(0.0, width - root.w);
        let h = surd.h + surd.d;
        let rise = if assembled { 1.9 } else { 0.55 * h } - (h - height);
        [
            width * root.rscale - offset,
            rise + js_max(0.0, root.d * root.rscale),
            dx,
        ]
    }

    pub(super) fn compute_root(&mut self, w: W, b: B, recompute: bool) {
        self.sizes[b].empty();
        let surd = self.bbox(self.surd(w));
        let surd = self.sizes[surd];
        let base = self.kid(w, 0);
        let base = BBox::of(&self.outer_size(base));
        let q = self.root_gap(w, &surd);
        let height = base.h + q + RULE_THICKNESS;
        let [x, rise, _] = self.root_place(w, &surd, height);
        self.sizes[b].h = height + SURD_HEIGHT;
        if self.wraps[w].kind == Kind::Mroot {
            let root = self.kid(w, 1);
            let root = self.outer_size(root);
            self.sizes[b].combine(&root, 0.0, rise);
        }
        let b = &mut self.sizes[b];
        b.combine(&surd, x, height - surd.h);
        b.combine(&base, x + surd.w, 0.0);
        b.clean();
        self.set_percent(w, recompute, None, true);
    }

    // Padded boxes.

    /// `getDimens`: the size of the content, what is added to it, and its place.
    pub(super) fn padding(&mut self, w: W) -> [f64; 9] {
        let inner = self.kid(w, 0);
        let b = self.outer_size(inner);
        let dimen = |name: &str, own: Option<f64>| {
            let text = self.attr(w, name);
            if text.is_empty() {
                return own.unwrap_or(0.0);
            }
            let named = ["width", "height", "depth"]
                .iter()
                .filter_map(|word| Some((text.find(word)?, word)))
                .min();
            let size = match named {
                Some((_, &"width")) => b.w,
                Some((_, &"height")) => b.h,
                Some(_) => b.d,
                None => own.unwrap_or(0.0),
            };
            let mut dimen = self.length(w, &text, size);
            if dimen.is_nan() {
                dimen = 0.0;
            }
            if own.is_some() {
                if text.starts_with(['-', '+']) {
                    dimen += size;
                }
                dimen = js_max(0.0, dimen);
            }
            dimen
        };
        let width = dimen("width", Some(b.w));
        let height = dimen("height", Some(b.h));
        let depth = dimen("depth", Some(b.d));
        let y = dimen("voffset", None);
        let x = dimen("lspace", None);
        let align = self.attr(w, "data-align");
        let dx = if align.is_empty() {
            0.0
        } else {
            Self::align_x(width, &b, &align)
        };
        [
            b.h,
            b.d,
            b.w,
            height - b.h,
            depth - b.d,
            width - b.w,
            x,
            y,
            dx,
        ]
    }

    fn pad(&mut self, w: W, b: B) {
        let [h, d, width, dh, dd, dw, ..] = self.padding(w);
        let b = &mut self.sizes[b];
        (b.w, b.h, b.d) = (width + dw, h + dh, d + dd);
    }

    pub(super) fn compute_padded(&mut self, w: W, b: B, recompute: bool) {
        self.pad(w, b);
        let inner = self.kid(w, 0);
        if self.outer_size(inner).w > self.sizes[b].w
            && (self.attr_is(w, "data-overflow", "linebreak")
                || self.attr_is(w, "data-overflow", "auto") && self.breaks_lines())
        {
            self.break_to_width(inner, self.sizes[b].w);
            self.pad(w, b);
        }
        let width = self.sizes[b].w;
        self.set_percent(w, recompute, Some(width), true);
    }

    /// Whether the whole formula is broken into lines.
    pub(super) fn breaks_lines(&self) -> bool {
        self.tree[self.root].attrs.is("overflow", "linebreak")
    }

    // Scripts.

    pub(super) fn scripts(&self, w: W) -> &Scripts {
        const NONE: &Scripts = &Scripts::NONE;
        match &self.wraps[w].extra {
            Extra::Scripts(data) => &data.0,
            _ => NONE,
        }
    }

    pub(super) fn prescripts(&self, w: W) -> Option<&Prescripts> {
        match &self.wraps[w].extra {
            Extra::Scripts(data) => data.1.as_ref(),
            _ => None,
        }
    }

    /// `scriptChild`.
    pub(super) fn script_child(&self, w: W) -> W {
        let at = match self.wraps[w].kind {
            Kind::Msubsup | Kind::Mmultiscripts | Kind::Munderover => 2,
            _ => 1,
        };
        self.wraps[w].children.get(at).copied().unwrap_or(w)
    }

    /// The size of `scriptChild`.
    fn script_size(&mut self, w: W) -> BBox {
        let script = self.script_child(w);
        if script == w {
            // Prescripts alone leave none.
            self.failed = true;
            return BBox::ZERO;
        }
        self.outer_size(script)
    }

    pub(super) fn make_scripts(&mut self, w: W) -> Result<(), Refused> {
        let kind = self.wraps[w].kind;
        let mut scripts = Scripts::NONE;
        // `getBaseCore`.
        let mut core = self.kid(w, 0);
        loop {
            let wrap = &self.wraps[core];
            if wrap.kind.is_limits() {
                let node = wrap.node;
                let accent = |name| self.tree[node].attrs.truthy(name);
                scripts.accent_over.get_or_insert(accent("accent"));
                scripts.accent_under.get_or_insert(accent("accentunder"));
            }
            let single = match wrap.kind {
                Kind::Mrow | Kind::Inferred | Kind::TexAtom | Kind::Mstyle | Kind::Mphantom => true,
                Kind::Mpadded => !self.tree.prop_true(wrap.node, "vbox"),
                _ => false,
            } && wrap.children.len() == 1;
            let accent = wrap.kind.is_limits() && self.scripts(core).math_accent;
            if !single && !accent {
                break;
            }
            core = self.kid(core, 0);
        }
        scripts.core = core;
        // `getBaseScale`.
        scripts.scale = 1.0;
        let mut at = Some(core);
        while let Some(child) = at.filter(|&child| child != w) {
            scripts.scale *= self.outer_size(child).rscale;
            at = self.wraps[child].parent;
        }
        scripts.ic = self.outer_size(core).ic * scripts.scale;
        // `isCharBase`.
        scripts.is_char = match self.wraps[core].kind {
            Kind::Mo => self.mo_size(core).is_none(),
            Kind::Mi | Kind::Mn => true,
            _ => false,
        } && self.size(core).rscale == 1.0
            && self.text_of(core).chars().count() == 1;
        let script = self.script_child(w);
        let has_script = script != w;
        if has_script && scripts.is_char {
            let mo = self.core_mo(script);
            let mo = self.wraps[mo].node;
            scripts.math_accent = self.tree.prop(mo, "mathaccent").is_some();
        }
        let is_line = |script: W| {
            let mo = self.core_mo(script);
            self.wraps[mo].kind.is_token() && self.text_of(mo) == "\u{2015}"
        };
        match kind {
            Kind::Mover => scripts.line_above = is_line(script),
            Kind::Munder => scripts.line_below = is_line(script),
            Kind::Munderover => {
                scripts.line_above = is_line(script);
                scripts.line_below = is_line(self.kid(w, 1));
            }
            _ => {}
        }
        let uses_ic = matches!(kind, Kind::Msup | Kind::Mover);
        scripts.remove_ic =
            !scripts.line_above && !scripts.line_below && (!uses_ic || scripts.math_accent);
        self.wraps[w].extra = Extra::Scripts(Box::new((scripts, None)));
        if kind.is_limits() {
            self.stretch_across(w);
        }
        if kind == Kind::Mmultiscripts {
            let data = self.script_data(w)?;
            if let Extra::Scripts(both) = &mut self.wraps[w].extra {
                both.1 = Some(data);
            }
        }
        Ok(())
    }

    /// `stretchChildren` of what has limits.
    fn stretch_across(&mut self, w: W) {
        let children = self.wraps[w].children.clone();
        let stretchy: Vec<W> = children
            .iter()
            .copied()
            .filter(|&child| self.can_stretch(child, H))
            .collect();
        if stretchy.is_empty() || children.len() < 2 {
            return;
        }
        let all = stretchy.len() > 1 && stretchy.len() == children.len();
        let mut width = 0.0;
        for &child in &children {
            let fixed = self.wraps[child].stretch.dir().is_none();
            if all || fixed {
                let b = if fixed {
                    self.outer(child)
                } else {
                    self.outer_unsaved(child)
                };
                let b = self.sizes[b];
                if b.w * b.rscale > width {
                    width = b.w * b.rscale;
                }
            }
        }
        for child in stretchy {
            let mo = self.core_mo(child);
            if self.mo_size(mo).is_none() {
                self.stretch(mo, &[width / self.core_rscale(child)], false);
            }
        }
    }

    /// `getAdjustedIc`.
    pub(super) fn adjusted_ic(&self, w: W) -> f64 {
        let ic = self.scripts(w).ic;
        if some(ic) {
            1.05 * ic + 0.05
        } else {
            0.0
        }
    }

    /// The size of the last line of a box.
    pub(super) fn last_line(&mut self, w: W) -> BBox {
        let n = self.break_count(w);
        let line = self.line(w, n);
        self.lines[line].b
    }

    /// `getBaseWidth`.
    pub(super) fn base_width(&mut self, w: W) -> f64 {
        let base = self.kid(w, 0);
        let b = self.last_line(base);
        let scripts = self.scripts(w);
        let ic = if scripts.remove_ic { scripts.ic } else { 0.0 };
        b.w * b.rscale - ic + EXTRA_IC
    }

    /// `getOffset`.
    pub(super) fn script_offset(&mut self, w: W) -> (f64, f64) {
        let x = self.adjusted_ic(w);
        let scripts = self.scripts(w);
        match self.wraps[w].kind {
            Kind::Msup | Kind::Mover => {
                let ic = if scripts.remove_ic { 0.0 } else { scripts.ic };
                (x - ic, self.sup_shift(w))
            }
            _ => {
                let x = if scripts.is_char { 0.0 } else { x };
                (x, -self.sub_shift(w))
            }
        }
    }

    /// `baseCharZero`.
    fn unless_char(&self, w: W, n: f64) -> f64 {
        let scripts = self.scripts(w);
        let core = scripts.core;
        let sized =
            self.wraps[core].kind == Kind::Mo && self.mo_size(core).is_some_and(|size| size != 0);
        if scripts.is_char && !self.flag(core, "largeop") && !sized && scripts.scale == 1.0 {
            0.0
        } else {
            n
        }
    }

    /// `getV`.
    fn sub_shift(&mut self, w: W) -> f64 {
        let Scripts { core, scale, .. } = *self.scripts(w);
        let b = self.last_line(core);
        let s = self.script_size(w);
        let shift = self.attr_length(w, "subscriptshift", SUB1);
        max_of([
            self.unless_char(w, b.d * scale + SUB_DROP * s.rscale),
            shift,
            s.h * s.rscale - (4.0 / 5.0) * X_HEIGHT,
        ])
    }

    /// `getU`.
    fn sup_shift(&mut self, w: W) -> f64 {
        let Scripts { core, scale, .. } = *self.scripts(w);
        let b = self.last_line(core);
        let s = self.script_size(w);
        let p = if self.tree.prop_true(self.wraps[w].node, "texprimestyle") {
            SUP3
        } else if self.flag(w, "displaystyle") {
            SUP1
        } else {
            SUP2
        };
        let shift = self.attr_length(w, "superscriptshift", p);
        max_of([
            self.unless_char(w, b.h * scale - SUP_DROP * s.rscale),
            shift,
            s.d * s.rscale + (1.0 / 4.0) * X_HEIGHT,
        ])
    }

    /// `getUVQ`.
    fn both_shifts(&mut self, w: W, sub: &BBox, sup: &BBox) -> [f64; 2] {
        let Scripts { core, scale, .. } = *self.scripts(w);
        let b = self.last_line(core);
        if let Some(uv) = self.scripts(w).uv {
            return uv;
        }
        let t = 3.0 * RULE_THICKNESS;
        let shift = self.attr_length(w, "subscriptshift", SUB2);
        let drop = self.unless_char(w, b.d * scale + SUB_DROP * sub.rscale);
        let sup_d = sup.d * sup.rscale;
        let sub_h = sub.h * sub.rscale;
        let mut u = self.sup_shift(w);
        let mut v = js_max(drop, shift);
        let q = u - sup_d - (sub_h - v);
        if q < t {
            v += t - q;
            let p = (4.0 / 5.0) * X_HEIGHT - (u - sup_d);
            if p > 0.0 {
                u += p;
                v -= p;
            }
        }
        u = js_max(self.attr_length(w, "superscriptshift", u), u);
        v = js_max(self.attr_length(w, "subscriptshift", v), v);
        self.keep_shifts(w, [u, -v])
    }

    fn keep_shifts(&mut self, w: W, uv: [f64; 2]) -> [f64; 2] {
        if let Extra::Scripts(both) = &mut self.wraps[w].extra {
            both.0.uv = Some(uv);
        }
        uv
    }

    /// `getUVQ` of the scripts of one side.
    pub(super) fn script_shifts(&mut self, w: W) -> [f64; 2] {
        let (sub, sup) = (self.kid(w, 1), self.kid(w, 2));
        let (sub, sup) = (self.outer_size(sub), self.outer_size(sup));
        self.both_shifts(w, &sub, &sup)
    }

    /// `getCombinedUV`.
    pub(super) fn combined_shifts(&mut self, w: W) -> [f64; 2] {
        let Some(data) = self.prescripts(w) else {
            return [0.0; 2];
        };
        let combine = |pre: &BBox, post: &BBox| {
            let mut b = BBox::of(pre);
            b.combine(post, 0.0, 0.0);
            b
        };
        let sub = combine(&data.sub, &data.psub);
        let sup = combine(&data.sup, &data.psup);
        if let Some(uv) = self.scripts(w).uv {
            return uv;
        }
        let uv = if sub.w == 0.0 {
            [self.sup_shift(w), 0.0]
        } else if sup.w == 0.0 {
            [-self.sub_shift(w), 0.0]
        } else {
            self.both_shifts(w, &sub, &sup)
        };
        self.keep_shifts(w, uv)
    }

    /// `appendScripts`.
    fn append_scripts(&mut self, w: W, b: &mut BBox) {
        match self.wraps[w].kind {
            Kind::Mmultiscripts => {
                b.empty();
                let [u, v] = self.combined_shifts(w);
                self.add_prescripts(w, b, u, v);
                if let Some(base) = self.prescripts(w).map(|data| data.base) {
                    b.append(&self.sizes[base]);
                }
                self.add_postscripts(w, b, u, v);
                b.clean();
            }
            Kind::Msubsup | Kind::Munderover => {
                let (sub, sup) = (self.kid(w, 1), self.kid(w, 2));
                let (sub, sup) = (self.outer_size(sub), self.outer_size(sup));
                let width = self.base_width(w);
                let x = self.adjusted_ic(w);
                let [u, v] = self.script_shifts(w);
                let base = self.kid(w, 0);
                let y = b.d - self.last_line(base).d;
                let sub_x = if self.scripts(w).is_char { 0.0 } else { x };
                b.combine(&sub, width + sub_x, v - y);
                b.combine(&sup, width + x, u - y);
                b.w += SCRIPT_SPACE;
            }
            _ => {
                let width = self.base_width(w);
                let (x, y) = self.script_offset(w);
                let script = self.script_size(w);
                b.combine(&script, width + x, y);
                b.w += SCRIPT_SPACE;
            }
        }
    }

    fn add_prescripts(&self, w: W, b: &mut BBox, u: f64, v: f64) {
        if let Some(data) = self.prescripts(w).filter(|data| data.prescripts > 0) {
            b.combine(&data.psup, SCRIPT_SPACE, u);
            b.combine(&data.psub, SCRIPT_SPACE, v);
        }
    }

    fn add_postscripts(&self, w: W, b: &mut BBox, u: f64, v: f64) {
        if let Some(data) = self.prescripts(w).filter(|data| data.scripts > 0) {
            let x = b.w;
            b.combine(&data.sup, x, u);
            b.combine(&data.sub, x, v);
            b.w += SCRIPT_SPACE;
        }
    }

    /// `getScriptData`.
    fn script_data(&mut self, w: W) -> Result<Prescripts, Refused> {
        // The base, what is under and over it after it, then before it.
        let mut lists: [Vec<B>; 5] = Default::default();
        let mut at = 0;
        for child in self.wraps[w].children.clone() {
            if self.wraps[child].kind == Kind::Mprescripts {
                at = 3;
                continue;
            }
            lists[at].push(self.outer(child));
            at = [1, 2, 1, 4, 3][at];
        }
        let [base, sub, sup, psub, psup] = &mut lists;
        let base = *base.first().ok_or(Refused)?;
        let first_prescript = sub.len() + sup.len() + 2;
        let mut sizes = [BBox::EMPTY; 4];
        for (i, (one, two)) in [(&*sub, sup), (&*psub, psup)].into_iter().enumerate() {
            if one.len() > two.len() {
                two.push(self.push_size(BBox::EMPTY));
            }
            for (&one, &two) in one.iter().zip(two.iter()) {
                let (one, two) = (self.sizes[one], self.sizes[two]);
                let width = js_max(one.w * one.rscale, two.w * two.rscale);
                for (j, b) in [one, two].iter().enumerate() {
                    let to = &mut sizes[2 * i + j];
                    to.w += width;
                    to.grow(b.h * b.rscale, b.d * b.rscale);
                }
            }
        }
        let [sub_size, sup_size, psub_size, psup_size] = sizes;
        Ok(Prescripts {
            base,
            sub: sub_size,
            sup: sup_size,
            psub: psub_size,
            psup: psup_size,
            scripts: sub.len(),
            prescripts: psub.len(),
            first_prescript,
        })
    }

    pub(super) fn scripts_line(&mut self, w: W, i: usize) -> L {
        let n = self.break_count(w);
        let base = self.kid(w, 0);
        let line = self.line(base, i);
        let line = self.push_line(self.lines[line].clone());
        if i < n {
            if i == 0 {
                self.add_left_border(w, line);
            }
            self.add_middle_borders(w, line);
        } else {
            let mut b = self.lines[line].b;
            self.append_scripts(w, &mut b);
            self.lines[line].b = b;
            self.add_middle_borders(w, line);
            self.add_right_border(w, line);
        }
        line
    }

    pub(super) fn multiscripts_line(&mut self, w: W, i: usize) -> L {
        let base = self.kid(w, 0);
        let n = self.break_count(base);
        let line = self.line(base, i);
        let mut line = self.push_line(self.lines[line].clone());
        let [u, v] = self.combined_shifts(w);
        if i == 0 {
            let mut b = BBox::ZERO;
            self.add_prescripts(w, &mut b, u, v);
            let whole = self.push_line(Line::from(b, LEADING));
            self.append_line(whole, line);
            line = whole;
            self.add_left_border(w, line);
            self.lines[line].b.l = self.size(w).l;
        } else if i == n {
            let mut b = self.lines[line].b;
            self.add_postscripts(w, &mut b, u, v);
            self.lines[line].b = b;
            self.add_right_border(w, line);
            self.lines[line].b.r = self.size(w).r;
        }
        self.add_middle_borders(w, line);
        line
    }

    // Limits.

    /// `hasMovableLimits`.
    pub(super) fn moves_limits(&self, w: W) -> bool {
        let mo = self.core_mo(self.kid(w, 0));
        !self.flag(w, "displaystyle") && self.flag(mo, "movablelimits")
    }

    /// The height of what is above, from `getOverKU`.
    fn over_shift(&self, w: W, base: &BBox, over: &BBox) -> f64 {
        let d = over.d * over.rscale;
        let t = RULE_THICKNESS * SEPARATION_FACTOR;
        let scripts = self.scripts(w);
        let delta = if scripts.accent_over == Some(true) {
            t
        } else {
            0.0
        };
        let k = if !self.flag(w, "accent") {
            js_max(BIG_OP_SPACING1, BIG_OP_SPACING3 - js_max(0.0, d))
        } else if scripts.line_above {
            3.0 * RULE_THICKNESS
        } else {
            t
        } - delta;
        base.h * base.rscale + k + d
    }

    /// The height of what is below, from `getUnderKV`.
    fn under_shift(&self, w: W, base: &BBox, under: &BBox) -> f64 {
        let h = under.h * under.rscale;
        let t = RULE_THICKNESS * SEPARATION_FACTOR;
        let scripts = self.scripts(w);
        let delta = if scripts.accent_under == Some(true) {
            t
        } else {
            0.0
        };
        let k = if !self.flag(w, "accentunder") {
            js_max(BIG_OP_SPACING2, BIG_OP_SPACING4 - h)
        } else if scripts.line_below {
            3.0 * RULE_THICKNESS
        } else {
            t
        } - delta;
        -(base.d * base.rscale + k + h)
    }

    /// `getDelta`.
    fn skew(&mut self, w: W, script: W, over: bool) -> f64 {
        let Scripts { core, scale, .. } = *self.scripts(w);
        let b = self.outer_size(core);
        let mut skew = 0.0;
        if self.flag(w, "accent") {
            let own = self.outer_size(script).sk;
            if over {
                skew = b.sk - own;
            }
        }
        (skew + SKEW_IC_FACTOR * b.ic) * scale
    }

    /// `getDeltaW`.
    fn align_limits(&self, w: W, boxes: &[BBox], delta: [f64; 3]) -> [f64; 3] {
        let align = self.attr(w, "align");
        let scripts = self.scripts(w);
        let mut widths = [0.0; 3];
        for (width, b) in widths.iter_mut().zip(boxes) {
            *width = b.w * b.rscale;
        }
        if scripts.remove_ic && !self.flag(scripts.core, "largeop") {
            widths[0] -= scripts.ic;
        }
        let widths = &widths[..boxes.len()];
        let full = max_of(widths.iter().copied());
        let mut places = [0.0; 3];
        let mut m = 0.0;
        for (i, width) in widths.iter().enumerate() {
            places[i] = match &*align {
                "center" => (full - width) / 2.0,
                "right" => full - width,
                _ => 0.0,
            } + delta[i];
            if places[i] < m {
                m = -places[i];
            }
        }
        for (place, b) in places.iter_mut().zip(boxes) {
            if some(m) {
                *place += m;
            }
            // The skew of the scripts, at the scale of the base.
            if !std::ptr::eq(b, &boxes[0]) {
                *place += b.dx * boxes[0].rscale;
            }
        }
        places
    }

    /// The places of the base, of what is below and of what is above it.
    pub(super) fn limit_places(&mut self, w: W, b: BBox) -> [(f64, f64); 3] {
        let kind = self.wraps[w].kind;
        let under = (kind != Kind::Mover).then(|| self.kid(w, 1));
        let over = (kind != Kind::Munder).then(|| self.script_child(w));
        let mut boxes = vec![b];
        let mut delta = [0.0; 3];
        let (mut u, mut v) = (0.0, 0.0);
        if let Some(under) = under {
            let size = self.outer_size(under);
            v = self.under_shift(w, &b, &size);
            if !self.scripts(w).line_below {
                delta[boxes.len()] = -self.skew(w, under, false);
            }
            boxes.push(size);
        }
        if let Some(over) = over {
            let size = self.outer_size(over);
            u = self.over_shift(w, &b, &size);
            if !self.scripts(w).line_above {
                delta[boxes.len()] = self.skew(w, over, true);
            }
            boxes.push(size);
        }
        let x = self.align_limits(w, &boxes, delta);
        [(x[0], 0.0), (x[1], v), (x[boxes.len() - 1], u)]
    }

    pub(super) fn compute_scripts(&mut self, w: W, b: B, recompute: bool) {
        self.sizes[b].empty();
        let kind = self.wraps[w].kind;
        let base = self.kid(w, 0);
        if !kind.is_limits() || self.moves_limits(w) {
            let mut size = self.sizes[b];
            size.append(&self.outer_size(base));
            self.append_scripts(w, &mut size);
            size.clean();
            self.sizes[b] = size;
            let recompute = recompute && !matches!(kind, Kind::Mover | Kind::Munderover);
            self.set_percent(w, recompute, None, true);
            return;
        }
        let outer = self.outer(base);
        if kind != Kind::Munder && self.flag(w, "accent") {
            let least = X_HEIGHT * self.scripts(w).scale;
            // The base keeps that height, unless it has a border.
            self.sizes[outer].h = js_max(self.sizes[outer].h, least);
        }
        let base = self.sizes[outer];
        let places = self.limit_places(w, base);
        let mut size = self.sizes[b];
        size.combine(&base, places[0].0, places[0].1);
        if kind != Kind::Munder {
            let over = self.script_child(w);
            let over = self.outer_size(over);
            size.combine(&over, places[2].0, places[2].1);
            size.h += BIG_OP_SPACING5;
        }
        if kind != Kind::Mover {
            let under = self.kid(w, 1);
            let under = self.outer_size(under);
            size.combine(&under, places[1].0, places[1].1);
            size.d += BIG_OP_SPACING5;
        }
        size.clean();
        self.sizes[b] = size;
        if kind == Kind::Munder {
            self.set_percent(w, recompute, None, true);
        }
    }
}
