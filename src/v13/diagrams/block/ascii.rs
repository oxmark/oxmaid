//! The block diagram's text output, `src/ascii/{grid,draw,route}.ts`: the blocks on a grid of
//! their own in cells, the edges routed around them on a [`Board`].

mod grid;
mod route;

use std::collections::{HashMap, HashSet};

use self::grid::{text_grid, text_label, BlockText, TextBox};
use self::route::{Board, EndSpec, Route, Router, Use};
use super::{BlockModel, BlockType};
use crate::v13::core::ascii::{
    cell_width, draw_box, draw_text, BoxOptions, Canvas, Cell, CellRect, Dir4, GlyphSet, DOWN,
    LEFT, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::shared::ascii::{box_form, cut, draw_line_cells, finish, tee};
use crate::Result;

/// `BLOCK_TEXT_METRICS.labelCap`: the widest label.
const LABEL_CAP: i64 = 40;
/// `titleFrame`: what a frame's title takes besides its text.
const TITLE_FRAME: i64 = 6;
/// `labelReach`: how far from its edge a label may go.
const LABEL_REACH: i64 = 10;

/// `LOOP_SIDES`: the sides a self loop leaves and reaches, tried in order.
const LOOP_SIDES: [(Dir4, Dir4); 10] = [
    (UP, RIGHT),
    (RIGHT, DOWN),
    (DOWN, LEFT),
    (LEFT, UP),
    (UP, DOWN),
    (RIGHT, LEFT),
    (UP, UP),
    (DOWN, DOWN),
    (LEFT, LEFT),
    (RIGHT, RIGHT),
];

/// `formOf`.
fn form_of(b: &TextBox<'_>, glyphs: &GlyphSet) -> BoxOptions {
    let shape = match b.block.ty {
        BlockType::BlockArrow => {
            let mut marks = [None; 4];
            for d in &b.block.directions {
                let sides: &[Dir4] = match d.as_str() {
                    "x" => &[RIGHT, LEFT],
                    "y" => &[UP, DOWN],
                    "right" => &[RIGHT],
                    "left" => &[LEFT],
                    "up" => &[UP],
                    "down" => &[DOWN],
                    _ => &[],
                };
                for &side in sides {
                    marks[usize::from(side)] = Some(glyphs.head[usize::from(side)]);
                }
            }
            return BoxOptions {
                marks,
                ..BoxOptions::default()
            };
        }
        BlockType::Round => "rounded",
        BlockType::Circle => "circle",
        BlockType::Stadium => "stadium",
        BlockType::Diamond => "diam",
        BlockType::Hexagon => "hex",
        BlockType::Subroutine => "fr-rect",
        BlockType::Cylinder => "cyl",
        _ => "rect",
    };
    box_form(shape, glyphs).unwrap_or_default()
}

/// `markCells`: the border cells an arrow block's heads take.
fn mark_cells(r: &CellRect, o: &BoxOptions) -> Vec<(i64, i64)> {
    let x = r.x + (r.width - 1).div_euclid(2);
    let y = r.y + (r.height - 1).div_euclid(2);
    [(x, r.y), (r.right(), y), (x, r.bottom()), (r.x, y)]
        .into_iter()
        .zip(o.marks)
        .filter_map(|(at, mark)| mark.map(|_| at))
        .collect()
}

struct Scene<'a> {
    glyphs: &'static GlyphSet,
    canvas: Canvas,
    board: Board,
    grid: BlockText<'a>,
    /// By box, the border cells no edge may use.
    marks: Vec<HashSet<usize>>,
}

impl Scene<'_> {
    fn draw_frame(&mut self, i: usize) {
        let b = &self.grid.boxes[i];
        let r = b.rect;
        draw_box(&mut self.canvas, self.glyphs, &r, &BoxOptions::default());
        let title = b.lines.first().map_or("", String::as_str);
        let width = cell_width(title);
        let x = r.x + (r.width - width).div_euclid(2);
        let shown = (width > 0).then_some((x - 1, width + 2));
        self.board.frame(&r, shown);
        if shown.is_none() {
            return;
        }
        for x in x - 1..=x + width {
            self.marks[i].insert(self.board.at(x, r.y));
        }
        self.canvas.clear(x - 1, r.y);
        draw_text(&mut self.canvas, x, r.y, title);
        self.canvas.clear(x + width, r.y);
    }

    fn draw_leaf(&mut self, i: usize) {
        let b = &self.grid.boxes[i];
        let r = b.rect;
        let form = form_of(b, self.glyphs);
        draw_box(&mut self.canvas, self.glyphs, &r, &form);
        self.board.wall(&r);
        if b.block.ty == BlockType::BlockArrow {
            for (x, y) in mark_cells(&r, &form) {
                self.marks[i].insert(self.board.at(x, y));
            }
        }
        let top = r.y + 1 + (r.height - 2 - b.lines.len() as i64).div_euclid(2);
        for (y, line) in (top..).zip(&b.lines) {
            let x = r.x + 1 + (r.width - 2 - cell_width(line)).div_euclid(2);
            draw_text(&mut self.canvas, x, y, line);
        }
    }

    /// Whether box `outer` is a frame around box `i`.
    fn holds(&self, outer: usize, i: usize) -> bool {
        std::iter::successors(self.grid.boxes[i].parent, |&p| self.grid.boxes[p].parent)
            .any(|p| p == outer)
    }
}

/// `Labels`: where an edge's label goes, over its line or beside it.
struct Labels {
    labelled: Vec<bool>,
}

/// The nearest place found: column, row and distance.
struct Best(Option<(i64, i64, f64)>);

impl Best {
    fn offer(&mut self, x: i64, y: i64, d: f64) {
        if self.0.is_none_or(|(_, _, best)| d < best) {
            self.0 = Some((x, y, d));
        }
    }
}

impl Labels {
    fn free(&self, sc: &Scene<'_>, x: i64, y: i64) -> bool {
        if !sc.board.inside(x, y) {
            return x >= 0 && y >= 0 && sc.canvas.get(x, y) == ' ';
        }
        let i = sc.board.at(x, y);
        sc.board.empty(i) && !self.labelled[i] && sc.canvas.get(x, y) == ' '
    }

    fn own(&self, sc: &Scene<'_>, c: Cell, edge: usize, used: Use) -> bool {
        sc.board.inside(c.x, c.y) && {
            let i = sc.board.at(c.x, c.y);
            sc.board.run_of(i, edge, used) && !self.labelled[i]
        }
    }

    fn fits(&self, sc: &Scene<'_>, x: i64, y: i64, width: i64, skip: Option<i64>) -> bool {
        (x - 1..=x + width).all(|j| Some(j) == skip || self.free(sc, j, y))
    }

    /// On the edge's straight runs across.
    fn across(&self, sc: &Scene<'_>, r: &Route, edge: usize, width: i64, best: &mut Best) {
        let cells = &r.cells;
        let mid = (cells.len() - 1) as f64 / 2.0;
        let mut i = 1;
        while i + 1 < cells.len() {
            let c = cells[i];
            let mut j = i;
            while j + 1 < cells.len() && cells[j].y == c.y && self.own(sc, cells[j], edge, Use::H) {
                j += 1;
            }
            let n = (j - i) as i64;
            if n >= width + 2 {
                let left = c.x.min(cells[j - 1].x);
                let d = ((i + j - 1) as f64 / 2.0 - mid).abs();
                best.offer(left + 1 + (n - width - 2) / 2, c.y, d);
            }
            i = j.max(i + 1);
        }
    }

    /// Over the edge's runs down.
    fn down(&self, sc: &Scene<'_>, r: &Route, edge: usize, width: i64, best: &mut Best) {
        let mid = (r.cells.len() - 1) as f64 / 2.0;
        for (i, &c) in r.cells.iter().enumerate().skip(1) {
            if i + 1 == r.cells.len() || !self.own(sc, c, edge, Use::V) {
                continue;
            }
            let x = c.x - (width - 1) / 2;
            if self.fits(sc, x, c.y, width, Some(c.x)) {
                best.offer(x, c.y, (i as f64 - mid).abs() + 0.5);
            }
        }
    }

    fn beside(&self, sc: &Scene<'_>, m: Cell, width: i64, best: &mut Best) {
        for y in m.y - LABEL_REACH..=m.y + LABEL_REACH {
            for x in m.x - LABEL_REACH - width..=m.x + LABEL_REACH {
                if self.fits(sc, x, y, width, None) {
                    let dx = (x as f64 + width as f64 / 2.0 - m.x as f64).abs();
                    best.offer(x, y, 1000.0 + (y - m.y).abs() as f64 + dx);
                }
            }
        }
    }

    fn place(&mut self, sc: &mut Scene<'_>, r: &Route, edge: usize, text: &str) {
        let width = cell_width(text);
        if width == 0 {
            return;
        }
        let mut best = Best(None);
        self.across(sc, r, edge, width, &mut best);
        self.down(sc, r, edge, width, &mut best);
        let m = r.cells[(r.cells.len() - 1) / 2];
        if best.0.is_none() {
            self.beside(sc, m, width, &mut best);
        }
        let (x, y) = match best.0 {
            Some((x, y, _)) => (x, y),
            None => (sc.canvas.columns().max(sc.board.width) + 1, m.y),
        };
        for j in x - 1..=x + width {
            sc.canvas.set(j, y, ' ');
            if sc.board.inside(j, y) {
                self.labelled[sc.board.at(j, y)] = true;
            }
        }
        draw_text(&mut sc.canvas, x, y, text);
    }
}

fn marker_of(kind: &str, into: Dir4, glyphs: &GlyphSet) -> Option<char> {
    match kind {
        "arrow_point" => Some(glyphs.head[usize::from(into)]),
        "arrow_circle" => Some(glyphs.circle),
        "arrow_cross" => Some(glyphs.cross),
        _ => None,
    }
}

/// `margin`: the cells around the grid, for edges to go round it.
fn margin(edges: usize) -> i64 {
    let used = edges.min((edges as f64).sqrt().ceil().max(10.0) as usize);
    2 + 2 * used as i64
}

pub(crate) fn ascii(model: &BlockModel, ctx: &RenderContext<'_>) -> Result<String> {
    let glyphs = ctx.ascii.glyphs();
    let mark = if glyphs.unicode { "…" } else { "~" };
    let mut grid = text_grid(model, ctx, mark);
    let around = margin(model.edges.len());
    let board = Board::new(grid.width + 2 * around, grid.height + 2 * around)?;
    for b in &mut grid.boxes {
        b.rect.x += around;
        b.rect.y += around;
    }
    let mut sc = Scene {
        glyphs,
        canvas: Canvas::new(),
        board,
        marks: vec![HashSet::new(); grid.boxes.len()],
        grid,
    };
    for i in 0..sc.grid.boxes.len() {
        if sc.grid.boxes[i].frame {
            sc.draw_frame(i);
        } else {
            sc.draw_leaf(i);
        }
    }

    // `routeEdges`.
    let index: HashMap<&str, usize> = sc
        .grid
        .boxes
        .iter()
        .enumerate()
        .map(|(i, b)| (b.block.id.as_str(), i))
        .collect();
    let mut router = Router::default();
    let mut routed = Vec::new();
    for (k, e) in model.edges.iter().enumerate() {
        let (Some(&s), Some(&t)) = (index.get(e.start.as_str()), index.get(e.end.as_str())) else {
            continue;
        };
        let inside = (sc.holds(s, t), sc.holds(t, s));
        let end = |i: usize, inside: bool, side: Option<Dir4>| EndSpec {
            rect: sc.grid.boxes[i].rect,
            inside,
            side,
            marks: &sc.marks[i],
        };
        let tries: Vec<(EndSpec<'_>, EndSpec<'_>)> = if s == t {
            LOOP_SIDES
                .iter()
                .map(|&(a, b)| (end(s, false, Some(a)), end(t, false, Some(b))))
                .collect()
        } else {
            vec![(end(s, inside.0, None), end(t, inside.1, None))]
        };
        let route = router.route(&mut sc.board, k, &tries)?;
        if !route.cells.is_empty() {
            routed.push((k, route));
        }
    }

    // `drawLine`.
    for (k, r) in &routed {
        let e = &model.edges[*k];
        let weight = if e.thick { 2 } else { 1 };
        let dotted = e.dotted.then_some(&glyphs.dotted);
        let canvas = &mut sc.canvas;
        let (start, end) = (r.start_into, r.end_into);
        draw_line_cells(canvas, glyphs, &r.cells, start, end, dotted, weight);
        let (first, last) = (r.cells[0], r.cells[r.cells.len() - 1]);
        match marker_of(e.arrow_start, start, glyphs).filter(|_| r.cells.len() > 1) {
            Some(g) => canvas.set(first.x, first.y, g),
            None => tee(canvas, &glyphs.tee, glyphs.unicode, first, start, weight),
        }
        match marker_of(e.arrow_end, end, glyphs) {
            Some(g) => canvas.set(last.x, last.y, g),
            None => tee(canvas, &glyphs.tee, glyphs.unicode, last, end, weight),
        }
    }
    let mut labels = Labels {
        labelled: vec![false; sc.board.len()],
    };
    for (k, r) in &routed {
        let label = text_label(&model.edges[*k].label, ctx);
        if !label.lines.is_empty() {
            let text = cut(&label.lines.join(" "), LABEL_CAP, mark, true);
            labels.place(&mut sc, r, *k, &text);
        }
    }
    finish(&sc.canvas, None, None)
}
