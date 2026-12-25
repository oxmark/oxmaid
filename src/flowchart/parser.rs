//! Hand-written flowchart parser.
//!
//! It follows Mermaid 12.3's Jison grammar (`flow.jison`) and the semantics
//! of `flowDb.ts`, but is written by hand: one statement at a time, with a
//! character cursor, so that errors carry an exact line and column. Where
//! Mermaid rejects odd input that is harmless (brackets inside an unquoted
//! label, for instance) this parser is more lenient.

use std::collections::HashMap;

use super::{
    Arrow, ClassDef, Direction, Edge, EdgeEnd, Flowchart, LabelType, Node, NodeShape, Stroke,
    StyleProp, Subgraph,
};
use crate::config::{self, DiagramConfig, Value};
use crate::error::{Error, ErrorKind};
use crate::source::{self, Line};
use crate::Result;

/// Mermaid caps link lengths at 10 ranks.
const MAX_LINK_LENGTH: usize = 10;

/// Parses a flowchart source (front matter and header included).
pub fn parse(src: &str) -> Result<Flowchart> {
    parse_limited(src, usize::MAX)
}

/// [`parse`], failing as soon as the source asks for more than `max_edges`
/// edges: `a & b --> c & d` builds the product of its two groups, so a short
/// source can ask for millions.
pub(crate) fn parse_limited(src: &str, max_edges: usize) -> Result<Flowchart> {
    parse_graph(src, false, max_edges)
}

pub(crate) fn parse_agentflow(src: &str, max_edges: usize) -> Result<Flowchart> {
    parse_graph(src, true, max_edges)
}

fn parse_graph(src: &str, agentflow: bool, max_edges: usize) -> Result<Flowchart> {
    let source = source::split(src);
    let swimlane = source.lines.first().is_some_and(|line| {
        line.text
            .split(|ch: char| ch.is_whitespace() || ch == ';')
            .next()
            == Some("swimlane-beta")
    });
    let mut p = Parser {
        max_edges,
        ..Parser::default()
    };
    p.chart.config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        if swimlane { "swimlane" } else { "flowchart" },
    );
    if swimlane {
        p.chart.config.layout = p
            .chart
            .config
            .lookup("swimlane", "layout")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(p.chart.config.layout)
            .or_else(|| Some("swimlane".into()));
    }
    p.chart.title = p.chart.config.title.clone();
    let mut header = false;
    for_each_chunk(src, &source.lines, true, agentflow, |chunk| {
        if header && p.accessibility(chunk)? {
            return Ok(());
        }
        for (start, end) in split_statements(&chunk.text) {
            let mut cur = Cursor::new(chunk, start, end);
            cur.skip_ws();
            cur.trim_end();
            if cur.at_end() {
                continue;
            }
            if header {
                p.statement(&mut cur)?;
            } else {
                p.header(&mut cur)?;
                header = true;
            }
        }
        Ok(())
    })?;
    if !header {
        return Err(Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"));
    }
    if let Some(open) = p.frames.last() {
        let last = source.lines.last().map_or(0, |l| l.number);
        return Err(Error::new(
            ErrorKind::Syntax,
            last,
            1,
            format!(
                "subgraph `{}` is never closed with `end`",
                open.id.as_deref().unwrap_or(&open.title)
            ),
        ));
    }
    p.finish()
}

/// A logical line: one or more source lines joined when a string, a
/// `@{ ... }` block or an `accDescr { ... }` block spans several lines.
struct Chunk {
    text: Vec<char>,
    /// (line, column) of every char, both starting at 1.
    pos: Vec<(usize, usize)>,
}

fn for_each_chunk(
    src: &str,
    lines: &[Line<'_>],
    join_links: bool,
    join_after_agentflow_link: bool,
    mut visit: impl FnMut(&Chunk) -> Result<()>,
) -> Result<()> {
    let mut chunk = Chunk {
        text: Vec::new(),
        pos: Vec::new(),
    };
    let mut open = false;
    let mut raw_lines: Option<Vec<&str>> = None;
    for (index, line) in lines.iter().enumerate() {
        if open {
            let previous = lines[index - 1].number;
            if line.number > previous + 1 {
                // Blank lines inside a string stay (a markdown paragraph
                // break); `cleanupComments` drops `%%` lines with the
                // blank lines before them.
                let raw = raw_lines.get_or_insert_with(|| src.split('\n').collect());
                let mut blanks = 0;
                for skipped in raw.get(previous..line.number - 1).unwrap_or_default() {
                    if skipped.trim().is_empty() {
                        blanks += 1;
                    } else if skipped.trim_start().starts_with("%%") {
                        blanks = 0;
                    }
                }
                for _ in 0..blanks {
                    chunk.text.push('\n');
                    chunk.pos.push((line.number, 1));
                }
            }
            chunk.text.push('\n');
            chunk.pos.push((line.number, line.offset + 1));
            // Keep the indentation: YAML in `@{ ... }` depends on it.
            for col in 0..line.offset {
                chunk.text.push(' ');
                chunk.pos.push((line.number, col + 1));
            }
        }
        let chars = line.text.chars().zip(0..);
        let mut push = |(c, i)| {
            chunk.text.push(c);
            chunk.pos.push((line.number, line.offset + i + 1));
        };
        if line.text.contains('#') {
            encode_entities(chars.collect()).into_iter().for_each(push);
        } else {
            chars.for_each(&mut push);
        }
        open = is_unclosed(&chunk.text)
            || join_after_agentflow_link && agentflow_link_needs_target(line.text)
            || join_links
                && lines.get(index + 1).is_some_and(|line| {
                    ["--", "-.", "==", "~~~", "o--", "x--", "<--", "<-."]
                        .iter()
                        .any(|prefix| line.text.starts_with(prefix))
                });
        if !open {
            visit(&chunk)?;
            chunk.text.clear();
            chunk.pos.clear();
        }
    }
    if open {
        visit(&chunk)?;
    }
    Ok(())
}

fn agentflow_link_needs_target(line: &str) -> bool {
    let last = line.trim_end();
    let last = last
        .strip_suffix('|')
        .and_then(|s| s.rsplit_once('|'))
        .map_or(last, |(before_label, _)| before_label.trim_end());
    if let Some(stem) = last.strip_suffix(['>', 'x']) {
        return stem.ends_with("--");
    }
    let stem = last.trim_end_matches('-');
    stem.len() != last.len() && stem.ends_with('.') && stem.trim_end_matches('.').ends_with('-')
}

/// Marks the start of a named entity (`#quot;` in the source).
const ENTITY: char = '\u{E000}';
/// Marks the start of a numeric entity (`#35;`).
const ENTITY_NUM: char = '\u{E001}';
/// Marks the end of an entity.
const ENTITY_END: char = '\u{E002}';

/// Mermaid's `encodeEntities`, run on each line before parsing. A `style` or
/// `classDef` line with a `:...#` value loses its last `;`, then every
/// `#word;` becomes an entity. Entities are kept as one-char markers so
/// columns do not move; labels decode them, and anywhere else they are a
/// syntax error, as in Mermaid. Returns each char with its column.
fn encode_entities(mut chars: Vec<(char, usize)>) -> Vec<(char, usize)> {
    for keyword in ["style", "classDef"] {
        if let Some(last) = style_semicolon(&chars, keyword) {
            chars.remove(last);
        }
    }
    let mut i = 0;
    while i < chars.len() {
        if chars[i].0 == '#' {
            let len = chars[i + 1..]
                .iter()
                .take_while(|(c, _)| c.is_ascii_alphanumeric() || *c == '_')
                .count();
            if len > 0 && chars.get(i + 1 + len).is_some_and(|(c, _)| *c == ';') {
                let numeric = chars[i + 1..i + 1 + len]
                    .iter()
                    .all(|(c, _)| c.is_ascii_digit());
                chars[i].0 = if numeric { ENTITY_NUM } else { ENTITY };
                chars[i + 1 + len].0 = ENTITY_END;
                i += len + 2;
                continue;
            }
        }
        i += 1;
    }
    chars
}

/// Index of the `;` that `/keyword.*:\S*#.*;/` would end on, if it matches.
fn style_semicolon(chars: &[(char, usize)], keyword: &str) -> Option<usize> {
    let kw: Vec<char> = keyword.chars().collect();
    let start = (0..chars.len()).find(|&p| {
        chars[p..]
            .iter()
            .map(|c| c.0)
            .take(kw.len())
            .eq(kw.iter().copied())
    })?;
    let last = chars.iter().rposition(|c| c.0 == ';')?;
    // The earliest `#` reachable through `:` and non-space chars.
    let hash = (start + kw.len()..chars.len())
        .filter(|&c| chars[c].0 == ':')
        .find_map(|c| {
            let h = c
                + 1
                + chars[c + 1..]
                    .iter()
                    .take_while(|x| !x.0.is_whitespace() && x.0 != '#')
                    .count();
            (chars.get(h).map(|x| x.0) == Some('#')).then_some(h)
        })?;
    (last > hash).then_some(last)
}

/// Mermaid's `formatUrl` with the default `strict` security level, which
/// runs `@braintree/sanitize-url`: script-like schemes become `about:blank`,
/// absolute URLs are normalized like `new URL()` does (`http://x` gives
/// `http://x/`), relative ones are kept.
pub(crate) fn format_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let cleaned: String = url
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    let Some((scheme, rest)) = cleaned.split_once(':') else {
        return Some(url.to_string());
    };
    let valid_scheme = scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    if !valid_scheme || url.starts_with(['.', '/']) {
        return Some(url.to_string());
    }
    let scheme = scheme.to_ascii_lowercase();
    if matches!(scheme.as_str(), "javascript" | "data" | "vbscript") {
        return Some("about:blank".to_string());
    }
    let special = matches!(
        scheme.as_str(),
        "http" | "https" | "ftp" | "ws" | "wss" | "file"
    );
    match rest.strip_prefix("//") {
        Some(after) if special => {
            let host_end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let (host, tail) = after.split_at(host_end);
            let slash = if tail.starts_with('/') { "" } else { "/" };
            Some(format!(
                "{scheme}://{}{slash}{tail}",
                host.to_ascii_lowercase()
            ))
        }
        _ => Some(format!("{scheme}:{rest}")),
    }
}

/// Chars of Mermaid's `NODE_STRING` token, except the conditional `-` and `=`.
fn is_node_string_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!\"#$%&'*+.`?\\_/".contains(c)
}

/// Mermaid lexes a whole statement as a direction when it contains
/// `direction` followed by whitespace and an upper-case direction, trying
/// `TB`, `BT`, `RL`, `LR` and `TD` in that order.
fn direction_statement(text: &[char]) -> Option<Direction> {
    const PREFIX: [char; 9] = ['d', 'i', 'r', 'e', 'c', 't', 'i', 'o', 'n'];
    let order = [
        (['T', 'B'], Direction::TopBottom),
        (['B', 'T'], Direction::BottomTop),
        (['R', 'L'], Direction::RightLeft),
        (['L', 'R'], Direction::LeftRight),
        (['T', 'D'], Direction::TopBottom),
    ];
    let mut best = order.len();
    for (i, window) in text.windows(PREFIX.len()).enumerate() {
        if window == PREFIX {
            let after = &text[i + PREFIX.len()..];
            if after.first().is_some_and(|c| c.is_whitespace()) {
                let lead = after.iter().take_while(|c| c.is_whitespace()).count();
                if let Some(k) = order[..best]
                    .iter()
                    .position(|(d, _)| after[lead..].starts_with(d))
                {
                    best = k;
                    if best == 0 {
                        break;
                    }
                }
            }
        }
    }
    order.get(best).map(|&(_, d)| d)
}

/// True when the text ends inside a string, a `@{` block or an `accDescr {` block.
fn is_unclosed(text: &[char]) -> bool {
    let mut trimmed = text.iter().copied().skip_while(|c| c.is_whitespace());
    if trimmed.by_ref().take(8).eq("accDescr".chars())
        && trimmed.by_ref().find(|c| !c.is_whitespace()) == Some('{')
    {
        return !trimmed.any(|c| c == '}');
    }
    let mut quoted = false;
    let mut data = false;
    // A `|text|` link label may span lines, as Mermaid's `text` lexer state.
    let mut piped = false;
    let mut depth = 0i32;
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && c == '@' && text.get(i + 1) == Some(&'{') {
            data = true;
        } else if !quoted && data && c == '}' {
            data = false;
        } else if !quoted && !data {
            match c {
                '[' | '(' | '{' if !piped => depth += 1,
                ']' | ')' | '}' if !piped => depth = (depth - 1).max(0),
                '|' if depth == 0 => piped = !piped,
                _ => {}
            }
        }
        i += 1;
    }
    quoted || data || piped
}

/// Splits a chunk on `;` outside strings, brackets, `|text|` and `@{ }`.
/// Returns (start, end) char ranges.
fn split_statements(text: &[char]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let (mut start, mut depth, mut quoted, mut piped) = (0, 0i32, false, false);
    text.iter()
        .copied()
        .map(Some)
        .chain([None])
        .enumerate()
        .filter_map(move |(i, c)| {
            match c {
                None => return Some((start, i)),
                Some('"') => quoted = !quoted,
                _ if quoted => {}
                Some('[' | '(' | '{') => depth += 1,
                Some(']' | ')' | '}') => depth = (depth - 1).max(0),
                Some('|') if depth == 0 => piped = !piped,
                Some(';') if depth == 0 && !piped => {
                    return Some((std::mem::replace(&mut start, i + 1), i))
                }
                _ => {}
            }
            None
        })
}

/// Characters allowed in a node id (Mermaid's `NODE_STRING` and the other
/// `idString` tokens), except `-` and `=` which depend on what follows.
fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || "_!#$%&'*+.`?\\/,".contains(c) || (c == ':')
}

struct Cursor<'a> {
    chunk: &'a Chunk,
    pos: usize,
    end: usize,
    /// End before `trim_end`.
    raw_end: usize,
}

impl<'a> Cursor<'a> {
    fn new(chunk: &'a Chunk, start: usize, end: usize) -> Self {
        Self {
            chunk,
            pos: start,
            end,
            raw_end: end,
        }
    }

    /// True when the statement had whitespace after its last token.
    fn had_trailing_ws(&self) -> bool {
        self.raw_end > self.end
    }

    fn peek(&self) -> Option<char> {
        self.peek_at(0)
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        let i = self.pos + n;
        (i < self.end).then(|| self.chunk.text[i])
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn at_end(&self) -> bool {
        self.pos >= self.end
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn trim_end(&mut self) {
        while self.end > self.pos && self.chunk.text[self.end - 1].is_whitespace() {
            self.end -= 1;
        }
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c))
    }

    /// `starts_with` followed by a word boundary.
    fn starts_with_word(&self, s: &str) -> bool {
        // Jison appends `\b` to keyword rules: an ASCII word char must not follow.
        self.starts_with(s)
            && !self
                .peek_at(s.chars().count())
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.starts_with(s) {
            self.pos += s.chars().count();
            true
        } else {
            false
        }
    }

    fn find(&self, s: &str) -> Option<usize> {
        let pat: Vec<char> = s.chars().collect();
        (self.pos..=self.end.saturating_sub(pat.len()))
            .find(|&i| self.chunk.text[i..self.end].starts_with(&pat))
    }

    fn count_run(&mut self, c: char) -> usize {
        let start = self.pos;
        while self.peek() == Some(c) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.chunk.text[from..to].iter().collect()
    }

    fn rest(&self) -> String {
        self.slice(self.pos, self.end)
    }

    /// The rest of a `style`, `classDef` or `linkStyle` statement. Mermaid's
    /// grammar rejects an entity (`#abc;`) there.
    fn style_rest(&self) -> Result<String> {
        match (self.pos..self.end).find(|&i| matches!(self.chunk.text[i], ENTITY | ENTITY_NUM)) {
            Some(i) => Err(self.err_at(
                i,
                "unexpected entity in a style; drop the `;` after the color",
            )),
            None => Ok(self.rest()),
        }
    }

    fn read_word(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| !c.is_whitespace()) {
            self.pos += 1;
        }
        self.slice(start, self.pos)
    }

    /// Reads a node id: Mermaid's `idString`. `-` is part of an id unless a
    /// link starts there (`-` followed by `-`, `.` or `>`), and `=` unless
    /// followed by another `=`. `:::` starts a class.
    fn read_id(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            let next = self.peek_at(1);
            let ok = match c {
                // `--` and `-.` start a link; any other `-` is NODE_STRING or MINUS.
                '-' => !matches!(next, Some('-' | '.')),
                '=' => next != Some('='),
                ':' => !self.starts_with(":::"),
                '@' => false,
                c => is_id_char(c),
            };
            if !ok {
                break;
            }
            self.pos += 1;
        }
        self.slice(start, self.pos)
    }

    /// Finds a keyword where Mermaid's lexer would start a token inside the id
    /// `start..end`. Jison tries its keyword rules before `NODE_STRING`, so
    /// `end-node` lexes as `end` then `-node`, while `endpoint` is one id.
    fn keyword_in_id(&self, start: usize, end: usize) -> Option<(usize, &'static str)> {
        const KEYWORDS: [&str; 15] = [
            "style",
            "linkStyle",
            "interpolate",
            "classDef",
            "class",
            "flowchart-elk",
            "swimlane-beta",
            "graph",
            "flowchart",
            "subgraph",
            "end",
            "_self",
            "_blank",
            "_parent",
            "_top",
        ];
        let text = &self.chunk.text;
        let mut t = start;
        while t < end {
            let at = |s: &str| {
                s.chars()
                    .enumerate()
                    .all(|(i, c)| text.get(t + i) == Some(&c))
            };
            for kw in KEYWORDS {
                let next = text.get(t + kw.len());
                if at(kw) && !next.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') {
                    return Some((t, kw));
                }
            }
            for kw in ["href", "click", "call"] {
                if at(kw) && text.get(t + kw.len()).is_some_and(|c| c.is_whitespace()) {
                    return Some((t, kw));
                }
            }
            let c = text[t];
            t += 1;
            if c.is_ascii_digit() {
                // `[0-9]+` is its own token (NUM).
                while t < end && text[t].is_ascii_digit() {
                    t += 1;
                }
            } else if matches!(c, '#' | '&' | '*' | ENTITY | ENTITY_NUM | ENTITY_END)
                || !is_node_string_char(c)
            {
                // A one-char token.
            } else {
                while t < end && (is_node_string_char(text[t]) || matches!(text[t], '-' | '=')) {
                    t += 1;
                }
            }
        }
        None
    }

    /// Reads `"..."` or ``"`...`"``, the cursor being on the opening quote.
    fn read_string(&mut self) -> Result<(String, LabelType)> {
        let start = self.pos;
        self.bump();
        if self.peek() == Some('`') {
            let content = self.pos + 1;
            let end = self
                .find("`\"")
                .ok_or_else(|| self.err_at(start, "unterminated markdown string, expected `\"`"))?;
            self.pos = end + 2;
            return Ok((self.slice(content, end), LabelType::Markdown));
        }
        let content = self.pos;
        while let Some(c) = self.bump() {
            if c == '"' {
                return Ok((self.slice(content, self.pos - 1), LabelType::String));
            }
        }
        Err(self.err_at(start, "unterminated string, expected a closing `\"`"))
    }

    fn err(&self, msg: impl Into<String>) -> Error {
        self.err_at(self.pos, msg)
    }

    fn err_at(&self, pos: usize, msg: impl Into<String>) -> Error {
        let (line, column) = self
            .chunk
            .pos
            .get(pos)
            .copied()
            .or_else(|| self.chunk.pos.last().map(|&(l, c)| (l, c + 1)))
            .unwrap_or((0, 0));
        Error::new(ErrorKind::Syntax, line, column, msg)
    }
}

/// Shape openers, longest first, with their closers.
const SHAPES: &[(&str, &[(&str, NodeShape)])] = &[
    ("(((", &[(")))", NodeShape::DoubleCircle)]),
    ("((", &[("))", NodeShape::Circle)]),
    ("(-", &[("-)", NodeShape::Ellipse)]),
    ("([", &[("])", NodeShape::Stadium)]),
    ("[[", &[("]]", NodeShape::Subroutine)]),
    ("[(", &[(")]", NodeShape::Cylinder)]),
    (
        "[/",
        &[
            ("/]", NodeShape::LeanRight),
            ("\\]", NodeShape::TrapezoidBottom),
        ],
    ),
    (
        "[\\",
        &[
            ("\\]", NodeShape::LeanLeft),
            ("/]", NodeShape::TrapezoidTop),
        ],
    ),
    ("{{", &[("}}", NodeShape::Hexagon)]),
    ("(", &[(")", NodeShape::Rounded)]),
    ("[", &[("]", NodeShape::Rect)]),
    ("{", &[("}", NodeShape::Diamond)]),
    (">", &[("]", NodeShape::Odd)]),
];

struct Link {
    id: Option<String>,
    stroke: Stroke,
    start: Arrow,
    end: Arrow,
    length: usize,
    label: Option<(String, LabelType)>,
}

/// An open `subgraph ... end` block.
struct Frame {
    id: Option<String>,
    title: String,
    label_type: LabelType,
    position: (usize, usize),
    /// Ids mentioned in the block, in Mermaid's order.
    items: Vec<String>,
    direction: Option<Direction>,
}

/// A closed subgraph with its member ids.
struct SubgraphDef {
    sg: Subgraph,
    members: Vec<String>,
    lost_duplicate_member: bool,
    position: (usize, usize),
}

#[derive(Default)]
struct Parser {
    chart: Flowchart,
    max_edges: usize,
    index: HashMap<String, usize>,
    edge_indices: HashMap<String, usize>,
    edge_counts: HashMap<(usize, usize), usize>,
    edge_id_collisions: usize,
    frames: Vec<Frame>,
    subgraphs: Vec<SubgraphDef>,
    sub_count: usize,
    vertex_counter: usize,
    node_had_data: bool,
}

impl Parser {
    fn header(&mut self, cur: &mut Cursor) -> Result<()> {
        let start = cur.pos;
        let keyword = cur.read_word();
        if !matches!(
            keyword.as_str(),
            "flowchart" | "graph" | "flowchart-elk" | "swimlane-beta"
        ) {
            return Err(cur.err_at(
                start,
                format!("expected `flowchart` or `graph`, found `{keyword}`"),
            ));
        }
        if keyword == "flowchart-elk" && self.chart.config.layout.is_none() {
            self.chart.config.layout = Some("elk".into());
        }
        cur.skip_ws();
        if !cur.at_end() {
            let start = cur.pos;
            let dir = cur.read_word();
            self.chart.direction = Direction::from_keyword(&dir).ok_or_else(|| {
                cur.err_at(
                    start,
                    format!("unknown direction `{dir}`, expected TB, TD, BT, LR or RL"),
                )
            })?;
            cur.skip_ws();
            if !cur.at_end() {
                return Err(cur.err("unexpected text after the diagram header"));
            }
        }
        Ok(())
    }

    /// `accTitle: ...`, `accDescr: ...` and `accDescr { ... }` take the
    /// whole logical line, `;` included.
    fn accessibility(&mut self, chunk: &Chunk) -> Result<bool> {
        if !chunk
            .text
            .iter()
            .copied()
            .skip_while(|c| c.is_whitespace())
            .take(3)
            .eq("acc".chars())
        {
            return Ok(false);
        }
        let text: String = chunk.text.iter().collect();
        let t = text.trim_start();
        if let Some(rest) = t.strip_prefix("accTitle") {
            if let Some(value) = rest.trim_start().strip_prefix(':') {
                self.chart.acc_title = Some(value.trim().to_string());
                return Ok(true);
            }
        }
        if let Some(rest) = t.strip_prefix("accDescr") {
            let rest = rest.trim_start();
            if let Some(value) = rest.strip_prefix(':') {
                self.chart.acc_descr = Some(value.trim().to_string());
                return Ok(true);
            }
            if let Some(body) = rest.strip_prefix('{') {
                let body = body.split_once('}').map_or(body, |(b, _)| b);
                let lines: Vec<&str> = body
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect();
                self.chart.acc_descr = Some(lines.join("\n"));
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn statement(&mut self, cur: &mut Cursor) -> Result<()> {
        let start = cur.pos;
        if cur.starts_with_word("subgraph") {
            let position = cur.chunk.pos[start];
            cur.pos += "subgraph".len();
            return self.subgraph(cur, position);
        }
        if cur.starts_with_word("end") {
            cur.pos += 3;
            cur.skip_ws();
            if cur.at_end() {
                return self.end_subgraph(cur, start);
            }
            cur.pos = start;
        }
        if let Some(d) = direction_statement(&cur.chunk.text[cur.pos..cur.end]) {
            // Outside a subgraph the statement is parsed and dropped.
            if let Some(frame) = self.frames.last_mut() {
                frame.direction = Some(d);
            }
            return Ok(());
        }
        for (keyword, f) in [
            (
                "classDef",
                Parser::class_def as fn(&mut Parser, &mut Cursor) -> Result<()>,
            ),
            ("class", Parser::class_statement),
            ("style", Parser::style_statement),
            ("linkStyle", Parser::link_style),
            ("click", Parser::click),
        ] {
            let with_space = keyword == "click";
            if if with_space {
                cur.starts_with(keyword)
            } else {
                cur.starts_with_word(keyword)
            } {
                if !cur.peek_at(keyword.len()).is_some_and(char::is_whitespace) {
                    if with_space {
                        continue;
                    }
                    return Err(cur.err_at(
                        cur.pos + keyword.len(),
                        format!("expected a space after `{keyword}`"),
                    ));
                }
                cur.pos += keyword.len();
                return f(self, cur);
            }
        }
        let ids = self.chain(cur)?;
        if let Some(frame) = self.frames.last_mut() {
            frame.items.extend(ids);
        }
        Ok(())
    }

    fn subgraph(&mut self, cur: &mut Cursor, position: (usize, usize)) -> Result<()> {
        cur.skip_ws();
        let mut frame = Frame {
            id: None,
            title: String::new(),
            label_type: LabelType::Text,
            position,
            items: Vec::new(),
            direction: None,
        };
        if !cur.at_end() {
            let (text, ty) = if cur.peek() == Some('"') {
                let (t, ty) = cur.read_string()?;
                // A quoted subgraph id/title is plain text unless it is markdown.
                (
                    t,
                    if ty == LabelType::Markdown {
                        ty
                    } else {
                        LabelType::Text
                    },
                )
            } else {
                let start = cur.pos;
                while cur.peek().is_some_and(|c| c != '[') {
                    cur.pos += 1;
                }
                (
                    cur.slice(start, cur.pos).trim().to_string(),
                    LabelType::Text,
                )
            };
            cur.skip_ws();
            if cur.peek() == Some('[') {
                let open = cur.pos;
                cur.bump();
                let (title, title_type) = if cur.peek() == Some('"') {
                    cur.read_string()?
                } else {
                    let end = cur
                        .find("]")
                        .ok_or_else(|| cur.err_at(open, "unclosed `[` in subgraph title"))?;
                    let t = cur.slice(cur.pos, end);
                    cur.pos = end;
                    (t, LabelType::Text)
                };
                cur.skip_ws();
                if !cur.eat("]") {
                    return Err(cur.err("expected `]` after the subgraph title"));
                }
                if cur.had_trailing_ws() {
                    return Err(cur.err("unexpected space after the subgraph title"));
                }
                if text.trim().is_empty() {
                    // Mermaid's grammar needs an id before `[`.
                    return Err(cur.err_at(open, "expected a subgraph id before `[`"));
                }
                frame.id = Some(text.trim().to_string());
                frame.title = title;
                frame.label_type = title_type;
            } else {
                // `subgraph one two`: a title with spaces gets a generated id,
                // and so does one followed by a space before the line ends.
                if !text.chars().any(char::is_whitespace) && !cur.had_trailing_ws() {
                    frame.id = Some(text.clone());
                }
                frame.title = text;
                frame.label_type = ty;
            }
            cur.skip_ws();
            if !cur.at_end() {
                return Err(cur.err("unexpected text after the subgraph title"));
            }
        }
        self.frames.push(frame);
        Ok(())
    }

    /// Closes a subgraph like `FlowDB.addSubGraph`: members already owned by
    /// an earlier subgraph stay there, and a repeated id merges.
    fn end_subgraph(&mut self, cur: &Cursor, at: usize) -> Result<()> {
        let frame = self
            .frames
            .pop()
            .ok_or_else(|| cur.err_at(at, "`end` without a matching `subgraph`"))?;
        let mut seen = std::collections::HashSet::new();
        let mut members: Vec<String> = frame
            .items
            .into_iter()
            .filter(|i| !i.trim().is_empty() && seen.insert(i.clone()))
            .collect();
        let id = frame
            .id
            .unwrap_or_else(|| format!("subGraph{}", self.sub_count));
        self.sub_count += 1;
        let mut lost_duplicate_member = false;
        members.retain(|member| {
            if *member == id {
                return false;
            }
            let owner = self.subgraphs.iter().find(|s| s.members.contains(member));
            lost_duplicate_member |= owner.is_some_and(|s| s.sg.id != id);
            owner.is_none()
        });
        match self.subgraphs.iter_mut().find(|s| s.sg.id == id) {
            Some(existing) => {
                existing.lost_duplicate_member |= lost_duplicate_member;
                existing.members.extend(members);
            }
            None => self.subgraphs.push(SubgraphDef {
                sg: Subgraph {
                    id: id.clone(),
                    title: clean_label(&frame.title, frame.label_type),
                    label_type: frame.label_type,
                    direction: frame.direction,
                    ..Subgraph::default()
                },
                members,
                lost_duplicate_member,
                position: frame.position,
            }),
        }
        if let Some(parent) = self.frames.last_mut() {
            parent.items.push(id);
        }
        Ok(())
    }

    fn class_def(&mut self, cur: &mut Cursor) -> Result<()> {
        cur.skip_ws();
        let names = cur.read_word();
        if names.is_empty() {
            return Err(cur.err("expected a class name after `classDef`"));
        }
        cur.skip_ws();
        let rest = cur.style_rest()?;
        let styles = parse_styles(&rest);
        let text: Vec<String> = style_parts(&rest)
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        for name in names.split(',').filter(|n| !n.is_empty()) {
            match self.chart.class_defs.iter_mut().find(|c| c.name == name) {
                Some(def) => {
                    def.styles.extend(styles.iter().cloned());
                    def.style_text.extend(text.iter().cloned());
                }
                None => self.chart.class_defs.push(ClassDef {
                    name: name.to_string(),
                    styles: styles.clone(),
                    style_text: text.clone(),
                }),
            }
        }
        Ok(())
    }

    fn class_statement(&mut self, cur: &mut Cursor) -> Result<()> {
        cur.skip_ws();
        let ids = cur.read_word();
        cur.skip_ws();
        let class = cur.read_word();
        if ids.is_empty() || class.is_empty() {
            return Err(cur.err("expected `class <node ids> <class name>`"));
        }
        self.set_class(&ids, &class);
        Ok(())
    }

    fn set_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            if let Some(&i) = self.index.get(id) {
                self.chart.nodes[i].classes.push(class.to_string());
            }
            if let Some(e) = self.chart.edges.iter_mut().find(|e| e.id == id) {
                e.classes.push(class.to_string());
            }
            if let Some(s) = self.subgraphs.iter_mut().find(|s| s.sg.id == id) {
                s.sg.classes.push(class.to_string());
            }
        }
    }

    fn style_statement(&mut self, cur: &mut Cursor) -> Result<()> {
        cur.skip_ws();
        let id = cur.read_word();
        if id.is_empty() {
            return Err(cur.err("expected a node id after `style`"));
        }
        cur.skip_ws();
        let rest = cur.style_rest()?;
        let styles = parse_styles(&rest);
        // Like Mermaid, styling an unknown node creates it.
        let i = self.ensure_node(&id);
        self.chart.nodes[i].styles.extend(styles);
        self.chart.nodes[i].style_text.extend(
            rest.trim()
                .trim_end_matches(';')
                .split(',')
                .filter(|t| !t.trim().is_empty())
                .map(str::to_string),
        );
        Ok(())
    }

    /// `linkStyle default|0,1 [interpolate curve] styles`
    fn link_style(&mut self, cur: &mut Cursor) -> Result<()> {
        cur.skip_ws();
        let at = cur.pos;
        let target = cur.read_word();
        let positions: Vec<Option<usize>> = if target == "default" {
            vec![None]
        } else {
            target
                .split(',')
                .map(|n| {
                    n.parse::<usize>()
                        .map(Some)
                        .map_err(|_| cur.err_at(at, format!("invalid linkStyle index `{n}`")))
                })
                .collect::<Result<_>>()?
        };
        for p in positions.iter().flatten() {
            if *p >= self.chart.edges.len() {
                return Err(cur.err_at(
                    at,
                    format!(
                        "the index {p} for linkStyle is out of bounds, valid indices are between 0 and {}",
                        self.chart.edges.len() as isize - 1
                    ),
                ));
            }
        }
        cur.skip_ws();
        let mut curve = None;
        if cur.starts_with_word("interpolate") {
            cur.pos += "interpolate".len();
            cur.skip_ws();
            curve = Some(cur.read_word());
            cur.skip_ws();
        }
        let rest = cur.style_rest()?;
        let mut styles = parse_styles(&rest);
        let mut text: Vec<String> = rest
            .trim_start()
            .trim_end_matches(['\n', '\r'])
            .split(',')
            .map(str::to_string)
            .collect();
        if text.len() == 1 && text[0].trim().is_empty() {
            text.clear();
        }
        for p in positions {
            match p {
                None => {
                    if curve.is_some() {
                        self.chart.default_curve = curve.clone();
                    }
                    if !styles.is_empty() {
                        self.chart.default_link_styles = styles.clone();
                    }
                    if !text.is_empty() {
                        self.chart.default_link_style_text = text.clone();
                    }
                }
                Some(i) => {
                    let edge = &mut self.chart.edges[i];
                    if curve.is_some() {
                        edge.curve = curve.clone();
                    }
                    if !styles.is_empty() {
                        if !styles.iter().any(|(k, _)| k.starts_with("fill")) {
                            styles.push(("fill".into(), "none".into()));
                        }
                        edge.styles = styles.clone();
                    }
                    if !text.is_empty() {
                        if !text.iter().any(|t| t.starts_with("fill")) {
                            text.push("fill:none".into());
                        }
                        edge.style_text = text.clone();
                    }
                }
            }
        }
        Ok(())
    }

    /// `click id callback`, `click id call fn(args)`, `click id href "url"`,
    /// `click id "url"`, each with an optional `"tooltip"` and link target.
    fn click(&mut self, cur: &mut Cursor) -> Result<()> {
        cur.skip_ws();
        let id = cur.read_word();
        if id.is_empty() {
            return Err(cur.err("expected a node id after `click`"));
        }
        cur.skip_ws();
        let mut link = None;
        if cur.starts_with_word("href") {
            cur.pos += 4;
            cur.skip_ws();
            link = Some(cur.read_string()?.0);
        } else if cur.peek() == Some('"') {
            link = Some(cur.read_string()?.0);
        } else if cur.starts_with_word("call") {
            cur.pos += 4;
            cur.skip_ws();
            while cur.peek().is_some_and(|c| c != ')') {
                cur.pos += 1;
            }
            cur.bump();
        } else {
            cur.read_word();
        }
        cur.skip_ws();
        let mut tooltip = None;
        if cur.peek() == Some('"') {
            tooltip = Some(cur.read_string()?.0);
            cur.skip_ws();
        }
        let target = (!cur.at_end()).then(|| cur.read_word());
        let link = link.and_then(|l| format_url(&restore_entities(&l)));
        let tooltip = tooltip.map(|t| restore_entities(&t));
        for id in id.split(',') {
            if let Some(&i) = self.index.get(id) {
                let node = &mut self.chart.nodes[i];
                if link.is_some() {
                    node.link.clone_from(&link);
                    node.link_target.clone_from(&target);
                }
                if tooltip.is_some() {
                    node.tooltip.clone_from(&tooltip);
                }
            }
        }
        // Mermaid's setLink and setClickEvent both tag the nodes.
        self.set_class(&id, "clickable");
        Ok(())
    }

    /// `A --> B & C -- text --> D`. Returns the node ids in Mermaid's order
    /// (last group first), for subgraph membership.
    fn chain(&mut self, cur: &mut Cursor) -> Result<Vec<String>> {
        let mut left = self.node_group(cur)?;
        let mut groups = Vec::new();
        let in_subgraph = !self.frames.is_empty();
        loop {
            cur.skip_ws();
            if cur.at_end() {
                break;
            }
            let link = self.link(cur)?;
            let right = self.node_group(cur)?;
            self.add_links(&left, &right, &link)?;
            if in_subgraph {
                groups.push(left);
            }
            left = right;
        }
        if in_subgraph {
            groups.push(left);
        }
        Ok(groups.into_iter().rev().flatten().map(|g| g.0).collect())
    }

    fn add_links(
        &mut self,
        left: &[(String, Option<usize>)],
        right: &[(String, Option<usize>)],
        link: &Link,
    ) -> Result<()> {
        // An entry without an index names an edge, which takes no link.
        let nodes =
            |group: &[(String, Option<usize>)]| group.iter().filter(|g| g.1.is_some()).count();
        let wanted = self.chart.edges.len() + nodes(left) * nodes(right);
        crate::check_edges(wanted, self.max_edges)?;
        let last_start = left.last().map(|l| &l.0);
        let first_end = right.first().map(|r| &r.0);
        for (start_id, from) in left {
            for (end_id, to) in right {
                let (Some(from), Some(to)) = (*from, *to) else {
                    continue;
                };
                let user_id = link.id.as_ref().filter(|id| {
                    Some(start_id) == last_start
                        && Some(end_id) == first_end
                        && !self.edge_indices.contains_key(*id)
                });
                let count = self.edge_counts.entry((from, to)).or_default();
                let id = if let Some(id) = user_id {
                    id.clone()
                } else {
                    let base = format!(
                        "L_{start_id}_{end_id}_{}",
                        if *count == 0 { 0 } else { *count + 1 }
                    );
                    if self.edge_indices.contains_key(&base) {
                        // A hyphen keeps these suffixes separate from Mermaid's `_N` IDs.
                        loop {
                            self.edge_id_collisions += 1;
                            let id = format!("{base}-{}", self.edge_id_collisions);
                            if !self.edge_indices.contains_key(&id) {
                                break id;
                            }
                        }
                    } else {
                        base
                    }
                };
                *count += 1;
                self.edge_indices.insert(id.clone(), self.chart.edges.len());
                let (label, label_type) = match &link.label {
                    Some((l, t)) => (Some(l.clone()), *t),
                    None => (None, LabelType::Text),
                };
                self.chart.edges.push(Edge {
                    id,
                    from: EdgeEnd::Node(from),
                    to: EdgeEnd::Node(to),
                    label: label.filter(|l| !l.is_empty()),
                    label_type,
                    stroke: link.stroke,
                    start: link.start,
                    end: link.end,
                    length: link.length.clamp(1, MAX_LINK_LENGTH),
                    curve: self.chart.default_curve.clone(),
                    ..Edge::default()
                });
            }
        }
        Ok(())
    }

    /// Nodes separated by `&`. Each entry is (id, node index); the index is
    /// `None` when the id named an edge (`e1@{ ... }`).
    fn node_group(&mut self, cur: &mut Cursor) -> Result<Vec<(String, Option<usize>)>> {
        // Mermaid's second addVertex call, with a node's shape data, runs
        // when its grammar rule reduces: after the next node of the group.
        let mut group = vec![self.node(cur)?];
        let mut pending = std::mem::take(&mut self.node_had_data);
        loop {
            let save = cur.pos;
            cur.skip_ws();
            if cur.peek() == Some('&') {
                // Mermaid's grammar is `node spaceList AMP spaceList node`.
                let spaced = cur.pos > save && cur.peek_at(1).is_some_and(char::is_whitespace);
                if !spaced {
                    return Err(cur.err("`&` between nodes needs a space on each side"));
                }
                cur.bump();
                group.push(self.node(cur)?);
                self.vertex_counter += usize::from(pending);
                pending = std::mem::take(&mut self.node_had_data);
            } else {
                cur.pos = save;
                self.vertex_counter += usize::from(pending);
                return Ok(group);
            }
        }
    }

    fn node(&mut self, cur: &mut Cursor) -> Result<(String, Option<usize>)> {
        cur.skip_ws();
        let id_start = cur.pos;
        let id = cur.read_id();
        if let Some((at, keyword)) = cur.keyword_in_id(id_start, cur.pos) {
            return Err(cur.err_at(
                at,
                format!("`{keyword}` is a keyword and cannot start a node id"),
            ));
        }
        if id.is_empty() {
            return Err(match cur.peek() {
                Some(c) => cur.err(format!("expected a node id, found `{c}`")),
                None => cur.err("expected a node id"),
            });
        }
        let shape = self.shape(cur)?;
        if shape.is_none() && matches!(cur.peek(), Some('[' | '(' | '{')) {
            return Err(cur.err("this node shape is never closed"));
        }
        let mut classes = Vec::new();
        while cur.eat(":::") {
            let class = cur.read_id();
            if class.is_empty() {
                return Err(cur.err("expected a class name after `:::`"));
            }
            classes.push(class);
        }
        // Mermaid 12.4 (`withShape`) allows spaces between a node and its
        // `@{ ... }` shape data.
        let mut gap = 0;
        while cur.peek_at(gap).is_some_and(|c| c == ' ' || c == '\t') {
            gap += 1;
        }
        if gap > 0 && cur.peek_at(gap) == Some('@') && cur.peek_at(gap + 1) == Some('{') {
            cur.pos += gap;
        }
        let data_at = cur.pos;
        let data = if cur.starts_with("@{") {
            Some(self.shape_data(cur)?)
        } else {
            None
        };

        // `e1@{ animate: true }` sets options of the edge `e1`.
        if let Some(data) = &data {
            // Shape data naming a declared subgraph is its metadata.
            if let Some(def) = self.subgraphs.iter_mut().find(|s| s.sg.id == id) {
                if let Some(view) = data.get("view") {
                    def.sg.collapsed = view.as_str() == Some("collapsed");
                }
                if let Some(algorithm) = data.get("algorithm") {
                    def.sg.algorithm = algorithm.as_str().map(str::to_string);
                }
                merge_layout_metadata(&mut def.sg.layout_metadata, data);
                if self.index.contains_key(&id) || shape.is_some() {
                    // Mermaid's first addVertex call (without the data)
                    // updates the existing vertex.
                    let idx = self.ensure_node(&id);
                    if let Some((shape, label, ty)) = shape {
                        let node = &mut self.chart.nodes[idx];
                        node.shape = shape;
                        node.label = clean_label(&label, ty);
                        node.label_type = ty;
                    }
                    return Ok((id, Some(idx)));
                }
            }
            if shape.is_none() && !self.index.contains_key(&id) {
                if let Some(&i) = self.edge_indices.get(&id) {
                    apply_edge_data(&mut self.chart.edges[i], data);
                    return Ok((id, None));
                }
                if let Some(def) = self.subgraphs.iter_mut().find(|s| s.sg.id == id) {
                    // `subGraph.metadata = { ...subGraph.metadata, ...doc }`.
                    if let Some(view) = data.get("view") {
                        def.sg.collapsed = view.as_str() == Some("collapsed");
                    }
                    if let Some(algorithm) = data.get("algorithm") {
                        def.sg.algorithm = algorithm.as_str().map(str::to_string);
                    }
                    merge_layout_metadata(&mut def.sg.layout_metadata, data);
                    // Mermaid's first addVertex call (without the data) still counts.
                    self.vertex_counter += 1;
                    return Ok((id, None));
                }
            }
        }

        let idx = self.ensure_node(&id);
        // Mermaid calls addVertex a second time with the shape data.
        self.node_had_data = data.is_some();
        let node = &mut self.chart.nodes[idx];
        if let Some((shape, label, ty)) = shape {
            node.shape = shape;
            node.label = clean_label(&label, ty);
            node.label_type = ty;
        }
        if let Some(data) = data {
            apply_node_data(node, &data).map_err(|m| cur.err_at(data_at, m))?;
        }
        for class in classes {
            self.set_class(&id, &class);
        }
        Ok((id, Some(idx)))
    }

    /// Reads `@{ ... }`, the cursor being on `@`.
    fn shape_data(&mut self, cur: &mut Cursor) -> Result<Value> {
        let open = cur.pos;
        cur.pos += 2;
        let mut quoted = false;
        let mut body = String::new();
        while let Some(c) = cur.peek() {
            match c {
                '"' => quoted = !quoted,
                '}' if !quoted => {
                    cur.bump();
                    return Ok(config::parse_shape_data(&body));
                }
                '^' if !quoted => return Err(cur.err("unexpected `^` in shape data")),
                // Mermaid's lexer turns a line break and the indentation after
                // it into `<br/>` inside a quoted value.
                '\n' if quoted => {
                    body.push_str("<br/>");
                    cur.bump();
                    while cur.peek().is_some_and(char::is_whitespace) {
                        cur.bump();
                    }
                    continue;
                }
                _ => {}
            }
            body.push(c);
            cur.bump();
        }
        Err(cur.err_at(open, "unclosed `@{`, expected `}`"))
    }

    fn shape(&mut self, cur: &mut Cursor) -> Result<Option<(NodeShape, String, LabelType)>> {
        let start = cur.pos;
        for (open, closers) in SHAPES {
            if !cur.eat(open) {
                continue;
            }
            if let Some(found) = shape_text(cur, closers)? {
                return Ok(Some(found));
            }
            cur.pos = start;
        }
        Ok(None)
    }

    fn link(&mut self, cur: &mut Cursor) -> Result<Link> {
        // Edge id: `A e1@--> B`.
        let mut id = None;
        let save = cur.pos;
        let word = cur.read_id();
        if !word.is_empty() && cur.peek() == Some('@') && !matches!(cur.peek_at(1), Some('{' | '"'))
        {
            cur.bump();
            id = Some(word);
        } else {
            cur.pos = save;
        }

        let link_start = cur.pos;
        let mut start = Arrow::None;
        match cur.peek() {
            Some('<') => {
                start = Arrow::Point;
                cur.bump();
            }
            Some(c @ ('o' | 'x')) if matches!(cur.peek_at(1), Some('-' | '=' | '.')) => {
                start = if c == 'o' {
                    Arrow::Circle
                } else {
                    Arrow::Cross
                };
                cur.bump();
            }
            _ => {}
        }
        let (stroke, length, mut label, end) = match cur.peek() {
            Some('-') if cur.peek_at(1) == Some('.') => dotted_link(cur)?,
            Some('.') => dotted_link(cur)?,
            Some('-') => solid_link(cur, '-')?,
            Some('=') => solid_link(cur, '=')?,
            Some('~') => {
                let n = cur.count_run('~');
                if n < 3 {
                    return Err(cur.err_at(link_start, "invisible links are written `~~~`"));
                }
                (Stroke::Invisible, n - 2, None, Arrow::None)
            }
            Some(c) => return Err(cur.err(format!("expected a link such as `-->`, found `{c}`"))),
            None => return Err(cur.err("expected a link such as `-->`")),
        };
        // A start marker only counts when it matches the end one (`<-->`,
        // `o--o`). With link text, a mismatch is an error, as in Mermaid.
        let start = match (start, end) {
            (s, e) if s == e => s,
            (Arrow::None, _) => Arrow::None,
            _ if label.is_some() => {
                return Err(cur.err_at(
                    link_start,
                    "the two ends of this link use different markers",
                ))
            }
            _ => Arrow::None,
        };
        let save = cur.pos;
        cur.skip_ws();
        if cur.peek() == Some('|') {
            let open = cur.pos;
            cur.bump();
            if cur.peek() == Some('"') {
                let (t, ty) = cur.read_string()?;
                cur.skip_ws();
                if !cur.eat("|") {
                    return Err(cur.err_at(open, "unterminated `|` link label"));
                }
                label = Some((t, ty));
            } else {
                let end_pos = cur
                    .find("|")
                    .ok_or_else(|| cur.err_at(open, "unterminated `|` link label"))?;
                label = Some((cur.slice(cur.pos, end_pos), LabelType::Text));
                cur.pos = end_pos + 1;
            }
        } else {
            cur.pos = save;
        }
        let label = label.map(|(t, ty)| (clean_label(&t, ty), ty));
        Ok(Link {
            id,
            stroke,
            start,
            end,
            length,
            label,
        })
    }

    /// Mermaid's `addVertex`: creates the node on first use. Every call moves
    /// the vertex counter that numbers SVG ids (`flowchart-A-0`).
    fn ensure_node(&mut self, id: &str) -> usize {
        let counter = self.vertex_counter;
        self.vertex_counter += 1;
        if let Some(&i) = self.index.get(id) {
            return i;
        }
        self.chart.nodes.push(Node {
            id: id.to_string(),
            label: id.to_string(),
            dom_index: counter,
            ..Node::default()
        });
        let i = self.chart.nodes.len() - 1;
        self.index.insert(id.to_string(), i);
        i
    }

    fn finish(mut self) -> Result<Flowchart> {
        // Subgraphs, in closing order, and their members.
        let defs = std::mem::take(&mut self.subgraphs);
        let sg_index: HashMap<String, usize> = defs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.sg.id.clone(), i))
            .collect();
        let mut subgraphs: Vec<Subgraph> = defs.iter().map(|d| d.sg.clone()).collect();
        for (s, def) in defs.iter().enumerate() {
            for m in &def.members {
                if sg_index.contains_key(m) {
                    // Subgraph parents are resolved below.
                } else if let Some(&n) = self.index.get(m) {
                    if self.chart.nodes[n].subgraph.is_none() {
                        self.chart.nodes[n].subgraph = Some(s);
                    }
                }
            }
        }
        {
            // Mermaid 12.4.1 (`getData`, and agentflow's): closing-order
            // membership in reverse, the last assignment winning, minus any
            // that would nest a subgraph inside itself.
            for (parent, def) in defs.iter().enumerate().rev() {
                for &child in def.members.iter().filter_map(|id| sg_index.get(id)) {
                    let mut ancestor = Some(parent);
                    while let Some(i) = ancestor {
                        if i == child {
                            break;
                        }
                        ancestor = subgraphs[i].parent;
                    }
                    if ancestor.is_none() {
                        subgraphs[child].parent = Some(parent);
                    }
                }
            }
        }
        // A revisit from this walk is a cycle; earlier walks were already checked.
        let mut visited_from = vec![None; subgraphs.len()];
        for start in 0..subgraphs.len() {
            let mut current = Some(start);
            while let Some(s) = current {
                if visited_from[s] == Some(start) {
                    let (line, column) = defs[s].position;
                    return Err(Error::new(
                        ErrorKind::Syntax,
                        line,
                        column,
                        format!(
                            "cyclic subgraph containment involving `{}`",
                            subgraphs[s].id
                        ),
                    ));
                }
                if visited_from[s].is_some() {
                    break;
                }
                visited_from[s] = Some(start);
                current = subgraphs[s].parent;
            }
        }
        self.chart.subgraphs = subgraphs;
        self.link_subgraphs(&sg_index);
        if self.chart.config.layout.as_deref() == Some("swimlane") {
            let lost_members = defs
                .iter()
                .map(|def| def.lost_duplicate_member)
                .collect::<Vec<_>>();
            super::swimlane_legacy::finalize_chart(&mut self.chart, &lost_members);
        }
        Ok(self.chart)
    }

    /// A node whose id is a subgraph id is the subgraph itself: retarget its
    /// links, move its classes and styles, and drop the node.
    fn link_subgraphs(&mut self, sg_index: &HashMap<String, usize>) {
        if !self
            .chart
            .nodes
            .iter()
            .any(|n| sg_index.contains_key(&n.id))
        {
            return;
        }
        let mut remap: Vec<EdgeEnd> = Vec::with_capacity(self.chart.nodes.len());
        let mut kept = Vec::new();
        for n in std::mem::take(&mut self.chart.nodes) {
            match sg_index.get(&n.id) {
                Some(&s) => {
                    let sg = &mut self.chart.subgraphs[s];
                    sg.classes.extend(n.classes);
                    sg.styles.extend(n.styles);
                    remap.push(EdgeEnd::Subgraph(s));
                }
                None => {
                    remap.push(EdgeEnd::Node(kept.len()));
                    kept.push(n);
                }
            }
        }
        self.chart.nodes = kept;
        for e in &mut self.chart.edges {
            for end in [&mut e.from, &mut e.to] {
                if let EdgeEnd::Node(i) = *end {
                    *end = remap[i];
                }
            }
        }
        self.index = self
            .chart
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
    }
}

/// `pickFlowchartLayoutMetadata` over `metadata = { ...metadata, ...doc }`:
/// the grid layout keys of `data` override the ones already set.
fn merge_layout_metadata(target: &mut Option<Value>, data: &Value) {
    const KEYS: [&str; 4] = ["row", "column", "horizontalAlign", "verticalAlign"];
    for key in KEYS {
        if let Some(v) = data.get(key) {
            let map = target.get_or_insert_with(|| Value::Map(Default::default()));
            if let Value::Map(m) = map {
                m.insert(key.to_string(), v.clone());
            }
        }
    }
}

fn apply_node_data(node: &mut Node, data: &Value) -> std::result::Result<(), String> {
    merge_layout_metadata(&mut node.layout_metadata, data);
    if let Some(shape) = data.get("shape").and_then(Value::as_str) {
        if shape != shape.to_lowercase() || shape.contains('_') {
            return Err(format!(
                "no such shape: `{shape}`, shape names are lowercase"
            ));
        }
        node.shape =
            NodeShape::from_name(shape).ok_or_else(|| format!("no such shape: `{shape}`"))?;
    }
    if let Some(label) = data.get("label").and_then(Value::as_str) {
        if !label.is_empty() {
            node.label_type = match data.get("labelType").and_then(Value::as_str) {
                Some("string") => LabelType::String,
                Some("text") => LabelType::Text,
                _ => LabelType::Markdown,
            };
            node.label = clean_label(label, node.label_type);
        }
    }
    // Truthy strings, as `if (doc?.icon)` reads them.
    let text = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    if let Some(icon) = text("icon") {
        node.icon = Some(icon);
    }
    if let Some(form) = text("form") {
        node.form = Some(form);
    }
    if let Some(pos) = text("pos") {
        node.pos = Some(pos);
    }
    // `Number(doc.w)`.
    let number = |key: &str| match data.get(key)? {
        Value::Num(n) if *n != 0.0 => Some(*n),
        Value::Str(s) if !s.is_empty() => Some(s.trim().parse().unwrap_or(f64::NAN)),
        _ => None,
    };
    if let Some(w) = number("w") {
        node.asset_width = Some(w);
    }
    if let Some(h) = number("h") {
        node.asset_height = Some(h);
    }
    let has_asset = data.get("icon").is_some() || data.get("img").is_some();
    if has_asset && data.get("label").is_none() && node.label == node.id {
        node.label.clear();
    }
    Ok(())
}

fn apply_edge_data(edge: &mut Edge, data: &Value) {
    if let Some(a) = data.get("animate").and_then(Value::as_bool) {
        edge.animate = a;
    }
    if let Some(a) = data.get("animation").and_then(Value::as_str) {
        edge.animation = Some(a.to_string());
    }
    if let Some(c) = data.get("curve").and_then(Value::as_str) {
        edge.curve = Some(c.to_string());
    }
}

/// Reads a node label up to one of `closers`. `None` means no closer was found.
fn shape_text(
    cur: &mut Cursor,
    closers: &[(&str, NodeShape)],
) -> Result<Option<(NodeShape, String, LabelType)>> {
    if cur.peek() == Some('"') {
        let (text, ty) = cur.read_string()?;
        cur.skip_ws();
        for (closer, shape) in closers {
            if cur.eat(closer) {
                return Ok(Some((*shape, text, ty)));
            }
        }
        return Ok(None);
    }
    let best = closers
        .iter()
        .filter_map(|(closer, shape)| cur.find(closer).map(|p| (p, *closer, *shape)))
        .min_by_key(|(p, _, _)| *p);
    Ok(best.map(|(p, closer, shape)| {
        let text = cur.slice(cur.pos, p);
        cur.pos = p + closer.chars().count();
        (shape, text, LabelType::Text)
    }))
}

/// Marker right after the line of a link: `>`, `o` or `x`. Like Mermaid,
/// `A--oB` is a circle end towards `B`; write `A--- oB` to link to `oB`.
fn link_head(cur: &mut Cursor) -> Option<Arrow> {
    let arrow = match cur.peek()? {
        '>' => Arrow::Point,
        'o' => Arrow::Circle,
        'x' => Arrow::Cross,
        _ => return None,
    };
    cur.bump();
    Some(arrow)
}

type LinkParts = (Stroke, usize, Option<(String, LabelType)>, Arrow);

/// Edge text between `--` (or `==`) and the closing link, plain or quoted.
fn edge_text(cur: &mut Cursor, end: usize) -> Result<(String, LabelType)> {
    let start = cur.pos;
    let raw = cur.slice(start, end);
    let trimmed = raw.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let lead = raw.len() - raw.trim_start().len();
        cur.pos = start + raw[..lead].chars().count();
        let t = cur.read_string()?;
        cur.pos = end;
        return Ok(t);
    }
    cur.pos = end;
    Ok((raw, LabelType::Text))
}

/// `-->`, `---`, `-- text -->`, and the thick `==>` variants.
fn solid_link(cur: &mut Cursor, ch: char) -> Result<LinkParts> {
    let stroke = if ch == '-' {
        Stroke::Normal
    } else {
        Stroke::Thick
    };
    let start = cur.pos;
    let n = cur.count_run(ch);
    if n < 2 {
        return Err(cur.err_at(start, format!("expected a link such as `{ch}{ch}>`")));
    }
    if let Some(head) = link_head(cur) {
        return Ok((stroke, n - 1, None, head));
    }
    if n >= 3 {
        return Ok((stroke, n - 2, None, Arrow::None));
    }
    // Text form: `-- text -->`. The text runs up to the next `--`.
    let pattern: String = [ch, ch].iter().collect();
    let end = cur.find(&pattern).ok_or_else(|| {
        cur.err_at(
            start,
            format!("unterminated link text, expected `{pattern}>` after it"),
        )
    })?;
    // The closing link may start with `x`, `o` or `<` (`\s*[xo<]?--+[-xo>]`):
    // Jison ends the text before it, and it counts in the link's length.
    let lead = end > cur.pos && matches!(cur.chunk.text[end - 1], 'x' | 'o' | '<');
    let text = edge_text(cur, if lead { end - 1 } else { end })?;
    if lead {
        cur.bump();
    }
    let run = cur.count_run(ch);
    let m = run + usize::from(lead);
    let head = link_head(cur);
    if head.is_none() && run < 3 {
        return Err(cur.err_at(
            end,
            format!("expected `{pattern}>` or `{pattern}{ch}` to close the link text"),
        ));
    }
    let length = if head.is_some() { m - 1 } else { m - 2 };
    Ok((
        stroke,
        length.max(1),
        Some(text),
        head.unwrap_or(Arrow::None),
    ))
}

/// `-.->`, `-.-`, `-..->`, `.->`, `-. text .->`.
fn dotted_link(cur: &mut Cursor) -> Result<LinkParts> {
    let start = cur.pos;
    let dash = cur.eat("-");
    let dots = cur.count_run('.');
    if cur.eat("-") {
        let head = link_head(cur).unwrap_or(Arrow::None);
        return Ok((Stroke::Dotted, dots, None, head));
    }
    if !dash || dots != 1 {
        return Err(cur.err_at(start, "expected a dotted link such as `-.->`"));
    }
    let end = cur.find(".-").ok_or_else(|| {
        cur.err_at(
            start,
            "unterminated dotted link text, expected `.->` after it",
        )
    })?;
    let text = edge_text(cur, end)?;
    let dots = cur.count_run('.');
    cur.bump();
    let head = link_head(cur).unwrap_or(Arrow::None);
    Ok((Stroke::Dotted, dots.max(1), Some(text), head))
}

/// `fill:#f9f,stroke:#333,stroke-width:4px`. A `\,` keeps a comma inside a
/// value, as in Mermaid.
fn parse_styles(s: &str) -> Vec<StyleProp> {
    style_parts(s)
        .into_iter()
        .filter_map(|p| match p.split_once(':') {
            Some((k, v)) => (!k.trim().is_empty() && !v.trim().is_empty())
                .then(|| (k.trim().to_string(), v.trim().to_string())),
            // Mermaid keeps a bare word (`style A red`) as is; it has no effect.
            None => (!p.trim().is_empty()).then(|| (p.trim().to_string(), String::new())),
        })
        .collect()
}

/// The declarations of a style list, split on `,` and `;` (but not `\,`).
fn style_parts(s: &str) -> Vec<String> {
    let s = s.trim().trim_end_matches(';');
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&',') => {
                current.push(',');
                chars.next();
            }
            ',' | ';' => parts.push(std::mem::take(&mut current)),
            c => current.push(c),
        }
    }
    parts.push(current);
    parts
}

/// Normalizes a label: trims, strips surrounding quotes, turns `<br>` (and,
/// in plain text, a literal `\n`) into a newline, and decodes Mermaid
/// entities (`#quot;`, `#35;`). Inline HTML and Markdown stay as written.
pub(crate) fn clean_label(s: &str, ty: LabelType) -> String {
    let mut s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    let mut out = String::new();
    let mut rest = s;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(i) = lower.find("<br") else {
            out.push_str(rest);
            break;
        };
        match lower[i..].find('>') {
            Some(j)
                if lower[i + 3..i + j]
                    .trim()
                    .trim_end_matches('/')
                    .trim()
                    .is_empty() =>
            {
                out.push_str(&rest[..i]);
                out.push('\n');
                rest = &rest[i + j + 1..];
            }
            _ => {
                out.push_str(&rest[..i + 3]);
                rest = &rest[i + 3..];
            }
        }
    }
    if ty != LabelType::Markdown {
        out = out.replace("\\n", "\n");
    }
    let decoded = decode_entities(&out);
    if ty == LabelType::Markdown {
        // Markdown: a newline and the indentation after it is one line break.
        // A blank line starts a paragraph, which keeps its indentation.
        let mut out = String::with_capacity(decoded.len());
        let mut paragraph_start = true;
        for (i, line) in decoded.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            if line.trim().is_empty() {
                paragraph_start = true;
            } else if paragraph_start {
                out.push_str(line);
                paragraph_start = false;
            } else {
                out.push_str(line.trim_start());
            }
        }
        out
    } else {
        decoded
    }
}

/// Decodes entity markers left by [`encode_entities`]. Unknown names stay as
/// `&name;`, which HTML output shows as written.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find([ENTITY, ENTITY_NUM]) {
        out.push_str(&rest[..i]);
        let numeric = rest[i..].starts_with(ENTITY_NUM);
        let after = &rest[i + ENTITY.len_utf8()..];
        let Some(j) = after.find(ENTITY_END) else {
            out.push('#');
            rest = after;
            continue;
        };
        let name = &after[..j];
        let decoded = if numeric {
            name.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            source::named_entity(name)
        };
        match decoded {
            Some(c) => out.push(c),
            None if numeric => out.push_str(&format!("&#{name};")),
            None => out.push_str(&format!("&{name};")),
        }
        rest = &after[j + ENTITY_END.len_utf8()..];
    }
    out.push_str(rest);
    out
}

/// Restores entity markers to the HTML entities Mermaid passes on (`&quot;`).
pub(crate) fn restore_entities(s: &str) -> String {
    s.replace(ENTITY_NUM, "&#")
        .replace(ENTITY, "&")
        .replace(ENTITY_END, ";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_drops_the_nesting_that_closes_a_cycle() {
        let defs = [("first", "second"), ("second", "third"), ("third", "first")];
        let parser = Parser {
            subgraphs: defs
                .into_iter()
                .enumerate()
                .map(|(i, (id, member))| SubgraphDef {
                    sg: Subgraph {
                        id: id.into(),
                        ..Subgraph::default()
                    },
                    members: vec![member.into()],
                    lost_duplicate_member: false,
                    position: (i + 2, 1),
                })
                .collect(),
            ..Parser::default()
        };
        // Mermaid 12.4.1 walks the subgraphs in reverse closing order and
        // drops `first` listing `second`, which would close the loop.
        let chart = parser.finish().unwrap();
        let parents: Vec<Option<usize>> = chart.subgraphs.iter().map(|s| s.parent).collect();
        assert_eq!(parents, [Some(2), None, Some(1)]);
    }

    #[test]
    fn labels() {
        assert_eq!(
            clean_label(" a<br>b<BR/>c <br />d ", LabelType::Text),
            "a\nb\nc \nd"
        );
        let encoded: String = encode_entities(
            "say #quot;hi#quot; #35;1 #x #zz;"
                .chars()
                .zip(0..)
                .collect(),
        )
        .into_iter()
        .map(|c| c.0)
        .collect();
        assert_eq!(
            clean_label(&encoded, LabelType::Text),
            "say \"hi\" #1 #x &zz;"
        );
        assert_eq!(clean_label("a\\nb", LabelType::Text), "a\nb");
        assert_eq!(clean_label("a\n   b", LabelType::Markdown), "a\nb");
    }

    #[test]
    fn statements_split_outside_brackets() {
        let chars: Vec<char> = "A[a;b]-->|x;y|B; C".chars().collect();
        let parts: Vec<String> = split_statements(&chars)
            .map(|(s, e)| chars[s..e].iter().collect())
            .collect();
        assert_eq!(parts, ["A[a;b]-->|x;y|B", " C"]);
    }

    #[test]
    fn styles() {
        assert_eq!(
            parse_styles("fill:#f9f,stroke:#333,font-family:a\\,b;"),
            vec![
                ("fill".into(), "#f9f".into()),
                ("stroke".into(), "#333".into()),
                ("font-family".into(), "a,b".into())
            ]
        );
    }
}
