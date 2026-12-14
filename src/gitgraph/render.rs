//! GitGraph rendering, ported from Mermaid 12.3's `gitGraphRenderer.ts` and
//! `styles.js`: the same elements, attributes and arithmetic, with the
//! browser's `getBBox` reproduced in single precision like Chromium.

use crate::browser_math::BrowserMath;
use std::collections::HashMap;

use super::{Commit, CommitType, Direction, GitGraph};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::text::{
    arial_bbox_extent, arial_width, layout_units, svg_text_extent, FontStyle, SvgFont,
};
use crate::theme::{Theme, V};
use crate::RenderOptions;

const LAYOUT_OFFSET: f64 = 10.0;
const COMMIT_STEP: f64 = 40.0;
const PX: f64 = 4.0;
const PY: f64 = 2.0;
const THEME_COLOR_LIMIT: f64 = 8.0;
const DEFAULT_POS: f64 = 30.0;
const REDUX_BRANCH_LABEL_PADDING_Y: f64 = 12.0;

const REDUX_GEOMETRY_THEMES: &[&str] = &["redux", "redux-dark", "redux-color", "redux-dark-color"];
const COLOR_THEMES: &[&str] = &["redux-color", "redux-dark-color"];
const DARK_THEMES: &[&str] = &["dark", "redux-dark", "redux-dark-color", "neo-dark"];
const NEO_THEMES: &[&str] = &["neo", "neo-dark"];
const NEO_COLOR_GEN_THEMES: &[&str] = &[
    "redux",
    "redux-dark",
    "redux-color",
    "redux-dark-color",
    "neo",
    "neo-dark",
];

// ---------------------------------------------------------------------------
// Bounding boxes, as Chromium computes them (gfx::RectF, AffineTransform).

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect {
            x: x as f32,
            y: y as f32,
            w: (w as f32).max(0.0),
            h: (h as f32).max(0.0),
        }
    }

    /// The box of a set of points (a path's tight bounds).
    fn points(points: &[(f64, f64)]) -> Self {
        let (mut l, mut t) = (f32::INFINITY, f32::INFINITY);
        let (mut r, mut b) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for &(x, y) in points {
            let (x, y) = (x as f32, y as f32);
            l = l.min(x);
            r = r.max(x);
            t = t.min(y);
            b = b.max(y);
        }
        Rect {
            x: l,
            y: t,
            w: r - l,
            h: b - t,
        }
    }

    /// `gfx::RectF::UnionEvenIfEmpty`.
    fn union(self, o: Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = (self.x + self.w).max(o.x + o.w);
        let b = (self.y + self.h).max(o.y + o.h);
        Rect {
            x,
            y,
            w: (r - x).max(0.0),
            h: (b - y).max(0.0),
        }
    }
}

/// An SVG `transform` as Chromium applies it: the attribute becomes a list
/// of operations on a `gfx::Transform`, which keeps a pure translation in
/// single precision and switches to a double matrix at the first rotation.
/// Boxes are then mapped corner by corner and rounded to floats.
#[derive(Clone, Copy, Debug)]
struct Affine {
    m: [f64; 6],
    full: bool,
}

impl Affine {
    const IDENTITY: Affine = Affine {
        m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        full: false,
    };

    fn translate(self, x: f64, y: f64) -> Self {
        let (x, y) = (x as f32, y as f32);
        let [a, b, c, d, e, f] = self.m;
        let m = if self.full {
            let (x, y) = (f64::from(x), f64::from(y));
            [a, b, c, d, e + a * x + c * y, f + b * x + d * y]
        } else {
            let e = f64::from(e as f32 + x);
            let f = f64::from(f as f32 + y);
            [a, b, c, d, e, f]
        };
        Affine { m, full: self.full }
    }

    /// `rotate(angle, cx, cy)`: `translate(cx, cy) rotate(angle)
    /// translate(-cx, -cy)`.
    fn rotate(self, angle: f64, cx: f64, cy: f64) -> Self {
        // `SinCosDegrees`: both are exactly `cos(45deg)` at odd multiples of 45.
        let (s, co) = if angle % 90.0 != 0.0 && angle % 45.0 == 0.0 {
            let v = std::f64::consts::FRAC_PI_4.browser_cos();
            let q = (angle / 45.0).rem_euclid(8.0) as i32;
            match q {
                1 => (v, v),
                3 => (v, -v),
                5 => (-v, -v),
                _ => (-v, v),
            }
        } else {
            angle.to_radians().sin_cos()
        };
        let t = self.translate(cx, cy);
        let [a, b, c, d, e, f] = t.m;
        let r = Affine {
            m: [
                a * co + c * s,
                b * co + d * s,
                c * co - a * s,
                d * co - b * s,
                e,
                f,
            ],
            full: true,
        };
        r.translate(-cx, -cy)
    }

    fn map_rect(self, r: Rect) -> Rect {
        let [a, b, c, d, e, f] = self.m;
        if a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 {
            return Rect {
                x: (f64::from(r.x) + e) as f32,
                y: (f64::from(r.y) + f) as f32,
                w: r.w,
                h: r.h,
            };
        }
        let map = |x: f32, y: f32| {
            let (x, y) = (f64::from(x), f64::from(y));
            ((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
        };
        let pts = [
            map(r.x, r.y),
            map(r.x + r.w, r.y),
            map(r.x + r.w, r.y + r.h),
            map(r.x, r.y + r.h),
        ];
        let l = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let rr = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        let t = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let bb = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        Rect {
            x: l,
            y: t,
            w: rr - l,
            h: bb - t,
        }
    }
}

#[derive(Default)]
struct Geo {
    bbox: Option<Rect>,
    transform: Option<Affine>,
    children: Vec<NodeId>,
}

/// The DOM being built, with the geometry `getBBox` needs.
struct Scene {
    dom: Dom,
    geo: Vec<Geo>,
}

impl Scene {
    fn new(id: &str) -> Self {
        let dom = doc::root(id);
        // `doc::root` holds the root and its empty `<g>`.
        let geo = vec![
            Geo {
                children: vec![1],
                ..Geo::default()
            },
            Geo::default(),
        ];
        Scene { dom, geo }
    }

    fn append(&mut self, parent: NodeId, tag: &'static str) -> NodeId {
        let id = self.dom.append(parent, tag);
        if self.geo.len() <= id {
            self.geo.resize_with(id + 1, Geo::default);
        }
        self.geo[parent].children.push(id);
        id
    }

    fn set_box(&mut self, id: NodeId, r: Rect) {
        self.geo[id].bbox = Some(r);
    }

    fn set_transform(&mut self, id: NodeId, t: Affine) {
        self.geo[id].transform = Some(t);
    }

    /// `getBBox()` of a node: its own box, or the union of its children's
    /// boxes mapped through their transforms.
    fn bbox(&self, id: NodeId) -> Option<Rect> {
        let g = &self.geo[id];
        if g.bbox.is_some() {
            return g.bbox;
        }
        let mut out: Option<Rect> = None;
        for &c in &g.children {
            if let Some(b) = self.bbox(c) {
                let b = match self.geo[c].transform {
                    Some(t) => t.map_rect(b),
                    None => b,
                };
                out = Some(match out {
                    Some(o) => o.union(b),
                    None => b,
                });
            }
        }
        out
    }
}

/// The box of one line of SVG text set in Arial, with its origin at `x`
/// and its baseline at `y`.
fn text_box(text: &str, x: f64, y: f64, size: f64, bold: bool) -> Option<Rect> {
    if text.is_empty() {
        return None;
    }
    let (left, right) = if bold {
        bold_bbox_span(text, size)
    } else {
        arial_bbox_extent(text, size)
    };
    let (top, bottom) = if bold {
        bold_text_extent(text, size)
    } else {
        svg_text_extent(text, size, SvgFont::Arial)
    };
    let x = x as f32;
    let y = y as f32;
    Some(Rect {
        x: x + left as f32,
        y: y + top as f32,
        w: (right - left) as f32,
        h: (bottom - top) as f32,
    })
}

/// [`arial_bbox_extent`] for Arial Bold.
fn bold_bbox_span(line: &str, font_size: f64) -> (f64, f64) {
    use crate::font_metrics as m;
    let px = font_size / 2048.0;
    let (mut units, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut prev: Option<char> = None;
    let mut last_ws = false;
    for c in line.trim().chars() {
        let ws = c.is_whitespace();
        if ws && last_ws {
            continue;
        }
        last_ws = ws;
        let c = if ws { ' ' } else { c };
        let code = c as u32;
        if let Some(p) = prev {
            if let (Ok(a), Ok(b)) = (u8::try_from(p as u32), u8::try_from(code)) {
                if let Ok(i) = m::BOLD_KERN.binary_search_by(|k| (k.0, k.1).cmp(&(a, b))) {
                    units += f64::from(m::BOLD_KERN[i].2);
                }
            }
        }
        let i = code.checked_sub(m::FIRST).map(|i| i as usize);
        let (advance, (x0, x1)) = match i.filter(|&i| i < m::BOLD_ADVANCE.len()) {
            Some(i) => {
                let (x0, x1, _, _) = super::bold::BOLD_INK[i];
                (f64::from(m::BOLD_ADVANCE[i]), (x0, x1))
            }
            None if code >= 0x2E80 => (2048.0, (0, 0)),
            None => (1139.0, (0, 0)),
        };
        if x0 != x1 {
            let o = units * px;
            left = left.min(o + (f64::from(x0) * px).floor());
            right = right.max(o + (f64::from(x1) * px).ceil());
        }
        units += advance;
        prev = Some(c);
    }
    (left, layout_units(units * px).max(right))
}

/// [`svg_text_extent`] for Arial Bold, which shares the regular face's
/// ascent and descent.
fn bold_text_extent(line: &str, font_size: f64) -> (f64, f64) {
    use crate::font_metrics_svg as m;
    if !line.is_empty() && line.chars().all(|c| c == ' ') {
        return (0.0, 0.0);
    }
    let s = font_size / 2048.0;
    let mut top = -(m::ARIAL_ASCENT * s).round();
    let mut bottom = (m::ARIAL_DESCENT * s).round();
    for c in line.chars() {
        let ink = (c as u32)
            .checked_sub(32)
            .and_then(|i| super::bold::BOLD_INK.get(i as usize));
        if let Some(&(_, _, y_min, y_max)) = ink {
            if y_min != 0 || y_max != 0 {
                top = top.min((-f64::from(y_max) * s).floor());
                bottom = bottom.max((-f64::from(y_min) * s).ceil());
            }
        }
    }
    (top, bottom)
}

/// A measured box as JavaScript sees it.
fn js(v: f32) -> f64 {
    f64::from(v)
}

/// `drawText`'s rows: `txt.split(/\\n|\n|<br\s*\/?>/gi)`, trimmed.
fn rows(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("\\n") {
            out.push(std::mem::take(&mut cur));
            rest = &rest[2..];
            continue;
        }
        if c == '\n' {
            out.push(std::mem::take(&mut cur));
            rest = &rest[1..];
            continue;
        }
        if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("<br") {
            let tail = rest[3..].trim_start_matches(char::is_whitespace);
            let tail = tail.strip_prefix('/').unwrap_or(tail);
            if let Some(t) = tail.strip_prefix('>') {
                out.push(std::mem::take(&mut cur));
                rest = t;
                continue;
            }
        }
        cur.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.push(cur);
    out.into_iter().map(|r| r.trim().to_string()).collect()
}

/// The box of `drawText(rows)` (tspans with `dy="1em"` and `x="0"`).
fn rows_box(rows: &[String], size: f64, bold: bool) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    for (i, row) in rows.iter().enumerate() {
        if let Some(b) = text_box(row, 0.0, size * (i as f64 + 1.0), size, bold) {
            out = Some(match out {
                Some(o) => o.union(b),
                None => b,
            });
        }
    }
    out
}

fn parse_px(v: &V, default: f64) -> f64 {
    match v {
        V::Num(n) => *n,
        V::Str(s) => {
            let t = s.trim_start();
            let end = t
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(t.len());
            t[..end].parse().unwrap_or(default)
        }
        _ => default,
    }
}

// ---------------------------------------------------------------------------
// Styles.

fn styles(theme: &Theme, svg_id: &str) -> String {
    let name = theme.name.as_str();
    let o = |k: &str| theme.s(k);
    let limit = match theme.get("THEME_COLOR_LIMIT") {
        V::Num(n) if n.is_finite() && n > 0.0 => n as usize,
        _ => 0,
    };
    let redux = REDUX_GEOMETRY_THEMES.contains(&name);
    let neo_gen = NEO_COLOR_GEN_THEMES.contains(&name);
    let weight = |on: bool| {
        if on {
            format!("font-weight:{}", o("noteFontWeight"))
        } else {
            String::new()
        }
    };
    let colors = if neo_gen {
        let mut s = String::new();
        if NEO_THEMES.contains(&name) {
            for i in 0..limit {
                if i == 0 {
                    s += &format!(
                        "\n.branch-label{i} {{ fill: {nb};}}\n.commit{i} {{ stroke: {nb};   }}\n.commit-highlight{i} {{ stroke: {nb}; fill: {nb}; }}\n.arrow{i} {{ stroke: {nb}; }}\n.commit-bullets {{ fill: {nb}; }}\n.commit-cherry-pick{i} {{ stroke: {nb}; }}\n{g}",
                        nb = o("nodeBorder"),
                        g = gradient_sections(theme, svg_id, limit)
                    );
                } else {
                    let ci = i % 8;
                    s += &format!(
                        "\n.branch-label{i} {{ fill: {}; }}\n.commit{i} {{ stroke: {g}; fill: {g}; }}\n.commit-highlight{i} {{ stroke: {inv}; fill: {inv}; }}\n.arrow{i} {{ stroke: {g}; }}\n",
                        o(&format!("gitBranchLabel{ci}")),
                        g = o(&format!("git{ci}")),
                        inv = o(&format!("gitInv{ci}")),
                    );
                }
            }
        } else if !COLOR_THEMES.contains(&name) {
            for i in 0..limit {
                s += &format!(
                    "\n.branch-label{i} {{ fill: {nb}; {w} }}\n.commit{i} {{ stroke: {nb};   }}\n.commit-highlight{i} {{ stroke: {nb}; fill: {nb}; }}\n.label{i}  {{ fill: {mb}; stroke: {nb}; stroke-width: {sw}; {w}}}\n.arrow{i} {{ stroke: {nb}; }}\n.commit-bullets {{ fill: {nb}; }}\n.commit-cherry-pick{i} {{ stroke: {nb}; }}\n",
                    nb = o("nodeBorder"),
                    mb = o("mainBkg"),
                    sw = o("strokeWidth"),
                    w = weight(redux),
                );
            }
        } else {
            let border: Vec<String> = match theme.get("borderColorArray") {
                V::Arr(a) => a.iter().map(V::to_js_string).collect(),
                _ => Vec::new(),
            };
            let dark = DARK_THEMES.contains(&name);
            for i in 0..limit {
                if i == 0 {
                    s += &format!(
                        "\n.branch-label{i} {{ fill: {nb}; {w} }}\n.commit{i} {{ stroke: {nb}; }}\n.commit-highlight{i} {{ stroke: {nb}; fill: {mb}; }}\n.label{i}  {{ fill: {mb}; stroke: {nb}; stroke-width: {sw}; {w} }}\n.arrow{i} {{ stroke: {nb}; }}\n.commit-bullets {{ fill: {nb}; }}\n",
                        nb = o("nodeBorder"),
                        mb = o("mainBkg"),
                        sw = o("strokeWidth"),
                        w = weight(redux),
                    );
                } else {
                    let c = if border.is_empty() {
                        "undefined".to_string()
                    } else {
                        border[i % border.len()].clone()
                    };
                    let fill = if dark { o("mainBkg") } else { c.clone() };
                    s += &format!(
                        "\n.branch-label{i} {{ fill: {nb}; {w} }}\n.commit{i} {{ stroke: {c}; fill: {c}; }}\n.commit-highlight{i} {{ stroke: {c}; fill: {c}; }}\n.label{i}  {{ fill: {fill}; stroke: {c};  stroke-width: {sw}; }}\n.arrow{i} {{ stroke: {c}; }}\n",
                        nb = o("nodeBorder"),
                        sw = o("strokeWidth"),
                        w = weight(redux),
                    );
                }
            }
        }
        s
    } else {
        (0..limit)
            .map(|i| {
                let ci = i % 8;
                format!(
                    "\n.branch-label{i} {{ fill: {}; }}\n.commit{i} {{ stroke: {g}; fill: {g}; }}\n.commit-highlight{i} {{ stroke: {inv}; fill: {inv}; }}\n.label{i}  {{ fill: {g}; }}\n.arrow{i} {{ stroke: {g}; }}\n",
                    o(&format!("gitBranchLabel{ci}")),
                    g = o(&format!("git{ci}")),
                    inv = o(&format!("gitInv{ci}")),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let pick = |a: String, b: String| if neo_gen { a } else { b };
    let commit_line = match theme.get("commitLineColor") {
        v if v.is_nullish() => o("lineColor"),
        v => v.to_js_string(),
    };
    format!(
        r#"
  .commit-id,
  .commit-msg,
  .branch-label {{
    fill: lightgrey;
    color: lightgrey;
    font-family: 'trebuchet ms', verdana, arial, sans-serif;
    font-family: var(--mermaid-font-family);
  }}
  {colors}
  .branch {{
    stroke-width: {sw};
    stroke: {commit_line};
    stroke-dasharray:  {dash};
  }}
  .commit-label {{ font-size: {clfs}; fill: {clc}; {clw}}}
  .commit-label-bkg {{ font-size: {clfs}; fill: {clb}; opacity: {clo};  }}
  .tag-label {{ font-size: {tlfs}; fill: {tlc};}}
  .tag-label-bkg {{ fill: {tlb}; stroke: {tlbd}; {tlf}  }}
  .tag-hole {{ fill: {text}; }}

  .commit-merge {{
    stroke: {prim};
    fill: {prim};
  }}
  .commit-reverse {{
    stroke: {prim};
    fill: {prim};
    stroke-width: {rsw};
  }}
  .commit-highlight-outer {{
  }}
  .commit-highlight-inner {{
    stroke: {prim};
    fill: {prim};
  }}

  .arrow {{
    stroke-width: {asw};
    stroke-linecap: round;
    fill: none
  }}
  .gitTitleText {{
    text-anchor: middle;
    font-size: 18px;
    fill: {text};
  }}
"#,
        sw = o("strokeWidth"),
        dash = if neo_gen { "4 2" } else { "2" },
        clfs = o("commitLabelFontSize"),
        clc = pick(o("nodeBorder"), o("commitLabelColor")),
        clw = if neo_gen {
            format!("font-weight:{};", o("noteFontWeight"))
        } else {
            String::new()
        },
        clb = pick("transparent".into(), o("commitLabelBackground")),
        clo = pick(String::new(), "0.5".into()),
        tlfs = o("tagLabelFontSize"),
        tlc = o("tagLabelColor"),
        tlb = pick(o("mainBkg"), o("tagLabelBackground")),
        tlbd = pick(o("nodeBorder"), o("tagLabelBorder")),
        tlf = if neo_gen {
            format!("filter:{}", o("dropShadow"))
        } else {
            String::new()
        },
        text = o("textColor"),
        prim = pick(o("mainBkg"), o("primaryColor")),
        rsw = pick(o("strokeWidth"), "3".into()),
        asw = if redux { o("strokeWidth") } else { "8".into() },
    )
}

fn gradient_sections(theme: &Theme, svg_id: &str, limit: usize) -> String {
    let mut out = String::new();
    if theme.get("useGradient").truthy() && !svg_id.is_empty() {
        for i in 0..limit {
            out += &format!(
                "\n.label{i}  {{ fill: {}; stroke: url({svg_id}-gradient); stroke-width: {};}}\n",
                theme.s("mainBkg"),
                theme.s("strokeWidth")
            );
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Layout and drawing.

struct Ctx<'a> {
    dir: Direction,
    vertical: bool,
    parallel: bool,
    rotate: bool,
    show_commit_label: bool,
    redux: bool,
    color_theme: bool,
    dark: bool,
    font_size: f64,
    /// Whether `noteFontWeight` sets branch labels in bold.
    bold_branches: bool,
    /// Whether `noteFontWeight` sets commit labels in bold.
    bold_labels: bool,
    commit_label_size: f64,
    tag_label_size: f64,
    commits: Vec<&'a Commit>,
    by_id: HashMap<&'a str, &'a Commit>,
    branch_pos: HashMap<&'a str, (f64, usize)>,
    commit_pos: HashMap<&'a str, (f64, f64)>,
    lanes: Vec<f64>,
    max_pos: f64,
}

fn calc_color_index(raw: f64, limit: f64, avoid_default: bool) -> f64 {
    if avoid_default && raw > 0.0 {
        return ((raw - 1.0) % (limit - 1.0)) + 1.0;
    }
    raw % limit
}

#[derive(Clone, Copy)]
struct CommitPosition {
    x: f64,
    y: f64,
    pos_with_offset: f64,
}

fn symbol(commit: &Commit) -> CommitType {
    commit.marker_override.unwrap_or(commit.kind)
}

fn class_type(commit: &Commit) -> &'static str {
    match symbol(commit) {
        CommitType::Normal => "commit-normal",
        CommitType::Reverse => "commit-reverse",
        CommitType::Highlight => "commit-highlight",
        CommitType::Merge => "commit-merge",
        CommitType::CherryPick => "commit-cherry-pick",
    }
}

impl<'a> Ctx<'a> {
    fn find_closest_parent(&self, parents: &[String]) -> Option<&'a str> {
        let bt = self.dir == Direction::BottomTop;
        let mut target = if bt { f64::INFINITY } else { 0.0 };
        let mut closest = None;
        for parent in parents {
            let Some((&c, _)) = self.by_id.get_key_value(parent.as_str()) else {
                continue;
            };
            let Some(&(x, y)) = self.commit_pos.get(parent.as_str()) else {
                continue;
            };
            let p = if self.vertical { y } else { x };
            let ok = if bt { p <= target } else { p >= target };
            if ok {
                closest = Some(c);
                target = p;
            }
        }
        closest
    }

    fn find_closest_parent_bt(&self, parents: &[String]) -> Option<&'a str> {
        let mut closest: Option<&'a str> = None;
        let mut max = f64::INFINITY;
        for parent in parents {
            let Some((&c, _)) = self.by_id.get_key_value(parent.as_str()) else {
                continue;
            };
            let y = self.commit_pos.get(c).map_or(f64::NAN, |p| p.1);
            if y <= max {
                closest = Some(c);
                max = y;
            }
        }
        closest.filter(|c| !c.is_empty())
    }

    fn calculate_commit_position(&self, commit: &Commit) -> f64 {
        let closest = self.find_closest_parent(&commit.parents);
        let y = closest
            .and_then(|c| self.commit_pos.get(c))
            .map_or(f64::NAN, |p| p.1);
        y + COMMIT_STEP
    }

    fn branch_x(&self, commit: &Commit) -> f64 {
        self.branch_pos
            .get(commit.branch.as_str())
            .map_or(f64::NAN, |b| b.0)
    }

    fn set_parallel_bt_pos(&mut self, sorted: &[&'a Commit], default_pos: f64) {
        let mut cur = default_pos;
        let mut max = default_pos;
        let mut roots = Vec::new();
        for &commit in sorted {
            if !commit.parents.is_empty() {
                cur = self.calculate_commit_position(commit);
                max = cur.max(max);
            } else {
                roots.push(commit);
            }
            let x = self.branch_x(commit);
            self.commit_pos
                .insert(commit.id.as_str(), (x, cur + LAYOUT_OFFSET));
        }
        cur = max;
        for commit in roots {
            let x = self.branch_x(commit);
            self.commit_pos
                .insert(commit.id.as_str(), (x, cur + default_pos));
        }
        for &commit in sorted {
            if !commit.parents.is_empty() {
                let closest = self.find_closest_parent_bt(&commit.parents);
                cur = closest
                    .and_then(|c| self.commit_pos.get(c))
                    .map_or(f64::NAN, |p| p.1)
                    - COMMIT_STEP;
                if cur <= max {
                    max = cur;
                }
                let x = self.branch_x(commit);
                self.commit_pos
                    .insert(commit.id.as_str(), (x, cur - LAYOUT_OFFSET));
            }
        }
    }

    fn calculate_position(&self, commit: &Commit) -> f64 {
        let current = || {
            self.commit_pos
                .get(commit.id.as_str())
                .copied()
                .unwrap_or((0.0, 0.0))
        };
        if !commit.parents.is_empty() {
            if let Some(closest) = self.find_closest_parent(&commit.parents) {
                let parent = self.commit_pos.get(closest).copied().unwrap_or((0.0, 0.0));
                return match self.dir {
                    Direction::TopBottom => parent.1 + COMMIT_STEP,
                    Direction::BottomTop => current().1 - COMMIT_STEP,
                    Direction::LeftRight => parent.0 + COMMIT_STEP,
                };
            }
            0.0
        } else {
            match self.dir {
                Direction::TopBottom => DEFAULT_POS,
                Direction::BottomTop => current().1 - COMMIT_STEP,
                Direction::LeftRight => 0.0,
            }
        }
    }

    fn commit_position(&self, commit: &Commit, pos: f64) -> CommitPosition {
        let pos_with_offset = if self.dir == Direction::BottomTop && self.parallel {
            pos
        } else {
            pos + LAYOUT_OFFSET
        };
        let branch_y = self.branch_x(commit);
        let x = if self.vertical {
            branch_y
        } else {
            pos_with_offset
        };
        let y = if self.vertical {
            pos_with_offset
        } else {
            branch_y
                + if self.redux {
                    REDUX_BRANCH_LABEL_PADDING_Y / 2.0 + 1.0
                } else {
                    -2.0
                }
        };
        CommitPosition {
            x,
            y,
            pos_with_offset,
        }
    }

    fn color(&self, branch_index: usize) -> String {
        js_num(calc_color_index(
            branch_index as f64,
            THEME_COLOR_LIMIT,
            self.color_theme,
        ))
    }

    fn draw_commits(&mut self, s: &mut Scene, modify: bool) {
        let bullets = s.append(Dom::ROOT, "g");
        s.dom.attr(bullets, "class", "commit-bullets");
        let labels = s.append(Dom::ROOT, "g");
        s.dom.attr(labels, "class", "commit-labels");
        let mut pos = if self.vertical { DEFAULT_POS } else { 0.0 };
        let mut sorted = self.commits.clone();
        if self.dir == Direction::BottomTop {
            if self.parallel {
                self.set_parallel_bt_pos(&sorted, pos);
            }
            sorted.reverse();
        }
        for commit in sorted {
            if self.parallel {
                pos = self.calculate_position(commit);
            }
            let cp = self.commit_position(commit, pos);
            if modify {
                let type_class = class_type(commit);
                let index = self
                    .branch_pos
                    .get(commit.branch.as_str())
                    .map_or(0, |b| b.1);
                self.draw_bullet(s, bullets, commit, cp, type_class, index);
                self.draw_label(s, labels, commit, cp, pos);
                self.draw_tags(s, labels, commit, cp, pos);
            }
            let p = if self.vertical {
                (cp.x, cp.pos_with_offset)
            } else {
                (cp.pos_with_offset, cp.y)
            };
            self.commit_pos.insert(commit.id.as_str(), p);
            pos = if self.dir == Direction::BottomTop && self.parallel {
                pos + COMMIT_STEP
            } else {
                pos + COMMIT_STEP + LAYOUT_OFFSET
            };
            if pos > self.max_pos {
                self.max_pos = pos;
            }
        }
    }

    fn draw_bullet(
        &self,
        s: &mut Scene,
        g: NodeId,
        commit: &Commit,
        p: CommitPosition,
        type_class: &str,
        index: usize,
    ) {
        let redux = self.redux;
        let color = self.color(index);
        let id = &commit.id;
        match symbol(commit) {
            CommitType::Highlight => {
                let off = if redux { 3.0 } else { 0.0 };
                let size = if redux { 14.0 } else { 20.0 };
                let rect = s.append(g, "rect");
                s.dom
                    .num(rect, "x", p.x - 10.0 + off)
                    .num(rect, "y", p.y - 10.0 + off)
                    .num(rect, "width", size)
                    .num(rect, "height", size)
                    .attr(
                        rect,
                        "class",
                        format!("commit {id} commit-highlight{color} {type_class}-outer"),
                    );
                s.set_box(
                    rect,
                    Rect::new(p.x - 10.0 + off, p.y - 10.0 + off, size, size),
                );
                let off = if redux { 2.0 } else { 0.0 };
                let size = if redux { 8.0 } else { 12.0 };
                let rect = s.append(g, "rect");
                s.dom
                    .num(rect, "x", p.x - 6.0 + off)
                    .num(rect, "y", p.y - 6.0 + off)
                    .num(rect, "width", size)
                    .num(rect, "height", size)
                    .attr(
                        rect,
                        "class",
                        format!("commit {id} commit{color} {type_class}-inner"),
                    );
                s.set_box(
                    rect,
                    Rect::new(p.x - 6.0 + off, p.y - 6.0 + off, size, size),
                );
            }
            CommitType::CherryPick => {
                let ink = if self.dark { "#000000" } else { "#fff" };
                let class = format!("commit {id} {type_class}");
                let r = if redux { 7.0 } else { 10.0 };
                let c = s.append(g, "circle");
                s.dom
                    .num(c, "cx", p.x)
                    .num(c, "cy", p.y)
                    .num(c, "r", r)
                    .attr(c, "class", class.clone());
                s.set_box(c, circle_box(p.x, p.y, r));
                let r = if redux { 2.5 } else { 2.75 };
                for dx in [-3.0, 3.0] {
                    let c = s.append(g, "circle");
                    s.dom
                        .num(c, "cx", p.x + dx)
                        .num(c, "cy", p.y + 2.0)
                        .num(c, "r", r)
                        .attr(c, "fill", ink)
                        .attr(c, "class", class.clone());
                    s.set_box(c, circle_box(p.x + dx, p.y + 2.0, r));
                }
                for dx in [3.0, -3.0] {
                    let l = s.append(g, "line");
                    s.dom
                        .num(l, "x1", p.x + dx)
                        .num(l, "y1", p.y + 1.0)
                        .num(l, "x2", p.x)
                        .num(l, "y2", p.y - 5.0)
                        .attr(l, "stroke", ink)
                        .attr(l, "class", class.clone());
                    s.set_box(l, Rect::points(&[(p.x + dx, p.y + 1.0), (p.x, p.y - 5.0)]));
                }
            }
            kind => {
                let r = if redux { 7.0 } else { 10.0 };
                let c = s.append(g, "circle");
                s.dom
                    .num(c, "cx", p.x)
                    .num(c, "cy", p.y)
                    .num(c, "r", r)
                    .attr(c, "class", format!("commit {id} commit{color}"));
                s.set_box(c, circle_box(p.x, p.y, r));
                if kind == CommitType::Merge {
                    let r = if redux { 5.0 } else { 6.0 };
                    let c = s.append(g, "circle");
                    s.dom
                        .num(c, "cx", p.x)
                        .num(c, "cy", p.y)
                        .num(c, "r", r)
                        .attr(
                            c,
                            "class",
                            format!("commit {type_class} {id} commit{color}"),
                        );
                    s.set_box(c, circle_box(p.x, p.y, r));
                }
                if kind == CommitType::Reverse {
                    let k = if redux { 4.0 } else { 5.0 };
                    let path = s.append(g, "path");
                    let (x, y) = (p.x, p.y);
                    s.dom
                        .attr(
                            path,
                            "d",
                            format!(
                                "M {},{}L{},{}M{},{}L{},{}",
                                js_num(x - k),
                                js_num(y - k),
                                js_num(x + k),
                                js_num(y + k),
                                js_num(x - k),
                                js_num(y + k),
                                js_num(x + k),
                                js_num(y - k)
                            ),
                        )
                        .attr(
                            path,
                            "class",
                            format!("commit {type_class} {id} commit{color}"),
                        );
                    s.set_box(path, Rect::points(&[(x - k, y - k), (x + k, y + k)]));
                }
            }
        }
    }

    fn draw_label(&self, s: &mut Scene, g: NodeId, commit: &Commit, p: CommitPosition, pos: f64) {
        let merge = commit.kind == CommitType::Merge;
        if commit.kind == CommitType::CherryPick
            || (merge && !commit.explicit_id)
            || !self.show_commit_label
        {
            return;
        }
        let wrapper = s.append(g, "g");
        let bkg = s.append(wrapper, "rect");
        s.dom.attr(bkg, "class", "commit-label-bkg");
        let text = s.append(wrapper, "text");
        s.dom
            .num(text, "x", pos)
            .num(text, "y", p.y + 25.0)
            .attr(text, "class", "commit-label")
            .text(text, commit.id.clone());
        let size = self.commit_label_size;
        let Some(bbox) = text_box(&commit.id, pos, p.y + 25.0, size, self.bold_labels) else {
            return;
        };
        let (bw, bh) = (js(bbox.w), js(bbox.h));
        let (mut bx, mut by) = (p.pos_with_offset - bw / 2.0 - PY, p.y + 13.5);
        let (tx, ty);
        s.dom
            .num(bkg, "x", bx)
            .num(bkg, "y", by)
            .num(bkg, "width", bw + 2.0 * PY)
            .num(bkg, "height", bh + 2.0 * PY);
        if self.vertical {
            bx = p.x - (bw + 4.0 * PX + 5.0);
            by = p.y - 12.0;
            tx = p.x - (bw + 4.0 * PX);
            ty = p.y + bh - 12.0;
            s.dom.num(bkg, "x", bx).num(bkg, "y", by);
            s.dom.num(text, "x", tx).num(text, "y", ty);
        } else {
            tx = p.pos_with_offset - bw / 2.0;
            ty = p.y + 25.0;
            s.dom.num(text, "x", tx);
        }
        s.set_box(bkg, Rect::new(bx, by, bw + 2.0 * PY, bh + 2.0 * PY));
        if let Some(b) = text_box(&commit.id, tx, ty, size, self.bold_labels) {
            s.set_box(text, b);
        }
        if self.rotate {
            if self.vertical {
                let t = format!("rotate(-45, {}, {})", js_num(p.x), js_num(p.y));
                s.dom.attr(text, "transform", t.clone());
                s.dom.attr(bkg, "transform", t);
                let r = Affine::IDENTITY.rotate(-45.0, p.x, p.y);
                s.set_transform(text, r);
                s.set_transform(bkg, r);
            } else {
                let r_x = -7.5 - ((bw + 10.0) / 25.0) * 9.5;
                let r_y = 10.0 + (bw / 25.0) * 8.5;
                s.dom.attr(
                    wrapper,
                    "transform",
                    format!(
                        "translate({}, {}) rotate(-45, {}, {})",
                        js_num(r_x),
                        js_num(r_y),
                        js_num(pos),
                        js_num(p.y)
                    ),
                );
                s.set_transform(
                    wrapper,
                    Affine::IDENTITY.translate(r_x, r_y).rotate(-45.0, pos, p.y),
                );
            }
        }
    }

    fn draw_tags(&self, s: &mut Scene, g: NodeId, commit: &Commit, p: CommitPosition, pos: f64) {
        if commit.tags.is_empty() {
            return;
        }
        let size = self.tag_label_size;
        let mut y_offset = 0.0;
        let mut max_w: f64 = 0.0;
        let mut max_h: f64 = 0.0;
        let mut elements = Vec::new();
        for tag in commit.tags.iter().rev() {
            let rect = s.append(g, "polygon");
            let hole = s.append(g, "circle");
            let text = s.append(g, "text");
            let ty = p.y - 16.0 - y_offset;
            s.dom
                .num(text, "y", ty)
                .attr(text, "class", "tag-label")
                .text(text, tag.clone());
            let b = text_box(tag, 0.0, ty, size, false);
            let (w, h) = b.map_or((0.0, 0.0), |b| (js(b.w), js(b.h)));
            max_w = max_w.max(w);
            max_h = max_h.max(h);
            let tx = p.pos_with_offset - w / 2.0;
            s.dom.num(text, "x", tx);
            elements.push((tag, text, hole, rect, y_offset, tx, ty));
            y_offset += 20.0;
        }
        for (tag, text, hole, rect, y_offset, tx, ty) in elements {
            let h2 = max_h / 2.0;
            let ly = p.y - 19.2 - y_offset;
            let n = js_num;
            let pts = [
                (pos - max_w / 2.0 - PX / 2.0, ly + PY),
                (pos - max_w / 2.0 - PX / 2.0, ly - PY),
                (p.pos_with_offset - max_w / 2.0 - PX, ly - h2 - PY),
                (p.pos_with_offset + max_w / 2.0 + PX, ly - h2 - PY),
                (p.pos_with_offset + max_w / 2.0 + PX, ly + h2 + PY),
                (p.pos_with_offset - max_w / 2.0 - PX, ly + h2 + PY),
            ];
            let points = format!(
                "{},{}  \n      {},{}\n      {},{}\n      {},{}\n      {},{}\n      {},{}",
                n(pts[0].0),
                n(pts[0].1),
                n(pts[1].0),
                n(pts[1].1),
                n(pts[2].0),
                n(pts[2].1),
                n(pts[3].0),
                n(pts[3].1),
                n(pts[4].0),
                n(pts[4].1),
                n(pts[5].0),
                n(pts[5].1)
            );
            s.dom
                .attr(rect, "class", "tag-label-bkg")
                .attr(rect, "points", points);
            s.set_box(rect, Rect::points(&pts));
            let hx = pos - max_w / 2.0 + PX / 2.0;
            s.dom
                .num(hole, "cy", ly)
                .num(hole, "cx", hx)
                .num(hole, "r", 1.5)
                .attr(hole, "class", "tag-hole");
            s.set_box(hole, circle_box(hx, ly, 1.5));
            if let Some(b) = text_box(tag, tx, ty, size, false) {
                s.set_box(text, b);
            }
            if self.vertical {
                let y0 = pos + y_offset;
                let x = p.x;
                let pts = [
                    (x, y0 + 2.0),
                    (x, y0 - 2.0),
                    (x + LAYOUT_OFFSET, y0 - h2 - 2.0),
                    (x + LAYOUT_OFFSET + max_w + 4.0, y0 - h2 - 2.0),
                    (x + LAYOUT_OFFSET + max_w + 4.0, y0 + h2 + 2.0),
                    (x + LAYOUT_OFFSET, y0 + h2 + 2.0),
                ];
                let points = pts
                    .iter()
                    .map(|(a, b)| format!("{},{}", n(*a), n(*b)))
                    .collect::<Vec<_>>()
                    .join("\n        ");
                let rot = format!("rotate(45, {},{})", n(x), n(pos));
                s.dom
                    .attr(rect, "class", "tag-label-bkg")
                    .attr(rect, "points", points)
                    .attr(rect, "transform", format!("translate(12,12) {rot}"));
                s.set_box(rect, Rect::points(&pts));
                let t12 = Affine::IDENTITY.translate(12.0, 12.0).rotate(45.0, x, pos);
                s.set_transform(rect, t12);
                s.dom
                    .num(hole, "cx", x + PX / 2.0)
                    .num(hole, "cy", y0)
                    .attr(hole, "transform", format!("translate(12,12) {rot}"));
                s.set_box(hole, circle_box(x + PX / 2.0, y0, 1.5));
                s.set_transform(hole, t12);
                s.dom.num(text, "x", x + 5.0).num(text, "y", y0 + 3.0).attr(
                    text,
                    "transform",
                    format!("translate(14,14) {rot}"),
                );
                if let Some(b) = text_box(tag, x + 5.0, y0 + 3.0, size, false) {
                    s.set_box(text, b);
                }
                s.set_transform(
                    text,
                    Affine::IDENTITY.translate(14.0, 14.0).rotate(45.0, x, pos),
                );
            }
        }
    }

    fn should_reroute(&self, a: &Commit, b: &Commit, p1: (f64, f64), p2: (f64, f64)) -> bool {
        let b_furthest = if self.vertical {
            p1.0 < p2.0
        } else {
            p1.1 < p2.1
        };
        let branch = if b_furthest { &b.branch } else { &a.branch };
        self.commits
            .iter()
            .any(|x| x.sequence > a.sequence && x.sequence < b.sequence && &x.branch == branch)
    }

    fn find_lane(&mut self, y1: f64, y2: f64, depth: u32) -> f64 {
        let candidate = y1 + (y1 - y2).abs() / 2.0;
        if depth > 5 {
            return candidate;
        }
        if self.lanes.iter().all(|l| (l - candidate).abs() >= 10.0) {
            self.lanes.push(candidate);
            return candidate;
        }
        let diff = (y1 - y2).abs();
        self.find_lane(y1, y2 - diff / 5.0, depth + 1)
    }

    fn draw_arrow(&mut self, s: &mut Scene, g: NodeId, a: &Commit, b: &Commit) {
        let (Some(&p1), Some(&p2)) = (
            self.commit_pos.get(a.id.as_str()),
            self.commit_pos.get(b.id.as_str()),
        ) else {
            return;
        };
        let reroute = self.should_reroute(a, b, p1, p2);
        let bp = self.branch_pos.clone();
        let index_of = |c: &Commit| bp.get(c.branch.as_str()).map(|p| p.1);
        let mut color = index_of(b);
        let merge_side = b.kind == CommitType::Merge && b.parents.first() != Some(&a.id);
        if merge_side {
            color = index_of(a);
        }
        let n = js_num;
        let (x1, y1, x2, y2) = (p1.0, p1.1, p2.0, p2.1);
        let mut pts = vec![(x1, y1), (x2, y2)];
        let line: Option<String>;
        if reroute {
            let arc = "A 10 10, 0, 0, 0,";
            let arc2 = "A 10 10, 0, 0, 1,";
            let radius = 10.0;
            let offset = 10.0;
            let line_y = if y1 < y2 {
                self.find_lane(y1, y2, 0)
            } else {
                self.find_lane(y2, y1, 0)
            };
            let line_x = if x1 < x2 {
                self.find_lane(x1, x2, 0)
            } else {
                self.find_lane(x2, x1, 0)
            };
            match self.dir {
                Direction::TopBottom => {
                    if x1 < x2 {
                        line = Some(format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x - radius),
                            n(y1),
                            n(line_x),
                            n(y1 + offset),
                            n(line_x),
                            n(y2 - radius),
                            n(line_x + offset),
                            n(y2),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (line_x - radius, y1),
                            (line_x, y1 + offset),
                            (line_x, y2 - radius),
                            (line_x + offset, y2),
                        ]);
                    } else {
                        color = index_of(a);
                        line = Some(format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x + radius),
                            n(y1),
                            n(line_x),
                            n(y1 + offset),
                            n(line_x),
                            n(y2 - radius),
                            n(line_x - offset),
                            n(y2),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (line_x + radius, y1),
                            (line_x, y1 + offset),
                            (line_x, y2 - radius),
                            (line_x - offset, y2),
                        ]);
                    }
                }
                Direction::BottomTop => {
                    if x1 < x2 {
                        line = Some(format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x - radius),
                            n(y1),
                            n(line_x),
                            n(y1 - offset),
                            n(line_x),
                            n(y2 + radius),
                            n(line_x + offset),
                            n(y2),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (line_x - radius, y1),
                            (line_x, y1 - offset),
                            (line_x, y2 + radius),
                            (line_x + offset, y2),
                        ]);
                    } else {
                        color = index_of(a);
                        line = Some(format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x + radius),
                            n(y1),
                            n(line_x),
                            n(y1 - offset),
                            n(line_x),
                            n(y2 + radius),
                            n(line_x - offset),
                            n(y2),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (line_x + radius, y1),
                            (line_x, y1 - offset),
                            (line_x, y2 + radius),
                            (line_x - offset, y2),
                        ]);
                    }
                }
                Direction::LeftRight => {
                    if y1 < y2 {
                        line = Some(format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(x1),
                            n(line_y - radius),
                            n(x1 + offset),
                            n(line_y),
                            n(x2 - radius),
                            n(line_y),
                            n(x2),
                            n(line_y + offset),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (x1, line_y - radius),
                            (x1 + offset, line_y),
                            (x2 - radius, line_y),
                            (x2, line_y + offset),
                        ]);
                    } else {
                        color = index_of(a);
                        line = Some(format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(x1),
                            n(line_y + radius),
                            n(x1 + offset),
                            n(line_y),
                            n(x2 - radius),
                            n(line_y),
                            n(x2),
                            n(line_y - offset),
                            n(x2),
                            n(y2)
                        ));
                        pts.extend([
                            (x1, line_y + radius),
                            (x1 + offset, line_y),
                            (x2 - radius, line_y),
                            (x2, line_y - offset),
                        ]);
                    }
                }
            }
        } else {
            let arc = "A 20 20, 0, 0, 0,";
            let arc2 = "A 20 20, 0, 0, 1,";
            let r = 20.0;
            let mut l = None;
            // A path through `via`, with an arc between its two inner points.
            let mut path = |via: [(f64, f64); 2], arc: &str| {
                pts.extend(via);
                format!(
                    "M {} {} L {} {} {arc} {} {} L {} {}",
                    n(x1),
                    n(y1),
                    n(via[0].0),
                    n(via[0].1),
                    n(via[1].0),
                    n(via[1].1),
                    n(x2),
                    n(y2)
                )
            };
            match self.dir {
                Direction::TopBottom => {
                    if x1 < x2 {
                        l = Some(if merge_side {
                            path([(x1, y2 - r), (x1 + r, y2)], arc)
                        } else {
                            path([(x2 - r, y1), (x2, y1 + r)], arc2)
                        });
                    }
                    if x1 > x2 {
                        l = Some(if merge_side {
                            path([(x1, y2 - r), (x1 - r, y2)], arc2)
                        } else {
                            path([(x2 + r, y1), (x2, y1 + r)], arc)
                        });
                    }
                    if x1 == x2 {
                        l = Some(format!("M {} {} L {} {}", n(x1), n(y1), n(x2), n(y2)));
                    }
                }
                Direction::BottomTop => {
                    if x1 < x2 {
                        l = Some(if merge_side {
                            path([(x1, y2 + r), (x1 + r, y2)], arc2)
                        } else {
                            path([(x2 - r, y1), (x2, y1 - r)], arc)
                        });
                    }
                    if x1 > x2 {
                        l = Some(if merge_side {
                            path([(x1, y2 + r), (x1 - r, y2)], arc)
                        } else {
                            path([(x2 + r, y1), (x2, y1 - r)], arc2)
                        });
                    }
                    if x1 == x2 {
                        l = Some(format!("M {} {} L {} {}", n(x1), n(y1), n(x2), n(y2)));
                    }
                }
                Direction::LeftRight => {
                    if y1 < y2 {
                        l = Some(if merge_side {
                            path([(x2 - r, y1), (x2, y1 + r)], arc2)
                        } else {
                            path([(x1, y2 - r), (x1 + r, y2)], arc)
                        });
                    }
                    if y1 > y2 {
                        l = Some(if merge_side {
                            path([(x2 - r, y1), (x2, y1 - r)], arc)
                        } else {
                            path([(x1, y2 + r), (x1 + r, y2)], arc2)
                        });
                    }
                    if y1 == y2 {
                        l = Some(format!("M {} {} L {} {}", n(x1), n(y1), n(x2), n(y2)));
                    }
                }
            }
            line = l;
        }
        let Some(line) = line else {
            return;
        };
        let class = match color {
            Some(c) => self.color(c),
            None => "NaN".into(),
        };
        let path = s.append(g, "path");
        s.dom
            .attr(path, "d", line)
            .attr(path, "class", format!("arrow arrow{class}"));
        s.set_box(path, Rect::points(&pts));
    }

    fn draw_arrows(&mut self, s: &mut Scene) {
        let g = s.append(Dom::ROOT, "g");
        s.dom.attr(g, "class", "commit-arrows");
        let commits = self.commits.clone();
        for commit in commits {
            for parent in &commit.parents {
                if let Some(&p) = self.by_id.get(parent.as_str()) {
                    self.draw_arrow(s, g, p, commit);
                }
            }
        }
    }

    fn draw_branches(
        &mut self,
        s: &mut Scene,
        branches: &[(&'a str, Vec<String>)],
        theme: &Theme,
        look: &str,
        id: &str,
    ) {
        let g = s.append(Dom::ROOT, "g");
        let theme_limit = match theme.get("THEME_COLOR_LIMIT") {
            V::Num(n) => n,
            _ => f64::NAN,
        };
        for (index, (name, rows)) in branches.iter().enumerate() {
            let limit = if self.redux {
                theme_limit
            } else {
                THEME_COLOR_LIMIT
            };
            let adjusted = js_num(calc_color_index(index as f64, limit, self.color_theme));
            let pos = self.branch_pos.get(name).map_or(f64::NAN, |b| b.0);
            let spine = if self.vertical {
                pos
            } else if self.redux {
                pos + REDUX_BRANCH_LABEL_PADDING_Y / 2.0 + 1.0
            } else {
                pos - 2.0
            };
            let line = s.append(g, "line");
            let (mut lx1, mut ly1, mut lx2, mut ly2) = (0.0, spine, self.max_pos, spine);
            s.dom
                .num(line, "x1", lx1)
                .num(line, "y1", ly1)
                .num(line, "x2", lx2)
                .num(line, "y2", ly2)
                .attr(line, "class", format!("branch branch{adjusted}"));
            match self.dir {
                Direction::TopBottom => {
                    (lx1, ly1, lx2, ly2) = (pos, DEFAULT_POS, pos, self.max_pos);
                }
                Direction::BottomTop => {
                    (lx1, ly1, lx2, ly2) = (pos, self.max_pos, pos, DEFAULT_POS);
                }
                Direction::LeftRight => {}
            }
            if self.vertical {
                s.dom
                    .num(line, "y1", ly1)
                    .num(line, "x1", lx1)
                    .num(line, "y2", ly2)
                    .num(line, "x2", lx2);
            }
            s.set_box(line, Rect::points(&[(lx1, ly1), (lx2, ly2)]));
            self.lanes.push(spine);

            let bkg = s.append(g, "rect");
            let branch_label = s.append(g, "g");
            s.dom.attr(branch_label, "class", "branchLabel");
            let label = s.append(branch_label, "g");
            s.dom
                .attr(label, "class", format!("label branch-label{adjusted}"));
            let text = s.append(label, "text");
            let mut tspans = Vec::new();
            for row in rows {
                let t = s.append(text, "tspan");
                s.dom
                    .attr(t, "xml:space", "preserve")
                    .attr(t, "dy", "1em")
                    .attr(t, "x", "0")
                    .attr(t, "class", "row")
                    .text(t, row.clone());
                tspans.push(t);
            }
            let bbox = rows_box(rows, self.font_size, self.bold_branches);
            if let Some(b) = bbox {
                s.set_box(text, b);
            }
            let (bw, bh) = bbox.map_or((0.0, 0.0), |b| (js(b.w), js(b.h)));
            let radius = if self.redux { 0.0 } else { 4.0 };
            let pad_x = if self.redux { 16.0 } else { 0.0 };
            let pad_y = if self.redux {
                REDUX_BRANCH_LABEL_PADDING_Y
            } else {
                0.0
            };
            if look == "neo" {
                s.dom.attr(bkg, "data-look", "neo");
            }
            let rot = if self.rotate { 30.0 } else { 0.0 };
            let style = if look == "neo" {
                if self.redux {
                    format!("filter:url(#{id}-drop-shadow)")
                } else {
                    format!("filter:{}", theme.s("dropShadow"))
                }
            } else {
                String::new()
            };
            let (mut bx, mut by) = (-bw - 4.0 - rot, -bh / 2.0 + 10.0);
            let (w, h) = (bw + 18.0 + pad_x, bh + 4.0 + pad_y);
            s.dom
                .attr(bkg, "class", format!("branchLabelBkg label{adjusted}"))
                .attr(bkg, "style", style)
                .num(bkg, "rx", radius)
                .num(bkg, "ry", radius)
                .num(bkg, "x", bx)
                .num(bkg, "y", by)
                .num(bkg, "width", w)
                .num(bkg, "height", h);
            let mut lt = (-bw - 14.0 - rot + pad_x / 2.0, spine - bh / 2.0 - 2.0);
            let mut bkg_t = None;
            match self.dir {
                Direction::TopBottom => {
                    bx = pos - bw / 2.0 - 10.0;
                    by = 0.0;
                    s.dom.num(bkg, "x", bx).num(bkg, "y", by);
                    lt = (pos - bw / 2.0 - 5.0, 0.0);
                    if self.redux {
                        bkg_t = Some((-pad_x / 2.0 - 3.0, -pad_y - 10.0));
                        lt = (pos - bw / 2.0 - 5.0, -pad_y * 2.0 + 7.0);
                    }
                }
                Direction::BottomTop => {
                    bx = pos - bw / 2.0 - 10.0;
                    by = self.max_pos;
                    s.dom.num(bkg, "x", bx).num(bkg, "y", by);
                    lt = (pos - bw / 2.0 - 5.0, self.max_pos);
                    if self.redux {
                        bkg_t = Some((-pad_x / 2.0 - 3.0, pad_y + 10.0));
                        lt = (pos - bw / 2.0 - 5.0, self.max_pos + pad_y * 2.0 + 4.0);
                    }
                }
                Direction::LeftRight => {
                    bkg_t = Some((-19.0, spine - 12.0 - pad_y / 2.0));
                }
            }
            s.dom.attr(
                label,
                "transform",
                format!("translate({}, {})", js_num(lt.0), js_num(lt.1)),
            );
            s.set_transform(label, Affine::IDENTITY.translate(lt.0, lt.1));
            if let Some((tx, ty)) = bkg_t {
                s.dom.attr(
                    bkg,
                    "transform",
                    format!("translate({}, {})", js_num(tx), js_num(ty)),
                );
                s.set_transform(bkg, Affine::IDENTITY.translate(tx, ty));
            }
            s.set_box(bkg, Rect::new(bx, by, w, h));
        }
    }
}

fn circle_box(cx: f64, cy: f64, r: f64) -> Rect {
    let (cx, cy, r) = (cx as f32, cy as f32, r as f32);
    Rect {
        x: cx - r,
        y: cy - r,
        w: r + r,
        h: r + r,
    }
}

/// Renders a GitGraph like Mermaid 12.3's `gitGraphRenderer.draw`.
pub fn render(chart: &GitGraph, options: &RenderOptions) -> String {
    let raw = chart.config.raw.as_ref();
    let setting = |k: &str| raw.and_then(|r| r.path(&format!("gitGraph.{k}")));
    let flag = |k: &str, d: bool| setting(k).and_then(Value::as_bool).unwrap_or(d);
    let number = |k: &str, d: f64| setting(k).and_then(Value::as_f64).unwrap_or(d);
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let theme = Theme::resolve(&chart.config, "gitGraph");
    let look = chart.config.look.as_deref().unwrap_or("classic");
    let style_options = StyleOptions {
        theme: &theme,
        look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &styles(&theme, &svg_id),
        &user_styles(&chart.config),
    );
    let theme_name = theme.name.as_str();
    let redux = REDUX_GEOMETRY_THEMES.contains(&theme_name);
    let heavy = match theme.get("noteFontWeight") {
        V::Num(n) => n >= 600.0,
        V::Str(w) => matches!(&*w, "bold" | "bolder") || w.parse::<f64>().is_ok_and(|n| n >= 600.0),
        _ => false,
    };

    let mut commits: Vec<&Commit> = chart.commits.iter().collect();
    commits.sort_by_key(|c| c.sequence);
    let by_id = chart.commits.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut ctx = Ctx {
        dir: chart.direction,
        vertical: chart.direction != Direction::LeftRight,
        parallel: flag("parallelCommits", false),
        rotate: flag("rotateCommitLabel", true),
        show_commit_label: flag("showCommitLabel", true),
        redux,
        color_theme: COLOR_THEMES.contains(&theme_name),
        dark: DARK_THEMES.contains(&theme_name),
        font_size: parse_px(&theme.get("fontSize"), 16.0),
        bold_branches: redux && heavy,
        bold_labels: NEO_COLOR_GEN_THEMES.contains(&theme_name) && heavy,
        commit_label_size: parse_px(&theme.get("commitLabelFontSize"), 10.0),
        tag_label_size: parse_px(&theme.get("tagLabelFontSize"), 10.0),
        commits,
        by_id,
        branch_pos: HashMap::new(),
        commit_pos: HashMap::new(),
        lanes: Vec::new(),
        max_pos: 0.0,
    };

    let mut s = Scene::new(id);
    if theme.get("useGradient").truthy() {
        let defs = s.append(Dom::ROOT, "defs");
        let grad = s.append(defs, "linearGradient");
        s.dom
            .attr(grad, "id", format!("{id}-gradient"))
            .attr(grad, "gradientUnits", "objectBoundingBox")
            .attr(grad, "x1", "0%")
            .attr(grad, "y1", "0%")
            .attr(grad, "x2", "100%")
            .attr(grad, "y2", "0%");
        for (offset, color) in [("0%", "gradientStart"), ("100%", "gradientStop")] {
            let stop = s.append(grad, "stop");
            s.dom
                .attr(stop, "offset", offset)
                .attr(stop, "stop-color", theme.s(color))
                .attr(stop, "stop-opacity", "1");
        }
    }
    if look == "neo" && redux {
        let defs = s.append(Dom::ROOT, "defs");
        let filter = s.append(defs, "filter");
        s.dom
            .attr(filter, "id", format!("{id}-drop-shadow"))
            .attr(filter, "height", "130%")
            .attr(filter, "width", "130%");
        let shadow = s.append(filter, "feDropShadow");
        s.dom
            .attr(shadow, "dx", "4")
            .attr(shadow, "dy", "4")
            .attr(shadow, "stdDeviation", "0")
            .attr(shadow, "flood-opacity", "0.06")
            .attr(shadow, "flood-color", theme.s("filterColor"));
    }

    let mut branches: Vec<_> = chart.branches.iter().collect();
    branches.sort_by(|a, b| {
        a.order
            .partial_cmp(&b.order)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let branches: Vec<(&str, Vec<String>)> = branches
        .iter()
        .map(|b| (b.name.as_str(), rows(&b.name)))
        .collect();
    let mut pos = 0.0;
    for (index, (name, rows)) in branches.iter().enumerate() {
        let width = rows_box(rows, ctx.font_size, false).map_or(0.0, |b| js(b.w));
        ctx.branch_pos.insert(name, (pos, index));
        pos += 50.0
            + if ctx.rotate { 40.0 } else { 0.0 }
            + if ctx.vertical { width / 2.0 } else { 0.0 };
    }

    ctx.draw_commits(&mut s, false);
    if flag("showBranches", true) {
        ctx.draw_branches(&mut s, &branches, &theme, look, id);
    }
    ctx.draw_arrows(&mut s);
    ctx.draw_commits(&mut s, true);

    if let Some(title) = chart.title.as_deref().filter(|t| !t.is_empty()) {
        if let Some(b) = s.bbox(Dom::ROOT) {
            let x = js(b.x) + js(b.w) / 2.0;
            let y = -number("titleTopMargin", 25.0);
            let t = s.append(Dom::ROOT, "text");
            s.dom
                .text(t, title.to_string())
                .attr(t, "text-anchor", "middle")
                .num(t, "x", x)
                .num(t, "y", y)
                .attr(t, "class", "gitTitleText");
            let advance = layout_units(arial_width(title, 18.0, FontStyle::Regular));
            if let Some(mut b) = text_box(title, x, y, 18.0, false) {
                // Chromium's `ApplyAnchoring`, in floats: the shift is the start
                // minus the middle of the chunk's extent.
                let start = x as f32;
                let end = start + advance as f32;
                let shift = start - (start + end) / 2.0;
                b.x = (start + shift) + (b.x - start);
                s.set_box(t, b);
            }
        }
    }

    let padding = number("diagramPadding", 8.0);
    let b = s.bbox(Dom::ROOT).unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    });
    let width = js(b.w) + padding * 2.0;
    let height = js(b.h) + padding * 2.0;
    doc::configure_size(
        &mut s.dom,
        js_num(height),
        js_num(width),
        flag("useMaxWidth", true),
    );
    s.dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(js(b.x) - padding),
            js_num(js(b.y) - padding),
            js_num(js(b.w) + 2.0 * padding),
            js_num(js(b.h) + 2.0 * padding)
        ),
    );
    doc::finish(
        s.dom,
        id,
        "gitGraph",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}
