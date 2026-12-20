//! Theme specs and diagram theme tables: `packages/core/src/theme/{spec,diagram,vocabulary}.ts`.

/// A theme family (D331, D909): which of a diagram table's family entries apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    Classic,
    Redux,
    Neo,
    Indigo,
}

/// A theme variable's kind (`ThemeVarKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Color,
    Length,
    Font,
    Weight,
    Filter,
    Padding,
    Flag,
    Opacity,
    Palette,
}

/// A theme variable: its v12 name, private alias, kind and nested key (D335, D540).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VarDef {
    pub name: &'static str,
    pub alias: &'static str,
    pub kind: Kind,
    pub nested: Option<&'static str>,
}

type Pairs = &'static [(&'static str, &'static str)];
type Lists = &'static [(&'static str, &'static [&'static str])];

/// A built-in theme (`ThemeSpec`).
#[derive(Debug)]
pub(crate) struct ThemeSpec {
    pub name: &'static str,
    pub dark: bool,
    pub family: Family,
    pub base: Pairs,
    pub tokens: Pairs,
    pub values: Pairs,
    pub rules: Pairs,
    pub palettes: Lists,
    pub dark_mode_palettes: Lists,
}

/// Literal values and rules for one family (`DiagramThemeEntries`).
#[derive(Debug)]
pub(crate) struct Entries {
    pub rules: Pairs,
    pub values: Pairs,
    pub tokens: Pairs,
}

/// A diagram table's entries for one family (`DiagramThemeFamily`).
#[derive(Debug)]
pub(crate) struct FamilyEntries {
    pub own: Entries,
    pub dark: Option<Entries>,
    pub fallback: Option<Family>,
}

/// A diagram's own theme variables (`DiagramPlugin.theme`, D331).
#[derive(Debug)]
pub(crate) struct DiagramTable {
    /// The nested `themeVariables` key v12 reads.
    pub section: Option<&'static str>,
    pub vars: &'static [VarDef],
    pub light: Pairs,
    pub dark: Pairs,
    pub families: &'static [(Family, FamilyEntries)],
}

/// The value of `key` in `pairs` (`Object.hasOwn` and read).
pub(crate) fn lookup(pairs: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
