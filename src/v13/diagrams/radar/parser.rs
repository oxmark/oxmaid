//! The radar parser. Ports `src/parser/{lexer,tokens,parser,normalise}.ts` of
//! `@mermaid-js/diagram-radar`. Every error diagnostic is a rejected source.

use std::collections::{HashMap, HashSet};

use super::{Named, RadarCurve, RadarModel, RadarOptions, MAX_TICKS};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::parser::common_values::{is_markdown_string, unquote};
use crate::v13::shared::parser::rule::{
    self, Scanner, TextValues, Tokens, EOF, FIRST_DIAGRAM_KIND, NEWLINE, TITLE,
};
use crate::Result;

const F: u16 = FIRST_DIAGRAM_KIND;
const RADAR_BETA_COLON: u16 = F;
const RADAR_BETA: u16 = F + 1;
const SHOW_LEGEND: u16 = F + 2;
const GRATICULE: u16 = F + 3;
const CURVE: u16 = F + 4;
const TICKS: u16 = F + 5;
const AXIS: u16 = F + 6;
const MAX: u16 = F + 7;
const MIN: u16 = F + 8;
const COLON: u16 = F + 9;
const COMMA: u16 = F + 10;
const LBRACKET: u16 = F + 11;
const RBRACKET: u16 = F + 12;
const LBRACE: u16 = F + 13;
const RBRACE: u16 = F + 14;
const GRATICULE_VALUE: u16 = F + 15;
const BOOLEAN: u16 = F + 16;
const NUMBER: u16 = F + 20;
const STRING: u16 = F + 21;
const ID: u16 = F + 22;
const RADAR: u16 = F + 24;

const WORDS: [(&str, u16); 7] = [
    ("showLegend", SHOW_LEGEND),
    ("graticule", GRATICULE),
    ("curve", CURVE),
    ("ticks", TICKS),
    ("axis", AXIS),
    ("max", MAX),
    ("min", MIN),
];

const TERMINALS: [(&str, u16); 4] = [
    ("circle", GRATICULE_VALUE),
    ("polygon", GRATICULE_VALUE),
    ("true", BOOLEAN),
    ("false", BOOLEAN),
];

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `idEnd`: `\w` then `[\w-]*` ending on a `\w`.
pub(crate) fn id_end(text: &str, p: usize) -> usize {
    let b = text.as_bytes();
    let mut j = p + 1;
    let mut end = j;
    while j < b.len() {
        if is_word(b[j]) {
            j += 1;
            end = j;
        } else if b[j] == b'-' {
            j += 1;
        } else {
            break;
        }
    }
    end
}

/// NUMBER: FLOAT or INT, with the regex's backtracking.
fn number(s: &Scanner<'_>, p: usize) -> Option<usize> {
    let b = s.text.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let d = s.digits(p);
    if at(d) == b'.' && at(d + 1).is_ascii_digit() {
        let f = s.digits(d + 1);
        if at(f) != b'.' {
            return Some(f);
        }
        if f - (d + 1) >= 2 {
            return Some(f - 1);
        }
    }
    if at(p) == b'0' {
        return Some(p + 1);
    }
    if at(d) != b'.' {
        return Some(d);
    }
    (d - p >= 2).then(|| d - 1)
}

fn is_space_at(text: &str, q: usize) -> bool {
    text[q..]
        .chars()
        .next()
        .is_some_and(crate::v13::core::preprocess::is_space)
}

fn lex(src: &str, from: usize) -> std::result::Result<Vec<rule::Token>, usize> {
    let seen = std::cell::Cell::new(false);
    let scan = |s: &Scanner<'_>, p: usize| -> Option<(u16, usize)> {
        let r = scan_at(s, p, seen.get());
        if r.is_some() {
            seen.set(true);
        }
        r
    };
    rule::lex(src, from, scan)
}

fn scan_at(s: &Scanner<'_>, p: usize, seen: bool) -> Option<(u16, usize)> {
    let text = s.text;
    let b = text.as_bytes();
    let c = b[p];
    let rest = &text[p..];
    // keywords
    if let Some(after) = rest.strip_prefix("radar-beta") {
        let q = p + 10;
        if b.get(q) == Some(&b':') {
            return Some((RADAR_BETA_COLON, q + 1));
        }
        let ok = q >= b.len() || is_space_at(text, q) || after.starts_with("%%");
        if ok {
            return Some((RADAR_BETA, q));
        }
    } else {
        if !seen && rest.starts_with("radar") {
            let q = p + 5;
            let ok =
                q >= b.len() || b[q] == b':' || is_space_at(text, q) || rest[5..].starts_with("%%");
            if ok {
                return Some((RADAR, q));
            }
        }
        for (word, kind) in WORDS {
            if !rest.starts_with(word) {
                continue;
            }
            let q = p + word.len();
            let end = id_end(text, p);
            return Some(if end > q { (ID, end) } else { (kind, q) });
        }
    }
    let punct = match c {
        b':' => Some(COLON),
        b',' => Some(COMMA),
        b'[' => Some(LBRACKET),
        b']' => Some(RBRACKET),
        b'{' => Some(LBRACE),
        b'}' => Some(RBRACE),
        _ => None,
    };
    if let Some(k) = punct {
        return Some((k, p + 1));
    }
    for (word, kind) in TERMINALS {
        if rest.starts_with(word) {
            return Some((kind, p + word.len()));
        }
    }
    if let Some(t) = s.accessibility(p) {
        return Some(t);
    }
    if c.is_ascii_digit() {
        if let Some(e) = number(s, p) {
            return Some((NUMBER, e));
        }
    }
    if c == b'"' || c == b'\'' {
        if let Some(e) = s.string(p) {
            return Some((STRING, e));
        }
    }
    if is_word(c) {
        return Some((ID, id_end(text, p)));
    }
    None
}

struct Curve {
    head: Named,
    name: String,
    /// `(axis, value)`; `axis` is `None` for a positional entry.
    entries: Vec<(Option<String>, f64)>,
}

/// `parseRadar`.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<RadarModel> {
    let tokens = lex(src, pre.body_start)
        .map_err(|at| syntax_error(src, at, "Unexpected character in a radar chart"))?;
    let mut t = Tokens::new(src, tokens);
    let fail =
        |t: &Tokens<'_>| syntax_error(src, t.token().start, "Unexpected token in a radar chart");
    t.skip_newlines();
    match t.kind() {
        RADAR | RADAR_BETA => {
            t.i += 1;
            t.accept(COLON);
        }
        RADAR_BETA_COLON => t.i += 1,
        _ => return Err(fail(&t)),
    }
    let mut texts = TextValues::default();
    let mut title_ast: Option<String> = None;
    let mut axes: Vec<(String, Named)> = Vec::new();
    let mut curves: Vec<Curve> = Vec::new();
    let mut show_legend: Option<bool> = None;
    let mut ticks: Option<f64> = None;
    let mut max: Option<f64> = None;
    let mut min: Option<f64> = None;
    let mut polygon: Option<bool> = None;

    // `("[" STRING "]")?`
    let label = |t: &mut Tokens<'_>, name: &str| -> Result<(String, bool)> {
        if t.accept(LBRACKET).is_none() {
            return Ok((name.to_string(), false));
        }
        let s = t.accept(STRING).ok_or_else(|| fail(t))?;
        let raw = t.raw(s);
        t.accept(RBRACKET).ok_or_else(|| fail(t))?;
        Ok((unquote(raw), is_markdown_string(raw)))
    };
    let count = |n: usize| -> Result<()> {
        if n > limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} axes and curves.",
                limits.max_nodes
            )));
        }
        Ok(())
    };

    loop {
        let k = t.kind();
        match k {
            EOF => break,
            NEWLINE => t.i += 1,
            AXIS => {
                t.i += 1;
                loop {
                    let n = t.accept(ID).ok_or_else(|| fail(&t))?;
                    let name = t.raw(n).to_string();
                    let (l, markdown) = label(&mut t, &name)?;
                    let ast_id = t.id(&format!("axis:{name}"));
                    axes.push((
                        name,
                        Named {
                            label: l,
                            markdown,
                            ast_id,
                        },
                    ));
                    count(axes.len() + curves.len())?;
                    if t.accept(COMMA).is_none() {
                        break;
                    }
                }
            }
            CURVE => {
                t.i += 1;
                loop {
                    let n = t.accept(ID).ok_or_else(|| fail(&t))?;
                    let name = t.raw(n).to_string();
                    let (l, markdown) = label(&mut t, &name)?;
                    t.accept(LBRACE).ok_or_else(|| fail(&t))?;
                    let ast_id = t.id(&format!("curve:{name}"));
                    t.skip_newlines();
                    let detailed = match t.kind() {
                        NUMBER => false,
                        ID => true,
                        _ => return Err(fail(&t)),
                    };
                    let mut entries = Vec::new();
                    loop {
                        if detailed {
                            let a = t.accept(ID).ok_or_else(|| fail(&t))?;
                            let axis = t.raw(a).to_string();
                            t.accept(COLON);
                            let v = t.accept(NUMBER).ok_or_else(|| fail(&t))?;
                            entries.push((Some(axis), js_number_of(t.raw(v))));
                        } else {
                            let v = t.accept(NUMBER).ok_or_else(|| fail(&t))?;
                            entries.push((None, js_number_of(t.raw(v))));
                        }
                        if t.accept(COMMA).is_none() {
                            break;
                        }
                        t.skip_newlines();
                    }
                    t.skip_newlines();
                    t.accept(RBRACE).ok_or_else(|| fail(&t))?;
                    curves.push(Curve {
                        head: Named {
                            label: l,
                            markdown,
                            ast_id,
                        },
                        name,
                        entries,
                    });
                    count(axes.len() + curves.len())?;
                    if t.accept(COMMA).is_none() {
                        break;
                    }
                }
            }
            SHOW_LEGEND | TICKS | MAX | MIN | GRATICULE => {
                let mut k = k;
                loop {
                    let name = match k {
                        SHOW_LEGEND => "showLegend",
                        TICKS => "ticks",
                        MAX => "max",
                        MIN => "min",
                        GRATICULE => "graticule",
                        _ => return Err(fail(&t)),
                    };
                    t.i += 1;
                    let want = match k {
                        SHOW_LEGEND => BOOLEAN,
                        GRATICULE => GRATICULE_VALUE,
                        _ => NUMBER,
                    };
                    let v = t.accept(want).ok_or_else(|| fail(&t))?;
                    let raw = t.raw(v);
                    match k {
                        SHOW_LEGEND => show_legend = Some(raw == "true"),
                        GRATICULE => polygon = Some(raw == "polygon"),
                        TICKS => ticks = Some(js_number_of(raw)),
                        MAX => max = Some(js_number_of(raw)),
                        _ => min = Some(js_number_of(raw)),
                    }
                    t.id(&format!("opt:{name}"));
                    if t.accept(COMMA).is_none() {
                        break;
                    }
                    k = t.kind();
                }
            }
            _ => {
                let j = t.i;
                if !texts.read(&t, j) {
                    return Err(fail(&t));
                }
                let word = match t.tokens[j].kind {
                    TITLE => "title",
                    rule::ACC_TITLE => "accTitle",
                    _ => "accDescr",
                };
                let id = t.id(word);
                if word == "title" {
                    title_ast = Some(id);
                }
                t.i += 1;
                if !t.line_end() {
                    return Err(fail(&t));
                }
            }
        }
    }

    // normalise
    let names: HashSet<&str> = axes.iter().map(|(n, _)| n.as_str()).collect();
    let mut out_curves = Vec::with_capacity(curves.len());
    for c in curves {
        let detailed = c.entries.first().is_some_and(|e| e.0.is_some());
        if !detailed {
            out_curves.push(RadarCurve {
                head: c.head,
                entries: c.entries.into_iter().map(|e| e.1).collect(),
            });
            continue;
        }
        if axes.is_empty() {
            return Err(syntax_error(
                src,
                0,
                "Axes must be populated before curves for reference entries",
            ));
        }
        let _ = &names;
        let mut first: HashMap<&str, f64> = HashMap::new();
        for (a, v) in &c.entries {
            if let Some(a) = a {
                first.entry(a.as_str()).or_insert(*v);
            }
        }
        let mut entries = Vec::with_capacity(axes.len());
        for (name, axis) in &axes {
            match first.get(name.as_str()) {
                Some(&v) => entries.push(v),
                None => {
                    return Err(syntax_error(
                        src,
                        0,
                        format!("Missing entry for axis {} (curve {})", axis.label, c.name),
                    ))
                }
            }
        }
        out_curves.push(RadarCurve {
            head: c.head,
            entries,
        });
    }
    let mut ticks = ticks.unwrap_or(5.0);
    if ticks > MAX_TICKS {
        ticks = MAX_TICKS;
    }
    let title_ast_id = if texts.title.is_empty() {
        None
    } else {
        title_ast
    };
    Ok(RadarModel {
        axes: axes.into_iter().map(|(_, a)| a).collect(),
        curves: out_curves,
        options: RadarOptions {
            show_legend: show_legend.unwrap_or(true),
            ticks,
            max,
            min: min.unwrap_or(0.0),
            polygon: polygon.unwrap_or(false),
        },
        title: texts.title(pre),
        title_ast_id,
        acc_title: texts.acc_title,
        acc_descr: texts.acc_descr,
    })
}
