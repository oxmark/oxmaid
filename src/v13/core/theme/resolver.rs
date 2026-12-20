//! The theme resolver: `Resolver` of `packages/core/src/theme/theme.ts`, with
//! `palette-source.ts`. Every variable of one spec is resolved under one set of overrides, to
//! the fallback CSS the root writes (`var(--mermaid-x, <css>)`) and the literal value.

use crate::grid::hash::{HashMap, HashSet};
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use super::color::{
    adjust_channels, composite, contrast_ratio, format_color, hsl_to_rgb, invert_color, khroma_rgb,
    luminance, mix_colors, parse_color, rgb_to_hsl, shift_hsl, Hsl, Rgba,
};
use super::contrast::{contrast_css, Piece, Plan};
use super::dsl::{parse_rule, Expr, Fn};
use super::generated::{
    variable, BASE_PLOT, BASE_SCALES_DARK, BASE_SCALES_LIGHT, BASE_SERIES, DARK_RULES, LIGHT_RULES,
    PALETTE_VARIABLES, VARIABLES,
};
use super::spec::{lookup, DiagramTable, Family, Kind, ThemeSpec, VarDef};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::style::{check_color, check_css_color, js_trim, split_top_level};
use crate::v13::core::svg::{js_number, num};

/// Whether a colour came from the author (`Resolved.authored`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Authored {
    No,
    Yes,
    /// The original CSS colour, which needs a browser to compute.
    Css(String),
}

impl Authored {
    fn truthy(&self) -> bool {
        match self {
            Authored::No => false,
            Authored::Yes => true,
            Authored::Css(s) => !s.is_empty(),
        }
    }
}

/// One resolved variable.
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    /// The fallback inside `var(--mermaid-x, …)`.
    pub css: String,
    /// The value in literal mode.
    pub lit: String,
    pub rgba: Option<Rgba>,
    pub hsl: Option<Hsl>,
    pub authored: Authored,
    /// Variables `css` references.
    pub deps: Vec<&'static str>,
    pub contrast: Option<Rc<Plan>>,
}

impl Resolved {
    fn plain(css: String, lit: String, rgba: Option<Rgba>) -> Self {
        Self {
            css,
            lit,
            rgba,
            hsl: None,
            authored: Authored::No,
            deps: Vec::new(),
            contrast: None,
        }
    }
}

fn rgb_channels(a: &Resolved) -> Option<Rgba> {
    match (a.hsl, a.rgba) {
        (Some(_), Some(c)) => Some(khroma_rgb(c)),
        (_, c) => c,
    }
}

fn derived(source: &Resolved, css: String, rgba: Option<Rgba>, hsl: Option<Hsl>) -> Resolved {
    Resolved {
        css,
        lit: rgba.map_or_else(|| source.lit.clone(), format_color),
        rgba,
        hsl,
        authored: source.authored.clone(),
        deps: source.deps.clone(),
        contrast: None,
    }
}

fn as_literal(mut v: Resolved) -> Resolved {
    v.css = v.lit.clone();
    v.deps.clear();
    v.contrast = None;
    v
}

fn authored_by(a: &Resolved, b: &Resolved) -> Authored {
    if let Authored::Css(_) = b.authored {
        return b.authored.clone();
    }
    if a.authored.truthy() {
        a.authored.clone()
    } else {
        b.authored.clone()
    }
}

fn contrast_source(on: &Resolved, a: &Resolved, b: &Resolved, pick: &Resolved) -> Authored {
    let c = authored_by(a, b);
    if let Authored::Css(_) = c {
        return c;
    }
    authored_by(pick, on)
}

/// `RE_SIZE`: `^(\d{1,6}(?:\.\d{1,6})?)(?:px)?$`: the number's text.
pub(crate) fn re_size(v: &str) -> Option<&str> {
    let n = v.strip_suffix("px").unwrap_or(v);
    decimal_6(n).then_some(n)
}

/// `\d{1,6}(?:\.\d{1,6})?` exactly.
fn decimal_6(n: &str) -> bool {
    let (int, frac) = match n.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (n, None),
    };
    (1..=6).contains(&int.len())
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| (1..=6).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()))
}

/// `RE_PADDING`: `^(?:(\d{1,6}(?:\.\d{1,6})?)\s*\*\s*)?padding$`: `Some(factor)`.
pub(crate) fn re_padding(v: &str) -> Option<Option<&str>> {
    let head = v.strip_suffix("padding")?;
    if head.is_empty() {
        return Some(None);
    }
    let head = head.trim_end_matches(crate::v13::core::svg::style::is_js_space);
    let head = head.strip_suffix('*')?;
    let n = head.trim_end_matches(crate::v13::core::svg::style::is_js_space);
    decimal_6(n).then_some(Some(n))
}

/// `RE_PERCENT`: `^(\d{1,3}(?:\.\d{1,6})?)%$`.
fn re_percent(v: &str) -> Option<&str> {
    let n = v.strip_suffix('%')?;
    let (int, frac) = match n.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (n, None),
    };
    let ok = (1..=3).contains(&int.len())
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| (1..=6).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()));
    ok.then_some(n)
}

fn check_opacity(v: &str) -> Option<String> {
    if let Some(p) = re_percent(v) {
        let n: f64 = p.parse().ok()?;
        return (n <= 100.0)
            .then(|| js_number(crate::v13::core::svg::escape::js_round(n * 1e4) / 1e6));
    }
    let n = re_size(v)?;
    (v == n && n.parse::<f64>().ok()? <= 1.0).then(|| v.to_string())
}

/// `checkValue`: an author's value of a variable of `kind`, checked.
pub(crate) fn check_value(kind: Kind, raw: &Value) -> Option<String> {
    let s: Cow<'_, str> = match raw {
        Value::Bool(b) => {
            return (kind == Kind::Flag).then(|| b.to_string());
        }
        Value::Num(n) => {
            if matches!(
                kind,
                Kind::Length | Kind::Padding | Kind::Weight | Kind::Opacity
            ) {
                return check_value(kind, &Value::Str(js_number(*n)));
            }
            return None;
        }
        Value::Str(s) => Cow::Borrowed(s.as_str()),
        _ => return None,
    };
    let v = js_trim(&s);
    match kind {
        Kind::Color => check_css_color(v).map(str::to_string),
        Kind::Length => re_size(v).map(|_| v.to_string()),
        Kind::Padding => (re_size(v).is_some() || re_padding(v).is_some()).then(|| v.to_string()),
        Kind::Weight => {
            let l = v.to_lowercase();
            matches!(
                l.as_str(),
                "normal"
                    | "bold"
                    | "100"
                    | "200"
                    | "300"
                    | "400"
                    | "500"
                    | "600"
                    | "700"
                    | "800"
                    | "900"
            )
            .then_some(l)
        }
        Kind::Font => crate::v13::core::svg::style::check_font_family(v),
        Kind::Filter => crate::v13::core::svg::style::check_filter(v),
        Kind::Flag => {
            let l = v.to_lowercase();
            (l == "true" || l == "false").then_some(l)
        }
        Kind::Opacity => check_opacity(v),
        Kind::Palette => None,
    }
}

/// `PALETTE_SLOT`: a shared palette's name and a slot number (`0|[1-9]\d?`).
pub(crate) fn palette_slot(name: &str) -> Option<(&'static str, usize)> {
    PALETTE_VARIABLES.iter().find_map(|&p| {
        let rest = name.strip_prefix(p)?;
        slot_number(rest).map(|n| (p, n))
    })
}

fn slot_number(rest: &str) -> Option<usize> {
    let b = rest.as_bytes();
    let ok = match b.len() {
        1 => b[0].is_ascii_digit(),
        2 => (b'1'..=b'9').contains(&b[0]) && b[1].is_ascii_digit(),
        _ => false,
    };
    ok.then(|| rest.parse().ok()).flatten()
}

/// The palettes of one render (`PaletteSource`).
#[derive(Debug, Default)]
pub(crate) struct Palettes {
    /// The theme's entries: colours or rules.
    pub spec: Vec<(&'static str, Vec<Cow<'static, str>>)>,
    /// The author's whole lists, checked.
    pub user: Vec<(String, Vec<String>)>,
    /// The author's numbered entries, checked.
    pub slots: Vec<(String, String)>,
}

impl Palettes {
    fn spec_list(&self, p: &str) -> Option<&[Cow<'static, str>]> {
        self.spec
            .iter()
            .rev()
            .find(|(n, _)| *n == p)
            .map(|(_, l)| l.as_slice())
    }

    fn user_list(&self, p: &str) -> Option<&[String]> {
        self.user
            .iter()
            .find(|(n, _)| n == p)
            .map(|(_, l)| l.as_slice())
    }

    fn slot(&self, key: &str) -> Option<&str> {
        self.slots
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

const SCALE_PALETTES: [&str; 6] = [
    "cScale",
    "cScaleInv",
    "cScaleLabel",
    "git",
    "gitInv",
    "gitBranchLabel",
];

/// `checkPalette`: an author's palette, an array or a comma-separated string.
fn check_palette(raw: &Value) -> Option<Vec<String>> {
    let items: Vec<Value> = match raw {
        Value::Arr(a) => a.clone(),
        Value::Str(s) => split_top_level(s, true)?
            .into_iter()
            .map(Value::Str)
            .collect(),
        _ => return None,
    };
    if items.len() > 64 {
        return None;
    }
    items
        .iter()
        .map(|i| match i {
            Value::Str(s) => check_css_color(s).map(str::to_string),
            _ => None,
        })
        .collect()
}

/// `paletteSource`.
pub(crate) fn palette_source(
    spec: &'static ThemeSpec,
    vars: Option<&Map>,
    author_dark: bool,
    table_palettes: &[&'static str],
) -> Palettes {
    let mut lists: Vec<(&'static str, Vec<Cow<'static, str>>)> = Vec::new();
    let add = |lists: &mut Vec<(&'static str, Vec<Cow<'static, str>>)>,
               name: &'static str,
               l: Vec<Cow<'static, str>>| {
        if let Some(slot) = lists.iter_mut().find(|(n, _)| *n == name) {
            slot.1 = l;
        } else {
            lists.push((name, l));
        }
    };
    let stat = |l: &'static [&'static str]| l.iter().map(|s| Cow::Borrowed(*s)).collect();
    add(&mut lists, "plotColorArray", stat(BASE_PLOT));
    for (n, l) in spec.palettes {
        add(&mut lists, n, stat(l));
    }
    if author_dark {
        for (n, l) in spec.dark_mode_palettes {
            add(&mut lists, n, stat(l));
        }
    }
    // `withBaseScales`.
    if !SCALE_PALETTES
        .iter()
        .all(|p| lists.iter().any(|(n, _)| n == p))
    {
        let mut base: Vec<(&'static str, Vec<Cow<'static, str>>)> = Vec::new();
        let scales = if author_dark {
            BASE_SCALES_DARK
        } else {
            BASE_SCALES_LIGHT
        };
        for (n, l) in scales {
            add(&mut base, n, stat(l));
        }
        for (p, inv) in [("cScale", "cScaleInv"), ("git", "gitInv")] {
            if let Some((_, l)) = lists.iter().find(|(n, _)| *n == p) {
                let inverted = (0..l.len())
                    .map(|i| Cow::Owned(format!("invert({p}{i})")))
                    .collect();
                add(&mut base, inv, inverted);
            }
        }
        for (n, l) in lists {
            add(&mut base, n, l);
        }
        lists = base;
    }
    let mut out = Palettes {
        spec: lists,
        ..Palettes::default()
    };
    let Some(vars) = vars else {
        return out;
    };
    for name in PALETTE_VARIABLES.iter().chain(table_palettes) {
        let Some(raw) = vars.get(name) else { continue };
        if raw.is_null() {
            continue;
        }
        let Some(checked) = check_palette(raw) else {
            continue;
        };
        if !checked.is_empty() || (*name != "plotColorArray" && !table_palettes.contains(name)) {
            out.user.push((name.to_string(), checked));
        }
    }
    for (key, raw) in vars.iter() {
        let Some((p, n)) = numbered(key) else {
            continue;
        };
        let limit = if p.starts_with('g') { 8 } else { 12 };
        if n >= limit || raw.is_null() || matches!(raw, Value::Str(s) if s.is_empty()) {
            continue;
        }
        let Value::Str(s) = raw else { continue };
        let Some(c) = check_css_color(s) else {
            continue;
        };
        let len = out
            .user_list(p)
            .map(<[String]>::len)
            .or_else(|| out.spec_list(p).map(<[Cow<'static, str>]>::len))
            .unwrap_or(0);
        if n < len {
            out.slots.push((key.to_string(), c.to_string()));
        }
    }
    out
}

/// `RE_SLOT` of `palette-source.ts`: `^(cScale(?:Inv|Label)?|git(?:Inv|BranchLabel)?)(0|[1-9]\d?)$`.
fn numbered(key: &str) -> Option<(&'static str, usize)> {
    [
        "cScaleInv",
        "cScaleLabel",
        "cScale",
        "gitInv",
        "gitBranchLabel",
        "git",
    ]
    .into_iter()
    .find_map(|p| key.strip_prefix(p).and_then(slot_number).map(|n| (p, n)))
}

/// The variables a render's theme knows: core's and the diagram table's own.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Defs {
    pub table: Option<&'static DiagramTable>,
}

impl Defs {
    pub(crate) fn get(&self, name: &str) -> Option<&'static VarDef> {
        if let Some(i) = variable(name) {
            return Some(&VARIABLES[i]);
        }
        self.table?.vars.iter().find(|v| v.name == name)
    }
}

/// The rule layers, highest first: the diagram's family rules, the theme's rules, the diagram's
/// dark rules (under a dark theme), its light rules, and core's light or dark rules.
#[derive(Debug)]
struct Rules {
    family: Vec<(&'static str, &'static str)>,
    spec: &'static [(&'static str, &'static str)],
    table_dark: &'static [(&'static str, &'static str)],
    table_light: &'static [(&'static str, &'static str)],
    core: &'static [(&'static str, &'static str)],
}

impl Rules {
    fn get(&self, name: &str) -> Option<&'static str> {
        self.family
            .iter()
            .rev()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| *v)
            .or_else(|| lookup(self.spec, name))
            .or_else(|| lookup(self.table_dark, name))
            .or_else(|| lookup(self.table_light, name))
            .or_else(|| lookup(self.core, name))
    }
}

/// `familyEntries`: the family entries that apply under `spec`, rules and literals.
#[allow(clippy::type_complexity)]
fn family_entries(
    table: Option<&'static DiagramTable>,
    spec: &'static ThemeSpec,
) -> (
    Vec<(&'static str, &'static str)>,
    Vec<(&'static str, &'static str)>,
) {
    let mut chain: Vec<&'static super::spec::FamilyEntries> = Vec::new();
    let mut f: Option<Family> = Some(spec.family);
    while let (Some(fam), Some(t)) = (f, table) {
        let Some((_, e)) = t.families.iter().find(|(x, _)| *x == fam) else {
            break;
        };
        if chain.iter().any(|c| std::ptr::eq(*c, e)) {
            break;
        }
        chain.insert(0, e);
        f = e.fallback;
    }
    let mut rules = Vec::new();
    let mut lits = Vec::new();
    for e in chain {
        for x in [Some(&e.own), if spec.dark { e.dark.as_ref() } else { None }]
            .into_iter()
            .flatten()
        {
            rules.extend_from_slice(x.rules);
            lits.extend_from_slice(x.values);
            lits.extend_from_slice(x.tokens);
        }
    }
    (rules, lits)
}

/// A palette entry: the palette and the index.
type Slot = (&'static str, usize);

/// Resolves every variable of one spec under one set of overrides.
#[derive(Debug)]
pub(crate) struct Resolver {
    spec: &'static ThemeSpec,
    rules: Rules,
    /// The family values and tokens, which beat every rule (last wins).
    lits: Vec<(&'static str, &'static str)>,
    /// Names the theme's own rules and the family rules write, for `inline(v, b)`.
    written_rules: HashSet<&'static str>,
    overrides: Vec<(String, String)>,
    pub(crate) defs: Defs,
    palettes: Palettes,
    memo: RefCell<HashMap<String, Rc<Resolved>>>,
    active: RefCell<HashSet<String>>,
    slots: RefCell<HashMap<Slot, Option<Rc<Resolved>>>>,
}

const WHITE: Rgba = [255.0, 255.0, 255.0, 1.0];
const AA: f64 = 4.5;

impl Resolver {
    pub(crate) fn new(
        spec: &'static ThemeSpec,
        dark: bool,
        table: Option<&'static DiagramTable>,
        overrides: Vec<(String, String)>,
        palettes: Palettes,
    ) -> Self {
        let (family, lits) = family_entries(table, spec);
        let mut written_rules: HashSet<&'static str> = spec.rules.iter().map(|(k, _)| *k).collect();
        written_rules.extend(family.iter().map(|(k, _)| *k));
        Self {
            spec,
            rules: Rules {
                family,
                spec: spec.rules,
                table_dark: if dark {
                    table.map_or(&[][..], |t| t.dark)
                } else {
                    &[]
                },
                table_light: table.map_or(&[][..], |t| t.light),
                core: if dark { DARK_RULES } else { LIGHT_RULES },
            },
            lits,
            written_rules,
            overrides,
            defs: Defs { table },
            palettes,
            memo: RefCell::default(),
            active: RefCell::default(),
            slots: RefCell::default(),
        }
    }

    fn override_of(&self, name: &str) -> Option<&str> {
        self.overrides
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn kind(&self, name: &str) -> Option<Kind> {
        self.defs.get(name).map(|d| d.kind)
    }

    /// Entry `i` of palette `p` (`slot`).
    fn slot(&self, p: &'static str, i: usize) -> Option<Rc<Resolved>> {
        if let Some(hit) = self.slots.borrow().get(&(p, i)) {
            return hit.clone();
        }
        let key = format!("{p}{i}");
        let user = self
            .palettes
            .slot(&key)
            .map(str::to_string)
            .or_else(|| self.palettes.user_list(p).and_then(|l| l.get(i).cloned()));
        let r = if let Some(u) = user {
            Some(Rc::new(self.literal("", &u, true)))
        } else {
            let entry: Option<Cow<'static, str>> = self
                .palettes
                .spec_list(p)
                .and_then(|l| l.get(i).cloned())
                .or_else(|| {
                    (p == "seriesColorArray")
                        .then(|| BASE_SERIES.get(i).map(|s| Cow::Borrowed(*s)))
                        .flatten()
                });
            entry.map(|e| Rc::new(self.evaluate_text(&e)))
        };
        self.slots.borrow_mut().insert((p, i), r.clone());
        r
    }

    /// `paletteOf`: the palette a name reads.
    pub(crate) fn palette_of(&self, p: &str) -> Option<&'static str> {
        if let Some(&s) = PALETTE_VARIABLES.iter().find(|&&s| s == p) {
            return Some(s);
        }
        let def = self.defs.get(p)?;
        if def.kind != Kind::Palette {
            return None;
        }
        let reads = if self.palettes.user_list(p).is_none() {
            self.rules.get(p)
        } else {
            None
        };
        if let Some(r) = reads {
            if let Some(&s) = PALETTE_VARIABLES.iter().find(|&&s| s == r) {
                return Some(s);
            }
        }
        Some(def.name)
    }

    /// The palette's entries as literal colours.
    pub(crate) fn palette(&self, p: &str) -> Vec<String> {
        let source = self.palette_of(p).unwrap_or("");
        let n = self
            .palettes
            .user_list(source)
            .map(<[String]>::len)
            .or_else(|| {
                self.palettes
                    .spec_list(source)
                    .map(<[Cow<'static, str>]>::len)
            })
            .unwrap_or(0);
        (0..n)
            .map(|i| {
                let r = self.slot(source, i);
                let lit = r.as_ref().map_or("", |r| r.lit.as_str());
                check_color(lit).unwrap_or("currentColor").to_string()
            })
            .collect()
    }

    /// The palette's entries as colour channels.
    pub(crate) fn palette_rgba(&self, p: &str) -> Vec<Option<Rgba>> {
        let source = self.palette_of(p).unwrap_or("");
        let n = self
            .palettes
            .user_list(source)
            .map(<[String]>::len)
            .or_else(|| {
                self.palettes
                    .spec_list(source)
                    .map(<[Cow<'static, str>]>::len)
            })
            .unwrap_or(0);
        (0..n)
            .map(|i| self.slot(source, i).and_then(|r| r.rgba))
            .collect()
    }

    fn is_set(&self, name: &str) -> bool {
        self.source(name).is_some() || self.written_rules.contains(name)
    }

    /// The spec's own value, ignoring overrides.
    fn source(&self, name: &str) -> Option<&'static str> {
        let s = self.spec;
        lookup(s.base, name)
            .or_else(|| lookup(s.tokens, name))
            .or_else(|| lookup(s.values, name))
            .or_else(|| {
                self.lits
                    .iter()
                    .rev()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| *v)
            })
    }

    /// The resolved variable `name`.
    pub(crate) fn get(&self, name: &str) -> Rc<Resolved> {
        self.once(name, |r| r.compute(name))
    }

    fn written(&self, name: &str) -> Rc<Resolved> {
        let key = format!(" {name}");
        self.once(&key, |r| r.of_spec(name).unwrap_or_else(|| r.unset(name)))
    }

    fn once(&self, key: &str, f: impl FnOnce(&Self) -> Resolved) -> Rc<Resolved> {
        if let Some(hit) = self.memo.borrow().get(key) {
            return hit.clone();
        }
        if !self.active.borrow_mut().insert(key.to_string()) {
            // A rule cycle (Mermaid throws): no value.
            return Rc::new(self.unset(key.trim_start()));
        }
        let r = Rc::new(f(self));
        self.active.borrow_mut().remove(key);
        self.memo.borrow_mut().insert(key.to_string(), r.clone());
        r
    }

    fn unset(&self, name: &str) -> Resolved {
        let fallback = if self.kind(name) == Some(Kind::Filter) {
            "none"
        } else {
            "currentColor"
        };
        Resolved::plain(fallback.into(), fallback.into(), None)
    }

    fn literal(&self, name: &str, text: &str, authored: bool) -> Resolved {
        let kind = self.kind(name).unwrap_or(Kind::Color);
        let padding = if kind == Kind::Padding {
            re_padding(text)
        } else {
            None
        };
        let (lit, css) = if let Some(factor) = padding {
            let n: f64 = factor.map_or(1.0, |f| f.parse().unwrap_or(f64::NAN));
            let l = format!("{}*padding", num(n));
            (l.clone(), l)
        } else if matches!(kind, Kind::Length | Kind::Padding) {
            let n: f64 = re_size(text).map_or(0.0, |t| t.parse().unwrap_or(0.0));
            let l = num(n);
            let c = format!("{l}px");
            (l, c)
        } else {
            (text.to_string(), text.to_string())
        };
        let rgba = if kind == Kind::Color {
            parse_color(text)
        } else {
            None
        };
        let mut r = Resolved::plain(css, lit, rgba);
        if authored {
            r.authored = if kind == Kind::Color && rgba.is_none() {
                Authored::Css(text.to_string())
            } else {
                Authored::Yes
            };
        }
        r
    }

    fn compute(&self, name: &str) -> Resolved {
        if self.kind(name) == Some(Kind::Palette) {
            let source = self.palette_of(name).unwrap_or("");
            let lit = self.palette(name).join(",");
            let mut r = Resolved::plain(lit.clone(), lit, None);
            if self.palettes.user_list(source).is_some() {
                r.authored = Authored::Yes;
            }
            return r;
        }
        if let Some(user) = self.override_of(name) {
            let mut r = self.literal(name, user, true);
            if r.rgba.is_some() || self.kind(name) != Some(Kind::Color) {
                return r;
            }
            r.rgba = self.of_spec(name).and_then(|s| s.rgba);
            return r;
        }
        self.of_spec(name).unwrap_or_else(|| self.unset(name))
    }

    fn of_spec(&self, name: &str) -> Option<Resolved> {
        if let Some(text) = self.source(name) {
            let base_rule = lookup(self.spec.base, name).is_some()
                && self.kind(name) == Some(Kind::Color)
                && check_color(text).is_none();
            return Some(if base_rule {
                self.evaluate_text(text)
            } else {
                self.literal(name, text, false)
            });
        }
        if let Some(rule) = self.rules.get(name) {
            return Some(self.evaluate_text(rule));
        }
        if self.defs.get(name).is_none() {
            if let Some((p, i)) = palette_slot(name) {
                return Some(self.entry(p, i));
            }
        }
        None
    }

    fn entry(&self, p: &'static str, i: usize) -> Resolved {
        match self.slot(p, i) {
            None => self.literal("", "currentColor", false),
            Some(r) if p == "seriesColorArray" => (*r).clone(),
            Some(r) => as_literal((*r).clone()),
        }
    }

    fn evaluate_text(&self, rule: &str) -> Resolved {
        match parse_rule(rule) {
            Some(e) => self.evaluate(&e),
            None => self.unset(""),
        }
    }

    fn evaluate(&self, e: &Expr) -> Resolved {
        match e {
            Expr::Pct(_) | Expr::Num(_) => self.unset(""),
            Expr::Lit(text) => self.literal("", text, false),
            Expr::Ref(name) => {
                if let Some(def) = self.defs.get(name) {
                    let mut r = (*self.get(name)).clone();
                    r.css = format!("var(--_{})", def.alias);
                    r.deps = vec![def.name];
                    return r;
                }
                if let Some(s) = self.of_spec(name) {
                    return s;
                }
                if parse_color(name).is_none() {
                    return self.unset("");
                }
                self.literal("", name, false)
            }
            Expr::Call(f, args) => self.call(*f, args),
        }
    }

    fn call(&self, f: Fn, args: &[Expr]) -> Resolved {
        let pct = |x: Option<&Expr>| match x {
            Some(Expr::Pct(v)) if *v <= 100.0 => *v,
            _ => f64::NAN,
        };
        let x = &args[0];
        match f {
            Fn::Inline => {
                let Expr::Ref(name) = x else {
                    return self.unset("");
                };
                if self.defs.get(name).is_none() {
                    return self.unset("");
                }
                if let Some(b) = args.get(1) {
                    if !self.is_set(name) {
                        return self.evaluate(b);
                    }
                }
                (*self.written(name)).clone()
            }
            Fn::Slot => {
                let p = match x {
                    Expr::Ref(n) => self.palette_of(n),
                    _ => None,
                };
                let (Some(p), Some(Expr::Num(n))) = (p, args.get(1)) else {
                    return self.unset("");
                };
                if n.fract() != 0.0 || *n < 0.0 {
                    return self.unset("");
                }
                let has = self
                    .palettes
                    .user_list(p)
                    .map(<[String]>::len)
                    .or_else(|| self.palettes.spec_list(p).map(<[Cow<'static, str>]>::len))
                    .unwrap_or(0)
                    > 0;
                if has {
                    self.entry(p, *n as usize)
                } else {
                    self.evaluate(&args[2])
                }
            }
            Fn::Literal => as_literal(self.evaluate(x)),
            Fn::Mix => self.mix(
                &self.evaluate(x),
                &self.evaluate(&args[1]),
                pct(args.get(2)),
            ),
            Fn::Lighten => self.mix(
                &self.evaluate(x),
                &self.literal("", "white", false),
                pct(args.get(1)),
            ),
            Fn::Darken => self.mix(
                &self.evaluate(x),
                &self.literal("", "black", false),
                pct(args.get(1)),
            ),
            Fn::LightenHsl | Fn::DarkenHsl => {
                let a = self.evaluate(x);
                let p = pct(args.get(1));
                let d = if f == Fn::LightenHsl { p } else { -p };
                let l = format!("l {} {}", if d < 0.0 { '-' } else { '+' }, num(d.abs()));
                let css = format!("hsl(from {} h s clamp(0, {l}, 100) / alpha)", a.css);
                self.hsl_step(&a, 0.0, d, css)
            }
            Fn::AdjustHue => {
                let a = self.evaluate(x);
                let h = match args.get(1) {
                    Some(Expr::Num(v)) => *v,
                    _ => f64::NAN,
                };
                if h.is_nan() || h.abs() > 360.0 {
                    return self.unset("");
                }
                if h == 0.0 {
                    return a;
                }
                let turn = format!(
                    "calc(h {} {})",
                    if h < 0.0 { '-' } else { '+' },
                    num(h.abs())
                );
                let css = format!("hsl(from {} {turn} s l / alpha)", a.css);
                self.hsl_step(&a, h, 0.0, css)
            }
            Fn::IfSet => self.if_set(x, &args[1]),
            Fn::Alpha => {
                let a = self.evaluate(x);
                let p = pct(args.get(1));
                let rgba = a.rgba.map(|c| mix_colors(c, [0.0; 4], p / 100.0));
                let css = format!("color-mix(in srgb,{} {}%,transparent)", a.css, num(p));
                derived(&a, css, rgba, None)
            }
            Fn::Invert => {
                let a = self.evaluate(x);
                let rgba = rgb_channels(&a).map(invert_color);
                let css = format!(
                    "color(from {} srgb calc(1 - r) calc(1 - g) calc(1 - b) / alpha)",
                    a.css
                );
                derived(&a, css, rgba, None)
            }
            Fn::Adjust => {
                let a = self.evaluate(x);
                let mut d = [0.0; 3];
                for (k, arg) in args[1..].iter().enumerate().take(3) {
                    match arg {
                        Expr::Num(v) if v.abs() <= 255.0 => d[k] = *v,
                        _ => return self.unset(""),
                    }
                }
                let rgba = rgb_channels(&a).map(|c| adjust_channels(c, d[0], d[1], d[2]));
                let ch = |c: &str, v: f64| {
                    format!(
                        "clamp(0, {c} {} {}, 255)",
                        if v < 0.0 { '-' } else { '+' },
                        num(v.abs())
                    )
                };
                let css = format!(
                    "rgb(from {} {} {} {} / alpha)",
                    a.css,
                    ch("r", d[0]),
                    ch("g", d[1]),
                    ch("b", d[2])
                );
                derived(&a, css, rgba, None)
            }
            Fn::Contrast => {
                let on = self.evaluate(x);
                let bg = self.opaque(on.rgba, None);
                let a = self.evaluate(&args[1]);
                let b = self.evaluate(&args[2]);
                let (Some(bg), Some(ar), Some(br)) = (bg, a.rgba, b.rgba) else {
                    let mut r = a.clone();
                    r.authored = contrast_source(&on, &a, &b, &a);
                    return r;
                };
                let oa = self.opaque(Some(ar), Some(bg)).unwrap_or(ar);
                let ob = self.opaque(Some(br), Some(bg)).unwrap_or(br);
                let ra = contrast_ratio(oa, bg);
                let rb = contrast_ratio(ob, bg);
                let pick = if ra >= AA || ra >= rb { &a } else { &b };
                let (css, plan) = contrast_css(
                    &on.css,
                    Piece {
                        hi: 1.0,
                        color: ar,
                        lum: luminance(oa),
                    },
                    Piece {
                        hi: 1.0,
                        color: br,
                        lum: luminance(ob),
                    },
                    a.contrast.as_deref(),
                    b.contrast.as_deref(),
                );
                Resolved {
                    css,
                    lit: pick.lit.clone(),
                    rgba: pick.rgba,
                    hsl: None,
                    authored: contrast_source(&on, &a, &b, pick),
                    deps: on.deps.clone(),
                    contrast: Some(Rc::new(plan)),
                }
            }
        }
    }

    fn hsl_step(&self, a: &Resolved, dh: f64, dl: f64, css: String) -> Resolved {
        let Some(c) = a.rgba else {
            return derived(a, css, None, None);
        };
        let hsl = shift_hsl(a.hsl.unwrap_or_else(|| rgb_to_hsl(c)), dh, dl);
        let rgba = hsl_to_rgb(hsl, c[3]);
        derived(a, css, Some(rgba), Some(hsl))
    }

    fn if_set(&self, v: &Expr, fallback: &Expr) -> Resolved {
        let Expr::Ref(name) = v else {
            return self.unset("");
        };
        let in_defs = self.defs.get(name).is_some();
        let slot = if in_defs { None } else { palette_slot(name) };
        if slot.is_none() && !in_defs {
            return self.unset("");
        }
        let set = match slot {
            Some((p, i)) => {
                self.palettes.slot(name).is_some()
                    || self.palettes.user_list(p).is_some_and(|l| i < l.len())
            }
            None => self.override_of(name).is_some(),
        };
        if set {
            return self.evaluate(v);
        }
        let mut b = self.evaluate(fallback);
        if slot.is_none() {
            b.css = format!("var(--mermaid-{name},{})", b.css);
        }
        b
    }

    fn mix(&self, a: &Resolved, b: &Resolved, p: f64) -> Resolved {
        let rgba = match (a.rgba, b.rgba) {
            (Some(x), Some(y)) => Some(mix_colors(x, y, 1.0 - p / 100.0)),
            _ => None,
        };
        let css = format!("color-mix(in srgb,{} {}%,{})", a.css, num(100.0 - p), b.css);
        let mut r = derived(a, css, rgba, None);
        r.authored = authored_by(a, b);
        r.deps = a.deps.iter().chain(&b.deps).copied().collect();
        r
    }

    /// A colour composited over `under` (default: the background).
    pub(crate) fn opaque(&self, c: Option<Rgba>, under: Option<Rgba>) -> Option<Rgba> {
        let c = c?;
        if c[3] >= 1.0 {
            return Some(c);
        }
        let bg = under
            .or_else(|| self.opaque(self.get("background").rgba, Some(WHITE)))
            .unwrap_or(WHITE);
        Some(composite(c, bg))
    }
}
