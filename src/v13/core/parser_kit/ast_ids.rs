//! `core/src/parser-kit/ast.ts`: the semantic AST ids (`n:A`, `n:A@2`, `e:A>B#2`, `s:one`,
//! `style:1`) a diagram writes as `data-ast`.

use std::collections::HashMap;

/// `esc`: `%`, `>`, `@` and `#` in a name as `%XX`.
pub(crate) fn esc(name: &str) -> std::borrow::Cow<'_, str> {
    if !name.contains(['%', '>', '@', '#']) {
        return name.into();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out.into()
}

/// `nodeId`: `n:<name>`.
pub(crate) fn node_id(name: &str) -> String {
    format!("n:{}", esc(name))
}

/// `AstIds`: the ids of one parse, which depend on call order.
#[derive(Debug, Default)]
pub(crate) struct AstIds {
    nodes: HashMap<String, u32>,
    edges: HashMap<(String, String), u32>,
    subgraphs: HashMap<String, u32>,
    statements: HashMap<&'static str, u32>,
}

fn bump<K: std::hash::Hash + Eq>(seen: &mut HashMap<K, u32>, key: K) -> u32 {
    let n = seen.entry(key).or_insert(0);
    *n += 1;
    *n
}

impl AstIds {
    /// `n:<name>`, then `n:<name>@2`, … for later mentions.
    pub(crate) fn node(&mut self, name: &str) -> String {
        let n = bump(&mut self.nodes, name.to_string());
        let id = node_id(name);
        if n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// `e:<from>><to>`, then `#2`, … for parallel edges.
    pub(crate) fn edge(&mut self, from: &str, to: &str) -> String {
        let n = bump(&mut self.edges, (from.to_string(), to.to_string()));
        let id = format!("e:{}>{}", esc(from), esc(to));
        if n == 1 {
            id
        } else {
            format!("{id}#{n}")
        }
    }

    /// `s:<id>`, then `@2`, … when the same subgraph id opens again.
    pub(crate) fn subgraph(&mut self, name: &str) -> String {
        let n = bump(&mut self.subgraphs, name.to_string());
        let id = format!("s:{}", esc(name));
        if n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// `<kind>:<n>`: the 1-based ordinal among the statements of `kind`.
    pub(crate) fn statement(&mut self, kind: &'static str) -> String {
        format!("{kind}:{}", bump(&mut self.statements, kind))
    }
}
