//! Ports `packages/core/src/layout/hops/writer.ts` (Mermaid 13.0.0, D537): the edge-path step
//! for line hops. The writer notes each edge line's path data (drawn with
//! `outline(Edge, Path, …)` or `plain_edge`) and the coordinate frame it is in, and `finish`
//! puts the hopped path data in the finished markup, in place of the lines that give way.

use super::{hop_paths, parse_path, HopStyle};
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::writer::{get_attr, has_attr, Attr};

/// One edge line: its path data as written, its frame, and whether its `<g>` carries step
/// marks.
#[derive(Debug, Clone)]
struct Line {
    d: String,
    frame: u32,
    has_step: bool,
}

/// The hop writer's notes (`hopWriter`'s closure state).
#[derive(Debug)]
pub(crate) struct HopNotes {
    style: HopStyle,
    lines: Vec<Line>,
    frames: Vec<u32>,
    next: u32,
    current: Option<usize>,
    edge_depth: usize,
}

impl HopNotes {
    pub(crate) fn new(style: HopStyle) -> HopNotes {
        HopNotes {
            style,
            lines: Vec::new(),
            frames: vec![0],
            next: 0,
            current: None,
            edge_depth: 0,
        }
    }

    fn top(&self) -> u32 {
        self.frames.last().copied().unwrap_or(0)
    }

    /// `note`: an edge line, when its attributes carry path data.
    pub(crate) fn note(&mut self, attrs: &[(&str, Attr<'_>)]) {
        let Some(d) = get_attr(attrs, "d").and_then(|a| a.as_str()) else {
            return;
        };
        let frame = if has_attr(attrs, "transform") {
            self.next += 1;
            self.next
        } else {
            self.top()
        };
        self.lines.push(Line {
            d: d.to_string(),
            frame,
            has_step: false,
        });
        self.current = Some(self.lines.len() - 1);
        self.edge_depth = self.frames.len();
    }

    /// `markStep`.
    pub(crate) fn mark_step(&mut self, tag: &str, attrs: &[(&str, Attr<'_>)]) {
        if let Some(k) = self.current {
            if tag == "path"
                && get_attr(attrs, "class").and_then(|a| a.as_str()) == Some("edge-step-highlight")
            {
                self.lines[k].has_step = true;
            }
        }
    }

    pub(crate) fn open(&mut self, attrs: &[(&str, Attr<'_>)]) {
        let frame = if has_attr(attrs, "transform") {
            self.next += 1;
            self.next
        } else {
            self.top()
        };
        self.frames.push(frame);
    }

    pub(crate) fn close(&mut self) {
        self.frames.pop();
        if self.frames.len() < self.edge_depth {
            self.current = None;
        }
    }

    /// `done`: `svg` with the hopped lines' new path data.
    pub(crate) fn done(&self, svg: String) -> String {
        if self.lines.len() < 2 {
            return svg;
        }
        let hopped = self.compute();
        if hopped.iter().all(Option::is_none) {
            return svg;
        }
        self.apply(&svg, &hopped)
    }

    /// `computeHops`: hopped path data by line, grouped by frame.
    fn compute(&self) -> Vec<Option<String>> {
        let mut out: Vec<Option<String>> = vec![None; self.lines.len()];
        let mut frames: Vec<(u32, Vec<usize>)> = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            match frames.iter_mut().find(|(f, _)| *f == l.frame) {
                Some((_, list)) => list.push(i),
                None => frames.push((l.frame, vec![i])),
            }
        }
        for (_, list) in &frames {
            let paths: Vec<&str> = list.iter().map(|&i| self.lines[i].d.as_str()).collect();
            for (k, d) in hop_paths(&paths, self.style).into_iter().enumerate() {
                if d.is_some() {
                    out[list[k]] = d;
                }
            }
        }
        out
    }

    /// `applyHops`: the lines are in the markup in drawing order, each looked for after the one
    /// before.
    fn apply(&self, svg: &str, hopped: &[Option<String>]) -> String {
        let mut out = String::with_capacity(svg.len() + 64);
        let mut at = 0;
        for (line, d) in self.lines.iter().zip(hopped) {
            let written = format!(" d=\"{}\"", line.d);
            let Some(i) = svg[at..].find(&written).map(|i| i + at) else {
                continue;
            };
            let after = i + written.len();
            out.push_str(&svg[at..i]);
            match d {
                None => out.push_str(&written),
                Some(d) => {
                    out.push_str(" d=\"");
                    out.push_str(d);
                    out.push('"');
                }
            }
            if line.has_step {
                let (tail, next) = rewrite_step_edge(svg, after, &line.d, d.as_deref());
                out.push_str(&tail);
                at = next;
            } else {
                at = after;
            }
        }
        out.push_str(&svg[at..]);
        out
    }
}

/// `toOriginPath`: shifts `d` so its initial point is at `(0, 0)`.
fn to_origin_path(d: &str) -> String {
    let Some(commands) = parse_path(d) else {
        return d.to_string();
    };
    let x0 = commands[0].args[0];
    let y0 = commands[0].args[1];
    let mut p = PathBuilder::new();
    for c in &commands {
        let n = &c.args;
        match c.op {
            b'M' => p.move_to(n[0] - x0, n[1] - y0),
            b'L' => p.line_to(n[0] - x0, n[1] - y0),
            b'C' => p.curve_to(
                n[0] - x0,
                n[1] - y0,
                n[2] - x0,
                n[3] - y0,
                n[4] - x0,
                n[5] - y0,
            ),
            b'Q' => p.quad_to(n[0] - x0, n[1] - y0, n[2] - x0, n[3] - y0),
            b'A' => p.arc_to(
                n[0],
                n[1],
                n[2],
                n[3] != 0.0,
                n[4] != 0.0,
                n[5] - x0,
                n[6] - y0,
            ),
            _ => p.close(),
        };
    }
    p.done()
}

/// `syncStepMarks`: rewrites the step highlight `d` and `<animateMotion path>` inside one
/// hopped edge's `<g>`.
fn sync_step_marks(chunk: &str, old_d: &str, new_d: &str) -> String {
    let updated = chunk.replacen(&format!(" d=\"{old_d}\""), &format!(" d=\"{new_d}\""), 1);
    const OPEN: &str = "<animateMotion path=\"";
    let Some(i) = updated.find(OPEN) else {
        return updated;
    };
    let from = i + OPEN.len();
    let Some(end) = updated[from..].find('"').map(|e| e + from) else {
        return updated;
    };
    format!(
        "{}{}{}",
        &updated[..from],
        to_origin_path(new_d),
        &updated[end..]
    )
}

/// `rewriteStepEdge`: a step edge's `<g>` tail after its main `d`, and where it ends.
fn rewrite_step_edge(svg: &str, after: usize, old_d: &str, new_d: Option<&str>) -> (String, usize) {
    let Some(group_end) = svg[after..].find("</g>").map(|e| e + after) else {
        return (String::new(), after);
    };
    let chunk = &svg[after..group_end];
    let tail = match new_d {
        None => chunk.to_string(),
        Some(n) => sync_step_marks(chunk, old_d, n),
    };
    (tail, group_end)
}
