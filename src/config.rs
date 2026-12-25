//! Diagram configuration from YAML front matter and `%%{init: ...}%%` directives.
//!
//! Only a small subset of YAML and JSON is understood: nested mappings,
//! strings, numbers and booleans, which is what Mermaid configs use.

use std::collections::BTreeMap;

/// A configuration value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    Map(BTreeMap<String, Value>),
    List(Vec<Value>),
    Null,
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.get(key),
            _ => None,
        }
    }

    /// Follows a dotted path such as `flowchart.curve`.
    pub fn path(&self, path: &str) -> Option<&Value> {
        path.split('.').try_fold(self, |v, k| v.get(k))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.trim_end_matches("px").parse().ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Str(s) if s == "true" => Some(true),
            Value::Str(s) if s == "false" => Some(false),
            _ => None,
        }
    }

    /// Merges `other` into `self`, `other` winning.
    fn merge(&mut self, other: Value) {
        match (self, other) {
            (Value::Map(a), Value::Map(b)) => {
                for (k, v) in b {
                    match a.get_mut(&k) {
                        Some(existing) => existing.merge(v),
                        None => {
                            a.insert(k, v);
                        }
                    }
                }
            }
            (slot, v) => *slot = v,
        }
    }
}

/// Settings a diagram can carry in its own source.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiagramConfig {
    /// `title` from the front matter.
    pub title: Option<String>,
    /// `theme` (`redux-color` by default for flowcharts, `default` for the old look).
    pub theme: Option<String>,
    /// `look` (`neo` by default for flowcharts, `classic` for the old look).
    pub look: Option<String>,
    /// `layout` (`elk` by default for flowcharts, or `dagre`).
    pub layout: Option<String>,
    /// The whole `config` mapping, for options not mapped to a field.
    pub raw: Option<Value>,
}

impl DiagramConfig {
    /// Reads a value under `config`, preferring the diagram-scoped one
    /// (`flowchart.<key>`) over the top-level one.
    pub fn lookup(&self, diagram: &str, key: &str) -> Option<&Value> {
        let raw = self.raw.as_ref()?;
        raw.path(&format!("{diagram}.{key}"))
            .or_else(|| raw.get(key))
    }

    /// `handDrawnSeed`, as rough.js reads it (`Math.imul` makes it an int32).
    /// 0, the default, means random.
    pub(crate) fn hand_drawn_seed(&self) -> i32 {
        let Some(v) = self.raw.as_ref().and_then(|r| r.get("handDrawnSeed")) else {
            return 0;
        };
        match v.as_f64() {
            Some(n) if n.is_finite() => (n.trunc().rem_euclid(4_294_967_296.0) as u32) as i32,
            _ => 0,
        }
    }

    pub(crate) fn from_source(
        front_matter: Option<&str>,
        directives: &[&str],
        diagram: &str,
    ) -> Self {
        if front_matter.is_none() && directives.is_empty() {
            return Self::default();
        }
        let mut cfg = DiagramConfig::default();
        let mut raw = Value::Map(BTreeMap::new());
        if let Some(fm) = front_matter {
            let doc = parse_yaml(fm);
            cfg.title = doc.get("title").and_then(scalar_string);
            if let Some(c) = doc.get("config") {
                raw.merge(c.clone());
            }
        }
        let mut init = Value::Map(BTreeMap::new());
        // `detectDirective` reads directives with `JSON.parse`: one that is
        // not JSON (a trailing comma) makes it drop them all.
        let directives = if directives.iter().any(|d| has_trailing_comma(d)) {
            &[][..]
        } else {
            directives
        };
        for d in directives {
            let mut p = JsonParser::new(format!("{{{d}}}").chars(), false);
            if let Some(Value::Map(m)) = p.object() {
                for (k, v) in m {
                    if k == "init" || k == "initialize" {
                        init.merge(v);
                    }
                }
            }
        }
        // `detectInit`: a `config` key applies to the diagram's own section.
        if let Value::Map(m) = &mut init {
            if let Some(c) = m.remove("config") {
                m.insert(diagram.to_string(), c);
            }
        }
        raw.merge(init);
        sanitize_directive(&mut raw, None);
        let pick = |key: &str| {
            raw.path(&format!("{diagram}.{key}"))
                .or_else(|| raw.get(key))
                .and_then(scalar_string)
        };
        cfg.theme = pick("theme");
        cfg.look = pick("look");
        cfg.layout = raw.get("layout").and_then(scalar_string);
        if matches!(&raw, Value::Map(m) if !m.is_empty()) {
            cfg.raw = Some(raw);
        }
        cfg
    }
}

/// Whether a directive has a comma right before a closing `}` or `]`
/// (outside strings), which `JSON.parse` rejects.
fn has_trailing_comma(d: &str) -> bool {
    let mut quote = None;
    let mut comma = false;
    let mut escaped = false;
    for c in d.chars() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                comma = false;
            }
            ',' => comma = true,
            '}' | ']' if comma => return true,
            c if c.is_whitespace() => {}
            _ => comma = false,
        }
    }
    false
}

/// Mermaid's `sanitizeDirective`, minus its check of key names against the
/// configuration schema: drops `__*`/`proto`/`constr` keys and nulls,
/// blanks theme variables with characters outside
/// `[\d "#%(),.;A-Za-z]`, and replaces unbalanced `themeCSS`/`fontFamily`
/// values.
fn sanitize_directive(v: &mut Value, parent: Option<&str>) {
    let m = match v {
        Value::List(items) => {
            for item in items {
                sanitize_directive(item, parent);
            }
            return;
        }
        Value::Map(m) => m,
        _ => return,
    };
    m.retain(|k, v| {
        !(k.starts_with("__") || k.contains("proto") || k.contains("constr"))
            && crate::config_keys::CONFIG_KEYS
                .binary_search(&k.as_str())
                .is_ok()
            && !matches!(v, Value::Null)
    });
    for (k, v) in m.iter_mut() {
        match v {
            Value::Map(d)
                if matches!(
                    k.as_str(),
                    "nodeColors" | "filenameIcons" | "extensionIcons"
                ) =>
            {
                let color = |s: &str| {
                    let s = s.to_ascii_lowercase();
                    let inner = |p: &str| {
                        s.strip_prefix(p)
                            .and_then(|r| r.strip_suffix(')'))
                            .is_some_and(|r| {
                                !r.is_empty()
                                    && r.chars()
                                        .all(|c| c.is_ascii_digit() || " \t\n%,.".contains(c))
                            })
                    };
                    s.strip_prefix('#').is_some_and(|h| {
                        (3..=8).contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit())
                    }) || inner("rgb(")
                        || inner("hsl(")
                        || (!s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase()))
                };
                let icon = |s: &str| {
                    let word = |w: &str| {
                        !w.is_empty()
                            && w.chars()
                                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
                    };
                    match s.split_once(':') {
                        Some((a, b)) => word(a) && word(b),
                        None => word(s),
                    }
                };
                let nodes = k == "nodeColors";
                d.retain(|dk, dv| {
                    !(dk.starts_with("__") || dk.contains("proto") || dk.contains("constr"))
                        && matches!(dv, Value::Str(s) if if nodes { color(s) } else { icon(s) })
                });
            }
            Value::Map(_) | Value::List(_) if parent == Some("grid") && k == "placements" => {
                sanitize_grid_placements(v);
            }
            Value::Map(_) | Value::List(_) => sanitize_directive(v, Some(k)),
            Value::Str(s)
                if ["themeCSS", "fontFamily", "altFontFamily"]
                    .iter()
                    .any(|c| k.contains(c)) =>
            {
                *s = sanitize_css(s);
            }
            _ => {}
        }
    }
    // Unlike Mermaid, which renders in its author's browser, oxmaid's SVG is
    // served to other readers: CSS that fetches a resource would let a
    // diagram track them. Such values are dropped, so the defaults apply.
    m.retain(|k, v| {
        !(["themeCSS", "fontFamily", "altFontFamily"]
            .iter()
            .any(|c| k.contains(c))
            && matches!(v, Value::Str(s) if css_loads_resources(s)))
    });
    if let Some(Value::Map(vars)) = m.get_mut("themeVariables") {
        for v in vars.values_mut() {
            if let Value::Str(s) = v {
                let ok = !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || " \"#%(),.;".contains(c));
                if !ok {
                    s.clear();
                }
            }
        }
    }
}

/// `sanitizeGridPlacements`: keeps the placement maps (or lists of them)
/// of `grid.placements`, with their coordinates and valid alignments.
fn sanitize_grid_placements(v: &mut Value) {
    let m = match v {
        Value::List(items) => {
            items.clear();
            return;
        }
        Value::Map(m) => m,
        _ => return,
    };
    m.retain(|k, v| {
        if matches!(k.as_str(), "__proto__" | "constructor" | "prototype") {
            return false;
        }
        let placements: Vec<&mut Value> = match v {
            Value::Map(_) => vec![v],
            Value::List(items) if !items.is_empty() => {
                if !items.iter().all(|p| matches!(p, Value::Map(_))) {
                    return false;
                }
                items.iter_mut().collect()
            }
            _ => return false,
        };
        for p in placements {
            if let Value::Map(p) = p {
                p.retain(|pk, pv| match pk.as_str() {
                    "row" | "column" => true,
                    "horizontalAlign" => {
                        matches!(pv.as_str(), Some("left" | "center" | "right"))
                    }
                    "verticalAlign" => matches!(pv.as_str(), Some("top" | "center" | "bottom")),
                    _ => false,
                });
            }
        }
        true
    });
}

/// Mermaid's `sanitizeCss`: CSS with unbalanced braces is replaced.
/// Whether CSS text may fetch something: `url(`, `image-set(`, `@import`,
/// `expression(`, or a backslash escape that could spell one of them.
fn css_loads_resources(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains('\\')
        || ["url(", "image-set(", "@import", "expression("]
            .iter()
            .any(|w| lower.contains(w))
}

fn sanitize_css(s: &str) -> String {
    let (mut open, mut close) = (0, 0);
    for c in s.chars() {
        if open < close {
            return "{ /* ERROR: Unbalanced CSS */ }".into();
        }
        match c {
            '{' => open += 1,
            '}' => close += 1,
            _ => {}
        }
    }
    if open != close {
        return "{ /* ERROR: Unbalanced CSS */ }".into();
    }
    s.to_string()
}

fn scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.clone()),
        Value::Num(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn scalar(text: &str) -> Value {
    let t = text.trim();
    let unquoted = |q: char| t.len() >= 2 && t.starts_with(q) && t.ends_with(q);
    if unquoted('"') {
        return Value::Str(yaml_unescape(&t[1..t.len() - 1]));
    }
    if unquoted('\'') {
        return Value::Str(t[1..t.len() - 1].replace("''", "'"));
    }
    match t {
        "" | "~" | "null" => Value::Null,
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => t
            .parse::<f64>()
            .map(Value::Num)
            .unwrap_or_else(|_| Value::Str(t.to_string())),
    }
}

/// The escapes of a YAML double-quoted scalar (`\"`, `\\`, `\n`, ...).
fn yaml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some(e @ ('"' | '\\' | '/' | ' ')) => out.push(e),
            Some(e) => {
                out.push('\\');
                out.push(e);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Strips a ` # comment` outside quotes.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (quote, c) {
            (Some('"'), '\\') => escaped = true,
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '#') if i == 0 || line[..i].ends_with(' ') => return &line[..i],
            _ => {}
        }
    }
    line
}

/// Parses a YAML block mapping (indentation based). Flow mappings
/// (`{ a: 1 }`) on a value are handled by the JSON-ish parser.
pub(crate) fn parse_yaml(src: &str) -> Value {
    let lines: Vec<_> = src.split_inclusive('\n').collect();
    let mut i = 0;
    yaml_block(&lines, &mut i, 0, 0)
}

fn yaml_indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn yaml_entry(line: &str) -> Option<(usize, &str)> {
    let text = strip_comment(line).trim();
    (!text.is_empty()).then(|| (yaml_indent(line), text))
}

fn yaml_block(lines: &[&str], i: &mut usize, indent: usize, depth: usize) -> Value {
    if depth == MAX_DEPTH {
        // Too deep: the lines are left to the enclosing block.
        return Value::Null;
    }
    let mut map = BTreeMap::new();
    let mut list = Vec::new();
    while let Some(line) = lines.get(*i) {
        let Some((ind, text)) = yaml_entry(line) else {
            *i += 1;
            continue;
        };
        if ind < indent {
            break;
        }
        *i += 1;
        if let Some(item) = text.strip_prefix("- ") {
            let item = item.trim_start();
            list.push(if item.starts_with(['{', '[']) {
                yaml_flow(item)
            } else if yaml_block_key(item) {
                // `- key: value` opens a block mapping whose further keys
                // are indented past the dash.
                let inner = ind + (text.len() - item.len());
                let first = format!("{}{item}\n", " ".repeat(inner));
                let mut sub: Vec<&str> = vec![first.as_str()];
                while let Some(line) = lines.get(*i) {
                    match yaml_entry(line) {
                        Some((next, _)) if next < inner => break,
                        _ => sub.push(line),
                    }
                    *i += 1;
                }
                let mut j = 0;
                yaml_block(&sub, &mut j, inner, depth + 1)
            } else {
                scalar(item)
            });
            continue;
        }
        let Some((key, rest)) = text.split_once(':') else {
            continue;
        };
        let key = scalar(key)
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| key.trim().to_string());
        let rest = rest.trim();
        let value = if rest.is_empty() {
            while lines.get(*i).is_some_and(|line| yaml_entry(line).is_none()) {
                *i += 1;
            }
            match lines.get(*i).and_then(|line| yaml_entry(line)) {
                Some((next, _)) if next > ind => yaml_block(lines, i, next, depth + 1),
                _ => Value::Null,
            }
        } else if rest.starts_with(['{', '[']) {
            yaml_flow(rest)
        } else if is_yaml_block_scalar(rest) {
            Value::Str(yaml_block_scalar(lines, i, ind, rest))
        } else {
            scalar(rest)
        };
        map.insert(key, value);
    }
    if map.is_empty() && !list.is_empty() {
        Value::List(list)
    } else {
        Value::Map(map)
    }
}

/// A YAML flow mapping or sequence (`{ row: 1 }`, `[a, { b: 2 }]`).
fn yaml_flow(text: &str) -> Value {
    let mut p = JsonParser::new(text.chars(), true);
    p.value().unwrap_or(Value::Null)
}

/// Whether a block sequence item is itself a `key: value` mapping entry.
fn yaml_block_key(item: &str) -> bool {
    !item.starts_with(['"', '\''])
        && item
            .find(':')
            .is_some_and(|c| item[c + 1..].is_empty() || item[c + 1..].starts_with([' ', '\t']))
}

fn yaml_block_scalar(lines: &[&str], i: &mut usize, parent: usize, header: &str) -> String {
    let indent = header
        .bytes()
        .find(u8::is_ascii_digit)
        .map(|digit| parent + usize::from(digit - b'0'))
        .or_else(|| {
            lines[*i..]
                .iter()
                .find(|line| !line.trim().is_empty())
                .map(|line| yaml_indent(line))
                .filter(|&indent| indent > parent)
        })
        .unwrap_or(parent + 1);
    let start = *i;
    while lines
        .get(*i)
        .is_some_and(|line| line.trim().is_empty() || yaml_indent(line) >= indent)
    {
        *i += 1;
    }
    let body = &lines[start..*i];
    let folded = header.starts_with('>');
    let mut value = String::new();
    let mut previous: Option<(usize, bool)> = None;
    for (index, line) in body.iter().enumerate() {
        let raw = line.trim_end_matches(['\r', '\n']);
        let text = raw.get(indent..).unwrap_or("");
        if text.is_empty() {
            continue;
        }
        let more_indented = text.starts_with(char::is_whitespace);
        if let Some((before, previous_indented)) = previous {
            let breaks = index - before;
            if folded && !previous_indented && !more_indented {
                if breaks == 1 {
                    value.push(' ');
                } else {
                    value.extend(std::iter::repeat_n('\n', breaks - 1));
                }
            } else {
                value.extend(std::iter::repeat_n('\n', breaks));
            }
        } else {
            value.extend(std::iter::repeat_n('\n', index));
        }
        value.push_str(text);
        previous = Some((index, more_indented));
    }
    let last_break = body.last().is_some_and(|line| line.ends_with('\n'));
    let lines_after = body
        .len()
        .saturating_sub(previous.map_or(1, |(index, _)| index + 1));
    let breaks = lines_after + usize::from(last_break);
    let keep = if header.contains('+') {
        breaks
    } else {
        usize::from(!header.contains('-') && previous.is_some() && breaks > 0)
    };
    value.extend(std::iter::repeat_n('\n', keep));
    value
}

fn is_yaml_block_scalar(header: &str) -> bool {
    matches!(
        header.as_bytes(),
        [b'|' | b'>']
            | [b'|' | b'>', b'+' | b'-' | b'1'..=b'9']
            | [b'|' | b'>', b'+' | b'-', b'1'..=b'9']
            | [b'|' | b'>', b'1'..=b'9', b'+' | b'-']
    )
}

/// The deepest nesting read from front matter, directives and shape data. No
/// Mermaid setting comes near it, and the readers recurse: without a cap,
/// diagram text could overflow the stack, which aborts the process.
const MAX_DEPTH: usize = 64;

/// A tolerant JSON / JSON5 reader: single or double quotes, bare keys.
struct JsonParser {
    s: Vec<char>,
    i: usize,
    /// YAML flow rules: a bare key only ends at a `:` followed by a space or
    /// a flow indicator, so `{shape:circle}` is one key with no value.
    yaml: bool,
    /// Lists and mappings open at `i`, at most [`MAX_DEPTH`].
    depth: usize,
}

impl JsonParser {
    fn new(s: impl Iterator<Item = char>, yaml: bool) -> Self {
        Self {
            s: s.collect(),
            i: 0,
            yaml,
            depth: 0,
        }
    }

    fn ws(&mut self) {
        while self
            .s
            .get(self.i)
            .is_some_and(|c| c.is_whitespace() || *c == ',')
        {
            self.i += 1;
        }
    }

    /// The value at `i`; `None` where it does not parse or nests too deep.
    fn value(&mut self) -> Option<Value> {
        self.depth += 1;
        let value = (self.depth <= MAX_DEPTH)
            .then(|| self.value_unchecked())
            .flatten();
        self.depth -= 1;
        value
    }

    fn value_unchecked(&mut self) -> Option<Value> {
        self.ws();
        match *self.s.get(self.i)? {
            '{' => self.object(),
            '[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&']') {
                        self.i += 1;
                        return Some(Value::List(items));
                    }
                    if self.s.get(self.i) == Some(&'}') {
                        return None;
                    }
                    items.push(self.value()?);
                }
            }
            '"' | '\'' => self.string().map(Value::Str),
            _ => {
                let start = self.i;
                while self
                    .s
                    .get(self.i)
                    .is_some_and(|c| !matches!(c, ',' | '}' | ']'))
                {
                    self.i += 1;
                }
                let raw: String = self.s[start..self.i].iter().collect();
                Some(scalar(&raw))
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        let q = *self.s.get(self.i)?;
        self.i += 1;
        let mut out = String::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                '\\' => {
                    if let Some(&n) = self.s.get(self.i) {
                        out.push(n);
                        self.i += 1;
                    }
                }
                c if c == q => return Some(out),
                c => out.push(c),
            }
        }
        None
    }

    fn object(&mut self) -> Option<Value> {
        self.ws();
        if self.s.get(self.i) != Some(&'{') {
            return None;
        }
        self.i += 1;
        let mut map = BTreeMap::new();
        loop {
            self.ws();
            match *self.s.get(self.i)? {
                '}' => {
                    self.i += 1;
                    return Some(Value::Map(map));
                }
                '"' | '\'' => {
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) == Some(&':') {
                        self.i += 1;
                    }
                    map.insert(k, self.value()?);
                }
                _ => {
                    let start = self.i;
                    let yaml = self.yaml;
                    let is_separator = |s: &[char], i: usize| {
                        s[i] == ':'
                            && (!yaml
                                || s.get(i + 1)
                                    .is_none_or(|n| n.is_whitespace() || "{}[],".contains(*n)))
                    };
                    while self.i < self.s.len()
                        && !is_separator(&self.s, self.i)
                        && !matches!(self.s[self.i], '}' | ',')
                    {
                        self.i += 1;
                    }
                    let k: String = self.s[start..self.i]
                        .iter()
                        .collect::<String>()
                        .trim()
                        .to_string();
                    if self.s.get(self.i) == Some(&':') {
                        self.i += 1;
                        map.insert(k, self.value()?);
                    } else {
                        map.insert(k, Value::Null);
                    }
                }
            }
        }
    }
}

/// Parses the body of a `@{ ... }` shape-data block: a YAML flow mapping on
/// one line, or a block mapping over several lines.
pub(crate) fn parse_shape_data(body: &str) -> Value {
    if body.contains('\n') {
        parse_yaml(body)
    } else {
        let mut p = JsonParser::new(format!("{{{body}}}").chars(), true);
        p.object().unwrap_or(Value::Map(BTreeMap::new()))
    }
}

/// `JSON.parse` of an object, keys in JavaScript property order (integer
/// keys ascending first, then the others in insertion order). Returns `None`
/// where `JSON.parse` throws or the value is not an object.
pub(crate) fn parse_json_object(src: &str) -> Option<Vec<(String, Value)>> {
    let s: Vec<char> = src.chars().collect();
    let mut i = 0;
    let v = strict_json(&s, &mut i, 0)?;
    json_ws(&s, &mut i);
    if i != s.len() {
        return None;
    }
    match v {
        JsonValue::Object(o) => Some(o),
        _ => None,
    }
}

enum JsonValue {
    Plain(Value),
    Object(Vec<(String, Value)>),
}

impl JsonValue {
    fn into_value(self) -> Value {
        match self {
            JsonValue::Plain(v) => v,
            JsonValue::Object(o) => Value::Map(o.into_iter().collect()),
        }
    }
}

fn json_ws(s: &[char], i: &mut usize) {
    while s
        .get(*i)
        .is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
    {
        *i += 1;
    }
}

fn json_string(s: &[char], i: &mut usize) -> Option<String> {
    if s.get(*i) != Some(&'"') {
        return None;
    }
    *i += 1;
    let mut out = String::new();
    loop {
        let c = *s.get(*i)?;
        *i += 1;
        match c {
            '"' => return Some(out),
            '\\' => {
                let e = *s.get(*i)?;
                *i += 1;
                out.push(match e {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let hex: String = s.get(*i..*i + 4)?.iter().collect();
                        *i += 4;
                        let mut cp = u32::from_str_radix(&hex, 16).ok()?;
                        if (0xD800..0xDC00).contains(&cp)
                            && s.get(*i) == Some(&'\\')
                            && s.get(*i + 1) == Some(&'u')
                        {
                            let lo: String = s.get(*i + 2..*i + 6)?.iter().collect();
                            if let Ok(lo) = u32::from_str_radix(&lo, 16) {
                                if (0xDC00..0xE000).contains(&lo) {
                                    *i += 6;
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                }
                            }
                        }
                        char::from_u32(cp).unwrap_or('\u{FFFD}')
                    }
                    _ => return None,
                });
            }
            c if (c as u32) < 0x20 => return None,
            c => out.push(c),
        }
    }
}

fn is_array_index(k: &str) -> bool {
    !k.is_empty()
        && k.bytes().all(|b| b.is_ascii_digit())
        && (k == "0" || !k.starts_with('0'))
        && k.parse::<u32>().is_ok_and(|n| n < u32::MAX)
}

fn strict_json(s: &[char], i: &mut usize, depth: usize) -> Option<JsonValue> {
    if depth > MAX_DEPTH {
        return None;
    }
    json_ws(s, i);
    let c = *s.get(*i)?;
    Some(match c {
        '{' => {
            *i += 1;
            let mut entries: Vec<(String, Value)> = Vec::new();
            json_ws(s, i);
            if s.get(*i) == Some(&'}') {
                *i += 1;
            } else {
                loop {
                    json_ws(s, i);
                    let k = json_string(s, i)?;
                    json_ws(s, i);
                    if s.get(*i) != Some(&':') {
                        return None;
                    }
                    *i += 1;
                    let v = strict_json(s, i, depth + 1)?.into_value();
                    match entries.iter_mut().find(|(ek, _)| *ek == k) {
                        Some(slot) => slot.1 = v,
                        None => entries.push((k, v)),
                    }
                    json_ws(s, i);
                    match s.get(*i)? {
                        ',' => *i += 1,
                        '}' => {
                            *i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            }
            let (mut idx, rest): (Vec<_>, Vec<_>) =
                entries.into_iter().partition(|(k, _)| is_array_index(k));
            idx.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0));
            idx.extend(rest);
            if depth == 0 {
                return Some(JsonValue::Object(idx));
            }
            JsonValue::Plain(Value::Map(idx.into_iter().collect()))
        }
        '[' => {
            *i += 1;
            let mut items = Vec::new();
            json_ws(s, i);
            if s.get(*i) == Some(&']') {
                *i += 1;
            } else {
                loop {
                    items.push(strict_json(s, i, depth + 1)?.into_value());
                    json_ws(s, i);
                    match s.get(*i)? {
                        ',' => *i += 1,
                        ']' => {
                            *i += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
            }
            JsonValue::Plain(Value::List(items))
        }
        '"' => JsonValue::Plain(Value::Str(json_string(s, i)?)),
        't' | 'f' | 'n' => {
            for (word, v) in [
                ("true", Value::Bool(true)),
                ("false", Value::Bool(false)),
                ("null", Value::Null),
            ] {
                let w: Vec<char> = word.chars().collect();
                if s.get(*i..*i + w.len()) == Some(&w[..]) {
                    *i += w.len();
                    return Some(JsonValue::Plain(v));
                }
            }
            return None;
        }
        _ => {
            let start = *i;
            if s.get(*i) == Some(&'-') {
                *i += 1;
            }
            match s.get(*i)? {
                '0' => *i += 1,
                '1'..='9' => {
                    while s.get(*i).is_some_and(char::is_ascii_digit) {
                        *i += 1;
                    }
                }
                _ => return None,
            }
            if s.get(*i) == Some(&'.') {
                *i += 1;
                if !s.get(*i).is_some_and(char::is_ascii_digit) {
                    return None;
                }
                while s.get(*i).is_some_and(char::is_ascii_digit) {
                    *i += 1;
                }
            }
            if matches!(s.get(*i), Some('e' | 'E')) {
                *i += 1;
                if matches!(s.get(*i), Some('+' | '-')) {
                    *i += 1;
                }
                if !s.get(*i).is_some_and(char::is_ascii_digit) {
                    return None;
                }
                while s.get(*i).is_some_and(char::is_ascii_digit) {
                    *i += 1;
                }
            }
            let n: String = s[start..*i].iter().collect();
            JsonValue::Plain(Value::Num(n.parse().ok()?))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_sequences_hold_flow_and_block_mappings() {
        let doc = parse_yaml(
            "p:\n  a:\n    - { row: 1, column: 1 }\n    - row: 3\n      column: 3\n    - x\n  b: [{ row: 2 }]\n",
        );
        let map = |pairs: &[(&str, f64)]| {
            Value::Map(
                pairs
                    .iter()
                    .map(|&(k, v)| (k.to_string(), Value::Num(v)))
                    .collect(),
            )
        };
        assert_eq!(
            doc.path("p.a"),
            Some(&Value::List(vec![
                map(&[("row", 1.0), ("column", 1.0)]),
                map(&[("row", 3.0), ("column", 3.0)]),
                Value::Str("x".into()),
            ]))
        );
        assert_eq!(
            doc.path("p.b"),
            Some(&Value::List(vec![map(&[("row", 2.0)])]))
        );
    }

    #[test]
    fn yaml_quoted_scalars_unescape() {
        let doc = parse_yaml("a: \"say \\\"hi\\\" # not a comment\"\nb: 'it''s'");
        assert_eq!(
            doc.get("a"),
            Some(&Value::Str("say \"hi\" # not a comment".into()))
        );
        assert_eq!(doc.get("b"), Some(&Value::Str("it's".into())));
    }

    #[test]
    fn arrays_stop_at_an_unexpected_object_delimiter() {
        let mut broken = JsonParser::new("{items: [1}".chars(), true);
        assert!(broken.object().is_none());

        let doc = parse_yaml("config: {items: [1, 2]}");
        assert_eq!(
            doc.path("config.items"),
            Some(&Value::List(vec![Value::Num(1.0), Value::Num(2.0)]))
        );
    }

    #[test]
    fn block_scalar_headers_keep_indented_keys_in_the_scalar() {
        let doc = parse_yaml("description: >-\n  case description\n  title: not a diagram title\ntitle: |2-\n  First line\n  Second line");
        assert_eq!(
            doc.get("description").and_then(Value::as_str),
            Some("case description title: not a diagram title")
        );
        assert_eq!(
            doc.get("title").and_then(Value::as_str),
            Some("First line\nSecond line")
        );
    }

    #[test]
    fn yaml_block_scalars_keep_content_and_line_breaks() {
        let source = "---\ntitle: |- # header comment\n  Team #1 dashboard\n\n  Update\n---\nflowchart LR\nA --> B";
        let crate::Diagram::Flowchart(chart) = crate::parse(source).unwrap() else {
            panic!("expected flowchart");
        };
        assert_eq!(chart.title.as_deref(), Some("Team #1 dashboard\n\nUpdate"));

        let doc = parse_yaml("fold: >-\n  first\n  second\n\n  third\n    indented\n\n  fourth\nclip: |\n  # literal\n\nkeep: |2+\n  four\n\nnext: value # comment\n");
        for (key, value) in [
            ("fold", "first second\nthird\n  indented\n\nfourth"),
            ("clip", "# literal\n"),
            ("keep", "four\n\n"),
            ("next", "value"),
        ] {
            assert_eq!(doc.get(key).and_then(Value::as_str), Some(value), "{key}");
        }
        let retained = "---\ntitle: |+\n  last line\n\n---\nflowchart LR\nA --> B";
        let crate::Diagram::Flowchart(chart) = crate::parse(retained).unwrap() else {
            panic!("expected flowchart");
        };
        assert_eq!(chart.title.as_deref(), Some("last line\n\n"));
    }

    #[test]
    fn front_matter_and_directive() {
        let fm = "title: Hello # c\nconfig:\n  theme: default\n  look: classic\n  layout: dagre\n  flowchart:\n    curve: linear";
        let c = DiagramConfig::from_source(
            Some(fm),
            &["init: {'flowchart': {'nodeSpacing': 20}}"],
            "flowchart",
        );
        assert_eq!(c.title.as_deref(), Some("Hello"));
        assert_eq!(c.theme.as_deref(), Some("default"));
        assert_eq!(c.look.as_deref(), Some("classic"));
        assert_eq!(c.layout.as_deref(), Some("dagre"));
        assert_eq!(
            c.lookup("flowchart", "curve").and_then(Value::as_str),
            Some("linear")
        );
        assert_eq!(
            c.lookup("flowchart", "nodeSpacing").and_then(Value::as_f64),
            Some(20.0)
        );
    }

    #[test]
    fn shape_data() {
        let v = parse_shape_data(r#" shape: rect, label: "a, b" "#);
        assert_eq!(v.get("shape").and_then(Value::as_str), Some("rect"));
        assert_eq!(v.get("label").and_then(Value::as_str), Some("a, b"));
        let v = parse_shape_data("\n  shape: diam\n  label: Is it?\n");
        assert_eq!(v.get("label").and_then(Value::as_str), Some("Is it?"));
    }
}
