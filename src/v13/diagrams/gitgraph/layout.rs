//! The gitGraph custom layout: `GitModel` in, `GitLayout` out.
//!
//! Ports `src/layout/{layout,env,metrics,place,labels,arrows,types}.ts` of
//! `@mermaid-js/diagram-gitgraph`: branch names, ids and tags are measured as plain text, then
//! v12's positioning places lanes, commits, labels, tags and arrows.

use std::collections::{HashMap, HashSet};

use super::{CommitType, Direction, GitCommit, GitModel};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::entities::decode_entities;
use crate::v13::core::text::FontKey;
use crate::v13::shared::layout::Rect;

// --- metrics.ts ------------------------------------------------------------------------------

const AXIS_STEP: f64 = 40.0;
const AXIS_OFFSET: f64 = 10.0;
const AXIS_START: f64 = 30.0;
const LANE_PITCH: f64 = 50.0;
const ROTATED_LANE_PITCH: f64 = 40.0;
const LANE_LIFT: f64 = 2.0;

const CL_BASELINE: f64 = 25.0;
const CL_BOX_TOP: f64 = 13.5;
const CL_PAD: f64 = 2.0;
const CL_SIDE_TEXT: f64 = 16.0;
const CL_SIDE_BOX: f64 = 5.0;
const CL_SIDE_TOP: f64 = 12.0;
const CL_ANGLE: f64 = -45.0;
const CL_SHIFT_X: f64 = -7.5;
const CL_SHIFT_X_PAD: f64 = 10.0;
const CL_SHIFT_UNIT: f64 = 25.0;
const CL_SHIFT_X_RATE: f64 = 9.5;
const CL_SHIFT_Y: f64 = 10.0;
const CL_SHIFT_Y_RATE: f64 = 8.5;

const TAG_BASELINE: f64 = 16.0;
const TAG_MIDDLE: f64 = 19.2;
const TAG_STEP: f64 = 20.0;
const TAG_PAD_X: f64 = 4.0;
const TAG_PAD_Y: f64 = 2.0;
const TAG_HOLE: f64 = 1.5;
const TAG_ANGLE: f64 = 45.0;
const TAG_SIDE_SHIFT: f64 = 12.0;
const TAG_SIDE_TEXT_SHIFT: f64 = 14.0;
const TAG_SIDE_BODY: f64 = 10.0;
const TAG_SIDE_TEXT_X: f64 = 5.0;
const TAG_SIDE_TEXT_BASELINE: f64 = 3.0;

const BL_BOX_LEFT: f64 = 4.0;
const BL_SHIFT_X: f64 = -19.0;
const BL_BOX_EXTRA_X: f64 = 18.0;
const BL_BOX_EXTRA_Y: f64 = 4.0;
const BL_ROTATED_SHIFT: f64 = 30.0;
const BL_TEXT_RISE: f64 = 2.0;
const BL_SIDE_BOX: f64 = 10.0;
const BL_SIDE_TEXT: f64 = 5.0;
const BL_LABEL_GAP: f64 = 10.0;

const ARROW_REROUTED_RADIUS: f64 = 10.0;
const ARROW_RADIUS: f64 = 20.0;
const ARROW_LANE_GAP: f64 = 10.0;
const ARROW_LANE_TRIES: usize = 5;
const ARROW_LANE_SHRINK: f64 = 5.0;

const TITLE_FONT_SIZE: f64 = 18.0;
const TITLE_FONT_WEIGHT: f64 = 400.0;
const TAG_FONT_WEIGHT: f64 = 400.0;
const TITLE_TOP_MARGIN: f64 = 25.0;
const DIAGRAM_PADDING: f64 = 8.0;

// --- types.ts --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

/// `translate(dx, dy) rotate(angle, cx, cy)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Transform {
    pub dx: f64,
    pub dy: f64,
    pub angle: f64,
    pub cx: f64,
    pub cy: f64,
}

/// `GitText`: plain text, top-left at `x`, `y`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GitText {
    pub lines: Vec<String>,
    pub font: FontKey,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub line_height: f64,
    pub baseline: f64,
}

impl GitText {
    fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }

    /// `atBaseline`.
    fn at_baseline(mut self, x: f64, baseline: f64) -> GitText {
        self.x = x;
        self.y = baseline - self.baseline;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Segment {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

pub(crate) struct BranchLabel {
    pub r#box: Rect,
    pub radius: f64,
    pub text: GitText,
}

pub(crate) struct Lane {
    pub branch: String,
    pub index: usize,
    pub line: Option<Segment>,
    pub label: Option<BranchLabel>,
}

pub(crate) struct CommitLabel {
    pub r#box: Rect,
    pub text: GitText,
    pub transform: Option<Transform>,
}

pub(crate) struct TagLayout {
    pub points: Vec<Point>,
    pub hole: Point,
    pub hole_r: f64,
    pub text: GitText,
    pub transform: Option<Transform>,
    pub text_transform: Option<Transform>,
}

pub(crate) struct CommitLayout {
    pub lane: usize,
    pub x: f64,
    pub y: f64,
    pub symbol: CommitType,
    pub radius: f64,
    pub label: Option<CommitLabel>,
    pub tags: Vec<TagLayout>,
}

/// `PathCommand`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PathCommand {
    M(f64, f64),
    L(f64, f64),
    /// `A r r, 0, 0, sweep, x y`.
    A(f64, bool, f64, f64),
}

impl PathCommand {
    fn point(self) -> Point {
        match self {
            PathCommand::M(x, y) | PathCommand::L(x, y) | PathCommand::A(_, _, x, y) => {
                Point { x, y }
            }
        }
    }
}

pub(crate) struct Arrow {
    /// Commit indices: the parent's and the commit's.
    pub from: usize,
    pub to: usize,
    pub lane: usize,
    pub path: Vec<PathCommand>,
}

pub(crate) struct GitLayout {
    pub lanes: Vec<Lane>,
    pub commits: Vec<CommitLayout>,
    pub arrows: Vec<Arrow>,
    pub arrow_width: f64,
    pub line_width: f64,
    pub title: Option<GitText>,
    pub bounds: Rect,
}

// --- env.ts ----------------------------------------------------------------------------------

/// `GitGeometry`.
struct Geometry {
    commit_radius: f64,
    lane_offset: f64,
    branch_label_padding_x: f64,
    branch_label_padding_y: f64,
    branch_label_radius: f64,
    branch_label_offset_x: f64,
    branch_label_offset_y: f64,
    arrow_width: f64,
}

struct Fonts {
    branch: FontKey,
    commit: FontKey,
    tag: FontKey,
    title: FontKey,
}

struct Env<'a> {
    ctx: &'a RenderContext<'a>,
    g: Geometry,
    show_commit_label: bool,
    show_branches: bool,
    rotate_commit_label: bool,
    parallel_commits: bool,
    title_top_margin: f64,
    diagram_padding: f64,
    line_width: f64,
    fonts: Fonts,
}

/// `fontWeightOf`.
pub(crate) fn font_weight_of(value: &str, bold: f64, normal: f64) -> f64 {
    if value == "bold" || value == "bolder" {
        return bold;
    }
    let n = js_to_number(value);
    if n.is_finite() && n > 0.0 {
        n
    } else {
        normal
    }
}

/// `Number(string)`.
pub(crate) fn js_to_number(value: &str) -> f64 {
    let t = crate::v13::core::svg::style::js_trim(value);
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
    if sign > 0.0 && t.len() > 2 && matches!(&t[..2], "0x" | "0X" | "0o" | "0O" | "0b" | "0B") {
        let radix = match t.as_bytes()[1] | 0x20 {
            b'x' => 16,
            b'o' => 8,
            _ => 2,
        };
        return u128::from_str_radix(&t[2..], radix).map_or(f64::NAN, |v| v as f64);
    }
    if body
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return t.parse().unwrap_or(f64::NAN);
    }
    f64::NAN
}

impl<'a> Env<'a> {
    fn new(ctx: &'a RenderContext<'a>) -> Env<'a> {
        let theme = &ctx.theme;
        let n = |name: &str| theme.number(name);
        let conf = ctx.config.at("gitGraph");
        let key = |k: &str| match conf {
            Some(Value::Obj(m)) => m.get(k),
            _ => None,
        };
        let length = |k: &str, fallback: f64| match key(k) {
            Some(Value::Num(v)) if v.is_finite() && *v >= 0.0 => *v,
            _ => fallback,
        };
        let not_false = |k: &str| !matches!(key(k), Some(Value::Bool(false)));
        let family = theme.value("fontFamily");
        let weight = font_weight_of(&theme.value("fontWeight"), 700.0, 400.0);
        let size = |name: &str| {
            let v = theme.number(name);
            if v.is_finite() && v > 0.0 {
                v
            } else {
                theme.number("fontSize")
            }
        };
        Env {
            ctx,
            g: Geometry {
                commit_radius: n("gitCommitRadius"),
                lane_offset: n("gitLaneShift") - LANE_LIFT,
                branch_label_padding_x: n("gitBranchLabelPaddingX"),
                branch_label_padding_y: n("gitBranchLabelPaddingY"),
                branch_label_radius: n("gitBranchLabelRadius"),
                branch_label_offset_x: -n("gitBranchLabelShiftX"),
                branch_label_offset_y: n("gitBranchLabelOffsetY"),
                arrow_width: n("gitArrowWidth"),
            },
            show_commit_label: not_false("showCommitLabel"),
            show_branches: not_false("showBranches"),
            rotate_commit_label: not_false("rotateCommitLabel"),
            parallel_commits: matches!(key("parallelCommits"), Some(Value::Bool(true))),
            title_top_margin: length("titleTopMargin", TITLE_TOP_MARGIN),
            diagram_padding: length("diagramPadding", DIAGRAM_PADDING),
            line_width: theme.number("strokeWidth"),
            fonts: Fonts {
                branch: FontKey {
                    family: family.clone(),
                    size: theme.number("fontSize"),
                    weight,
                },
                commit: FontKey {
                    family: family.clone(),
                    size: size("commitLabelFontSize"),
                    weight,
                },
                tag: FontKey {
                    family: family.clone(),
                    size: size("tagLabelFontSize"),
                    weight: TAG_FONT_WEIGHT,
                },
                title: FontKey {
                    family,
                    size: TITLE_FONT_SIZE,
                    weight: TITLE_FONT_WEIGHT,
                },
            },
        }
    }

    /// `text`: plain text at the origin, entities decoded.
    fn text<S: AsRef<str>>(&self, written: &[S], font: &FontKey) -> GitText {
        let lines: Vec<String> = written
            .iter()
            .map(|l| decode_entities(l.as_ref()))
            .collect();
        let m = self.ctx.measurer.metrics(font);
        let mut width: f64 = 0.0;
        for line in &lines {
            width = js_max(width, self.ctx.measurer.width(line, font, 0));
        }
        GitText {
            height: lines.len() as f64 * m.line_height,
            lines,
            font: font.clone(),
            x: 0.0,
            y: 0.0,
            width,
            line_height: m.line_height,
            baseline: m.ascent,
        }
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// Where `transform` takes `p`.
fn apply(t: Option<&Transform>, p: Point) -> Point {
    let Some(t) = t else { return p };
    let a = t.angle * (std::f64::consts::PI / 180.0);
    let cos = crate::jsmath::cos(a);
    let sin = crate::jsmath::sin(a);
    let x = p.x - t.cx;
    let y = p.y - t.cy;
    Point {
        x: t.cx + x * cos - y * sin + t.dx,
        y: t.cy + x * sin + y * cos + t.dy,
    }
}

/// A growing bounding box.
struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Bounds {
    fn new() -> Self {
        Bounds {
            x1: f64::INFINITY,
            y1: f64::INFINITY,
            x2: f64::NEG_INFINITY,
            y2: f64::NEG_INFINITY,
        }
    }

    fn point(&mut self, p: Point, reach: f64) -> &mut Self {
        self.x1 = js_min(self.x1, p.x - reach);
        self.y1 = js_min(self.y1, p.y - reach);
        self.x2 = js_max(self.x2, p.x + reach);
        self.y2 = js_max(self.y2, p.y + reach);
        self
    }

    fn rect(&mut self, r: &Rect, t: Option<&Transform>) -> &mut Self {
        let corners = [
            Point { x: r.x, y: r.y },
            Point {
                x: r.x + r.width,
                y: r.y,
            },
            Point {
                x: r.x + r.width,
                y: r.y + r.height,
            },
            Point {
                x: r.x,
                y: r.y + r.height,
            },
        ];
        for c in corners {
            self.point(apply(t, c), 0.0);
        }
        self
    }

    fn rect_box(&self, pad: f64) -> Rect {
        if self.x1 > self.x2 {
            return Rect {
                x: -pad,
                y: -pad,
                width: 2.0 * pad,
                height: 2.0 * pad,
            };
        }
        Rect {
            x: self.x1 - pad,
            y: self.y1 - pad,
            width: self.x2 - self.x1 + 2.0 * pad,
            height: self.y2 - self.y1 + 2.0 * pad,
        }
    }
}

// --- place.ts --------------------------------------------------------------------------------

struct Placed {
    lanes: Vec<f64>,
    names: Vec<GitText>,
    points: Vec<Point>,
    raw: Vec<f64>,
    lane_of: Vec<usize>,
    max_pos: f64,
}

/// Branch names break only on a newline; each line is trimmed.
fn name_lines(name: &str) -> Vec<&str> {
    name.split('\n')
        .map(crate::v13::core::svg::style::js_trim)
        .collect()
}

/// `labelSpan`: where a branch label's box starts across the lanes, and its size.
fn label_span(env: &Env<'_>, dir: Direction, name: &GitText) -> (f64, f64) {
    if dir == Direction::LR {
        let size = name.height + BL_BOX_EXTRA_Y + env.g.branch_label_padding_y;
        return (env.g.lane_offset - size / 2.0, size);
    }
    (
        -name.width / 2.0 - BL_SIDE_BOX + env.g.branch_label_offset_x,
        name.width + BL_BOX_EXTRA_X + env.g.branch_label_padding_x,
    )
}

fn place(env: &Env<'_>, model: &GitModel) -> Placed {
    let vertical = model.direction != Direction::LR;
    let names: Vec<GitText> = model
        .branches
        .iter()
        .map(|b| env.text(&name_lines(&b.name), &env.fonts.branch))
        .collect();
    let mut lanes = Vec::with_capacity(names.len());
    let mut at = 0.0;
    let mut label_end = f64::NEG_INFINITY;
    for t in &names {
        if env.show_branches {
            let (start, size) = label_span(env, model.direction, t);
            if at + start < label_end {
                at = label_end + BL_LABEL_GAP - start;
            }
            label_end = at + start + size;
        }
        lanes.push(at);
        at += LANE_PITCH
            + if env.rotate_commit_label {
                ROTATED_LANE_PITCH
            } else {
                0.0
            }
            + if vertical { t.width / 2.0 } else { 0.0 };
    }

    let lane_index: HashMap<&str, usize> = {
        let mut m = HashMap::new();
        for (i, b) in model.branches.iter().enumerate() {
            m.insert(b.name.as_str(), i);
        }
        m
    };
    let commits = &model.commits;
    let lane_of: Vec<usize> = commits
        .iter()
        .map(|c| lane_index.get(c.branch.as_str()).copied().unwrap_or(0))
        .collect();
    let index = commit_index(commits);
    let earlier = |c: &GitCommit, i: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for p in &c.parents {
            if let Some(&j) = index.get(p.as_str()) {
                if j != i && commits[j].seq < c.seq {
                    out.push(j);
                }
            }
        }
        out
    };
    let closest = |js: &[usize], pos: &dyn Fn(usize) -> f64, low: bool| -> usize {
        let mut best = js[0];
        for &j in js {
            if if low {
                pos(j) <= pos(best)
            } else {
                pos(j) >= pos(best)
            } {
                best = j;
            }
        }
        best
    };
    // The commits are by `seq` already.
    let n = commits.len();
    let order: Vec<usize> = (0..n).collect();
    let mut along = vec![0.0; n];
    let mut raw = vec![0.0; n];
    let mut max_pos: f64 = 0.0;

    if model.direction == Direction::BT && env.parallel_commits {
        let mut first = vec![0.0; n];
        let mut roots: Vec<usize> = Vec::new();
        let mut is_root = vec![false; n];
        let mut cur = AXIS_START;
        let mut deepest = AXIS_START;
        for &i in &order {
            let ps = earlier(&commits[i], i);
            if !ps.is_empty() {
                cur = first[closest(&ps, &|j| first[j], true)] + AXIS_STEP;
                deepest = js_max(deepest, cur);
            } else {
                roots.push(i);
                is_root[i] = true;
            }
            first[i] = cur + AXIS_OFFSET;
        }
        let mut second = vec![0.0; n];
        for &i in &roots {
            second[i] = deepest + AXIS_START;
        }
        for &i in &order {
            if is_root[i] {
                continue;
            }
            let ps = earlier(&commits[i], i);
            second[i] = second[closest(&ps, &|j| second[j], true)] - AXIS_STEP - AXIS_OFFSET;
        }
        for &i in order.iter().rev() {
            let pos = second[i] - AXIS_STEP;
            raw[i] = pos;
            along[i] = pos;
            max_pos = js_max(max_pos, pos + AXIS_STEP);
        }
    } else {
        let mut pos = if vertical { AXIS_START } else { 0.0 };
        let seq: Vec<usize> = if model.direction == Direction::BT {
            order.iter().rev().copied().collect()
        } else {
            order.clone()
        };
        for &i in &seq {
            if env.parallel_commits {
                let ps = earlier(&commits[i], i);
                if !ps.is_empty() {
                    pos = along[closest(&ps, &|j| along[j], false)] + AXIS_STEP;
                } else {
                    pos = if vertical { AXIS_START } else { 0.0 };
                }
            }
            raw[i] = pos;
            along[i] = pos + AXIS_OFFSET;
            pos += AXIS_STEP + AXIS_OFFSET;
            max_pos = js_max(max_pos, pos);
        }
    }

    let points = (0..n)
        .map(|i| {
            let lane = lanes.get(lane_of[i]).copied().unwrap_or(0.0);
            if vertical {
                Point {
                    x: lane,
                    y: along[i],
                }
            } else {
                Point {
                    x: along[i],
                    y: lane + env.g.lane_offset,
                }
            }
        })
        .collect();
    Placed {
        lanes,
        names,
        points,
        raw,
        lane_of,
        max_pos,
    }
}

/// `new Map(commits.map((c, i) => [c.id, i]))`: the last index wins.
fn commit_index(commits: &[GitCommit]) -> HashMap<&str, usize> {
    let mut m = HashMap::with_capacity(commits.len());
    for (i, c) in commits.iter().enumerate() {
        m.insert(c.id.as_str(), i);
    }
    m
}

// --- labels.ts -------------------------------------------------------------------------------

fn lanes_of(env: &Env<'_>, model: &GitModel, p: &Placed) -> Vec<Lane> {
    let g = &env.g;
    let dir = model.direction;
    model
        .branches
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let pos = p.lanes[i];
            if !env.show_branches {
                return Lane {
                    branch: b.name.clone(),
                    index: i,
                    line: None,
                    label: None,
                };
            }
            let name = &p.names[i];
            let spine = if dir == Direction::LR {
                pos + g.lane_offset
            } else {
                pos
            };
            let width = name.width + BL_BOX_EXTRA_X + g.branch_label_padding_x;
            let height = name.height + BL_BOX_EXTRA_Y + g.branch_label_padding_y;
            let (start, _) = label_span(env, dir, name);
            let (bx, text_x) = if dir == Direction::LR {
                let rotated = if env.rotate_commit_label {
                    BL_ROTATED_SHIFT
                } else {
                    0.0
                };
                let x = -name.width - BL_BOX_LEFT - rotated + BL_SHIFT_X;
                (
                    Rect {
                        x,
                        y: pos + start,
                        width,
                        height,
                    },
                    x + (width - name.width) / 2.0,
                )
            } else {
                let y = if dir == Direction::TB {
                    0.0 - g.branch_label_offset_y
                } else {
                    p.max_pos + g.branch_label_offset_y
                };
                (
                    Rect {
                        x: pos + start,
                        y,
                        width,
                        height,
                    },
                    pos - name.width / 2.0 - BL_SIDE_TEXT,
                )
            };
            let top = bx.y + (height - name.height) / 2.0 - BL_TEXT_RISE;
            let size = name.font.size;
            let text = name.clone().at_baseline(text_x, top + size);
            let (from, to) = if dir == Direction::BT {
                (p.max_pos, AXIS_START)
            } else {
                (AXIS_START, p.max_pos)
            };
            let line = if dir == Direction::LR {
                Segment {
                    x1: 0.0,
                    y1: spine,
                    x2: p.max_pos,
                    y2: spine,
                }
            } else {
                Segment {
                    x1: pos,
                    y1: from,
                    x2: pos,
                    y2: to,
                }
            };
            Lane {
                branch: b.name.clone(),
                index: i,
                line: Some(line),
                label: Some(BranchLabel {
                    r#box: bx,
                    radius: g.branch_label_radius,
                    text,
                }),
            }
        })
        .collect()
}

fn commit_label(
    env: &Env<'_>,
    model: &GitModel,
    c: &GitCommit,
    at: Point,
    raw: f64,
) -> Option<CommitLabel> {
    let labelled = c.kind != CommitType::CherryPick && (c.kind != CommitType::Merge || c.custom_id);
    if !env.show_commit_label || !labelled {
        return None;
    }
    let t = env.text(&[c.id.as_str()], &env.fonts.commit);
    let w = t.width;
    let h = t.height;
    let (width, height) = (w + 2.0 * CL_PAD, h + 2.0 * CL_PAD);
    if model.direction == Direction::LR {
        let bx = Rect {
            x: at.x - w / 2.0 - CL_PAD,
            y: at.y + CL_BOX_TOP,
            width,
            height,
        };
        let text = t.at_baseline(at.x - w / 2.0, at.y + CL_BASELINE);
        let transform = env.rotate_commit_label.then_some(Transform {
            dx: CL_SHIFT_X - ((w + CL_SHIFT_X_PAD) / CL_SHIFT_UNIT) * CL_SHIFT_X_RATE,
            dy: CL_SHIFT_Y + (w / CL_SHIFT_UNIT) * CL_SHIFT_Y_RATE,
            angle: CL_ANGLE,
            cx: raw,
            cy: at.y,
        });
        return Some(CommitLabel {
            r#box: bx,
            text,
            transform,
        });
    }
    let bx = Rect {
        x: at.x - (w + CL_SIDE_TEXT + CL_SIDE_BOX),
        y: at.y - CL_SIDE_TOP,
        width,
        height,
    };
    let text = t.at_baseline(at.x - (w + CL_SIDE_TEXT), at.y + h - CL_SIDE_TOP);
    let transform = env.rotate_commit_label.then_some(Transform {
        dx: 0.0,
        dy: 0.0,
        angle: CL_ANGLE,
        cx: at.x,
        cy: at.y,
    });
    Some(CommitLabel {
        r#box: bx,
        text,
        transform,
    })
}

fn tags_of(env: &Env<'_>, model: &GitModel, c: &GitCommit, at: Point, raw: f64) -> Vec<TagLayout> {
    if c.tags.is_empty() {
        return Vec::new();
    }
    let texts: Vec<GitText> = c
        .tags
        .iter()
        .map(|tag| env.text(&[tag.as_str()], &env.fonts.tag))
        .collect();
    let mut max_w: f64 = 0.0;
    let mut max_h: f64 = 0.0;
    for t in &texts {
        max_w = js_max(max_w, t.width);
        max_h = js_max(max_h, t.height);
    }
    let h2 = max_h / 2.0;
    let n = c.tags.len();
    texts
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let y_offset = (n - 1 - i) as f64 * TAG_STEP;
            if model.direction == Direction::LR {
                let ly = at.y - TAG_MIDDLE - y_offset;
                let left = at.x - max_w / 2.0 - TAG_PAD_X;
                let right = at.x + max_w / 2.0 + TAG_PAD_X;
                let tail = raw - max_w / 2.0 - TAG_PAD_X / 2.0;
                let tw = t.width;
                return TagLayout {
                    points: vec![
                        Point {
                            x: tail,
                            y: ly + TAG_PAD_Y,
                        },
                        Point {
                            x: tail,
                            y: ly - TAG_PAD_Y,
                        },
                        Point {
                            x: left,
                            y: ly - h2 - TAG_PAD_Y,
                        },
                        Point {
                            x: right,
                            y: ly - h2 - TAG_PAD_Y,
                        },
                        Point {
                            x: right,
                            y: ly + h2 + TAG_PAD_Y,
                        },
                        Point {
                            x: left,
                            y: ly + h2 + TAG_PAD_Y,
                        },
                    ],
                    hole: Point {
                        x: raw - max_w / 2.0 + TAG_PAD_X / 2.0,
                        y: ly,
                    },
                    hole_r: TAG_HOLE,
                    text: t.at_baseline(at.x - tw / 2.0, at.y - TAG_BASELINE - y_offset),
                    transform: None,
                    text_transform: None,
                };
            }
            let yo = raw + y_offset;
            let body = at.x + TAG_SIDE_BODY;
            let end = body + max_w + TAG_PAD_X;
            TagLayout {
                points: vec![
                    Point {
                        x: at.x,
                        y: yo + TAG_PAD_Y,
                    },
                    Point {
                        x: at.x,
                        y: yo - TAG_PAD_Y,
                    },
                    Point {
                        x: body,
                        y: yo - h2 - TAG_PAD_Y,
                    },
                    Point {
                        x: end,
                        y: yo - h2 - TAG_PAD_Y,
                    },
                    Point {
                        x: end,
                        y: yo + h2 + TAG_PAD_Y,
                    },
                    Point {
                        x: body,
                        y: yo + h2 + TAG_PAD_Y,
                    },
                ],
                hole: Point {
                    x: at.x + TAG_PAD_X / 2.0,
                    y: yo,
                },
                hole_r: TAG_HOLE,
                text: t.at_baseline(at.x + TAG_SIDE_TEXT_X, yo + TAG_SIDE_TEXT_BASELINE),
                transform: Some(Transform {
                    dx: TAG_SIDE_SHIFT,
                    dy: TAG_SIDE_SHIFT,
                    angle: TAG_ANGLE,
                    cx: at.x,
                    cy: raw,
                }),
                text_transform: Some(Transform {
                    dx: TAG_SIDE_TEXT_SHIFT,
                    dy: TAG_SIDE_TEXT_SHIFT,
                    angle: TAG_ANGLE,
                    cx: at.x,
                    cy: raw,
                }),
            }
        })
        .collect()
}

// --- arrows.ts -------------------------------------------------------------------------------

fn arrows_of(env: &Env<'_>, model: &GitModel, p: &Placed) -> Vec<Arrow> {
    use PathCommand::{A, L, M};
    let dir = model.direction;
    let commits = &model.commits;
    let index = commit_index(commits);
    let mut taken: Vec<f64> = Vec::new();
    if env.show_branches {
        for &pos in &p.lanes {
            taken.push(if dir == Direction::LR {
                pos + env.g.lane_offset
            } else {
                pos
            });
        }
    }
    let find_lane = |taken: &mut Vec<f64>, lo: f64, hi: f64| -> f64 {
        let mut far = hi;
        let mut depth = 0;
        loop {
            let candidate = lo + (lo - far).abs() / 2.0;
            if depth > ARROW_LANE_TRIES {
                return candidate;
            }
            if taken
                .iter()
                .all(|lane| (lane - candidate).abs() >= ARROW_LANE_GAP)
            {
                taken.push(candidate);
                return candidate;
            }
            far -= (lo - far).abs() / ARROW_LANE_SHRINK;
            depth += 1;
        }
    };
    // For `reroute`: the commits of each branch, by seq.
    let mut by_branch: HashMap<&str, Vec<usize>> = HashMap::new();
    for c in commits {
        by_branch.entry(c.branch.as_str()).or_default().push(c.seq);
    }
    let reroute = |a: &GitCommit, b: &GitCommit, p1: Point, p2: Point| -> bool {
        let b_furthest = if dir == Direction::LR {
            p1.y < p2.y
        } else {
            p1.x < p2.x
        };
        let branch = if b_furthest { &b.branch } else { &a.branch };
        let Some(seqs) = by_branch.get(branch.as_str()) else {
            return false;
        };
        // The first seq above a's.
        let k = seqs.partition_point(|&s| s <= a.seq);
        seqs.get(k).is_some_and(|&s| s < b.seq)
    };

    let mut out = Vec::new();
    for (bi, b) in commits.iter().enumerate() {
        let mut seen: HashSet<&str> = HashSet::new();
        for parent in &b.parents {
            if !seen.insert(parent.as_str()) {
                continue;
            }
            let Some(&ai) = index.get(parent.as_str()) else {
                continue;
            };
            if ai == bi {
                continue;
            }
            let a = &commits[ai];
            let p1 = p.points[ai];
            let p2 = p.points[bi];
            let second = b.kind == CommitType::Merge && Some(&a.id) != b.parents.first();
            let mut lane = if second { p.lane_of[ai] } else { p.lane_of[bi] };
            let path = if reroute(a, b, p1, p2) {
                let r = ARROW_REROUTED_RADIUS;
                let line_y = if p1.y < p2.y {
                    find_lane(&mut taken, p1.y, p2.y)
                } else {
                    find_lane(&mut taken, p2.y, p1.y)
                };
                let line_x = if p1.x < p2.x {
                    find_lane(&mut taken, p1.x, p2.x)
                } else {
                    find_lane(&mut taken, p2.x, p1.x)
                };
                if dir != Direction::LR {
                    let s = if dir == Direction::TB { 1.0 } else { -1.0 };
                    let (s1, s2) = if dir == Direction::TB {
                        (true, false)
                    } else {
                        (false, true)
                    };
                    if p1.x < p2.x {
                        vec![
                            M(p1.x, p1.y),
                            L(line_x - r, p1.y),
                            A(r, s1, line_x, p1.y + s * r),
                            L(line_x, p2.y - s * r),
                            A(r, s2, line_x + r, p2.y),
                            L(p2.x, p2.y),
                        ]
                    } else {
                        lane = p.lane_of[ai];
                        vec![
                            M(p1.x, p1.y),
                            L(line_x + r, p1.y),
                            A(r, s2, line_x, p1.y + s * r),
                            L(line_x, p2.y - s * r),
                            A(r, s1, line_x - r, p2.y),
                            L(p2.x, p2.y),
                        ]
                    }
                } else if p1.y < p2.y {
                    vec![
                        M(p1.x, p1.y),
                        L(p1.x, line_y - r),
                        A(r, false, p1.x + r, line_y),
                        L(p2.x - r, line_y),
                        A(r, true, p2.x, line_y + r),
                        L(p2.x, p2.y),
                    ]
                } else {
                    lane = p.lane_of[ai];
                    vec![
                        M(p1.x, p1.y),
                        L(p1.x, line_y + r),
                        A(r, true, p1.x + r, line_y),
                        L(p2.x - r, line_y),
                        A(r, false, p2.x, line_y - r),
                        L(p2.x, p2.y),
                    ]
                }
            } else {
                plain(dir, p1, p2, second, ARROW_RADIUS)
            };
            out.push(Arrow {
                from: ai,
                to: bi,
                lane,
                path,
            });
        }
    }
    out
}

/// An arrow with no commit in the way.
fn plain(dir: Direction, p1: Point, p2: Point, second: bool, r: f64) -> Vec<PathCommand> {
    use PathCommand::{A, L, M};
    let start = M(p1.x, p1.y);
    let end = L(p2.x, p2.y);
    if dir == Direction::LR {
        if p1.y == p2.y {
            return vec![start, end];
        }
        let s = if p1.y < p2.y { 1.0 } else { -1.0 };
        if second {
            return vec![
                start,
                L(p2.x - r, p1.y),
                A(r, s > 0.0, p2.x, p1.y + s * r),
                end,
            ];
        }
        return vec![
            start,
            L(p1.x, p2.y - s * r),
            A(r, s < 0.0, p1.x + r, p2.y),
            end,
        ];
    }
    if p1.x == p2.x {
        return vec![start, end];
    }
    let s = if dir == Direction::TB { 1.0 } else { -1.0 };
    let right = p1.x < p2.x;
    let h = if right { 1.0 } else { -1.0 };
    let across = right == (dir == Direction::TB);
    let into = !across;
    if second {
        return vec![
            start,
            L(p1.x, p2.y - s * r),
            A(r, into, p1.x + h * r, p2.y),
            end,
        ];
    }
    vec![
        start,
        L(p2.x - h * r, p1.y),
        A(r, across, p2.x, p1.y + s * r),
        end,
    ]
}

// --- layout.ts -------------------------------------------------------------------------------

/// `layoutGitGraph`.
pub(crate) fn layout(model: &GitModel, ctx: &RenderContext<'_>) -> GitLayout {
    let env = Env::new(ctx);
    let p = place(&env, model);
    let lanes = lanes_of(&env, model, &p);
    let commits: Vec<CommitLayout> = model
        .commits
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let at = p.points[i];
            let raw = p.raw[i];
            CommitLayout {
                lane: p.lane_of[i],
                x: at.x,
                y: at.y,
                symbol: c.custom_type.unwrap_or(c.kind),
                radius: env.g.commit_radius,
                label: commit_label(&env, model, c, at, raw),
                tags: tags_of(&env, model, c, at, raw),
            }
        })
        .collect();
    let arrows = arrows_of(&env, model, &p);
    let mut drawn = drawn_bounds(&env, &lanes, &commits, &arrows);
    let title = title_of(&env, model.title.as_deref(), &drawn);
    if let Some(t) = &title {
        drawn.rect(&t.rect(), None);
    }
    GitLayout {
        lanes,
        commits,
        arrows,
        arrow_width: env.g.arrow_width,
        line_width: env.line_width,
        title,
        bounds: drawn.rect_box(env.diagram_padding),
    }
}

fn drawn_bounds(
    env: &Env<'_>,
    lanes: &[Lane],
    commits: &[CommitLayout],
    arrows: &[Arrow],
) -> Bounds {
    let mut b = Bounds::new();
    for lane in lanes {
        if let Some(l) = &lane.line {
            let half = env.line_width / 2.0;
            b.point(Point { x: l.x1, y: l.y1 }, half)
                .point(Point { x: l.x2, y: l.y2 }, half);
        }
        if let Some(label) = &lane.label {
            b.rect(&label.r#box, None).rect(&label.text.rect(), None);
        }
    }
    for c in commits {
        b.point(Point { x: c.x, y: c.y }, c.radius);
        if let Some(l) = &c.label {
            b.rect(&l.r#box, l.transform.as_ref())
                .rect(&l.text.rect(), l.transform.as_ref());
        }
        for t in &c.tags {
            for pt in &t.points {
                b.rect(
                    &Rect {
                        x: pt.x,
                        y: pt.y,
                        width: 0.0,
                        height: 0.0,
                    },
                    t.transform.as_ref(),
                );
            }
            b.point(apply(t.transform.as_ref(), t.hole), t.hole_r);
            b.rect(&t.text.rect(), t.text_transform.as_ref());
        }
    }
    let half = env.g.arrow_width / 2.0;
    for a in arrows {
        for cmd in &a.path {
            b.point(cmd.point(), half);
        }
    }
    b
}

fn title_of(env: &Env<'_>, title: Option<&str>, drawn: &Bounds) -> Option<GitText> {
    let title = title?;
    if crate::v13::core::svg::style::js_trim(title).is_empty() {
        return None;
    }
    let t = env.text(&[title], &env.fonts.title);
    let b = drawn.rect_box(0.0);
    let x = b.x + b.width / 2.0 - t.width / 2.0;
    Some(t.at_baseline(x, -env.title_top_margin))
}
