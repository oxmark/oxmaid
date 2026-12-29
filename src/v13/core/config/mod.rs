//! One render's configuration, resolved as Mermaid 13 resolves it.
//!
//! Ports `core/src/config/resolve.ts` (`resolveSite`, `resolveText`, `check`, `merge`,
//! `resolveAppearance`, the `look` stripper), `core/src/config/fragment.ts` (`applyAliases`),
//! `core/src/config/keys.ts` (`KeyTree`) and `directiveConfig` / `buildPluginDefaults` of
//! `mermaid-base/src/config-snapshot.ts`.
//!
//! oxmaid has no `initialize()`: the integrator's layer is always empty, so the site is the
//! core defaults (with the config fragments' defaults, generated in) under the diagram
//! plugin's section defaults, and the secure keys are the generated [`generated::SECURE_KEYS`].
//! Warnings are not reported.

#[rustfmt::skip]
#[allow(clippy::all, dead_code)]
pub(crate) mod generated;
pub(crate) mod value;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use crate::v13::core::preprocess::{DirectiveKind, Preprocessed};
pub(crate) use value::{Map, Value};

/// One schema key (`keys.ts`): a known leaf, an object whose own keys are free, a removed
/// key, or the tree of a known object's keys (sorted by key).
#[derive(Debug)]
pub(crate) enum KeyTree {
    Leaf,
    Open,
    Removed,
    Obj(&'static [(&'static str, KeyTree)]),
}

static OPEN: KeyTree = KeyTree::Open;

impl KeyTree {
    /// The node of `key` under this one: `None` for an unknown key.
    fn child(&self, key: &str) -> Option<&KeyTree> {
        match self {
            KeyTree::Obj(keys) => keys
                .binary_search_by(|(k, _)| (*k).cmp(key))
                .ok()
                .map(|i| &keys[i].1),
            _ => Some(&OPEN),
        }
    }

    fn has(&self, key: &str) -> bool {
        matches!(self, KeyTree::Obj(_)) && self.child(key).is_some()
    }
}

/// Never copied from any source.
fn pollution(key: &str) -> bool {
    matches!(key, "__proto__" | "constructor" | "prototype")
}

/// The keys a diagram section may set over the top-level one, with the type that counts.
const APPEARANCE: [(&str, Kind); 3] = [
    ("theme", Kind::Str),
    ("layout", Kind::Str),
    ("markdownAlwaysOn", Kind::Bool),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Str,
    Bool,
}

fn of_kind(v: &Value, kind: Kind) -> bool {
    match kind {
        Kind::Str => matches!(v, Value::Str(_)),
        Kind::Bool => matches!(v, Value::Bool(_)),
    }
}

fn core_defaults() -> &'static Map {
    static DEFAULTS: OnceLock<Map> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        let mut defaults = match generated::core_defaults() {
            Value::Obj(map) => map,
            _ => Map::new(),
        };
        strip_look(&mut defaults);
        defaults
    })
}

/// A `ConfigAlias`: from, when, to, value.
type Alias = (&'static str, Option<Value>, &'static str, Option<Value>);

fn aliases() -> &'static [Alias] {
    static ALIASES: OnceLock<Vec<Alias>> = OnceLock::new();
    ALIASES.get_or_init(generated::aliases)
}

/// What a diagram type brings to its config: its section and its section's defaults.
#[derive(Clone, Copy)]
pub(crate) struct Plugin {
    /// The config section (`plugin.configSection ?? plugin.id`).
    pub(crate) section: &'static str,
    /// The section's defaults (`plugin.configDefaults`), as generated.
    pub(crate) defaults: Option<fn() -> Option<Value>>,
    /// The default layout engine (`plugin.layoutEngine.default`).
    pub(crate) layout: Option<&'static str>,
}

/// The host of the embedded diagrams being parsed: its config, which theirs start from.
pub(crate) struct BlockHost<'a> {
    config: &'a Map,
    /// The configs of the blocks that set none, by section and chained section.
    plain: RefCell<Vec<PlainConfig>>,
}

type PlainConfig = (&'static str, Option<&'static str>, Arc<Map>);

impl<'a> BlockHost<'a> {
    pub(crate) fn new(config: &'a Map) -> BlockHost<'a> {
        BlockHost {
            config,
            plain: RefCell::default(),
        }
    }

    /// `blockConfig`: a block's config over its host's: the host's theme, drawn at its natural
    /// size (`useMaxWidth: false` in its sections).
    fn resolve(&self, site: &Site, text: &Map) -> Arc<Map> {
        let mut plain = self.plain.borrow_mut();
        if text.is_empty() {
            let hit = plain
                .iter()
                .find(|(s, c, _)| *s == site.section && *c == site.chain);
            if let Some((_, _, config)) = hit {
                return config.clone();
            }
        }
        let mut config = site.resolve_text(text, Some(self.config));
        if let Some(theme) = self.config.get("theme") {
            config.insert("theme", theme.clone());
        }
        for section in site.chain.into_iter().chain([site.section]) {
            let mut own = match config.remove(section) {
                Some(Value::Obj(own)) => own,
                _ => Map::new(),
            };
            own.insert("useMaxWidth", Value::Bool(false));
            config.insert(section, Value::Obj(own));
        }
        let config = Arc::new(config);
        if text.is_empty() {
            plain.push((site.section, site.chain, config.clone()));
        }
        config
    }
}

/// A chained type's own section and its default layout, if any.
pub(crate) type Chain = (&'static str, Option<&'static str>);

/// The integrator's side of a config: everything but the diagram text.
pub(crate) struct Site {
    base: Map,
    plugin: Map,
    section: &'static str,
    /// Whether `section` is not a schema section (its keys are free).
    open_section: bool,
    /// A chained type's own section, read over `section` (`['swimlane', 'flowchart']`, D534).
    chain: Option<&'static str>,
}

impl Site {
    /// `resolveSite(CORE_DEFAULTS, {}, buildPluginDefaults(plugin), { section })`.
    pub(crate) fn new(plugin: &Plugin) -> Site {
        let mut defaults = Map::new();
        if let Some(Value::Obj(map)) = plugin.defaults.and_then(|f| f()) {
            defaults.insert(plugin.section, Value::Obj(map));
        }
        if let Some(layout) = plugin.layout {
            defaults.insert("layout", Value::Str(layout.into()));
        }
        strip_look(&mut defaults);
        let mut base = core_defaults().clone();
        merge(&mut base, &defaults);
        Site {
            base,
            plugin: defaults,
            section: plugin.section,
            open_section: !generated::KEY_TREE.has(plugin.section),
            chain: None,
        }
    }

    /// A type that reads its own schema section `first` over its plugin's (`swimlane` over
    /// `flowchart`, D534), with its default `layout` if it has one (`buildPluginDefaults` with a
    /// detected section and layout).
    pub(crate) fn chained(
        plugin: &Plugin,
        first: &'static str,
        layout: Option<&'static str>,
    ) -> Site {
        let mut site = Site::new(plugin);
        let mut extra = Map::new();
        if let Some(own) = core_defaults().get(first) {
            extra.insert(first, own.clone());
        }
        if let Some(layout) = layout {
            extra.insert("layout", Value::Str(layout.into()));
            site.plugin.remove("layout");
        }
        strip_look(&mut extra);
        merge(&mut site.base, &extra);
        site.plugin.remove(first);
        merge(&mut site.plugin, &extra);
        site.chain = Some(first);
        site
    }

    /// `isSection`: whether `key` is a diagram section, all that an embedded diagram's front
    /// matter and directives may set: one of the type's own, or one with the keys every diagram
    /// has (`useMaxWidth`).
    fn is_section(&self, key: &str) -> bool {
        key == self.section
            || self.chain == Some(key)
            || generated::KEY_TREE
                .child(key)
                .is_some_and(|t| t.has("useMaxWidth"))
    }

    /// The config the diagram text sets: front matter `config`, then the directives, checked.
    /// An embedded diagram's (`block`) sets its diagram sections only (`blockLayers`).
    fn text(&self, pre: &Preprocessed, block: bool) -> Map {
        let mut text = Map::new();
        let front = pre.front_matter.as_ref().and_then(|f| f.config.as_ref());
        let mut sources: Vec<Map> = Vec::new();
        for d in &pre.directives {
            match d.kind {
                DirectiveKind::Wrap => {
                    let mut m = Map::new();
                    m.insert("wrap", Value::Bool(true));
                    sources.push(m);
                }
                DirectiveKind::Init => {
                    if let Some(Value::Obj(args)) = &d.args {
                        let mut args = args.clone();
                        if let (Some(first), Some(Value::Obj(v))) = (self.chain, args.get("config"))
                        {
                            // `applyInitConfig` with a chain: a key the first section's schema
                            // has goes there, any other to the plugin's section.
                            let own = generated::KEY_TREE.child(first);
                            let v = v.clone();
                            args.remove("config");
                            for (k, item) in v.iter() {
                                let to = if own.is_some_and(|t| t.has(k)) {
                                    first
                                } else {
                                    self.section
                                };
                                let mut one = Map::new();
                                one.insert(k, item.clone());
                                let merged = match args.get(to) {
                                    Some(Value::Obj(cur)) => {
                                        let mut cur = cur.clone();
                                        merge_into(&mut cur, &one);
                                        Value::Obj(cur)
                                    }
                                    _ => Value::Obj(one),
                                };
                                args.insert(to, merged);
                            }
                        } else if let Some(v) = args.remove("config") {
                            let to = self.chain.unwrap_or(self.section);
                            let merged = match (args.get(to), v) {
                                (Some(Value::Obj(cur)), Value::Obj(v)) => {
                                    let mut cur = cur.clone();
                                    merge_into(&mut cur, &v);
                                    Value::Obj(cur)
                                }
                                (_, v) => v,
                            };
                            args.insert(self.section, merged);
                        }
                        sources.push(args);
                    }
                }
                DirectiveKind::Other => {}
            }
        }
        for input in front.into_iter().chain(sources.iter()) {
            let mut allowed = strip_secure_keys(input);
            if block {
                let sections = allowed.iter().filter(|(k, _)| self.is_section(k));
                allowed = Map::from_vec(sections.map(|(k, v)| (k.into(), v.clone())).collect());
            }
            let mut aliased = apply_aliases(allowed);
            strip_look(&mut aliased);
            let checked = self.check(&aliased);
            merge(&mut text, &checked);
        }
        if let Some(Value::Str(family)) = text.get("fontFamily") {
            let family = family.clone();
            let mut vars = match text.get("themeVariables") {
                Some(Value::Obj(m)) => m.clone(),
                _ => Map::new(),
            };
            if vars.get("fontFamily").is_none() {
                vars.insert("fontFamily", Value::Str(family));
                text.insert("themeVariables", Value::Obj(vars));
            }
        }
        text
    }

    /// `resolveText`: the config the diagram text sets over the site, with `under` (an embedded
    /// diagram's host config) between the two.
    fn resolve_text(&self, text: &Map, under: Option<&Map>) -> Map {
        let mut config = self.layered(text, under);
        // Which `lineHops` keys the author set, for `hopStyle` (D537), which reads the author's
        // layers.
        if let Some(set) = crate::v13::core::layout::hops::style::authored_line_hops(text) {
            config.insert(
                crate::v13::core::layout::hops::style::AUTHORED_LINE_HOPS,
                set,
            );
        }
        config
    }

    /// The resolved config of a plugin (with `chain`'s section and layout, see [`Site::chained`])
    /// for `pre`. The site and the config of a text that sets none are the same for every
    /// source of a type, so each thread keeps them. `host` is an embedded diagram's.
    pub(crate) fn resolve_for(
        plugin: &Plugin,
        chain: Option<Chain>,
        pre: &Preprocessed,
        host: Option<&BlockHost<'_>>,
    ) -> Arc<Map> {
        type Entry = (
            &'static str,
            Option<&'static str>,
            Rc<Site>,
            Option<Arc<Map>>,
        );
        thread_local! {
            static SITES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
        }
        let first = chain.map(|(first, _)| first);
        let (i, site) = SITES.with(|c| {
            let mut c = c.borrow_mut();
            if let Some(i) = c
                .iter()
                .position(|(s, f, _, _)| *s == plugin.section && *f == first)
            {
                return (i, c[i].2.clone());
            }
            let site = Rc::new(match chain {
                Some((first, layout)) => Site::chained(plugin, first, layout),
                None => Site::new(plugin),
            });
            c.push((plugin.section, first, site.clone(), None));
            (c.len() - 1, site)
        });
        let text = site.text(pre, host.is_some());
        if let Some(host) = host {
            return host.resolve(&site, &text);
        }
        if !text.is_empty() {
            return Arc::new(site.resolve_text(&text, None));
        }
        if let Some(hit) = SITES.with(|c| c.borrow()[i].3.clone()) {
            return hit;
        }
        let config = Arc::new(site.resolve_text(&text, None));
        SITES.with(|c| c.borrow_mut()[i].3 = Some(config.clone()));
        config
    }

    fn layered(&self, text: &Map, under: Option<&Map>) -> Map {
        let mut config = self.base.clone();
        if let Some(under) = under {
            merge(&mut config, under);
            config.remove(crate::v13::core::layout::hops::style::AUTHORED_LINE_HOPS);
        }
        merge(&mut config, text);
        let layers = [text, &self.plugin, core_defaults()];
        if let Some(first) = self.chain {
            self.layered_chain(&mut config, &layers, first);
            return config;
        }
        for (key, kind) in APPEARANCE {
            let Some(value) = appearance_of(&layers, self.section, key, kind) else {
                continue;
            };
            let value = value.clone();
            config.insert(key, value.clone());
            if let Some(Value::Obj(scoped)) = config.get_mut(self.section) {
                if scoped.get(key).is_some_and(|v| *v != value) {
                    scoped.insert(key, value);
                }
            }
        }
        config
    }

    /// `resolveAppearance` for a chained type: every key both sections' schemas have but
    /// `curve`, first section first in each layer, written into both sections.
    fn layered_chain(&self, config: &mut Map, layers: &[&Map], first: &'static str) {
        let tree = &generated::KEY_TREE;
        let (Some(KeyTree::Obj(own)), Some(other)) = (tree.child(first), tree.child(self.section))
        else {
            return;
        };
        let sections = [first, self.section];
        for &(key, _) in own.iter() {
            if key == "curve" || !other.has(key) {
                continue;
            }
            let kind = APPEARANCE.iter().find(|(k, _)| *k == key).map(|&(_, k)| k);
            let value = layers.iter().find_map(|layer| {
                for s in sections {
                    if let Some(v) = layer.get(s).and_then(|o| o.as_obj()?.get(key)) {
                        if kind.is_none_or(|k| of_kind(v, k)) {
                            return Some(v);
                        }
                    }
                }
                let v = layer.get(key)?;
                kind.is_some_and(|k| of_kind(v, k)).then_some(v)
            });
            let Some(value) = value.cloned() else {
                continue;
            };
            if kind.is_some() {
                config.insert(key, value.clone());
            }
            for s in sections {
                match config.get_mut(s) {
                    Some(Value::Obj(scoped)) => {
                        if scoped.get(key) != Some(&value) {
                            scoped.insert(key, value.clone());
                        }
                    }
                    _ => {
                        let mut scoped = Map::new();
                        scoped.insert(key, value.clone());
                        config.insert(s, Value::Obj(scoped));
                    }
                }
            }
        }
    }

    /// `check` for diagram text: unknown keys dropped, values sanitised.
    fn check(&self, input: &Map) -> Map {
        let tree = &generated::KEY_TREE;
        let mut out = Map::new();
        for (key, child) in input.iter() {
            if pollution(key) || child.is_null() {
                continue;
            }
            let node = if key == self.section && self.open_section {
                Some(&OPEN)
            } else {
                tree.child(key)
            };
            walk_entry(&mut out, key, key, child, node);
        }
        out
    }
}

fn walk_object(value: &Map, node: &KeyTree, path: &str) -> Map {
    let mut out = Map::new();
    for (key, child) in value.iter() {
        let keep_null = path.starts_with("grid.placements.");
        if pollution(key) || (child.is_null() && !keep_null) {
            continue;
        }
        let at = if path.is_empty() {
            key.to_string()
        } else {
            format!("{path}.{key}")
        };
        walk_entry(&mut out, key, &at, child, node.child(key));
    }
    out
}

fn walk_entry(out: &mut Map, key: &str, at: &str, child: &Value, node: Option<&KeyTree>) {
    match node {
        None | Some(KeyTree::Removed) => {}
        Some(node) => {
            if let Some(kept) = walk_value(child, node, at, key) {
                let kept = if kept.is_null() {
                    Value::Num(f64::NAN)
                } else {
                    kept
                };
                out.insert(key, kept);
            }
        }
    }
}

fn walk_value(value: &Value, node: &KeyTree, path: &str, key: &str) -> Option<Value> {
    match value {
        Value::Obj(map) => {
            let mut out = walk_object(map, node, path);
            if path == "themeVariables" {
                sanitize_theme_variables(&mut out);
            }
            Some(Value::Obj(out))
        }
        Value::Arr(items) => Some(Value::Arr(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    walk_value(item, node, &format!("{path}.{i}"), key).unwrap_or(Value::Null)
                })
                .collect(),
        )),
        Value::Str(s) => {
            if s.contains('<') || s.contains('>') || s.contains("url(data:") {
                return None;
            }
            if ["themeCSS", "fontFamily", "altFontFamily"]
                .iter()
                .any(|css| key.contains(css))
            {
                return Some(Value::Str(balanced_css(s)));
            }
            Some(value.clone())
        }
        _ => Some(value.clone()),
    }
}

/// v12 `sanitizeDirective`: theme variables from diagram text must match
/// `/^[\d "#%(),.;A-Za-z]+$/`, or are blanked.
fn sanitize_theme_variables(out: &mut Map) {
    let names: Vec<String> = out
        .iter()
        .filter(|(_, v)| match v {
            Value::Str(s) => {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b" \"#%(),.;".contains(&b))
            }
            _ => false,
        })
        .map(|(k, _)| k.to_string())
        .collect();
    for name in names {
        out.insert(name, Value::Str(String::new()));
    }
}

/// v12 `sanitizeCss`.
fn balanced_css(value: &str) -> String {
    let (mut open, mut close) = (0usize, 0usize);
    for ch in value.chars() {
        if open < close {
            return "{ /* ERROR: Unbalanced CSS */ }".into();
        }
        match ch {
            '{' => open += 1,
            '}' => close += 1,
            _ => {}
        }
    }
    if open == close {
        value.to_string()
    } else {
        "{ /* ERROR: Unbalanced CSS */ }".into()
    }
}

fn strip_secure_keys(input: &Map) -> Map {
    let mut out = Map::new();
    for (key, value) in input.iter() {
        if !pollution(key) && !generated::SECURE_KEYS.contains(&key) {
            out.insert(key, value.clone());
        }
    }
    out
}

/// Removes `look` from `config` and its sections (`themeVariables` excepted).
fn strip_look(config: &mut Map) {
    config.remove("look");
    for (key, value) in config.iter_mut() {
        if key != "themeVariables" {
            if let Value::Obj(section) = value {
                section.remove("look");
            }
        }
    }
}

fn get_path<'a>(map: &'a Map, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let mut at = map.get(parts.next()?)?;
    for p in parts {
        at = at.as_obj()?.get(p)?;
    }
    Some(at)
}

fn remove_path(map: &mut Map, path: &str) {
    match path.rsplit_once('.') {
        None => {
            map.remove(path);
        }
        Some((head, last)) => {
            let mut at = map;
            for p in head.split('.') {
                match at.get_mut(p) {
                    Some(Value::Obj(next)) => at = next,
                    _ => return,
                }
            }
            at.remove(last);
        }
    }
}

fn set_path(map: &mut Map, path: &str, value: Value) {
    let (head, last) = match path.rsplit_once('.') {
        None => (None, path),
        Some((h, l)) => (Some(h), l),
    };
    let mut at = map;
    for p in head.into_iter().flat_map(|h| h.split('.')) {
        let slot = at.entry(p, || Value::Obj(Map::new()));
        if !slot.is_obj() {
            *slot = Value::Obj(Map::new());
        }
        let Value::Obj(next) = slot else {
            unreachable!()
        };
        at = next;
    }
    at.insert(last, value);
}

/// `applyAliases` (not keeping the source key).
fn apply_aliases(mut out: Map) -> Map {
    for (from, when, to, value) in aliases() {
        let Some(v) = get_path(&out, from) else {
            continue;
        };
        if when.as_ref().is_some_and(|w| w != v) {
            continue;
        }
        let v = v.clone();
        remove_path(&mut out, from);
        if get_path(&out, to).is_none() {
            set_path(&mut out, to, value.clone().unwrap_or(v));
        }
    }
    out
}

/// `mergeInto` of `config-snapshot.ts`: deep, objects merged, everything else replaced.
fn merge_into(target: &mut Map, source: &Map) {
    for (k, v) in source.iter() {
        if pollution(k) {
            continue;
        }
        match v {
            Value::Obj(src) => {
                let mut into = match target.get(k) {
                    Some(Value::Obj(t)) => t.clone(),
                    _ => Map::new(),
                };
                merge_into(&mut into, src);
                target.insert(k, Value::Obj(into));
            }
            _ => target.insert(k, v.clone()),
        }
    }
}

/// v12's `assignWithDepth`: deep, arrays unioned, nullish values skipped.
pub(crate) fn merge(dst: &mut Map, src: &Map) {
    for (key, value) in src.iter() {
        if value.is_null() || pollution(key) {
            continue;
        }
        match (value, dst.get_mut(key)) {
            (Value::Obj(src), Some(Value::Obj(cur))) => merge(cur, src),
            (Value::Obj(src), _) => {
                let mut fresh = Map::new();
                merge(&mut fresh, src);
                dst.insert(key, Value::Obj(fresh));
            }
            (Value::Arr(items), Some(Value::Arr(cur))) => {
                for item in items {
                    let same = |c: &Value| !matches!(c, Value::Obj(_) | Value::Arr(_)) && c == item;
                    if !cur.iter().any(same) {
                        cur.push(item.clone());
                    }
                }
            }
            _ => dst.insert(key, value.clone()),
        }
    }
}

fn appearance_of<'a>(
    layers: &[&'a Map],
    section: &str,
    key: &str,
    kind: Kind,
) -> Option<&'a Value> {
    for layer in layers {
        if let Some(v) = layer.get(section).and_then(|s| s.as_obj()?.get(key)) {
            if of_kind(v, kind) {
                return Some(v);
            }
        }
        if let Some(v) = layer.get(key) {
            if of_kind(v, kind) {
                return Some(v);
            }
        }
    }
    None
}

/// Reads of a resolved config.
pub(crate) trait ConfigExt {
    /// The value at a dotted `path`.
    fn at(&self, path: &str) -> Option<&Value>;
    /// A number at `path`, when it is one.
    fn num(&self, path: &str) -> Option<f64>;
    /// A boolean at `path`, when it is one.
    fn flag(&self, path: &str) -> Option<bool>;
    /// A string at `path`, when it is one.
    fn str(&self, path: &str) -> Option<&str>;
}

impl ConfigExt for Map {
    fn at(&self, path: &str) -> Option<&Value> {
        get_path(self, path)
    }
    fn num(&self, path: &str) -> Option<f64> {
        match self.at(path)? {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn flag(&self, path: &str) -> Option<bool> {
        match self.at(path)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn str(&self, path: &str) -> Option<&str> {
        match self.at(path)? {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}
