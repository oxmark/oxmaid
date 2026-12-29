//! Tree views (file trees).
//!
//! Ports `@mermaid-js/diagram-treeview`: `src/model.ts`, `src/plugin.ts`, `src/config.ts`,
//! `src/icons.ts` and `src/theme/table.ts` here, the parser (`src/parser/*.ts`) in [`parser`],
//! the layout (`src/layout/{layout,metrics,extent}.ts`) in [`layout`], the render
//! (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::config::{ConfigExt, Plugin};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::{is_treeview_header, parse};
pub(crate) use render::render;

/// The treeView theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::TREEVIEW_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::TREEVIEW_SECTION,
    defaults: Some(generated::treeview_config_defaults),
    layout: generated::TREEVIEW_LAYOUT,
};

/// `TreeViewNode`, in the model's arena.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeNode {
    pub(crate) name: String,
    pub(crate) directory: bool,
    /// The name was a quoted markdown string.
    pub(crate) markdown: bool,
    pub(crate) icon: Option<String>,
    pub(crate) css_class: Option<String>,
    pub(crate) description: Option<String>,
    /// Arena indices, in source order.
    pub(crate) children: Vec<usize>,
    /// `node:<dir>/<name>`, `@2` for a repeat in one directory.
    pub(crate) ast_id: String,
}

/// `TreeViewModel`: every node in source order (the tree read depth first).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeViewModel {
    pub(crate) nodes: Vec<TreeNode>,
    pub(crate) roots: Vec<usize>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
}

/// `TreeViewOptions`: the `treeView` section's options, each checked.
pub(crate) struct Options {
    pub(crate) row_indent: f64,
    pub(crate) padding_x: f64,
    pub(crate) padding_y: f64,
    pub(crate) line_thickness: f64,
    pub(crate) show_icons: bool,
    pub(crate) default_icon_pack: String,
    pub(crate) filename_icons: Vec<(String, String)>,
    pub(crate) extension_icons: Vec<(String, String)>,
}

/// JavaScript's truthiness of a config value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        _ => true,
    }
}

/// `rawConfigNumber`: a number, or a non-blank string as `Number` reads it; else NaN.
fn raw_number(v: &Value) -> f64 {
    match v {
        Value::Num(n) => *n,
        Value::Str(s) if !js_trim(s).is_empty() => js_to_number(s),
        _ => f64::NAN,
    }
}

/// JavaScript's `Number(string)`.
fn js_to_number(value: &str) -> f64 {
    let t = js_trim(value);
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if t.len() > 2 && matches!(&t[..2], "0x" | "0X" | "0o" | "0O" | "0b" | "0B") {
        let radix = match t.as_bytes()[1] | 0x20 {
            b'x' => 16,
            b'o' => 8,
            _ => 2,
        };
        return u128::from_str_radix(&t[2..], radix).map_or(f64::NAN, |v| v as f64);
    }
    let valid = !body.is_empty()
        && body
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && body
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == b'.');
    if valid {
        return t.parse().unwrap_or(f64::NAN);
    }
    f64::NAN
}

/// A plain object's string entries.
fn icon_map(v: &Value) -> Option<Vec<(String, String)>> {
    match v {
        Value::Obj(m) => Some(
            m.iter()
                .filter_map(|(k, v)| match v {
                    Value::Str(s) => Some((k.to_string(), s.clone())),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    }
}

/// `treeViewOptions`.
pub(crate) fn options(config: &Map) -> Options {
    let length = |key: &str, default: f64| {
        config
            .at(&format!("treeView.{key}"))
            .map(raw_number)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(default)
    };
    let map = |key: &str| {
        config
            .at(&format!("treeView.{key}"))
            .and_then(icon_map)
            .unwrap_or_default()
    };
    Options {
        row_indent: length("rowIndent", 10.0),
        padding_x: length("paddingX", 5.0),
        padding_y: length("paddingY", 5.0),
        line_thickness: length("lineThickness", 1.0),
        show_icons: config.at("treeView.showIcons").is_some_and(truthy),
        default_icon_pack: config
            .str("treeView.defaultIconPack")
            .unwrap_or("")
            .to_string(),
        filename_icons: map("filenameIcons"),
        extension_icons: map("extensionIcons"),
    }
}

/// `treeViewUseMaxWidth`: only a falsy value turns it off.
pub(crate) fn use_max_width(config: &Map) -> bool {
    config.at("treeView.useMaxWidth").is_none_or(truthy)
}

/// The prefix of the built-in glyphs.
pub(crate) const BUILTIN_ICON_PACK: &str = "mermaid-treeview";

fn own<'a>(map: &'a [(String, String)], key: &str) -> Option<&'a str> {
    map.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// `detectIcon`: the icon the maps give a file name.
fn detect_icon<'a>(name: &str, o: &'a Options) -> Option<&'a str> {
    if let Some(v) = own(&o.filename_icons, name).filter(|v| !v.is_empty()) {
        return Some(v);
    }
    let dot = name.rfind('.')?;
    if dot == 0 {
        return None;
    }
    let ext = name[dot..].to_lowercase();
    own(&o.extension_icons, &ext).or_else(|| own(&o.extension_icons, &ext[1..]))
}

fn qualify(icon: &str, pack: &str) -> String {
    if icon.contains(':') {
        return icon.to_string();
    }
    if icon == "file" || icon == "folder" || pack.is_empty() {
        return format!("{BUILTIN_ICON_PACK}:{icon}");
    }
    format!("{pack}:{icon}")
}

/// `resolveIcon`: the icon to draw for a node, or `None`.
pub(crate) fn resolve_icon(
    name: &str,
    directory: bool,
    icon: Option<&str>,
    o: &Options,
) -> Option<String> {
    if icon == Some("none") {
        return None;
    }
    if let Some(i) = icon.filter(|i| !i.is_empty()) {
        return Some(qualify(i, &o.default_icon_pack));
    }
    if !o.show_icons {
        return None;
    }
    if !directory {
        match detect_icon(name, o) {
            Some("none") => return None,
            Some(d) if !d.is_empty() => return Some(qualify(d, &o.default_icon_pack)),
            _ => {}
        }
    }
    Some(format!(
        "{BUILTIN_ICON_PACK}:{}",
        if directory { "folder" } else { "file" }
    ))
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let mut deep = String::from("treeView-beta\n");
        for i in 0..3000 {
            deep.push_str(&" ".repeat(i + 1));
            deep.push_str("d/\n");
        }
        let mut wide = String::from("treeView-beta\n");
        for _ in 0..12_000 {
            wide.push_str("  f\n");
        }
        let mut boxed = String::from("treeView-beta\n");
        for i in 0..200 {
            boxed.push_str(&"│   ".repeat(i));
            boxed.push_str("└── x\n");
        }
        let blanks = format!("treeView-beta\n  a{}b", " ".repeat(50_000));
        let quotes = format!(
            "treeView-beta\n{}",
            "  \"x\n  'y\n  accDescr {\n".repeat(20_000)
        );
        let sources = [
            deep.as_str(),
            wide.as_str(),
            boxed.as_str(),
            blanks.as_str(),
            quotes.as_str(),
            "treeView-beta",
            "treeView",
            "treeView-beta\n├──\n",
            "treeView-beta\n  \"\n  '\n  icon(\n  :::\n",
            "treeView-beta\n  accDescr {\n  a #;#99999999999;&#0; \u{2028}\n",
            "treeView-beta\n  a icon(:) icon(x:) ##\n  \"\"\n  ''/\n",
            "treeView-beta\n  \"`\"\n  \"``\"\n  `\n",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
