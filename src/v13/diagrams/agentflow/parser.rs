//! `diagram-agentflow/src/parser/` (`lexer.ts`, `source.ts`, `parser.ts`, `tables.ts`,
//! `trailing-commas.ts`, `detect.ts`): agentflow's dialect of the flow family
//! (`shared::parser::flow`). Its lexer keeps v12's `%%` comments as tokens (agentflow's DB set
//! `preserveCommentsWhenParsing`), reads `flow … end`, `global … end` and `connector`, and
//! links `-->`, `--x`, `-.-` and `-- text -->` only. The model builder is in [`super::model`].

use super::model::{destruct_link, AgentflowModel, Builder};
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::parser_kit::chars::{is_blank, is_space, space_len};
use crate::v13::core::parser_kit::source_view::{Hole, HoleKind, SourceView, SourceViewOptions};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::parser::flow::kinds::{flow_chars, state as S, Tail, ELLIPSE_STOP, K};
use crate::v13::shared::parser::flow::lexer::{FlowLexer, LexDialect, Token};
use crate::v13::shared::parser::flow::model::{DocItem, LabelText, LabelType, LinkInfo};
use crate::v13::shared::parser::flow::parser::{builder_limits, FlowParser, ParseDialect};
use crate::Result;

/// `flow`.
pub(crate) const FLOW: K = K::Own(0);
/// `connector`.
pub(crate) const CONNECTOR: K = K::Own(1);
/// `global`.
pub(crate) const GLOBAL: K = K::Own(2);
/// A `%%` comment outside labels (jison `COMMENT`): a statement end.
pub(crate) const COMMENT: K = K::Own(3);

// ---- the source view ---------------------------------------------------------------------------

/// The UTF-16 length of `s`.
fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `withCommentsLength`: the length of v12's `withComments` for `src[from..]`.
fn with_comments_length(src: &str, from: usize, directives: &[(usize, usize)]) -> usize {
    let mut n = utf16_len(&src[from..]);
    for &(s, e) in directives {
        if s >= from {
            n = n.saturating_sub(utf16_len(&src[s..e]));
        }
    }
    let b = src.as_bytes();
    let mut d = 0;
    let mut i = from;
    while let Some(k) = src[i..].find("\r\n") {
        let at = i + k;
        while d < directives.len() && directives[d].1 <= at {
            d += 1;
        }
        if directives.get(d).is_none_or(|r| r.0 > at) {
            n = n.saturating_sub(1);
        }
        i = at + 2;
        if i >= b.len() {
            break;
        }
    }
    n
}

/// `braceBlanks`: the `[start, end)` runs of `t` between a `}` and its line break.
fn brace_blanks(t: &str, from: usize) -> Vec<(usize, usize)> {
    let b = t.as_bytes();
    let mut out = Vec::new();
    let mut i = b[from.min(b.len())..]
        .iter()
        .position(|&c| c == b'}')
        .map(|k| k + from);
    while let Some(at) = i {
        let mut j = at + 1;
        while j < b.len() && b[j] != b'\n' && b[j] != b'\r' {
            let l = space_len(b, j);
            if l == 0 {
                break;
            }
            j += l;
        }
        if j > at + 1 && (j == b.len() || b[j] == b'\n' || b[j] == b'\r') {
            out.push((at + 1, j));
        }
        i = b[j.min(b.len())..]
            .iter()
            .position(|&c| c == b'}')
            .map(|k| k + j);
    }
    out
}

/// `withDrops`: the view over `holes` plus the blanks v12 removed after them.
fn with_drops(src: &str, from: usize, holes: Vec<Hole>, mask: Vec<u8>, trim: bool) -> SourceView {
    let base = SourceView::from_parts(src, holes.clone(), Vec::new());
    let t = base.text.as_bytes();
    let mut spans = brace_blanks(&base.text, from);
    if trim {
        let mut e = from;
        while e < t.len() {
            let l = space_len(t, e);
            if l == 0 {
                break;
            }
            e += l;
        }
        if e > from {
            spans.insert(0, (from, e));
        }
    }
    let mut blanks: Vec<Hole> = Vec::new();
    for (a, b) in spans {
        for i in a..b {
            let s = base.source(i);
            match blanks.last_mut() {
                Some(last) if last.end == s => last.end += 1,
                _ => blanks.push(Hole {
                    start: s,
                    end: s + 1,
                    kind: HoleKind::Drop,
                }),
            }
        }
    }
    if blanks.is_empty() {
        return SourceView::from_parts(src, holes, mask);
    }
    let mut all = holes;
    all.extend(blanks);
    all.sort_by_key(|h| h.start);
    SourceView::from_parts(src, all, mask)
}

/// `agentflowSourceView`: what v12 did to an agentflow text before its lexer saw it (comments
/// kept), or past `maxTextSize` its comment-free text.
pub(crate) fn source_view(
    src: &str,
    from: usize,
    directives: &[(usize, usize)],
    max_text_size: f64,
) -> SourceView {
    let mask = SourceView::tag_quote_mask(src, from);
    if with_comments_length(src, from, directives) as f64 > max_text_size {
        let core = SourceView::new(src, from, directives, SourceViewOptions::default());
        return with_drops(src, from, core.holes, mask, true);
    }
    let mut holes: Vec<Hole> = directives
        .iter()
        .filter(|d| d.0 >= from)
        .map(|&(start, end)| Hole {
            start,
            end,
            kind: HoleKind::Directive,
        })
        .collect();
    if src[from..].contains(';') {
        for d in SourceView::dropped_semicolons_of(src, from, &holes) {
            holes.push(Hole {
                start: d,
                end: d + 1,
                kind: HoleKind::Drop,
            });
        }
        holes.sort_by_key(|h| h.start);
    }
    with_drops(src, from, holes, mask, false)
}

// ---- the lexer ---------------------------------------------------------------------------------

static CHARS: [u8; 128] = flow_chars(true, false, b"a@c\"h_cgesdlif");

static KEYWORDS: [(&str, K, Tail); 9] = [
    ("agentflow-beta", K::Graph, Tail::Graph),
    ("connector", CONNECTOR, Tail::None),
    ("global", GLOBAL, Tail::Blanks),
    ("end", K::EndKw, Tail::Blanks),
    ("style", K::Style, Tail::None),
    ("default", K::Default, Tail::None),
    ("linkStyle", K::LinkStyle, Tail::None),
    ("interpolate", K::Interpolate, Tail::None),
    ("flow", FLOW, Tail::None),
];

/// `LinkEnds`: the ends of the links after the blanks at `from` (`None` when none matches).
#[derive(Clone, Copy, Default)]
struct LinkEnds {
    from: Option<usize>,
    link: Option<usize>,
    start_link: Option<usize>,
    dotted: Option<usize>,
}

/// Agentflow's own lexer state: the memos that keep its scans linear.
#[derive(Default)]
pub(crate) struct AgentflowLex {
    tabs: Option<(usize, usize)>,
    memo: LinkEnds,
    dashes: Option<(usize, usize)>,
}

type Lx<'a, 'v> = FlowLexer<'v, AgentflowLex>;

fn is_nl(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}

impl AgentflowLex {
    /// The end of the line at `q`: its line break, or the end.
    fn line_break(lx: &Lx<'_, '_>, q: usize) -> usize {
        let mut j = q;
        while j < lx.n && !is_nl(lx.text[j]) {
            j += 1;
        }
        j
    }

    /// The first character after the `[ \t]` run at `q`.
    fn skip_tabs(lx: &mut Lx<'_, '_>, q: usize) -> usize {
        if let Some((a, b)) = lx.d.tabs {
            if q >= a && q <= b {
                return b;
            }
        }
        let mut j = q;
        while j < lx.n && matches!(lx.text[j], b' ' | b'\t') {
            j += 1;
        }
        lx.d.tabs = Some((q, j));
        j
    }

    /// `%%` not followed by `{` at `q`.
    fn is_comment(lx: &Lx<'_, '_>, q: usize) -> bool {
        lx.b(q) == b'%' && lx.b(q + 1) == b'%' && lx.b(q + 2) != b'{'
    }

    /// The end of the dash run at `j`.
    fn dash_run_end(lx: &mut Lx<'_, '_>, j: usize) -> usize {
        if let Some((a, b)) = lx.d.dashes {
            if j >= a && j < b {
                return b;
            }
        }
        let mut e = j;
        while lx.b(e) == b'-' {
            e += 1;
        }
        lx.d.dashes = Some((j, e));
        e
    }

    /// `links(q)`: `\s*--+[x>]\s*`, `\s*--\s*` and `\s*-.+-\s*` after the blanks at `q`.
    fn links(lx: &mut Lx<'_, '_>, q: usize) -> LinkEnds {
        let j = lx.skip_ws(q);
        if lx.d.memo.from == Some(j) {
            return lx.d.memo;
        }
        let mut m = LinkEnds {
            from: Some(j),
            ..Default::default()
        };
        if lx.b(j) == b'-' {
            let d = lx.b(j + 1);
            if d == b'-' {
                let e = Self::dash_run_end(lx, j);
                let c = lx.b(e);
                m.start_link = Some(lx.skip_ws(j + 2));
                if c == b'x' || c == b'>' {
                    m.link = Some(lx.skip_ws(e + 1));
                }
            } else if d == b'.' {
                let mut e = j + 2;
                while lx.b(e) == b'.' {
                    e += 1;
                }
                if lx.b(e) == b'-' {
                    m.dotted = Some(lx.skip_ws(e + 1));
                }
            }
        }
        lx.d.memo = m;
        m
    }

    /// `[ \t]*"%%"(?!\{)[^\n]*` at p.
    fn comment(lx: &mut Lx<'_, '_>) -> bool {
        let p = lx.p;
        let j = Self::skip_tabs(lx, p);
        if !Self::is_comment(lx, j) {
            return false;
        }
        let e = Self::line_break(lx, j);
        lx.emit(COMMENT, p, e);
        true
    }

    /// A label's `%%` comment, which jison skips: trivia.
    fn label_comment(lx: &mut Lx<'_, '_>) -> bool {
        if !Self::is_comment(lx, lx.p) {
            return false;
        }
        lx.p = Self::line_break(lx, lx.p);
        true
    }

    /// The bare `agentflow` header (the first only).
    fn bare_header(lx: &mut Lx<'_, '_>) -> bool {
        if !lx.text[lx.p..].starts_with(b"agentflow") {
            return false;
        }
        let e = lx.p + 9;
        let c = lx.c(e);
        (e >= lx.n || is_space(c) || c == u32::from(b';')) && lx.graph(9)
    }
}

impl LexDialect for AgentflowLex {
    fn chars() -> &'static [u8; 128] {
        &CHARS
    }

    fn keywords() -> &'static [(&'static str, K, Tail)] {
        &KEYWORDS
    }

    const TRIM: bool = false;

    fn initial(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        if lx.first_graph && (c == u32::from(b'%') || is_blank(c)) && Self::comment(lx) {
            return true;
        }
        if lx.first_graph && Self::bare_header(lx) {
            return true;
        }
        lx.family_initial(c)
    }

    fn word(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        (c == u32::from(b'%') && Self::comment(lx)) || lx.word(c)
    }

    fn link(lx: &mut FlowLexer<'_, Self>, _c: u32) -> bool {
        let p = lx.p;
        let m = Self::links(lx, p);
        if let Some(e) = m.link {
            lx.emit(K::Link, p, e);
            return true;
        }
        if let Some(e) = m.start_link {
            lx.push_state(S::EDGE_TEXT);
            lx.emit(K::StartLink, p, e);
            return true;
        }
        if let Some(e) = m.dotted {
            lx.emit(K::Link, p, e);
            return true;
        }
        false
    }

    fn blank_rule(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        if !is_space(c) {
            return false;
        }
        if Self::link(lx, c) {
            return true;
        }
        if is_blank(c) && Self::comment(lx) {
            return true;
        }
        if let Some(e) = lx.newline_end(lx.p) {
            lx.emit(K::Newline, lx.p, e);
            return true;
        }
        let l = space_len(&lx.text, lx.p).max(1);
        lx.token(K::Space, l)
    }

    fn edge_text(lx: &mut FlowLexer<'_, Self>, c: u32) -> bool {
        let p = lx.p;
        if c == u32::from(b'"') && lx.is_quote(p) {
            lx.quote();
            return true;
        }
        if let Some(e) = Self::links(lx, p).link {
            lx.pop_state();
            lx.emit(K::Link, p, e);
            return true;
        }
        if c == u32::from(b'-') && lx.b(p + 1) == b'-' {
            return false;
        }
        let mut q = p + 1;
        while q < lx.n {
            let ch = lx.text[q];
            if ch == b'"' && lx.is_quote(q) {
                break;
            }
            if ch == b'-' {
                if lx.b(q + 1) == b'-' {
                    break;
                }
            } else if lx.space_at(q) {
                if Self::links(lx, q).link.is_some() {
                    break;
                }
                q = lx.blank_run_after(q);
                continue;
            }
            q += 1;
        }
        lx.emit(K::EdgeText, p, q);
        true
    }

    fn label_token(lx: &mut FlowLexer<'_, Self>, c: u32) -> Option<bool> {
        match lx.state {
            S::TEXT | S::TRAP_TEXT => {
                if c != u32::from(b'%') || lx.b(lx.p + 1) != b'%' {
                    return None;
                }
                Some(Self::label_comment(lx))
            }
            S::ELLIPSE_TEXT => Self::label_comment(lx).then_some(true),
            _ => None,
        }
    }

    fn ellipse_run(lx: &mut FlowLexer<'_, Self>, q: usize) -> usize {
        let mut q = q;
        while q < lx.n {
            let ch = lx.text[q];
            if lx.class(u32::from(ch), ELLIPSE_STOP) || (ch == b'"' && lx.is_quote(q)) {
                break;
            }
            if (ch == b'-' || ch == b'/') && lx.b(q + 1) == b')' {
                break;
            }
            if Self::is_comment(lx, q) {
                break;
            }
            q += 1;
        }
        q
    }
}

// ---- the parser --------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Flow,
    Global,
}

/// An open `flow` or `global` block.
struct Frame {
    kind: FrameKind,
    id: Option<LabelText>,
    title: Option<LabelText>,
    data: Option<Map>,
    list: Vec<DocItem>,
    collect: bool,
}

/// Agentflow's own parse state.
pub(crate) struct AgentflowParse {
    frames: Vec<Frame>,
    max_depth: usize,
}

type P<'a> = FlowParser<'a, AgentflowParse>;

fn not_found<T>(p: &P<'_>, what: &str) -> Result<T> {
    p.fail(what)
}

impl AgentflowParse {
    /// `flow`, `flow id`, `flow id[title]`, each named one with optional metadata.
    fn flow_header(p: &mut P<'_>) -> Result<()> {
        p.i += 1;
        let mut id = None;
        let mut title = None;
        let mut data = None;
        if !p.line_end() {
            p.expect(K::Space)?;
            id = Some(p.text_no_tags()?);
            if p.kind() == K::Sqs {
                p.i += 1;
                title = Some(p.text()?);
                p.expect(K::Sqe)?;
            }
            if p.kind() == K::ShapeData {
                data = Self::shape_data(p)?;
            }
            if !p.line_end() {
                return not_found(p, "a line break or `;`");
            }
        }
        p.i += 1;
        Self::open_frame(p, FrameKind::Flow, id, title, data)
    }

    fn open_frame(
        p: &mut P<'_>,
        kind: FrameKind,
        id: Option<LabelText>,
        title: Option<LabelText>,
        data: Option<Map>,
    ) -> Result<()> {
        let frame = Frame {
            kind,
            id,
            title,
            data,
            list: std::mem::take(&mut p.list),
            collect: p.collect,
        };
        p.d.frames.push(frame);
        p.collect = true;
        if p.d.frames.len() == p.d.max_depth + 1 {
            return Err(limit_error(format!(
                "Flows are nested {} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                p.d.frames.len(),
                p.d.max_depth
            )));
        }
        Ok(())
    }

    fn close_frame(p: &mut P<'_>, frame: Frame) -> Result<()> {
        let list = std::mem::take(&mut p.list);
        let item = match frame.kind {
            FrameKind::Global => {
                p.db.add_global(&list);
                None
            }
            FrameKind::Flow => {
                // `flow id` has an empty title; `flow id[title]` the bracketed one.
                let title = frame.id.as_ref().map(|_| {
                    frame.title.clone().unwrap_or(LabelText {
                        text: String::new(),
                        ty: LabelType::Text,
                    })
                });
                let ids = &mut p.ids;
                let (fid, opening) =
                    p.db.add_flow(frame.id.as_ref(), &list, title.as_ref(), |name| {
                        ids.subgraph(name)
                    });
                // v12 applied the header's metadata once the flow existed, at its `end`.
                if let Some(data) = frame.data {
                    let r = p.db.add_vertex_data(&fid, &opening, data);
                    r.map_err(|e| p.build_error(e))?;
                }
                Some(fid)
            }
        };
        p.list = frame.list;
        p.collect = frame.collect;
        if p.collect {
            if let Some(item) = item {
                p.list.push(DocItem::Str(item));
            }
        }
        Ok(())
    }

    /// `connector id`, `connector id[title]`, each with optional metadata: its id.
    fn connector_statement(p: &mut P<'_>) -> Result<DocItem> {
        p.i += 1;
        p.expect(K::Space)?;
        let id = p.text_no_tags()?;
        let mut title = None;
        if p.kind() == K::Sqs {
            p.i += 1;
            title = Some(p.text()?);
            p.expect(K::Sqe)?;
        }
        let data = if p.kind() == K::ShapeData {
            Self::shape_data(p)?
        } else {
            None
        };
        if !p.line_end() {
            return not_found(p, "a line break or `;`");
        }
        let name = js_trim(&id.text).to_string();
        let ast = p.ids.node(&name);
        let sid = p.db.add_connector(&name, title.as_ref(), &ast);
        if let Some(data) = data {
            if !sid.is_empty() {
                let r = p.db.add_vertex_data(&sid, &ast, data);
                r.map_err(|e| p.build_error(e))?;
            }
        }
        p.separator()?;
        Ok(DocItem::Str(sid))
    }
}

/// `stripLineTrailingCommas`: the multi-line `@{ … }` body without the commas that end its
/// lines, for v12's one retry (D464).
pub(crate) fn strip_line_trailing_commas(body: &str) -> String {
    let mut single = false;
    let mut double = false;
    let mut flow_depth = 0usize;
    let mut block_indent: Option<usize> = None;
    let mut out: Vec<String> = Vec::new();
    let indent_of = |line: &str| line.len() - line.trim_start_matches(is_js_ws).len();
    for line in body.split('\n') {
        if let Some(bi) = block_indent {
            if js_trim(line).is_empty() || indent_of(line) > bi {
                out.push(line.to_string());
                continue;
            }
            block_indent = None;
        }
        // `scanLine`.
        let chars: Vec<char> = line.chars().collect();
        let mut comment: Option<usize> = None;
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if double {
                if ch == '\\' {
                    i += 1;
                } else if ch == '"' {
                    double = false;
                }
            } else if single {
                if ch == '\'' {
                    single = false;
                }
            } else if ch == '"' {
                double = true;
            } else if ch == '\'' {
                single = true;
            } else if ch == '#' && (i == 0 || chars[i - 1] == ' ' || chars[i - 1] == '\t') {
                comment = Some(i);
                break;
            } else if ch == '[' || ch == '{' {
                flow_depth += 1;
            } else if ch == ']' || ch == '}' {
                flow_depth = flow_depth.saturating_sub(1);
            }
            i += 1;
        }
        if single || double || flow_depth > 0 {
            out.push(line.to_string());
            continue;
        }
        let split = comment.map_or(line.len(), |k| {
            chars[..k].iter().map(|c| c.len_utf8()).sum()
        });
        let (code, rest) = line.split_at(split);
        if opens_block_scalar(code) {
            block_indent = Some(indent_of(line));
            out.push(line.to_string());
            continue;
        }
        // `code.replace(/,([\t ]*)$/, '$1')`.
        let body = code.trim_end_matches([' ', '\t']);
        let tail = &code[body.len()..];
        let code = match body.strip_suffix(',') {
            Some(b) => format!("{b}{tail}"),
            None => code.to_string(),
        };
        out.push(code + rest);
    }
    out.join("\n")
}

fn is_js_ws(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

/// `/:\s*[>|][\d+-]*\s*$/`.
fn opens_block_scalar(code: &str) -> bool {
    let t = code.trim_end_matches(is_js_ws);
    let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
    let Some(t) = t.strip_suffix(['>', '|']) else {
        return false;
    };
    t.trim_end_matches(is_js_ws).ends_with(':')
}

fn parse_yaml(text: &str) -> std::result::Result<Value, String> {
    crate::v13::core::preprocess::yaml::parse_yaml(text, 0, text.len(), "").map_err(|e| e.message)
}

impl AgentflowParse {
    /// `@{ … }`, read as v12 read it, with its trailing-comma retry; a value that is no map is
    /// `{}`.
    fn shape_data(p: &mut P<'_>) -> Result<Option<Map>> {
        let at = p.at(p.i);
        let block = p.data_block()?;
        let first = if block.multiline {
            parse_yaml(&format!("{}\n", block.built))
        } else {
            parse_yaml(&format!("{{\n{}\n}}", block.built))
        };
        let value = match first {
            Ok(v) => v,
            Err(message) => {
                let mut retried = None;
                if block.multiline {
                    let stripped = strip_line_trailing_commas(&block.built);
                    if stripped != block.built {
                        retried = parse_yaml(&format!("{stripped}\n")).ok();
                    }
                }
                match retried {
                    Some(v) => v,
                    None => return Err(syntax_error(p.src, at, message)),
                }
            }
        };
        Ok(Some(match value {
            Value::Obj(m) => m,
            _ => Map::new(),
        }))
    }
}

impl ParseDialect for AgentflowParse {
    type B = Builder;
    const DATA_BLANKS: bool = false;

    fn is_keyword(k: K) -> bool {
        k == FLOW || k == GLOBAL || k == CONNECTOR
    }

    fn is_separator(k: K) -> bool {
        k == COMMENT
    }

    fn on_mention(p: &mut FlowParser<'_, Self>, name: &str) {
        p.ids.node(name);
    }

    fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
        destruct_link(end, start)
    }

    fn block(p: &mut P<'_>, t: K) -> Result<bool> {
        if t == COMMENT {
            p.i += 1;
        } else if t == FLOW {
            Self::flow_header(p)?;
        } else if t == GLOBAL {
            p.i += 1;
            p.separator()?;
            Self::open_frame(p, FrameKind::Global, None, None, None)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn close_end(p: &mut P<'_>) -> Result<()> {
        let Some(frame) = p.d.frames.pop() else {
            return Err(syntax_error(
                p.src,
                p.at(p.i),
                "Unexpected `end`: there is no open `flow` or `global` to close. Remove it, or add a `flow` above.",
            ));
        };
        p.i += 1;
        Self::close_frame(p, frame)
    }

    fn close_open_blocks(p: &mut P<'_>) -> Result<()> {
        if let Some(frame) = p.d.frames.last() {
            let kind = if frame.kind == FrameKind::Flow {
                "flow"
            } else {
                "global"
            };
            return Err(syntax_error(
                p.src,
                p.src.len(),
                format!("Unclosed {kind}: this `{kind}` has no `end`. Add `end` to close it."),
            ));
        }
        Ok(())
    }

    fn own_statement(p: &mut P<'_>, t: K) -> Result<Option<DocItem>> {
        if t == CONNECTOR {
            return Self::connector_statement(p).map(Some);
        }
        Ok(None)
    }

    fn shape_data(p: &mut P<'_>) -> Result<Option<Map>> {
        Self::shape_data(p)
    }
}

/// `parseAgentflow`.
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    limits: &Limits,
    inherit_dir: bool,
    max_text_size: f64,
) -> Result<AgentflowModel> {
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let view = source_view(src, pre.body_start, &directives, max_text_size);
    let from = view.local(pre.body_start);
    let toks: Vec<Token> = FlowLexer::new(&view, from, true, AgentflowLex::default()).run();
    let db = Builder::new(builder_limits(limits, inherit_dir));
    let mut p = FlowParser::new(
        src,
        &view,
        toks,
        db,
        AgentflowParse {
            frames: Vec::new(),
            max_depth: limits.max_depth,
        },
    );
    p.header()?;
    p.document()?;
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    Ok(p.db.finish(title))
}
