//! Inline images in labels: `packages/core/src/text/image-label.ts` (D904, D907, D934). With
//! `imageLabels: true`, HTML `<img>` and Markdown `![alt](url)` become measured `<image>`
//! boxes (their URL checked with `check_image_url`); without it an `<img>` is drawn as
//! written, but for the payload of a `data:` URI, drawn as `…`.

use super::entities::{decode_entities, decode_xml_entities, entity_at};
use super::inline::{ImageConfig, MAX_BOXES};
use super::link_label::{
    attr, attr_matches, is_escapable, md_link_at, parse_tag_attrs, tag_end, LineMarks,
};
use crate::v13::core::svg::fragment::{FragChild, Fragment, InlineBox};
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::svg::url::check_image_url;
use crate::v13::core::svg::Attr;

const MAX_DIM: f64 = 4000.0;

/// `ImageLabelContext`: one label's image settings and how many boxes it holds.
#[derive(Debug)]
pub(crate) struct ImageContext<'a> {
    pub font_size: f64,
    pub ascent: f64,
    pub line_height: f64,
    pub cfg: &'a ImageConfig,
    pub boxes: usize,
}

/// `ImgTagResult`: where the scan resumes, and a box, a text, or a payload cut.
#[derive(Debug, Default)]
pub(crate) struct ImgFound {
    pub next: usize,
    pub boxed: Option<InlineBox>,
    pub text: Option<String>,
    /// The span drawn as `…` and the tag's end.
    pub cut: Option<[usize; 3]>,
}

struct ImgAttrs {
    src: Option<String>,
    width: Option<String>,
    height: Option<String>,
    alt: Option<String>,
    title: Option<String>,
}

/// `RE_DIM`: `^\s*(\d+(?:\.\d+)?)(?:px)?\s*$` (case-insensitive).
fn parse_dim(raw: Option<&str>) -> Option<f64> {
    let t = js_trim(raw.unwrap_or(""));
    let b = t.as_bytes();
    let int = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if int == 0 {
        return None;
    }
    let mut end = int;
    if b.get(int) == Some(&b'.') {
        let frac = b[int + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if frac > 0 {
            end = int + 1 + frac;
        }
    }
    let rest = &t[end..];
    if !(rest.is_empty() || rest.eq_ignore_ascii_case("px")) {
        return None;
    }
    let n: f64 = t[..end].parse().ok()?;
    (n > 0.0 && n <= MAX_DIM).then_some(n)
}

fn image_box(raw: &str, href: String, a: &ImgAttrs, ctx: &ImageContext<'_>) -> InlineBox {
    let w = parse_dim(a.width.as_deref());
    let h = parse_dim(a.height.as_deref());
    let side = w.or(h).unwrap_or(ctx.font_size * 5.0);
    let width = w.unwrap_or(side);
    let height = h.unwrap_or(side);
    let mut attrs: Vec<(&'static str, Attr<'static>)> = vec![
        ("href", Attr::Owned(href)),
        ("width", Attr::Num(width)),
        ("height", Attr::Num(height)),
        ("preserveAspectRatio", Attr::Str("xMidYMid meet")),
    ];
    if let Some(alt) = a.alt.as_ref().filter(|a| !a.is_empty()) {
        attrs.push(("aria-label", Attr::Owned(alt.clone())));
    }
    let children = match a.title.as_ref().filter(|t| !t.is_empty()) {
        Some(t) => vec![FragChild::Node(Fragment {
            tag: "title",
            attrs: Vec::new(),
            children: vec![FragChild::Text(t.clone())],
        })],
        None => Vec::new(),
    };
    InlineBox {
        text: raw.to_string(),
        width,
        height,
        baseline: ctx.ascent + (height - ctx.line_height) / 2.0,
        node: Fragment {
            tag: "image",
            attrs,
            children,
        },
    }
}

/// `pastDrawn`: the index in `source` past the first `n` bytes drawn from `from`, character
/// references decoded.
fn past_drawn(source: &str, from: usize, n: usize) -> usize {
    let mut at = from;
    let mut drawn = 0;
    while drawn < n && at < source.len() {
        match entity_at(source, at, false).filter(|_| source.as_bytes()[at] == b'&') {
            Some((text, len)) => {
                drawn += text.len();
                at += len;
            }
            None => {
                let c = source[at..].chars().next().map_or(1, char::len_utf8);
                drawn += c;
                at += c;
            }
        }
    }
    at
}

/// `RE_DATA_HEAD`: `^\s*data:(?:[^,]{0,64},)?` (case-insensitive), its length in bytes.
fn data_head(s: &str) -> Option<usize> {
    let start = s.len() - s.trim_start_matches(is_js_space).len();
    let rest = &s[start..];
    if rest.len() < 5 || !rest.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        return None;
    }
    let after = start + 5;
    let mut units = 0;
    for (i, c) in s[after..].char_indices() {
        if c == ',' {
            return Some(after + i + 1);
        }
        units += c.len_utf16();
        if units > 64 {
            break;
        }
    }
    Some(after)
}

/// `payloadOf`: the span of `raw`, an `<img>` tag, holding the payload of a `data:` URI in its
/// first `src` with a value.
fn payload_of(raw: &str) -> Option<(usize, usize)> {
    let body = &raw[..raw.len() - if raw.ends_with("/>") { 2 } else { 1 }];
    for m in attr_matches(body) {
        let Some(value) = m.value else { continue };
        if !m.name.eq_ignore_ascii_case("src") {
            continue;
        }
        let head = data_head(&decode_entities(value))?;
        let at = m.value_at;
        let from = past_drawn(raw, at, head);
        return (from < at + value.len()).then_some((from, at + value.len()));
    }
    None
}

/// `shortened`: an `<img>` tag with its `data:` payload drawn as `…`.
fn shortened(raw: &str) -> String {
    match raw.starts_with('<').then(|| payload_of(raw)).flatten() {
        Some((a, b)) => format!("{}…{}", &raw[..a], &raw[b..]),
        None => raw.to_string(),
    }
}

fn img_from_attrs(raw: &str, a: ImgAttrs, next: usize, ctx: &mut ImageContext<'_>) -> ImgFound {
    if ctx.cfg.ascii {
        return ImgFound {
            next,
            text: Some(
                a.alt
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| shortened(raw)),
            ),
            ..Default::default()
        };
    }
    if ctx.boxes >= MAX_BOXES {
        return ImgFound {
            next,
            text: Some(shortened(raw)),
            ..Default::default()
        };
    }
    let href = a
        .src
        .as_deref()
        .map(js_trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| check_image_url(s, ctx.cfg.security));
    let Some(href) = href else {
        return ImgFound {
            next,
            text: a.alt,
            ..Default::default()
        };
    };
    ctx.boxes += 1;
    let b = image_box(raw, href, &a, ctx);
    ImgFound {
        next,
        boxed: Some(b),
        ..Default::default()
    }
}

/// `RE_IMG_START` (sticky, case-insensitive): `<img` followed by a space, `/` or `>`.
fn img_start(source: &str, at: usize) -> bool {
    let b = source.as_bytes();
    b.get(at) == Some(&b'<')
        && b.len() >= at + 4
        && b[at + 1..at + 4].eq_ignore_ascii_case(b"img")
        && source[at + 4..]
            .chars()
            .next()
            .is_some_and(|c| is_js_space(c) || c == '/' || c == '>')
}

/// `imgTagAt`: an HTML `<img …>` at `at`. Without `ctx` (`imageLabels` off) only a `data:`
/// payload to cut is found.
pub(crate) fn img_tag_at(
    source: &str,
    at: usize,
    marks: &mut LineMarks,
    ctx: Option<&mut ImageContext<'_>>,
) -> Option<ImgFound> {
    if !img_start(source, at) {
        return None;
    }
    let next = tag_end(source, at, at + 4, marks, None)?;
    let raw = &source[at..next];
    let Some(ctx) = ctx else {
        let (a, b) = payload_of(raw)?;
        return Some(ImgFound {
            next: 0,
            cut: Some([at + a, at + b, next]),
            ..Default::default()
        });
    };
    let body = &raw[4..raw.len() - if raw.ends_with("/>") { 2 } else { 1 }];
    let a = parse_tag_attrs(body);
    let dec = |v: Option<&str>| {
        v.map(|v| {
            if v.is_empty() {
                String::new()
            } else {
                decode_xml_entities(v)
            }
        })
    };
    let attrs = ImgAttrs {
        src: dec(attr(&a, "src")),
        width: attr(&a, "width").map(str::to_string),
        height: attr(&a, "height").map(str::to_string),
        alt: dec(attr(&a, "alt")),
        title: dec(attr(&a, "title")),
    };
    Some(img_from_attrs(raw, attrs, next, ctx))
}

/// `mdImageAt`: a Markdown `![alt](url "title")` at `!` (`i`), when images are on.
pub(crate) fn md_image_at(
    source: &str,
    i: usize,
    marks: &mut LineMarks,
    img: Option<&mut ImageContext<'_>>,
) -> Option<ImgFound> {
    let img = img?;
    let found = md_link_at(source, i + 1, marks)?;
    let mut unescaped = String::with_capacity(found.label.len());
    let mut chars = found.label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&n) = chars.peek() {
                if n != '\n' && n != '\r' && n != '\u{2028}' && n != '\u{2029}' {
                    chars.next();
                    if !is_escapable(n) {
                        unescaped.push('\\');
                    }
                    unescaped.push(n);
                    continue;
                }
            }
        }
        unescaped.push(c);
    }
    let alt = Some(decode_entities(&unescaped)).filter(|a| !a.is_empty());
    let raw = &source[i..found.next];
    let attrs = ImgAttrs {
        src: Some(found.dest),
        width: None,
        height: None,
        alt,
        title: found.title,
    };
    Some(img_from_attrs(raw, attrs, found.next, img))
}
