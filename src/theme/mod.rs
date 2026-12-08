//! Mermaid 12.3 theme variables.
//!
//! Mermaid derives several hundred variables (`primaryBorderColor`, `pie3`,
//! `xyChart.plotColorPalette`...) from a few base colors, with JavaScript
//! classes whose bodies `src/theme/js.rs` runs as they are written.

mod js;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::config::{DiagramConfig, Value};
pub(crate) use js::V;

/// The theme names Mermaid 12.3 knows, with their sources.
const THEMES: &[(&str, &str)] = &[
    ("base", include_str!("js/base.js")),
    ("dark", include_str!("js/dark.js")),
    ("default", include_str!("js/default.js")),
    ("forest", include_str!("js/forest.js")),
    ("neutral", include_str!("js/neutral.js")),
    ("neo", include_str!("js/neo.js")),
    ("neo-dark", include_str!("js/neo-dark.js")),
    ("redux", include_str!("js/redux.js")),
    ("redux-dark", include_str!("js/redux-dark.js")),
    ("redux-color", include_str!("js/redux-color.js")),
    ("redux-dark-color", include_str!("js/redux-dark-color.js")),
];

/// Diagram config sections whose default theme is `redux-color` (and look
/// `neo`) rather than the global `default`.
const REDUX_DEFAULT: &[&str] = &[
    "flowchart",
    "sequence",
    "class",
    "state",
    "er",
    "requirement",
    "swimlane",
    "agentflow",
    "usecase",
    "venn",
];

fn program(name: &str) -> Option<&'static js::Program> {
    static CACHE: OnceLock<Vec<js::Program>> = OnceLock::new();
    let all = CACHE.get_or_init(|| THEMES.iter().map(|(_, src)| js::compile(src)).collect());
    let i = THEMES.iter().position(|(n, _)| *n == name)?;
    Some(&all[i])
}

/// Whether `name` is a theme Mermaid 12.3 can render with.
pub(crate) fn is_theme(name: &str) -> bool {
    THEMES.iter().any(|(n, _)| *n == name)
}

/// A resolved set of theme variables.
#[derive(Clone)]
pub(crate) struct Theme {
    /// The theme's name (`default`, `redux-color`...).
    pub(crate) name: String,
    env: js::Env,
}

impl Theme {
    /// A variable's value.
    pub(crate) fn get(&self, name: &str) -> V {
        self.env.get(name)
    }

    /// A variable as JavaScript would interpolate it in a template string.
    pub(crate) fn s(&self, name: &str) -> String {
        self.env.get(name).to_js_string()
    }

    /// A key of an object-valued variable (`xyChart.titleColor`), as a string.
    #[allow(dead_code)]
    pub(crate) fn sub(&self, name: &str, key: &str) -> String {
        self.env.get(name).get(key).to_js_string()
    }

    /// Mermaid's `getThemeVariables(overrides)` for theme `name`.
    pub(crate) fn compute(name: &str, overrides: Option<&Value>) -> Option<Theme> {
        let prog = program(name)?;
        let mut env = js::Env::default();
        env.run_constructor(prog);
        if name == "default" {
            for v in env.this.values_mut() {
                if matches!(v, V::Str(s) if &**s == "calculated") {
                    *v = V::Undef;
                }
            }
        }
        match overrides {
            Some(Value::Map(m)) => {
                for (k, v) in m {
                    env.this.insert(k.clone(), to_v(v));
                }
                env.run_update(prog);
                for (k, v) in m {
                    let over = to_v(v);
                    let merged = match (env.get(k), &over) {
                        (V::Obj(gen), V::Obj(o)) => {
                            let mut out: Vec<(String, V)> = (*gen).clone();
                            for (ok, ov) in o.iter() {
                                match out.iter_mut().find(|(x, _)| x == ok) {
                                    Some(slot) => slot.1 = ov.clone(),
                                    None => out.push((ok.clone(), ov.clone())),
                                }
                            }
                            V::Obj(out.into())
                        }
                        _ => over,
                    };
                    env.this.insert(k.clone(), merged);
                }
                if name == "base" && m.contains_key("nodeBorder") && !m.contains_key("useGradient")
                {
                    env.this.insert("useGradient".into(), V::Bool(false));
                }
            }
            _ => env.run_update(prog),
        }
        Some(Theme {
            name: name.to_string(),
            env,
        })
    }

    /// The theme Mermaid 12.3 renders a diagram with: its configured theme
    /// (diagram section first) or the diagram type's default, and the
    /// `themeVariables` of its front matter and directives.
    ///
    /// As in Mermaid, the variables are only derived again when the theme
    /// differs from the global `default`; otherwise the overrides are merged
    /// over the default theme's variables as they are.
    pub(crate) fn resolve(config: &DiagramConfig, section: &str) -> Theme {
        let raw = config.raw.as_ref();
        let pick = |v: Option<&Value>| match v {
            Some(Value::Str(s)) if is_theme(s) => Some(s.clone()),
            _ => None,
        };
        let directive = raw.and_then(|r| {
            pick(r.path(&format!("{section}.theme"))).or_else(|| pick(r.get("theme")))
        });
        let name = directive.clone().unwrap_or_else(|| {
            if REDUX_DEFAULT.contains(&section) {
                "redux-color".into()
            } else {
                "default".into()
            }
        });
        let mut overrides = raw.and_then(|r| r.get("themeVariables")).cloned();
        if let Some(font) = raw.and_then(|r| r.get("fontFamily")) {
            let has = overrides
                .as_ref()
                .and_then(|o| o.get("fontFamily"))
                .is_some_and(|v| !matches!(v, Value::Null));
            if !has && !matches!(font, Value::Null | Value::Str(_) if font.as_str() == Some("")) {
                let mut m = match overrides.take() {
                    Some(Value::Map(m)) => m,
                    _ => Default::default(),
                };
                m.insert("fontFamily".into(), font.clone());
                overrides = Some(Value::Map(m));
            }
        }
        let has_directive_theme = raw
            .and_then(|r| {
                r.get("theme")
                    .or_else(|| r.path(&format!("{section}.theme")))
            })
            .is_some_and(|v| !matches!(v, Value::Null) && v.as_str() != Some(""));
        if has_directive_theme || name != "default" {
            if overrides.is_none() {
                return builtin_theme(&name);
            }
            return Theme::compute(&name, overrides.as_ref()).expect("known theme");
        }
        let mut theme = default_theme().clone();
        if let Some(Value::Map(m)) = &overrides {
            for (k, v) in m {
                let merged = merge_deep(theme.get(k), to_v(v));
                theme.env.this.insert(k.clone(), merged);
            }
        }
        theme
    }
}

/// A built-in theme without overrides, computed once per process: running
/// its program takes about as long as laying out a small diagram.
fn builtin_theme(name: &str) -> Theme {
    static THEMES: OnceLock<Mutex<HashMap<String, Theme>>> = OnceLock::new();
    let themes = THEMES.get_or_init(Default::default);
    if let Some(theme) = themes
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(name)
    {
        return theme.clone();
    }
    let theme = Theme::compute(name, None).expect("known theme");
    themes
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(name.to_owned(), theme.clone());
    theme
}

fn default_theme() -> &'static Theme {
    static DEFAULT: OnceLock<Theme> = OnceLock::new();
    DEFAULT.get_or_init(|| Theme::compute("default", None).expect("default theme"))
}

/// Mermaid's `assignWithDepth` for one key: objects merge, the rest replace.
fn merge_deep(old: V, new: V) -> V {
    match (old, new) {
        (V::Obj(o), V::Obj(n)) => {
            let mut out: Vec<(String, V)> = (*o).clone();
            for (k, v) in n.iter() {
                match out.iter_mut().find(|(x, _)| x == k) {
                    Some(slot) => slot.1 = merge_deep(slot.1.clone(), v.clone()),
                    None => out.push((k.clone(), v.clone())),
                }
            }
            V::Obj(out.into())
        }
        (_, n) => n,
    }
}

fn to_v(v: &Value) -> V {
    match v {
        Value::Str(s) => V::str(s),
        Value::Num(n) => V::Num(*n),
        Value::Bool(b) => V::Bool(*b),
        Value::Null => V::Null,
        Value::List(l) => V::Arr(l.iter().map(to_v).collect::<Vec<_>>().into()),
        Value::Map(m) => V::Obj(
            m.iter()
                .map(|(k, v)| (k.clone(), to_v(v)))
                .collect::<Vec<_>>()
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variable of every theme, with and without overrides, matches
    /// what Mermaid 12.3 computes (`tools/conformance/theme`).
    #[test]
    fn theme_variables_match_mermaid() {
        let fixture = include_str!("../../tests/fixtures/theme-mermaid-12.3.txt");
        let mut failures = Vec::new();
        let mut current: Option<Theme> = None;
        let mut label = String::new();
        let mut checked = 0;
        for line in fixture.lines() {
            if let Some(head) = line.strip_prefix(">>> ") {
                let (name, json) = head.split_once('\t').unwrap();
                let overrides = crate::config::parse_json_object(json)
                    .map(|o| Value::Map(o.into_iter().collect()));
                current = Theme::compute(name, overrides.as_ref());
                label = head.to_string();
                continue;
            }
            let theme = current.as_ref().unwrap();
            let (key, want) = line.split_once('\t').unwrap();
            let want = want.replace("\\n", "\n").replace("\\\\", "\\");
            let got = match key.split_once('.') {
                Some((k, s)) => theme.sub(k, s),
                None => theme.s(key),
            };
            checked += 1;
            if got != want {
                failures.push(format!("{label}: {key} = {got:?}, Mermaid {want:?}"));
            }
        }
        assert!(checked > 10_000);
        assert!(
            failures.is_empty(),
            "{} of {checked} differ:\n{}",
            failures.len(),
            failures[..failures.len().min(40)].join("\n")
        );
    }
}
