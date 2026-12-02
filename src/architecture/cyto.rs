//! The parts of cytoscape.js 3.x that Mermaid's architecture layout depends
//! on: compound node bounds, bounding boxes with labels, and the geometry of
//! `straight` and `segments` edges with manual endpoints. The arithmetic
//! follows cytoscape's sources so that coordinates match bit for bit.

/// A cytoscape bounding box.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bb {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

impl Bb {
    pub(super) fn empty() -> Self {
        Self {
            x1: f64::INFINITY,
            y1: f64::INFINITY,
            x2: f64::NEG_INFINITY,
            y2: f64::NEG_INFINITY,
        }
    }

    /// `updateBounds`: zero-area boxes are skipped.
    fn update(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        if x2 - x1 == 0.0 || y2 - y1 == 0.0 {
            return;
        }
        if x1 < self.x1 {
            self.x1 = x1;
        }
        if x2 > self.x2 {
            self.x2 = x2;
        }
        if y1 < self.y1 {
            self.y1 = y1;
        }
        if y2 > self.y2 {
            self.y2 = y2;
        }
    }

    fn update_from(&mut self, b: &Bb) {
        self.update(b.x1, b.y1, b.x2, b.y2);
    }

    fn expand(&mut self, by: f64) {
        self.x1 -= by;
        self.x2 += by;
        self.y1 -= by;
        self.y2 += by;
    }

    pub(super) fn w(&self) -> f64 {
        self.x2 - self.x1
    }

    pub(super) fn h(&self) -> f64 {
        self.y2 - self.y1
    }

    /// `noninf` on every side.
    fn finite(mut self) -> Self {
        for v in [&mut self.x1, &mut self.y1, &mut self.x2, &mut self.y2] {
            if v.is_infinite() {
                *v = 0.0;
            }
        }
        self
    }
}

/// One coordinate of `source-endpoint`/`target-endpoint`: its numeric
/// value and whether it is a percentage.
#[derive(Clone, Copy, Debug)]
pub(super) struct EndCoord {
    pub value: f64,
    pub percent: bool,
}

pub(super) struct Node {
    pub parent: Option<usize>,
    /// Style `width`/`height` of a childless node.
    pub width: f64,
    pub height: f64,
    pub padding: f64,
    /// Label width (`Math.ceil` of the canvas width) and height.
    pub label: Option<(f64, f64)>,
    pub x: f64,
    pub y: f64,
}

pub(super) struct Edge {
    pub source: usize,
    pub target: usize,
    pub source_endpoint: [EndCoord; 2],
    pub target_endpoint: [EndCoord; 2],
    pub segments: bool,
    pub segment_weight: f64,
    pub segment_distance: f64,
    pub label: Option<(f64, f64)>,
}

/// The rendered geometry of an edge (`rscratch`).
#[derive(Clone, Debug, Default)]
pub(super) struct EdgeGeometry {
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub mid: (f64, f64),
    pub segpts: Vec<(f64, f64)>,
}

#[derive(Clone, Copy)]
struct Compound {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(super) struct Cy {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    children: Vec<Vec<usize>>,
    compounds: Vec<Option<Compound>>,
}

const EDGE_HALF_WIDTH: f64 = 1.5;
const LABEL_MARGIN: f64 = 2.0;

impl Cy {
    pub(super) fn new(nodes: Vec<Node>, edges: Vec<Edge>) -> Self {
        let mut children = vec![Vec::new(); nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                children[p].push(i);
            }
        }
        let compounds = vec![None; nodes.len()];
        let mut cy = Self {
            nodes,
            edges,
            children,
            compounds,
        };
        cy.update_compounds();
        cy
    }

    pub(super) fn is_parent(&self, n: usize) -> bool {
        !self.children[n].is_empty()
    }

    /// Recomputes the bounds of every compound node (`updateCompoundBounds`).
    pub(super) fn update_compounds(&mut self) {
        for n in 0..self.nodes.len() {
            self.compounds[n] = None;
        }
        for n in 0..self.nodes.len() {
            self.compound(n);
        }
    }

    fn compound(&mut self, n: usize) -> Option<Compound> {
        if !self.is_parent(n) {
            return None;
        }
        if let Some(c) = self.compounds[n] {
            return Some(c);
        }
        let mut bb = Bb::empty();
        for i in 0..self.children[n].len() {
            let child = self.children[n][i];
            self.compound(child);
            // cachedBoundingBoxImpl with { includeLabels, includeOverlays: false }:
            // the body bounds (expanded by 1) and the unexpanded label bounds.
            let mut body = self.body(child);
            body.expand(1.0);
            bb.update_from(&body);
            if let Some(label) = self.label_bounds(child) {
                bb.update_from(&label);
            }
        }
        let bb = bb.finite();
        let c = Compound {
            x: (bb.x1 + bb.x2) / 2.0,
            y: (bb.y1 + bb.y2) / 2.0,
            width: bb.w(),
            height: bb.h(),
        };
        self.compounds[n] = Some(c);
        Some(c)
    }

    pub(super) fn position(&self, n: usize) -> (f64, f64) {
        match self.compounds[n] {
            Some(c) => (c.x, c.y),
            None => (self.nodes[n].x, self.nodes[n].y),
        }
    }

    pub(super) fn outer(&self, n: usize) -> (f64, f64) {
        let node = &self.nodes[n];
        // Cytoscape's default stylesheet gives parents (`$node > node`) a
        // 1px centered border, which counts in full in the outer size.
        let (w, h, border) = match self.compounds[n] {
            Some(c) => (c.width, c.height, 1.0),
            None => (node.width, node.height, 0.0),
        };
        let padding = 2.0 * node.padding;
        (w + border + padding, h + border + padding)
    }

    /// The node body.
    fn body(&self, n: usize) -> Bb {
        let (x, y) = self.position(n);
        let (w, h) = self.outer(n);
        let (half_w, half_h) = (w / 2.0, h / 2.0);
        let mut bb = Bb::empty();
        bb.update(x - half_w, y - half_h, x + half_w, y + half_h);
        bb
    }

    /// Bounds of a node label: bottom-center, widened by the margin of error.
    fn label_bounds(&self, n: usize) -> Option<Bb> {
        let (lw, lh) = self.nodes[n].label?;
        let (x, y) = self.position(n);
        let label_x = x;
        let label_y = y + self.nodes[n].height / 2.0 + self.nodes[n].padding;
        let mut bb = Bb::empty();
        bb.update(
            label_x - lw / 2.0 + -LABEL_MARGIN,
            label_y + -LABEL_MARGIN,
            label_x + lw / 2.0 + LABEL_MARGIN,
            label_y + lh + LABEL_MARGIN,
        );
        Some(bb)
    }

    /// `node.boundingBox()` with the default options.
    pub(super) fn node_bb(&self, n: usize) -> Bb {
        let mut bb = self.body(n);
        if let Some(label) = self.label_bounds(n) {
            bb.update_from(&label);
        }
        let mut bb = bb.finite();
        if bb.w() > 0.0 && bb.h() > 0.0 {
            bb.expand(1.0);
        }
        bb
    }

    fn manual_endpoint(&self, n: usize, coords: &[EndCoord; 2]) -> (f64, f64) {
        let (x, y) = self.position(n);
        let (w, h) = self.outer(n);
        let mut p = [coords[0].value, coords[1].value];
        if coords[0].percent {
            p[0] *= w;
        }
        if coords[1].percent {
            p[1] *= h;
        }
        p[0] += x;
        p[1] += y;
        (p[0], p[1])
    }

    /// The edge's `rscratch` after `findEdgeControlPoints`.
    pub(super) fn edge_geometry(&self, e: usize) -> EdgeGeometry {
        let edge = &self.edges[e];
        let src = self.manual_endpoint(edge.source, &edge.source_endpoint);
        let tgt = self.manual_endpoint(edge.target, &edge.target_endpoint);
        let mut segpts = Vec::new();
        if edge.segments {
            let (x1, y1) = src;
            let (x2, y2) = tgt;
            let dy = y2 - y1;
            let dx = x2 - x1;
            let l = (dx * dx + dy * dy).sqrt();
            let inverse = (-dy / l, dx / l);
            let w = edge.segment_weight;
            let d = edge.segment_distance;
            let (w1, w2) = (1.0 - w, w);
            let mid = (x1 * w1 + x2 * w2, y1 * w1 + y2 * w2);
            segpts.push((mid.0 + inverse.0 * d, mid.1 + inverse.1 * d));
        }
        let (p1, p2) = if edge.segments {
            (segpts[segpts.len() - 1], segpts[0])
        } else {
            let (sp, tp) = (self.position(edge.source), self.position(edge.target));
            (
                (
                    sp.0 + edge.source_endpoint[0].value,
                    sp.1 + edge.source_endpoint[1].value,
                ),
                (
                    tp.0 + edge.target_endpoint[0].value,
                    tp.1 + edge.target_endpoint[1].value,
                ),
            )
        };
        let end = shorten(tgt, p1);
        let start = shorten(src, p2);
        let mid = if edge.segments {
            segpts[0]
        } else {
            (
                (start.0 + end.0 + start.0 + end.0) / 4.0,
                (start.1 + end.1 + start.1 + end.1) / 4.0,
            )
        };
        EdgeGeometry {
            start,
            end,
            mid,
            segpts,
        }
    }

    /// `edge.boundingBox()` with the default options.
    pub(super) fn edge_bb(&self, e: usize) -> Bb {
        let g = self.edge_geometry(e);
        let mut bb = Bb::empty();
        let min3 = |a: f64, b: f64, c: f64| js_min(js_min(a, b), c);
        let max3 = |a: f64, b: f64, c: f64| js_max(js_max(a, b), c);
        bb.update(
            min3(g.start.0, g.mid.0, g.end.0) - EDGE_HALF_WIDTH,
            min3(g.start.1, g.mid.1, g.end.1) - EDGE_HALF_WIDTH,
            max3(g.start.0, g.mid.0, g.end.0) + EDGE_HALF_WIDTH,
            max3(g.start.1, g.mid.1, g.end.1) + EDGE_HALF_WIDTH,
        );
        if self.edges[e].segments {
            let pts = std::iter::once(g.start)
                .chain(g.segpts.iter().copied())
                .chain(std::iter::once(g.end));
            for (x, y) in pts {
                bb.update(
                    x - EDGE_HALF_WIDTH,
                    y - EDGE_HALF_WIDTH,
                    x + EDGE_HALF_WIDTH,
                    y + EDGE_HALF_WIDTH,
                );
            }
        }
        if let Some((lw, lh)) = self.edges[e].label {
            let (lx, ly) = g.mid;
            bb.update(
                lx - lw / 2.0 + -LABEL_MARGIN,
                ly - lh / 2.0 + -LABEL_MARGIN,
                lx + lw / 2.0 + LABEL_MARGIN,
                ly + lh / 2.0 + LABEL_MARGIN,
            );
        }
        let mut bb = bb.finite();
        if bb.w() > 0.0 && bb.h() > 0.0 {
            bb.expand(1.0);
        }
        bb
    }

    /// `cy.elements().boundingBox()`.
    pub(super) fn bounding_box(&self) -> Bb {
        let mut bb = Bb::empty();
        for n in 0..self.nodes.len() {
            bb.update_from(&self.node_bb(n));
        }
        for e in 0..self.edges.len() {
            bb.update_from(&self.edge_bb(e));
        }
        bb.finite()
    }
}

/// `Math.min` of two numbers, NaN-propagating.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `shortenIntersection` by zero: the point moved from `offset` back to
/// `point`, with the rounding that brings.
fn shorten(point: (f64, f64), offset: (f64, f64)) -> (f64, f64) {
    let disp = (point.0 - offset.0, point.1 - offset.1);
    let length = (disp.0 * disp.0 + disp.1 * disp.1).sqrt();
    let mut ratio = (length - 0.0) / length;
    if ratio < 0.0 {
        ratio = 0.00001;
    }
    (offset.0 + ratio * disp.0, offset.1 + ratio * disp.1)
}
