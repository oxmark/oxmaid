use std::collections::HashMap;
use std::fmt::Write;

use super::style::{number, Theme};
use super::{Branch, Commit, CommitType, Direction, GitGraph};
use crate::config::Value;
use crate::elk::Rect;
use crate::layout::Point;
use crate::svg::{esc, num};
use crate::text::{arial_width, layout_units, svg_text_height, FontStyle, SvgFont};
use crate::RenderOptions;

struct Lane<'a> {
    branch: &'a Branch,
    pos: f64,
    width: f64,
    height: f64,
    lines: Vec<String>,
}

struct Geometry<'a> {
    lanes: Vec<Lane<'a>>,
    points: Vec<Point>,
    commit_index: HashMap<&'a str, usize>,
    branch_index: HashMap<&'a str, usize>,
    max_time: f64,
}

impl<'a> Geometry<'a> {
    fn new(chart: &'a GitGraph, theme: &Theme<'_>, rotate: bool, parallel: bool) -> Self {
        let vertical = chart.direction != Direction::LeftRight;
        let reverse = chart.direction == Direction::BottomTop;
        let mut branches: Vec<_> = chart.branches.iter().collect();
        branches.sort_by(|a, b| a.order.total_cmp(&b.order));
        let mut pos = 0.0;
        let lanes: Vec<_> = branches
            .iter()
            .map(|&branch| {
                let lines = lines(&branch.name);
                let (width, height) = measure_lines(&lines, theme.font_size);
                let lane = Lane {
                    branch,
                    pos,
                    width,
                    height,
                    lines,
                };
                pos += if rotate { 90.0 } else { 50.0 } + if vertical { width / 2.0 } else { 0.0 };
                lane
            })
            .collect();
        let branch_index: HashMap<_, _> = lanes
            .iter()
            .enumerate()
            .map(|(i, l)| (l.branch.name.as_str(), i))
            .collect();
        let commit_index: HashMap<_, _> = chart
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        let mut times = vec![None; chart.commits.len()];
        let parents = |commit: &Commit| {
            commit
                .parents
                .iter()
                .filter_map(|p| commit_index.get(p.as_str()).copied())
                .collect::<Vec<_>>()
        };
        let first = if vertical { 40.0 } else { 10.0 };
        let mut max_time: f64 = 0.0;
        if reverse && parallel {
            let mut next = 30.0;
            let mut peak: f64 = 30.0;
            for (i, commit) in chart.commits.iter().enumerate() {
                if let Some(time) = parents(commit)
                    .into_iter()
                    .filter_map(|p| times[p])
                    .min_by(f64::total_cmp)
                {
                    next = time + 40.0;
                    peak = peak.max(next);
                }
                times[i] = Some(next + 10.0);
            }
            for (i, commit) in chart.commits.iter().enumerate() {
                if commit.parents.is_empty() {
                    times[i] = Some(peak + 30.0);
                }
            }
            for (i, commit) in chart.commits.iter().enumerate() {
                if let Some(time) = parents(commit)
                    .into_iter()
                    .filter_map(|p| (p != i).then_some(times[p]).flatten())
                    .min_by(f64::total_cmp)
                {
                    times[i] = Some(time - 50.0);
                }
            }
            for time in &mut times {
                let t = time.unwrap_or(60.0);
                *time = Some(t - 40.0);
                max_time = max_time.max(t);
            }
        } else {
            let order: Vec<_> = if reverse {
                (0..chart.commits.len()).rev().collect()
            } else {
                (0..chart.commits.len()).collect()
            };
            for (slot, i) in order.into_iter().enumerate() {
                let time = if parallel {
                    parents(&chart.commits[i])
                        .into_iter()
                        .filter_map(|p| times[p])
                        .max_by(f64::total_cmp)
                        .map_or(first, |p| p + 50.0)
                } else {
                    first + slot as f64 * 50.0
                };
                times[i] = Some(time);
                max_time = max_time.max(time + 40.0);
            }
        }
        let points = chart
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let lane = branch_index
                    .get(c.branch.as_str())
                    .and_then(|&j| lanes.get(j))
                    .map_or(0.0, |lane| lane.pos);
                let t = times[i].unwrap_or(first);
                if vertical {
                    Point { x: lane, y: t }
                } else {
                    Point {
                        x: t,
                        y: lane + if theme.redux { 7.0 } else { -2.0 },
                    }
                }
            })
            .collect();
        Self {
            lanes,
            points,
            commit_index,
            branch_index,
            max_time,
        }
    }
}

struct Bounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            left: f64::INFINITY,
            top: f64::INFINITY,
            right: f64::NEG_INFINITY,
            bottom: f64::NEG_INFINITY,
        }
    }
}

impl Bounds {
    fn point(&mut self, p: Point) {
        self.left = self.left.min(p.x);
        self.top = self.top.min(p.y);
        self.right = self.right.max(p.x);
        self.bottom = self.bottom.max(p.y);
    }

    fn rect(&mut self, r: Rect) {
        self.point(Point { x: r.x, y: r.y });
        self.point(Point {
            x: r.x + r.w,
            y: r.y + r.h,
        });
    }

    fn transformed(&mut self, r: Rect, origin: Point, degrees: f64, translation: Point) {
        let (sin, cos) = degrees.to_radians().sin_cos();
        for x in [r.x, r.x + r.w] {
            for y in [r.y, r.y + r.h] {
                let dx = x - origin.x;
                let dy = y - origin.y;
                self.point(Point {
                    x: origin.x + dx * cos - dy * sin + translation.x,
                    y: origin.y + dx * sin + dy * cos + translation.y,
                });
            }
        }
    }

    fn finish(&self, pad: f64) -> Rect {
        if !self.left.is_finite() {
            return Rect {
                x: -pad,
                y: -pad,
                w: pad * 2.0,
                h: pad * 2.0,
            };
        }
        Rect {
            x: self.left - pad,
            y: self.top - pad,
            w: self.right - self.left + 2.0 * pad,
            h: self.bottom - self.top + 2.0 * pad,
        }
    }
}

fn lines(content: &str) -> Vec<String> {
    let content = content.replace("\\n", "\n");
    let mut out = String::new();
    let mut tail = content.as_str();
    while let Some((before, after)) = tail.split_once('<') {
        out.push_str(before);
        if let Some(i) = after.find('>') {
            if after[..i]
                .trim()
                .trim_end_matches('/')
                .trim()
                .eq_ignore_ascii_case("br")
            {
                out.push('\n');
                tail = &after[i + 1..];
                continue;
            }
        }
        out.push('<');
        tail = after;
    }
    out.push_str(tail);
    out.split('\n').map(|s| s.trim().to_string()).collect()
}

fn measure(text: &str, size: f64) -> (f64, f64) {
    (
        layout_units(arial_width(text, size, FontStyle::Regular)),
        svg_text_height(text, size, SvgFont::Arial),
    )
}

fn measure_lines(lines: &[String], size: f64) -> (f64, f64) {
    let width = lines.iter().map(|s| measure(s, size).0).fold(0.0, f64::max);
    let height =
        svg_text_height("Ag", size, SvgFont::Arial) + size * lines.len().saturating_sub(1) as f64;
    (width, height)
}

struct Draw<'a> {
    svg: String,
    bounds: Bounds,
    theme: &'a Theme<'a>,
    geometry: Geometry<'a>,
    direction: Direction,
    rotate: bool,
    parallel: bool,
}

impl Draw<'_> {
    fn branch_lines(&mut self, marker_prefix: &str, neo_look: bool) -> Vec<f64> {
        let mut spines = Vec::new();
        self.svg.push_str(r#"<g class="branches">"#);
        let py = if self.theme.redux { 12.0 } else { 0.0 };
        let px = if self.theme.redux { 16.0 } else { 0.0 };
        for (i, lane) in self.geometry.lanes.iter().enumerate() {
            let index = self.theme.index(i);
            let pos = lane.pos;
            let spine = if self.direction == Direction::LeftRight {
                pos + if self.theme.redux { 7.0 } else { -2.0 }
            } else {
                pos
            };
            spines.push(spine);
            let (from, to) = match self.direction {
                Direction::LeftRight => (
                    Point { x: 0.0, y: spine },
                    Point {
                        x: self.geometry.max_time,
                        y: spine,
                    },
                ),
                Direction::TopBottom => (
                    Point { x: pos, y: 30.0 },
                    Point {
                        x: pos,
                        y: self.geometry.max_time,
                    },
                ),
                Direction::BottomTop => (
                    Point {
                        x: pos,
                        y: self.geometry.max_time,
                    },
                    Point { x: pos, y: 30.0 },
                ),
            };
            self.bounds.point(from);
            self.bounds.point(to);
            let dash = if self.theme.redux || self.theme.neo {
                "4 2"
            } else {
                "2"
            };
            let _ = write!(
                self.svg,
                r#"<line class="branch branch{index}" x1="{}" x2="{}" y1="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-dasharray="{dash}"/>"#,
                num(from.x),
                num(to.x),
                num(from.y),
                num(to.y),
                self.theme.line_color,
                num(self.theme.stroke)
            );

            let w = lane.width;
            let h = lane.height;
            let (x, y, tx, ty) = match self.direction {
                Direction::LeftRight => {
                    let left = -w - if self.rotate { 30.0 } else { 0.0 };
                    (
                        left - 23.0,
                        spine - h / 2.0 - 2.0 - py / 2.0,
                        left - 14.0 + px / 2.0,
                        spine - h / 2.0 - 2.0,
                    )
                }
                Direction::TopBottom => (
                    pos - w / 2.0 - 10.0 - if self.theme.redux { 11.0 } else { 0.0 },
                    if self.theme.redux { -22.0 } else { 0.0 },
                    pos - w / 2.0 - 5.0,
                    if self.theme.redux { -17.0 } else { 0.0 },
                ),
                Direction::BottomTop => (
                    pos - w / 2.0 - 10.0 - if self.theme.redux { 11.0 } else { 0.0 },
                    self.geometry.max_time + if self.theme.redux { 22.0 } else { 0.0 },
                    pos - w / 2.0 - 5.0,
                    self.geometry.max_time + if self.theme.redux { 28.0 } else { 0.0 },
                ),
            };
            let background = Rect {
                x,
                y,
                w: w + 18.0 + px,
                h: h + 4.0 + py,
            };
            self.bounds.rect(background);
            let rounded = if self.theme.redux { 0 } else { 4 };
            let fill = self.theme.branch_fill(index);
            let outline = if self.theme.redux {
                self.theme.commit(index).to_string()
            } else if self.theme.neo && self.theme.gradient.is_some() {
                format!("url(#{marker_prefix}-gradient)")
            } else {
                "none".into()
            };
            let _ = write!(
                self.svg,
                r#"<rect class="branchLabelBkg label{index}" x="{}" y="{}" width="{}" height="{}" rx="{rounded}" ry="{rounded}" fill="{fill}" stroke="{outline}" stroke-width="{}""#,
                num(x),
                num(y),
                num(background.w),
                num(background.h),
                num(self.theme.stroke)
            );
            if neo_look && self.theme.redux {
                let _ = write!(self.svg, r#" filter="url(#{marker_prefix}-drop-shadow)""#);
            }
            self.svg.push_str("/>");
            self.bounds.rect(Rect {
                x: tx,
                y: ty + self.theme.font_size - h,
                w,
                h,
            });
            let weight = if self.theme.redux { "600" } else { "normal" };
            let _ = write!(
                self.svg,
                r#"<g class="branchLabel"><text class="label branch-label{index}" x="{}" y="{}" font-weight="{weight}" fill="{}">"#,
                num(tx),
                num(ty),
                self.theme.label(index)
            );
            for row in &lane.lines {
                let _ = write!(
                    self.svg,
                    r#"<tspan class="row" xml:space="preserve" x="{}" dy="1em">{}</tspan>"#,
                    num(tx),
                    esc(row)
                );
            }
            self.svg.push_str("</text></g>");
        }
        self.svg.push_str("</g>");
        spines
    }

    fn arrows(&mut self, chart: &GitGraph, mut used_lanes: Vec<f64>) {
        let mut branch_sequences: Vec<Vec<usize>> = vec![Vec::new(); self.geometry.lanes.len()];
        for c in &chart.commits {
            if let Some(&j) = self.geometry.branch_index.get(c.branch.as_str()) {
                branch_sequences[j].push(c.sequence);
            }
        }
        let mut path_arrows = String::new();
        let vertical = self.direction != Direction::LeftRight;
        let axes = |p: Point| if vertical { (p.y, p.x) } else { (p.x, p.y) };
        let point = |time: f64, lane: f64| {
            if vertical {
                Point { x: lane, y: time }
            } else {
                Point { x: time, y: lane }
            }
        };
        for (i, commit) in chart.commits.iter().enumerate() {
            let branch = self
                .geometry
                .branch_index
                .get(commit.branch.as_str())
                .copied()
                .unwrap_or(0);
            let b = self.geometry.points[i];
            for (j, parent) in commit.parents.iter().enumerate() {
                let Some(&parent_index) = self.geometry.commit_index.get(parent.as_str()) else {
                    continue;
                };
                let source = &chart.commits[parent_index];
                let source_branch = self
                    .geometry
                    .branch_index
                    .get(source.branch.as_str())
                    .copied()
                    .unwrap_or(0);
                let a = self.geometry.points[parent_index];
                let (at, al) = axes(a);
                let (bt, bl) = axes(b);
                let merge = commit.kind == CommitType::Merge && j != 0;
                let mut color_branch = if merge { source_branch } else { branch };
                let lane_branch = if al < bl { branch } else { source_branch };
                let reroute = al != bl
                    && branch_sequences.get(lane_branch).is_some_and(|seqs| {
                        let overlap = seqs.partition_point(|&s| s <= source.sequence);
                        seqs.get(overlap).is_some_and(|&s| s < commit.sequence)
                    });
                let mut vertices = vec![a];
                if reroute {
                    // Keep a separate lane between crowded branches.
                    let mid = free_lane(al, bl, &mut used_lanes);
                    if al > bl {
                        color_branch = source_branch;
                    }
                    vertices.extend([point(at, mid), point(bt, mid)]);
                } else if al != bl {
                    vertices.push(if merge { point(bt, al) } else { point(at, bl) });
                }
                vertices.push(b);
                for &p in &vertices {
                    self.bounds.point(p);
                }
                let path = rounded(&vertices, if reroute { 10.0 } else { 20.0 });
                let color = self.theme.index(color_branch);
                let width = if self.theme.redux {
                    self.theme.stroke
                } else {
                    8.0
                };
                let _ = write!(
                    path_arrows,
                    r#"<path class="arrow arrow{color}" d="{path}" fill="none" stroke="{}" stroke-width="{}" stroke-linecap="round" data-from="{}" data-to="{}"/>"#,
                    self.theme.commit(color),
                    num(width),
                    esc(parent),
                    esc(&commit.id)
                );
            }
        }
        self.svg.push_str(r#"<g class="commit-arrows">"#);
        self.svg.push_str(&path_arrows);
        self.svg.push_str("</g>");
    }

    fn bullet(&mut self, commit: &Commit, p: Point) {
        let index = self.theme.index(
            self.geometry
                .branch_index
                .get(commit.branch.as_str())
                .copied()
                .unwrap_or(0),
        );
        let fill = self.theme.commit(index);
        let radius = if self.theme.redux { 7.0 } else { 10.0 };
        self.bounds
            .rect(Rect::around(p, radius * 2.0, radius * 2.0));
        let id = esc(&commit.id);
        let kind = commit.marker_override.unwrap_or(commit.kind);
        let _ = write!(
            self.svg,
            r#"<g class="commit-node" data-commit-id="{id}" data-branch="{}">"#,
            esc(&commit.branch)
        );
        if !commit.message.is_empty() {
            let _ = write!(self.svg, "<title>{}</title>", esc(&commit.message));
        }
        match kind {
            CommitType::Highlight => {
                let (r1, r2) = (radius, if self.theme.redux { 4.0 } else { 6.0 });
                for (r, class, fill) in [
                    (r1, "outer", self.theme.highlight(index)),
                    (r2, "inner", self.theme.marker_inner),
                ] {
                    let _ = write!(
                        self.svg,
                        r#"<rect class="commit {id} commit-highlight-{class} commit{index}" x="{}" y="{}" width="{}" height="{}" stroke="{fill}" fill="{fill}"/>"#,
                        num(p.x - r),
                        num(p.y - r),
                        num(2.0 * r),
                        num(2.0 * r)
                    );
                }
            }
            CommitType::CherryPick => {
                let ink = if self.theme.dark { "#000" } else { "#fff" };
                let color = self.theme.text;
                circle(
                    &mut self.svg,
                    p,
                    radius,
                    &format!("commit {id} commit-cherry-pick"),
                    color,
                );
                for x in [p.x - 3.0, p.x + 3.0] {
                    circle(
                        &mut self.svg,
                        Point { x, y: p.y + 2.0 },
                        if self.theme.redux { 2.5 } else { 2.75 },
                        "commit-cherry-pick",
                        ink,
                    );
                    let _ = write!(
                        self.svg,
                        r#"<line class="commit-cherry-pick" x1="{}" y1="{}" x2="{}" y2="{}" stroke="{ink}"/>"#,
                        num(x),
                        num(p.y + 1.0),
                        num(p.x),
                        num(p.y - 5.0)
                    );
                }
            }
            CommitType::Normal | CommitType::Merge | CommitType::Reverse => {
                circle(
                    &mut self.svg,
                    p,
                    radius,
                    &format!("commit {id} commit{index}"),
                    fill,
                );
                if kind == CommitType::Merge {
                    circle(
                        &mut self.svg,
                        p,
                        if self.theme.redux { 5.0 } else { 6.0 },
                        &format!("commit {id} commit{index} commit-merge"),
                        self.theme.marker_inner,
                    );
                } else if kind == CommitType::Reverse {
                    let t = if self.theme.redux { 4.0 } else { 5.0 };
                    let _ = write!(
                        self.svg,
                        r#"<path class="commit {id} commit{index} commit-reverse" d="M{},{}L{},{}M{},{}L{},{}" stroke="{}" stroke-width="{}" fill="none"/>"#,
                        num(p.x - t),
                        num(p.y - t),
                        num(p.x + t),
                        num(p.y + t),
                        num(p.x - t),
                        num(p.y + t),
                        num(p.x + t),
                        num(p.y - t),
                        self.theme.marker_inner,
                        num(if self.theme.redux || self.theme.neo {
                            self.theme.stroke
                        } else {
                            3.0
                        })
                    );
                }
            }
        }
        self.svg.push_str("</g>");
    }

    fn commit_label(&mut self, c: &Commit, p: Point) {
        let size = self.theme.commit_label_size;
        let (width, height) = measure(&c.id, size);
        let vertical = self.direction != Direction::LeftRight;
        let (r, tx, ty) = if vertical {
            (
                Rect {
                    x: p.x - width - 21.0,
                    y: p.y - 12.0,
                    w: width + 4.0,
                    h: height + 4.0,
                },
                p.x - width - 16.0,
                p.y + height - 12.0,
            )
        } else {
            (
                Rect {
                    x: p.x - width / 2.0 - 2.0,
                    y: p.y + 13.5,
                    w: width + 4.0,
                    h: height + 4.0,
                },
                p.x - width / 2.0,
                p.y + 25.0,
            )
        };
        let transform = if self.rotate {
            let center = if vertical {
                p
            } else {
                Point {
                    x: p.x - 10.0,
                    y: p.y,
                }
            };
            let shift = if vertical {
                Point::default()
            } else {
                Point {
                    x: -7.5 - ((width + 10.0) / 25.0) * 9.5,
                    y: 10.0 + (width / 25.0) * 8.5,
                }
            };
            self.bounds.transformed(r, center, -45.0, shift);
            format!(
                "transform=\"translate({}, {}) rotate(-45, {}, {})\"",
                num(shift.x),
                num(shift.y),
                num(center.x),
                num(center.y)
            )
        } else {
            self.bounds.rect(r);
            String::new()
        };
        let opacity = if self.theme.redux || self.theme.neo {
            1.0
        } else {
            0.5
        };
        let _ = write!(
            self.svg,
            r#"<g {transform}><rect class="commit-label-bkg" x="{}" y="{}" width="{}" height="{}" fill="{}" opacity="{}"/><text class="commit-label" x="{}" y="{}" font-size="{}" fill="{}"{}>{}</text></g>"#,
            num(r.x),
            num(r.y),
            num(r.w),
            num(r.h),
            self.theme.commit_label_bg,
            num(opacity),
            num(tx),
            num(ty),
            num(size),
            self.theme.commit_label_color,
            if self.theme.redux {
                r#" font-weight="600""#
            } else {
                ""
            },
            esc(&c.id)
        );
    }

    fn tags(&mut self, c: &Commit, p: Point) {
        let size = self.theme.tag_size;
        let w = c
            .tags
            .iter()
            .map(|t| measure(t, size).0)
            .fold(0.0, f64::max);
        let h = c
            .tags
            .iter()
            .map(|t| measure(t, size).1)
            .fold(0.0, f64::max)
            / 2.0;
        for (i, tag) in c.tags.iter().rev().enumerate() {
            let offset = i as f64 * 20.0;
            let width = measure(tag, size).0;
            let vertical = self.direction != Direction::LeftRight;
            let (pts, hole, label, transform, text_transform) = if vertical {
                let pos = if self.direction == Direction::BottomTop && self.parallel {
                    p.y
                } else {
                    p.y - 10.0
                };
                let y = pos + offset;
                let anchor = Point { x: p.x, y: pos };
                self.bounds.transformed(
                    Rect {
                        x: p.x,
                        y: y - h - 2.0,
                        w: 14.0 + w,
                        h: h * 2.0 + 4.0,
                    },
                    anchor,
                    45.0,
                    Point { x: 12.0, y: 12.0 },
                );
                let poly = [
                    (p.x, y + 2.0),
                    (p.x, y - 2.0),
                    (p.x + 10.0, y - h - 2.0),
                    (p.x + 14.0 + w, y - h - 2.0),
                    (p.x + 14.0 + w, y + h + 2.0),
                    (p.x + 10.0, y + h + 2.0),
                ];
                (
                    poly,
                    Point { x: p.x + 2.0, y },
                    Point {
                        x: p.x + 5.0,
                        y: y + 3.0,
                    },
                    format!(
                        r#" transform="translate(12, 12) rotate(45, {}, {})""#,
                        num(p.x),
                        num(pos)
                    ),
                    format!(
                        r#" transform="translate(14, 14) rotate(45, {}, {})""#,
                        num(p.x),
                        num(pos)
                    ),
                )
            } else {
                let y = p.y - 19.2 - offset;
                let left = p.x - 10.0 - w / 2.0 - 2.0;
                let body = p.x - w / 2.0 - 4.0;
                let right = p.x + w / 2.0 + 4.0;
                self.bounds.rect(Rect {
                    x: left,
                    y: y - h - 2.0,
                    w: right - left,
                    h: h * 2.0 + 4.0,
                });
                let poly = [
                    (left, y + 2.0),
                    (left, y - 2.0),
                    (body, y - h - 2.0),
                    (right, y - h - 2.0),
                    (right, y + h + 2.0),
                    (body, y + h + 2.0),
                ];
                (
                    poly,
                    Point { x: left + 4.0, y },
                    Point {
                        x: p.x - width / 2.0,
                        y: p.y - 16.0 - offset,
                    },
                    String::new(),
                    String::new(),
                )
            };
            self.svg
                .push_str(r#"<polygon class="tag-label-bkg" points=""#);
            for (x, y) in pts {
                let _ = write!(self.svg, "{},{} ", num(x), num(y));
            }
            let _ = write!(
                self.svg,
                r#"" fill="{}" stroke="{}"{transform}/><circle class="tag-hole" cx="{}" cy="{}" r="1.5" fill="{}"{transform}/><text class="tag-label" x="{}" y="{}" font-size="{}" fill="{}"{text_transform}>{}</text>"#,
                self.theme.tag_bg,
                self.theme.tag_border,
                num(hole.x),
                num(hole.y),
                self.theme.text,
                num(label.x),
                num(label.y),
                num(size),
                self.theme.tag_text,
                esc(tag)
            );
        }
    }
}

/// Renders a GitGraph diagram to SVG.
pub fn render(chart: &GitGraph, options: &RenderOptions) -> String {
    let settings = |key| chart.config.lookup("gitGraph", key);
    let enabled = |key, default| settings(key).and_then(Value::as_bool).unwrap_or(default);
    let theme = Theme::new(&chart.config);
    let rotate = enabled("rotateCommitLabel", true);
    let parallel = enabled("parallelCommits", false);
    let show_commit_label = enabled("showCommitLabel", true);
    let padding = number(settings("diagramPadding"), 8.0);
    let theme_look = chart.config.look.as_deref() == Some("neo");
    let geo = Geometry::new(chart, &theme, rotate, parallel);
    let mut d = Draw {
        svg: String::new(),
        bounds: Bounds::default(),
        theme: &theme,
        geometry: geo,
        direction: chart.direction,
        rotate,
        parallel,
    };
    let id = esc(&options.id_prefix);
    let marker_prefix: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_-.:".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    if let Some((start, stop)) = theme.gradient {
        let _ = write!(
            d.svg,
            r#"<defs><linearGradient id="{marker_prefix}-gradient"><stop offset="0%" stop-color="{start}"/><stop offset="100%" stop-color="{stop}"/></linearGradient></defs>"#
        );
    }
    if theme_look && theme.redux {
        let _ = write!(
            d.svg,
            r#"<defs><filter id="{marker_prefix}-drop-shadow" width="130%" height="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06"/></filter></defs>"#
        );
    }
    let spines = if enabled("showBranches", true) {
        d.branch_lines(&marker_prefix, theme_look)
    } else {
        Vec::new()
    };
    d.arrows(chart, spines);
    d.svg.push_str(r#"<g class="commit-bullets">"#);
    let order: Vec<_> = if chart.direction == Direction::BottomTop {
        (0..chart.commits.len()).rev().collect()
    } else {
        (0..chart.commits.len()).collect()
    };
    for &i in &order {
        d.bullet(&chart.commits[i], d.geometry.points[i]);
    }
    d.svg.push_str(r#"</g><g class="commit-labels">"#);
    for &i in &order {
        let c = &chart.commits[i];
        let p = d.geometry.points[i];
        if show_commit_label
            && c.kind != CommitType::CherryPick
            && (c.kind != CommitType::Merge || c.explicit_id)
        {
            d.commit_label(c, p);
        }
        d.tags(c, p);
    }
    d.svg.push_str("</g>");
    if let Some(title) = chart.title.as_deref().filter(|s| !s.is_empty()) {
        let base = d.bounds.finish(0.0);
        let (width, height) = measure(title, 18.0);
        let x = base.center().x;
        let y = -number(settings("titleTopMargin"), 25.0);
        d.bounds.rect(Rect {
            x: x - width / 2.0,
            y: y - height,
            w: width,
            h: height,
        });
        let _ = write!(
            d.svg,
            r#"<text class="gitTitleText" x="{}" y="{}" text-anchor="middle" font-size="18" fill="{}">{}</text>"#,
            num(x),
            num(y),
            theme.text,
            esc(title)
        );
    }
    let view = d.bounds.finish(padding);
    let mut output = String::new();
    let _ = write!(
        output,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}" font-family="{}" font-size="{}" fill="{}" role="graphics-document document" aria-roledescription="gitGraph""#,
        num(view.x),
        num(view.y),
        num(view.w),
        num(view.h),
        esc(theme.font),
        num(theme.font_size),
        theme.text
    );
    if enabled("useMaxWidth", true) {
        let _ = write!(
            output,
            r#" width="100%" style="max-width: {}px;""#,
            num(view.w)
        );
    } else {
        let _ = write!(
            output,
            r#" width="{}" height="{}""#,
            num(view.w),
            num(view.h)
        );
    }
    let title = chart.acc_title.as_deref().filter(|t| !t.is_empty());
    let desc = chart.acc_descr.as_deref().filter(|t| !t.is_empty());
    if title.is_some() {
        let _ = write!(output, r#" aria-labelledby="chart-title-{id}""#);
    }
    if desc.is_some() {
        let _ = write!(output, r#" aria-describedby="chart-desc-{id}""#);
    }
    output.push('>');
    if let Some(title) = title {
        let _ = write!(
            output,
            r#"<title id="chart-title-{id}">{}</title>"#,
            esc(title)
        );
    }
    if let Some(desc) = desc {
        let _ = write!(output, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(desc));
    }
    output.push_str(&d.svg);
    output.push_str("</svg>");
    output
}

fn circle(svg: &mut String, p: Point, r: f64, class: &str, fill: &str) {
    let _ = write!(
        svg,
        r#"<circle class="{class}" cx="{}" cy="{}" r="{}" fill="{fill}"/>"#,
        num(p.x),
        num(p.y),
        num(r)
    );
}

fn free_lane(a: f64, b: f64, used: &mut Vec<f64>) -> f64 {
    let lo = a.min(b);
    let hi = a.max(b);
    for step in 0..=5 {
        let p = lo + (hi - lo) * (0.5 - step as f64 * 0.1);
        if used.iter().all(|&lane| (lane - p).abs() >= 10.0) {
            used.push(p);
            return p;
        }
    }
    (lo + hi) / 2.0
}

fn rounded(points: &[Point], radius: f64) -> String {
    let mut path = String::new();
    if let Some(p) = points.first() {
        let _ = write!(path, "M {} {}", num(p.x), num(p.y));
    }
    for w in points.windows(3) {
        let [a, b, c] = [w[0], w[1], w[2]];
        let ix = b.x - a.x;
        let iy = b.y - a.y;
        let ox = c.x - b.x;
        let oy = c.y - b.y;
        let h1 = ix.hypot(iy);
        let h2 = ox.hypot(oy);
        let r = radius.min(h1 / 2.0).min(h2 / 2.0);
        if r > 0.0 {
            let sweep = u8::from(ix * oy - iy * ox > 0.0);
            let _ = write!(
                path,
                " L {} {} A {} {} 0 0 {sweep} {} {}",
                num(b.x - ix * r / h1),
                num(b.y - iy * r / h1),
                num(r),
                num(r),
                num(b.x + ox * r / h2),
                num(b.y + oy * r / h2)
            );
        } else {
            let _ = write!(path, " L {} {}", num(b.x), num(b.y));
        }
    }
    if let Some(p) = points.last() {
        let _ = write!(path, " L {} {}", num(p.x), num(p.y));
    }
    path
}
