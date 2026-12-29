//! Themes: `packages/core/src/theme` (DESIGN §8.1, ADR-4).
//!
//! A render's [`Theme`] references every variable a renderer asks for through a short private
//! alias (`var(--_p)`); the root `style` declares only the aliases used, in first-use order, each
//! as `var(--mermaid-<name>,<fallback>)` followed by the aliases its fallback depends on. Read
//! every theme value a root attribute or the root style needs *before* writing the root.

pub(crate) mod color;
pub(crate) mod contrast;
pub(crate) mod dsl;
#[rustfmt::skip]
#[allow(clippy::all)]
pub(crate) mod generated;
pub(crate) mod resolver;
pub(crate) mod spec;

use std::cell::RefCell;
use std::rc::Rc;

pub(crate) use color::Rgba;
use resolver::{check_value, palette_source, Defs, Resolver};
pub(crate) use spec::{DiagramTable, Entries, Family, FamilyEntries, Kind, ThemeSpec, VarDef};

use crate::v13::core::config::value::{Map, Value};

/// The theme used when none is set.
pub(crate) const DEFAULT_THEME: &str = "default";

/// `resolveThemeName`: the built-in theme for a config `theme` value (unknown names: the
/// default; `null`: `base`), and for `auto` the dark theme too.
pub(crate) fn resolve_theme_name(
    theme: Option<&Value>,
) -> (&'static ThemeSpec, Option<&'static ThemeSpec>) {
    let by_name = |n: &str| generated::THEMES.iter().find(|t| t.name == n);
    let default = by_name(DEFAULT_THEME).unwrap_or(&generated::THEMES[0]);
    let name = match theme {
        None | Some(Value::Null) => return (default, None),
        Some(Value::Str(s)) if s.is_empty() => return (default, None),
        Some(Value::Str(s)) => s.as_str(),
        Some(other) => {
            return (
                if other.js_string().as_deref() == Some("null") {
                    by_name("base").unwrap_or(default)
                } else {
                    default
                },
                None,
            )
        }
    };
    if name == "auto" {
        return (default, by_name("dark"));
    }
    if let Some(t) = by_name(name) {
        return (t, None);
    }
    (
        if name == "null" {
            by_name("base").unwrap_or(default)
        } else {
            default
        },
        None,
    )
}

/// The resolver of a built-in theme without author overrides, for one diagram table. Its
/// resolutions depend only on static data, so the renders of one thread share it, memo
/// included.
fn cached(spec: &'static ThemeSpec, table: Option<&'static DiagramTable>) -> Rc<Resolver> {
    type Key = (*const ThemeSpec, *const DiagramTable);
    thread_local! {
        static CACHE: RefCell<Vec<(Key, Rc<Resolver>)>> = const { RefCell::new(Vec::new()) };
    }
    let key: Key = (spec, table.map_or(std::ptr::null(), |t| t as *const _));
    CACHE.with(|c| {
        if let Some((_, r)) = c.borrow().iter().find(|(k, _)| *k == key) {
            return r.clone();
        }
        let r = Rc::new(Resolver::new(
            spec,
            spec.dark,
            table,
            Vec::new(),
            palette_source(spec, None, false, &[]),
        ));
        c.borrow_mut().push((key, r.clone()));
        r
    })
}

/// One render's theme. It records which variables were used, in order.
#[derive(Debug)]
pub(crate) struct Theme {
    /// The theme is dark, or the author set `darkMode`.
    pub dark: bool,
    /// Shared by the renders of one built-in theme without `themeVariables` (see [`cached`]).
    main: Rc<Resolver>,
    /// `theme: 'auto'`: the theme used under `prefers-color-scheme: dark`.
    night: Option<Rc<Resolver>>,
    used: RefCell<Vec<&'static str>>,
    /// The render's id prefix, which names the gradient (`options.idPrefix`).
    id_prefix: String,
}

/// `flatten`: the table's nested `themeVariables` section mapped onto its flat names.
fn flatten(tv: Option<&Map>, table: Option<&'static DiagramTable>) -> Option<Map> {
    let tv = tv?;
    let mut out = tv.clone();
    let (Some(table), Some(section)) = (table, table.and_then(|t| t.section)) else {
        return Some(out);
    };
    let Some(sec) = tv.get(section).and_then(Value::as_obj) else {
        return Some(out);
    };
    for v in table.vars {
        let Some(key) = v.nested else { continue };
        let Some(val) = sec.get(key) else { continue };
        let unset = match out.get(v.name) {
            None | Some(Value::Null) => true,
            Some(Value::Str(s)) => s.is_empty(),
            Some(Value::Arr(a)) => a.is_empty(),
            _ => false,
        };
        if unset {
            out.insert(v.name, val.clone());
        }
    }
    Some(out)
}

impl Theme {
    /// `themeFor`: the theme a config's `theme` names, under its `themeVariables`.
    pub(crate) fn from_config(
        theme: Option<&Value>,
        theme_variables: Option<&Map>,
        table: Option<&'static DiagramTable>,
    ) -> Self {
        let (spec, dark) = resolve_theme_name(theme);
        let mut out = Self::new(spec, theme_variables, table);
        out.night = dark.map(|d| Self::resolver(d, true, theme_variables, table).1);
        out
    }

    /// `createTheme`: `spec` under the author's `themeVariables` and the diagram's table.
    pub(crate) fn new(
        spec: &'static ThemeSpec,
        theme_variables: Option<&Map>,
        table: Option<&'static DiagramTable>,
    ) -> Self {
        let (dark, main) = Self::resolver(spec, spec.dark, theme_variables, table);
        Self {
            dark,
            main,
            night: None,
            used: RefCell::new(Vec::new()),
            id_prefix: String::from("mermaid"),
        }
    }

    /// The resolver of `spec` (`deriveParts`), and whether it is dark: `dark`, or the author's
    /// `darkMode`.
    fn resolver(
        spec: &'static ThemeSpec,
        dark: bool,
        theme_variables: Option<&Map>,
        table: Option<&'static DiagramTable>,
    ) -> (bool, Rc<Resolver>) {
        if theme_variables.is_none_or(Map::is_empty) && dark == spec.dark {
            return (dark, cached(spec, table));
        }
        let tv = flatten(theme_variables, table);
        let defs = Defs { table };
        let mut overrides = Vec::new();
        if let Some(vars) = &tv {
            for (name, raw) in vars.iter() {
                let Some(def) = defs.get(name) else { continue };
                if def.kind == Kind::Palette
                    || raw.is_null()
                    || matches!(raw, Value::Str(s) if s.is_empty())
                {
                    continue;
                }
                if let Some(v) = check_value(def.kind, raw) {
                    overrides.push((name.to_string(), v));
                }
            }
        }
        let author_dark = matches!(
            tv.as_ref().and_then(|t| t.get("darkMode")),
            Some(Value::Bool(true))
        ) || matches!(tv.as_ref().and_then(|t| t.get("darkMode")), Some(Value::Str(s)) if s == "true");
        let dark = dark || author_dark;
        let table_palettes: Vec<&'static str> = table
            .map(|t| {
                t.vars
                    .iter()
                    .filter(|v| {
                        v.kind == Kind::Palette
                            && defs.get(v.name).is_some_and(|d| std::ptr::eq(d, *v))
                    })
                    .map(|v| v.name)
                    .collect()
            })
            .unwrap_or_default();
        let palettes = palette_source(spec, tv.as_ref(), author_dark, &table_palettes);
        let main = Rc::new(Resolver::new(spec, dark, table, overrides, palettes));
        (dark, main)
    }

    fn def(&self, name: &str) -> &'static VarDef {
        match self.main.defs.get(name) {
            Some(d) => d,
            None => {
                debug_assert!(false, "unknown theme variable {name:?}");
                &generated::VARIABLES[0]
            }
        }
    }

    fn reference(&self, name: &str) -> String {
        let d = self.def(name);
        let mut used = self.used.borrow_mut();
        if !used.contains(&d.name) {
            used.push(d.name);
        }
        let mut out = String::with_capacity(9 + d.alias.len());
        out.push_str("var(--_");
        out.push_str(d.alias);
        out.push(')');
        out
    }

    /// A colour variable as paint: `var(--_x)`.
    pub(crate) fn color(&self, name: &str) -> String {
        debug_assert_eq!(self.def(name).kind, Kind::Color, "{name} is not a colour");
        self.reference(name)
    }

    /// Sets the render's id prefix, which names the gradient (`ThemeOptions.idPrefix`).
    pub(crate) fn set_id_prefix(&mut self, prefix: &str) {
        self.id_prefix = prefix.to_string();
    }

    /// `gradient()`: the render's gradient (D182) while `useGradient` is on. Its stops are the
    /// public variables over the computed values.
    pub(crate) fn gradient(&self) -> Option<crate::v13::core::svg::writer::SvgGradient> {
        if self.main.get("useGradient").lit != "true" {
            return None;
        }
        let stop = |name: &str| format!("var(--mermaid-{name},{})", self.main.get(name).lit);
        Some(crate::v13::core::svg::writer::SvgGradient {
            id: format!(
                "{}-gradient",
                crate::v13::core::svg::style::style_scope(&self.id_prefix)
            ),
            start: stop("gradientStart"),
            stop: stop("gradientStop"),
        })
    }

    /// `outline(name)`: the paint for an outline, the gradient while `useGradient` is on,
    /// else [`color`](Self::color).
    pub(crate) fn outline(&self, name: &str) -> String {
        match self.gradient() {
            Some(g) => format!("url(#{})", g.id),
            None => self.color(name),
        }
    }

    /// A length variable for an attribute: `var(--_x)`.
    pub(crate) fn length(&self, name: &str) -> String {
        debug_assert_eq!(self.def(name).kind, Kind::Length, "{name} is not a length");
        self.reference(name)
    }

    /// The font family for `font-family`: `var(--_ff)` for `fontFamily`.
    pub(crate) fn font(&self, name: &str) -> String {
        self.reference(name)
    }

    /// A filter variable for `filter`.
    pub(crate) fn filter(&self, name: &str) -> String {
        self.reference(name)
    }

    /// A length, padding or opacity variable as a number, for geometry and measuring.
    pub(crate) fn number(&self, name: &str) -> f64 {
        self.main.get(name).lit.parse().unwrap_or(f64::NAN)
    }

    /// A `padding` variable (D152): px, or a multiple of the diagram's own `padding`.
    pub(crate) fn padding(&self, name: &str, padding: f64) -> f64 {
        let lit = self.main.get(name).lit.clone();
        match resolver::re_padding(&lit) {
            Some(factor) => factor.map_or(1.0, |f| f.parse().unwrap_or(f64::NAN)) * padding,
            None => lit.parse().unwrap_or(f64::NAN),
        }
    }

    /// The variable's computed value as written in literal mode.
    pub(crate) fn value(&self, name: &str) -> String {
        self.main.get(name).lit.clone()
    }

    /// The variable's colour channels, when they can be computed.
    pub(crate) fn rgba(&self, name: &str) -> Option<Rgba> {
        self.main.get(name).rgba
    }

    /// A palette as literal colours (D151, D152, D545).
    pub(crate) fn palette(&self, name: &str) -> Vec<String> {
        self.main.palette(name)
    }

    /// A palette's entries as colour channels.
    pub(crate) fn palette_rgba(&self, name: &str) -> Vec<Option<Rgba>> {
        self.main.palette_rgba(name)
    }

    /// `ink`: text colour for a fill the author chose (R-THEME-12), or `None` when the theme's
    /// node text reads on it.
    pub(crate) fn ink(&self, fill: &str) -> Option<&'static str> {
        use color::{contrast_ratio, parse_color};
        let c = parse_color(fill)?;
        if c[3] < 0.5 {
            return None;
        }
        let bg = self.main.opaque(Some(c), None)?;
        if let Some(text) = self.main.get("nodeTextColor").rgba {
            if let Some(t) = self.main.opaque(Some(text), Some(bg)) {
                if contrast_ratio(t, bg) >= 4.5 {
                    return None;
                }
            }
        }
        let black = [0.0, 0.0, 0.0, 1.0];
        let white = [255.0, 255.0, 255.0, 1.0];
        Some(if contrast_ratio(black, bg) >= contrast_ratio(white, bg) {
            "#000000"
        } else {
            "#ffffff"
        })
    }

    /// `rootStyleText()`: the declarations of the aliases used so far and what they depend on.
    /// Under `theme: 'auto'` the colours are in [`auto_declarations`](Self::auto_declarations).
    pub(crate) fn root_style_text(&self) -> String {
        self.decls(&self.main, self.is_auto().then_some(false))
    }

    /// Whether the theme is `auto`: its colours switch with the page's colour scheme.
    pub(crate) fn is_auto(&self) -> bool {
        self.night.is_some()
    }

    /// `autoDeclarations()`: the colour aliases for light and dark, for `theme: 'auto'`.
    pub(crate) fn auto_declarations(&self) -> Option<(String, String)> {
        let night = self.night.as_ref()?;
        Some((
            self.decls(&self.main, Some(true)),
            self.decls(night, Some(true)),
        ))
    }

    /// The declarations of the aliases used, as `resolver` resolves them: all of them, or only
    /// the colours (`Some(true)`) or the rest (`Some(false)`).
    fn decls(&self, resolver: &Resolver, colours: Option<bool>) -> String {
        let mut out = String::new();
        let mut seen: Vec<&'static str> = Vec::new();
        for name in self.used.borrow().iter() {
            self.decl(resolver, name, colours, &mut seen, &mut out);
        }
        out
    }

    fn decl(
        &self,
        resolver: &Resolver,
        name: &'static str,
        colours: Option<bool>,
        seen: &mut Vec<&'static str>,
        out: &mut String,
    ) {
        if seen.contains(&name) {
            return;
        }
        seen.push(name);
        let r = resolver.get(name);
        let d = self.def(name);
        if colours.is_none_or(|c| (d.kind == Kind::Color) == c) {
            if !out.is_empty() {
                out.push(';');
            }
            out.push_str("--_");
            out.push_str(d.alias);
            out.push_str(":var(--mermaid-");
            out.push_str(name);
            out.push(',');
            out.push_str(&r.css);
            out.push(')');
        }
        for dep in r.deps.clone() {
            self.decl(resolver, dep, colours, seen, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declares_the_aliases_used() {
        let (spec, _) = resolve_theme_name(None);
        let t = Theme::new(spec, None, None);
        assert_eq!(t.color("textColor"), "var(--_tx)");
        assert_eq!(t.font("fontFamily"), "var(--_ff)");
        assert_eq!(
            t.root_style_text(),
            "--_tx:var(--mermaid-textColor,var(--_pt));--_pt:var(--mermaid-primaryTextColor,#1f2240);--_ff:var(--mermaid-fontFamily,Arimo, Arial, \"Liberation Sans\", Helvetica, sans-serif)"
        );
    }
}
