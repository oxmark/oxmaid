//! A port of the parts of stylis 4.4 Mermaid 12.3 compiles its stylesheets
//! with (`compile`, then `serialize` with `stringify`), plus Mermaid's
//! `compileCSS` namespacing. The output is the minified CSS Mermaid writes
//! in each SVG's `<style>` element.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Rule,
    Decl,
    Comment,
    /// An at-rule, by name (`@keyframes`, `@media`...).
    At,
}

#[derive(Debug)]
struct Node {
    value: String,
    ty: Ty,
    /// The at-rule name (`@keyframes`) for `Ty::At`.
    at: String,
    /// Selectors of a rule; the property of a declaration.
    props: Vec<String>,
    /// Node list id of the children.
    children: usize,
    parent: Option<usize>,
}

struct Stylis {
    chars: Vec<char>,
    position: usize,
    character: u32,
    /// Blocks and parentheses open, at most [`MAX_DEPTH`].
    depth: usize,
    nodes: Vec<Node>,
    lists: Vec<Vec<usize>>,
    points: Vec<i64>,
}

fn code(c: char) -> u32 {
    c as u32
}

fn token(t: u32) -> u8 {
    match t {
        0 | 9 | 10 | 13 | 32 => 5,
        33 | 43 | 44 | 47 | 62 | 64 | 126 | 59 | 123 | 125 => 4,
        58 => 3,
        34 | 39 | 40 | 91 => 2,
        41 | 93 => 1,
        _ => 0,
    }
}

fn from(c: u32) -> char {
    char::from_u32(c).unwrap_or('\u{fffd}')
}

/// `String.prototype.slice` on chars.
fn substr(s: &str, begin: i64, end: Option<i64>) -> String {
    if s.is_ascii() {
        // One char per byte: slice the string itself, without a char vector.
        let n = s.len() as i64;
        let norm = |i: i64| if i < 0 { (n + i).max(0) } else { i.min(n) };
        let (b, e) = (norm(begin), end.map_or(n, norm));
        return if b >= e {
            String::new()
        } else {
            s[b as usize..e as usize].to_owned()
        };
    }
    let v: Vec<char> = s.chars().collect();
    let n = v.len() as i64;
    let norm = |i: i64| if i < 0 { (n + i).max(0) } else { i.min(n) };
    let b = norm(begin);
    let e = end.map_or(n, norm);
    if b >= e {
        return String::new();
    }
    v[b as usize..e as usize].iter().collect()
}

fn strlen(s: &str) -> i64 {
    s.chars().count() as i64
}

fn charat(s: &str, i: i64) -> u32 {
    if i < 0 {
        return 0;
    }
    s.chars().nth(i as usize).map_or(0, code)
}

impl Stylis {
    fn next(&mut self) -> u32 {
        self.character = if self.position < self.chars.len() {
            let c = code(self.chars[self.position]);
            self.position += 1;
            c
        } else {
            0
        };
        self.character
    }

    fn prev(&mut self) -> u32 {
        self.character = if self.position > 0 {
            self.position -= 1;
            code(self.chars[self.position])
        } else {
            0
        };
        self.character
    }

    fn peek(&self) -> u32 {
        self.chars.get(self.position).map_or(0, |&c| code(c))
    }

    fn slice(&self, begin: usize, end: usize) -> String {
        let end = end.min(self.chars.len());
        if begin >= end {
            return String::new();
        }
        self.chars[begin..end].iter().collect()
    }

    fn delimit(&mut self, t: u32) -> String {
        let start = self.position - 1;
        let close = match t {
            91 => t + 2,
            40 => t + 1,
            _ => t,
        };
        let end = self.delimiter(close);
        self.slice(start, end).trim().to_string()
    }

    fn whitespace(&mut self, t: u32) -> &'static str {
        loop {
            let c = self.peek();
            self.character = c;
            if c != 0 && c < 33 {
                self.next();
            } else {
                break;
            }
        }
        if token(t) > 2 || token(self.character) > 3 {
            ""
        } else {
            " "
        }
    }

    fn escaping(&mut self, index: usize, mut count: u32) -> String {
        loop {
            count -= 1;
            if count == 0 || self.next() == 0 {
                break;
            }
            let c = self.character;
            if !(48..=102).contains(&c) || (58..65).contains(&c) || (71..97).contains(&c) {
                break;
            }
        }
        let extra = usize::from(count < 6 && self.peek() == 32 && self.next() == 32);
        self.slice(index, self.position + extra)
    }

    fn delimiter(&mut self, t: u32) -> usize {
        if !self.enter() {
            return self.position;
        }
        while self.next() != 0 {
            let c = self.character;
            if c == t {
                break;
            }
            match c {
                34 | 39 => {
                    if t != 34 && t != 39 {
                        self.delimiter(c);
                    }
                }
                40 => {
                    if t == 41 {
                        self.delimiter(t);
                    }
                }
                92 => {
                    self.next();
                }
                _ => {}
            }
        }
        self.depth -= 1;
        self.position
    }

    /// Opens a nested block. Past [`MAX_DEPTH`] it refuses and skips the rest
    /// of the stylesheet: the parser recurses, and `themeCSS` is diagram text.
    fn enter(&mut self) -> bool {
        if self.depth == MAX_DEPTH {
            self.position = self.chars.len();
            return false;
        }
        self.depth += 1;
        true
    }

    fn commenter(&mut self, t: u32, index: usize) -> String {
        while self.next() != 0 {
            if t + self.character == 47 + 10 {
                break;
            }
            if t + self.character == 42 + 42 && self.peek() == 47 {
                break;
            }
        }
        let body = self.slice(index, self.position - 1);
        let last = if t == 47 { t } else { self.next() };
        format!("/*{body}*{}", from(last))
    }

    fn identifier(&mut self, index: usize) -> String {
        while token(self.peek()) == 0 {
            self.next();
        }
        self.slice(index, self.position)
    }

    fn list(&mut self) -> usize {
        self.lists.push(Vec::new());
        self.lists.len() - 1
    }

    fn node(
        &mut self,
        value: String,
        parent: Option<usize>,
        ty: Ty,
        at: String,
        props: Vec<String>,
        children: usize,
    ) -> usize {
        self.nodes.push(Node {
            value,
            ty,
            at,
            props,
            children,
            parent,
        });
        self.nodes.len() - 1
    }

    #[allow(clippy::too_many_arguments)]
    fn ruleset(
        &mut self,
        value: &str,
        parent: Option<usize>,
        index: usize,
        offset: i64,
        rules: &[String],
        ty: &str,
        children: usize,
    ) -> usize {
        let mut post = offset - 1;
        let blank = [String::new()];
        let rule: &[String] = if offset == 0 { rules } else { &blank };
        let mut props = Vec::new();
        for &j in self.points.iter().take(index) {
            let y = substr(value, post + 1, Some(j.abs()));
            post = j.abs();
            for r in rule {
                let z = if j > 0 {
                    format!("{r} {y}")
                } else {
                    y.replace("&\u{c}", r)
                };
                let z = z.trim().to_string();
                if !z.is_empty() {
                    props.push(z);
                }
            }
        }
        let (t, at) = if offset == 0 {
            (Ty::Rule, String::new())
        } else {
            (Ty::At, ty.to_string())
        };
        self.node(value.to_string(), parent, t, at, props, children)
    }

    fn declaration(&mut self, value: String, parent: Option<usize>, length: i64, siblings: usize) {
        let prop = substr(&value, 0, Some(length));
        let id = self.node(
            value,
            parent,
            Ty::Decl,
            String::new(),
            vec![prop],
            usize::MAX,
        );
        self.lists[siblings].push(id);
    }

    #[allow(clippy::too_many_arguments)]
    fn parse(
        &mut self,
        parent: Option<usize>,
        rules: Vec<String>,
        rulesets: usize,
        pseudo: i64,
        declarations: usize,
    ) {
        if !self.enter() {
            return;
        }
        let mut index = 0usize;
        let mut offset: i64 = 0;
        let mut length = pseudo;
        let mut property = 0u32;
        let mut previous;
        let mut variable: i64 = 1;
        let mut scanning = true;
        let mut ampersand: i64 = 1;
        let mut parens: i64 = 0;
        let mut character: u32 = 0;
        let mut ty = String::new();
        let mut characters = String::new();
        let set_point = |points: &mut Vec<i64>, index: &mut usize, v: i64| {
            if points.len() <= *index {
                points.resize(*index + 1, 0);
            }
            points[*index] = v;
            *index += 1;
        };
        while scanning {
            previous = character;
            character = self.next();
            let c = character;
            if c == 40 {
                if previous != 108 && charat(&characters, length - 1) == 58 {
                    parens += 1;
                    characters.push('(');
                } else {
                    let d = self.delimit(c);
                    characters.push_str(&d);
                }
                continue;
            }
            if c == 41 {
                parens -= 1;
                characters.push(')');
                continue;
            }
            if c == 34 || c == 39 || c == 91 {
                let d = self.delimit(c);
                characters.push_str(&d);
                continue;
            }
            if c == 9 || c == 10 || c == 13 || c == 32 {
                if parens > 0 {
                    characters.push(from(c));
                } else {
                    let w = self.whitespace(previous);
                    characters.push_str(w);
                }
                continue;
            }
            if c == 92 {
                let e = self.escaping(self.position - 1, 7);
                characters.push_str(&e);
                continue;
            }
            if c == 47 {
                match self.peek() {
                    42 | 47 => {
                        let t = self.next();
                        let pos = self.position;
                        let body = self.commenter(t, pos);
                        let id = self.node(
                            body,
                            parent,
                            Ty::Comment,
                            String::new(),
                            Vec::new(),
                            usize::MAX,
                        );
                        self.lists[declarations].push(id);
                        let peek = self.peek();
                        if (token(if previous == 0 { 1 } else { previous }) == 5
                            || token(if peek == 0 { 1 } else { peek }) == 5)
                            && !characters.is_empty()
                            && !characters.ends_with(' ')
                        {
                            characters.push(' ');
                        }
                    }
                    _ => characters.push('/'),
                }
                continue;
            }
            let brace = i64::from(c) == 123 * variable;
            if brace || i64::from(c) == 125 * variable || c == 59 || c == 0 {
                if brace {
                    set_point(
                        &mut self.points,
                        &mut index,
                        strlen(&characters) * ampersand,
                    );
                }
                if parens > 0 && c != 0 {
                    characters.push(from(c));
                    continue;
                }
                let decl = c == 0 || c == 125 || i64::from(c) == 59 + offset;
                if c == 0 || c == 125 {
                    scanning = false;
                }
                if decl {
                    if ampersand == -1 {
                        characters = characters.replace('\u{c}', "");
                    }
                    if property > 0 && (strlen(&characters) - length != 0 || variable == 0) {
                        if property > 32 {
                            self.declaration(
                                characters.clone() + ";",
                                parent,
                                length - 1,
                                declarations,
                            );
                        } else {
                            let v = characters.replacen(' ', "", 1) + ";";
                            self.declaration(v, parent, length - 2, declarations);
                        }
                    }
                } else {
                    if c == 59 {
                        characters.push(';');
                    }
                    let props_children = self.list();
                    let reference = self.ruleset(
                        &characters,
                        parent,
                        index,
                        offset,
                        &rules,
                        &ty,
                        props_children,
                    );
                    self.lists[rulesets].push(reference);
                    if c == 123 {
                        let props = self.nodes[reference].props.clone();
                        if offset == 0 {
                            self.parse(Some(reference), props, rulesets, length, props_children);
                        } else {
                            // Nested at-rules (`@media`...) are flattened like
                            // the others: Mermaid's stylesheets only use
                            // `@keyframes`.
                            self.parse(
                                Some(reference),
                                vec![String::new()],
                                props_children,
                                0,
                                props_children,
                            );
                        }
                    }
                }
                index = 0;
                offset = 0;
                property = 0;
                variable = 1;
                ampersand = 1;
                ty.clear();
                characters.clear();
                length = pseudo;
                continue;
            }
            if c == 58 {
                length = 1 + strlen(&characters);
                property = previous;
            }
            if variable < 1 {
                if c == 123 {
                    variable -= 1;
                } else if c == 125 {
                    let was = variable;
                    variable += 1;
                    if was == 0 && self.prev() == 125 {
                        continue;
                    }
                }
            }
            characters.push(from(c));
            match i64::from(c) * variable {
                38 => {
                    ampersand = if offset > 0 {
                        1
                    } else {
                        characters.push('\u{c}');
                        -1
                    };
                }
                44 => {
                    if parens <= 0 {
                        set_point(
                            &mut self.points,
                            &mut index,
                            (strlen(&characters) - 1) * ampersand,
                        );
                        ampersand = 1;
                    }
                }
                64 => {
                    if self.peek() == 45 {
                        let n = self.next();
                        let d = self.delimit(n);
                        characters.push_str(&d);
                    }
                    let id = self.identifier(self.position);
                    characters.push_str(&id);
                    ty = characters.clone();
                    offset = strlen(&ty);
                    length = offset;
                    character += 1;
                }
                45 if previous == 45 && strlen(&characters) == 2 => variable = 0,
                _ => {}
            }
        }
        self.depth -= 1;
    }

    fn stringify(&mut self, list: usize, namespace: &str) -> String {
        let mut out = String::new();
        for i in 0..self.lists[list].len() {
            let id = self.lists[list][i];
            out.push_str(&self.element(id, namespace));
        }
        out
    }

    fn element(&mut self, id: usize, namespace: &str) -> String {
        // Mermaid's `addNamespace` middleware.
        match self.nodes[id].ty {
            Ty::Rule => {
                let in_keyframes = self.nodes[id].parent.is_some_and(|p| {
                    self.nodes[p].ty == Ty::At && self.nodes[p].at == "@keyframes"
                });
                if !in_keyframes {
                    let children = self.nodes[id].children;
                    let only_inherited = self.lists[children].iter().all(|&c| {
                        self.nodes[c].ty == Ty::Decl
                            && matches!(
                                self.nodes[c].props[0].as_str(),
                                "font-family" | "font-size" | "fill"
                            )
                    });
                    let props = std::mem::take(&mut self.nodes[id].props);
                    self.nodes[id].props = props
                        .into_iter()
                        .map(|p| {
                            if p == namespace && only_inherited {
                                return p;
                            }
                            let done = (p.starts_with(&format!("{namespace} "))
                                || p.starts_with(&format!("{namespace}>")))
                                && !p.starts_with(&format!("{namespace} ||"));
                            if done {
                                p
                            } else {
                                format!("{namespace} {p}")
                            }
                        })
                        .collect();
                }
            }
            Ty::At => {
                const ALLOWED: &[&str] = &[
                    "@media",
                    "@supports",
                    "@layer",
                    "@scope",
                    "@container",
                    "@starting-style",
                    "@keyframes",
                ];
                if !ALLOWED.contains(&self.nodes[id].at.as_str()) {
                    self.nodes[id].ty = Ty::Comment;
                }
            }
            _ => {}
        }
        // stylis `stringify`.
        let node = &self.nodes[id];
        match node.ty {
            Ty::Decl => node.value.clone(),
            Ty::Comment => String::new(),
            Ty::At if node.at == "@keyframes" => {
                let (value, children) = (node.value.clone(), node.children);
                let inner = self.stringify(children, namespace);
                format!("{value}{{{inner}}}")
            }
            Ty::At | Ty::Rule => {
                let value = if node.ty == Ty::Rule {
                    let v = node.props.join(",");
                    if v.is_empty() {
                        return String::new();
                    }
                    v
                } else {
                    node.value.clone()
                };
                let children = node.children;
                let inner = self.stringify(children, namespace);
                if inner.is_empty() {
                    String::new()
                } else {
                    format!("{value}{{{inner}}}")
                }
            }
        }
    }
}

/// Mermaid's `compileCSS(namespace, css)`: compiles nested CSS under
/// `namespace` (`#id`) to the minified stylesheet of a rendered SVG.
pub(crate) fn compile(namespace: &str, css: &str) -> String {
    // Diagrams of one theme share their stylesheet but not their id, so the
    // stylesheet is compiled once under a placeholder id and the id is put
    // in afterwards. That gives the same text only when the id is a plain
    // CSS identifier that the stylesheet itself never mentions: the
    // compiler compares selectors with the id.
    let plain = namespace.len() > 1
        && namespace.starts_with('#')
        && namespace[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let (id, mark) = (&namespace[1..], &PLACEHOLDER[1..]);
    if !plain || id.contains(mark) || mark.contains(id) || css.contains(mark) {
        return compile_uncached(namespace, css);
    }
    // The stylesheet may name the id itself (`url(#id-drop-shadow)`): it is
    // renamed along with the namespace, which keeps every comparison the
    // compiler makes between selectors and the id.
    let renamed;
    let css = if css.contains(id) {
        renamed = css.replace(id, mark);
        &renamed[..]
    } else {
        css
    };
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let cached = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(css)
        .cloned();
    let compiled = cached.unwrap_or_else(|| {
        let compiled = compile_uncached(PLACEHOLDER, css);
        let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        // Themes and user styles are few; bound the cache all the same.
        if cache.len() >= CACHE_ENTRIES {
            cache.clear();
        }
        cache.insert(css.to_owned(), compiled.clone());
        compiled
    });
    compiled.replace(mark, id)
}

/// The id stylesheets are compiled under before the real id is put in.
const PLACEHOLDER: &str = "#stylesheet-placeholder-7f3a";
/// The deepest nesting of blocks and parentheses compiled.
const MAX_DEPTH: usize = 128;

/// The most stylesheets kept compiled.
const CACHE_ENTRIES: usize = 64;

fn compile_uncached(namespace: &str, css: &str) -> String {
    let src = format!("{namespace}{{{css}}}");
    let mut st = Stylis {
        chars: src.chars().collect(),
        position: 0,
        character: 0,
        depth: 0,
        nodes: Vec::new(),
        lists: Vec::new(),
        points: vec![0],
    };
    let root = st.list();
    st.parse(None, vec![String::new()], root, 0, root);
    st.stringify(root, namespace)
}

/// `#` and the SVG id as `CSS.escape` writes it (Mermaid 12.4 scopes its
/// stylesheets with `#${escapeCssIdentifier(id)}`, so an id that starts with
/// a digit still selects its diagram).
pub(crate) fn id_selector(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 1);
    out.push('#');
    let first_dash = id.starts_with('-');
    for (i, c) in id.chars().enumerate() {
        let code = c as u32;
        if code == 0 {
            out.push('\u{FFFD}');
        } else if code <= 0x1f
            || code == 0x7f
            || (c.is_ascii_digit() && (i == 0 || (i == 1 && first_dash)))
        {
            out.push_str(&format!("\\{code:x} "));
        } else if i == 0 && c == '-' && id.len() == 1 {
            out.push_str("\\-");
        } else if code >= 0x80 || c == '-' || c == '_' || c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::compile;

    #[test]
    fn cached_stylesheets_match_a_fresh_compile() {
        let css = "& { fill: #333 }\n .node rect { stroke: red }\n & > g { x: 1 }\n @media (x) { .a { b: c } }";
        for id in ["#a", "#mermaid-0", "#my_svg-12", "#a", "#mermaid-0"] {
            assert_eq!(compile(id, css), super::compile_uncached(id, css), "{id}");
        }
        // Ids the placeholder cannot stand for take the direct path.
        let mentions = "#d .x { a: b }\n & { c: d }";
        assert_eq!(
            compile("#d", mentions),
            super::compile_uncached("#d", mentions)
        );
        assert_eq!(compile("#a.b", css), super::compile_uncached("#a.b", css));
    }

    #[test]
    fn compiles_like_stylis() {
        let css = "& {\n    font-family: \"trebuchet ms\", verdana;\n    font-size: 16px;\n    fill: #333\n  }\n  @keyframes dash {\n    to {\n      stroke-dashoffset: 0;\n    }\n  }\n  & .edge-animation-slow {\n    stroke-dasharray: 9,5 !important;\n    animation: dash 50s linear infinite;\n  }\n  .edge-pattern-dotted {\n    stroke-dasharray: 2;\n  }\n  /* comment */\n  [data-look=\"neo\"].node rect, [data-look=\"neo\"].cluster rect {\n    filter: drop-shadow( 1px 2px 2px rgba(185,185,185,1));\n  }\n   & p {\n    margin: 0\n   }\n";
        assert_eq!(
            compile("#d", css),
            "#d{font-family:\"trebuchet ms\",verdana;font-size:16px;fill:#333;}@keyframes dash{to{stroke-dashoffset:0;}}#d .edge-animation-slow{stroke-dasharray:9,5!important;animation:dash 50s linear infinite;}#d .edge-pattern-dotted{stroke-dasharray:2;}#d [data-look=\"neo\"].node rect,#d [data-look=\"neo\"].cluster rect{filter:drop-shadow( 1px 2px 2px rgba(185,185,185,1));}#d p{margin:0;}"
        );
    }
}
