//! The gitGraph's text output, `src/ascii.ts` and `src/ascii/rails.ts`: a lane per branch, a
//! numbered mark per commit and the commits listed under them.

use std::collections::BTreeMap;

use super::layout::{layout, GitLayout};
use super::{CommitType, Direction, GitCommit, GitModel};
use crate::v13::core::ascii::{
    arm_of, cell_width, check_cell_work, draw_text, glyph_for, opposite, Canvas, Cell, GlyphSet,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::decode_entities;
use crate::v13::shared::ascii::{dir_of, finish, text_title};
use crate::Result;

/// A cell of the rails: its arms, the first path through it and whether others cross it.
struct Ink {
    arms: u8,
    path: usize,
    shared: bool,
}

/// `Rails`: the lines between commits, each named by the commit it leaves.
struct Rails {
    max: usize,
    work: i64,
    width: i64,
    height: i64,
    paths: Vec<(Vec<Cell>, usize)>,
}

impl Rails {
    fn new(max: usize) -> Rails {
        Rails {
            max,
            work: 0,
            width: 0,
            height: 0,
            paths: Vec::new(),
        }
    }

    fn path(&mut self, points: Vec<Cell>, path: usize) -> Result<()> {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            self.width = self.width.max(a.x + 1).max(b.x + 1);
            self.height = self.height.max(a.y + 1).max(b.y + 1);
            self.work += (b.x - a.x).abs() + (b.y - a.y).abs();
        }
        let area = self.width as f64 * self.height as f64;
        check_cell_work(area.max(self.work as f64), self.max)?;
        self.paths.push((points, path));
        Ok(())
    }

    fn draw(&self, canvas: &mut Canvas, glyphs: &GlyphSet) {
        let mut cells: BTreeMap<(i64, i64), Ink> = BTreeMap::new();
        for (points, path) in &self.paths {
            let mut arm = |x, y, d| {
                let ink = cells.entry((y, x)).or_insert(Ink {
                    arms: 0,
                    path: *path,
                    shared: false,
                });
                ink.arms |= arm_of(d, 1);
                ink.shared |= ink.path != *path;
            };
            for pair in points.windows(2) {
                let (mut a, b) = (pair[0], pair[1]);
                let (dx, dy) = ((b.x - a.x).signum(), (b.y - a.y).signum());
                let d = dir_of(a, b);
                while a != b {
                    arm(a.x, a.y, d);
                    a = Cell::new(a.x + dx, a.y + dy);
                    arm(a.x, a.y, opposite(d));
                }
            }
        }
        let crossing = if glyphs.unicode { '╪' } else { '#' };
        for ((y, x), ink) in cells {
            let glyph = if ink.arms == 0x55 && ink.shared {
                crossing
            } else {
                glyph_for(ink.arms, glyphs).unwrap_or(glyphs.solid.h)
            };
            canvas.set(x, y, glyph);
        }
    }
}

/// `routes`: every arrow, straight along a lane or by a track under the lanes.
fn routes(
    layout: &GitLayout,
    project: impl Fn(i64, i64) -> Cell,
    time: impl Fn(usize) -> i64,
    lane_rows: &[i64],
    max: usize,
) -> Result<Rails> {
    let mut rails = Rails::new(max);
    let mut track_ends: Vec<i64> = Vec::new();
    let first_track = lane_rows.last().copied().unwrap_or(0);
    for arrow in &layout.arrows {
        let (from, to) = (time(arrow.from), time(arrow.to));
        let source = lane_rows[layout.commits[arrow.from].lane];
        let target = lane_rows[layout.commits[arrow.to].lane];
        if source == target && arrow.from + 1 == arrow.to {
            let line = vec![project(from, source), project(to, target)];
            rails.path(line, arrow.from)?;
            continue;
        }
        let start = from.min(to);
        let free = track_ends.iter().position(|&end| end < start);
        let slot = free.unwrap_or_else(|| {
            track_ends.push(0);
            track_ends.len() - 1
        });
        track_ends[slot] = from.max(to);
        let track = first_track + slot as i64;
        let line = vec![
            project(from, source),
            project(from + 1, source),
            project(from + 1, track),
            project(to - 1, track),
            project(to - 1, target),
            project(to, target),
        ];
        rails.path(line, arrow.from)?;
    }
    Ok(rails)
}

fn symbol(commit: &GitCommit, unicode: bool) -> char {
    match (commit.custom_type.unwrap_or(commit.kind), unicode) {
        (CommitType::Normal, true) => '●',
        (CommitType::Reverse, true) => '○',
        (CommitType::Highlight, true) => '◆',
        (CommitType::Merge, true) => '◎',
        (CommitType::CherryPick, true) => '★',
        (CommitType::Normal, false) => 'o',
        (CommitType::Reverse, false) => 'O',
        (CommitType::Highlight, false) => '*',
        (CommitType::Merge, false) => 'M',
        (CommitType::CherryPick, false) => 'P',
    }
}

/// `relationLabel`: what a merge or a cherry-pick takes.
fn relation_label(commit: &GitCommit) -> String {
    let parents: Vec<String> = commit.parents.iter().map(|p| decode_entities(p)).collect();
    match commit.kind {
        CommitType::Merge => format!("  merge {}", parents.join(" + ")),
        CommitType::CherryPick => {
            let first = parents.first().map_or("", String::as_str);
            let last = parents.last().map_or("", String::as_str);
            format!("  pick {last} onto {first}")
        }
        _ => String::new(),
    }
}

/// `legend`: the lanes' names when they run down, then the commits.
fn legend(canvas: &mut Canvas, model: &GitModel, layout: &GitLayout) {
    let mut y = canvas.rows() + 1;
    let mut row = |text: &str| {
        draw_text(canvas, 0, y, text);
        y += text.split('\n').count() as i64;
    };
    if model.direction != Direction::LR {
        for (i, lane) in layout.lanes.iter().enumerate() {
            row(&format!(
                "Lane {}  {}",
                i + 1,
                decode_entities(&lane.branch)
            ));
        }
    }
    for (i, commit) in model.commits.iter().enumerate() {
        let mut label = format!("{}  {}", i + 1, decode_entities(&commit.id));
        for tag in &commit.tags {
            label.push_str(&format!(" [{}]", decode_entities(tag)));
        }
        label.push_str(&relation_label(commit));
        row(&label);
    }
}

pub(crate) fn ascii(model: &GitModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let glyphs = ctx.ascii.glyphs();
    let lr = model.direction == Direction::LR;
    // `laneSpacing`
    let mut lane_rows = vec![0];
    let mut name_width = 0;
    let mut row = 0;
    for lane in &layout.lanes {
        let name = decode_entities(&lane.branch);
        name_width = name_width.max(name.split('\n').map(cell_width).max().unwrap_or(0));
        row += if lr {
            (name.split('\n').count() as i64 + 1).max(2)
        } else {
            layout.lanes.len().to_string().len() as i64 + 1
        };
        lane_rows.push(row);
    }
    let digits = model.commits.len().to_string().len() as i64;
    let step = (digits + 1).max(if ctx.ascii.max_width.is_some() { 3 } else { 4 });
    let time = |i: usize| 2 + i as i64 * step;
    let time_end = time(model.commits.len().saturating_sub(1));
    let project = |t: i64, l: i64| match model.direction {
        Direction::LR => Cell::new(name_width + 1 + t, 2 + l),
        Direction::TB => Cell::new(digits + 2 + l, 2 + t),
        Direction::BT => Cell::new(digits + 2 + l, 2 + time_end + 2 - t),
    };
    let max_work = ctx.limits.max_layout_work;
    let mut canvas = Canvas::with_max(max_work);
    routes(&layout, project, time, &lane_rows, max_work)?.draw(&mut canvas, glyphs);
    for (i, lane) in layout.lanes.iter().enumerate() {
        let origin = project(0, lane_rows[i]);
        if lr {
            draw_text(&mut canvas, 0, origin.y, &decode_entities(&lane.branch));
        } else {
            draw_text(&mut canvas, origin.x, 0, &(i + 1).to_string());
        }
    }
    for (i, commit) in model.commits.iter().enumerate() {
        let at = project(time(i), lane_rows[layout.commits[i].lane]);
        let (x, y) = if lr { (at.x, 0) } else { (0, at.y) };
        draw_text(&mut canvas, x, y, &(i + 1).to_string());
        canvas.set(at.x, at.y, symbol(commit, glyphs.unicode));
    }
    legend(&mut canvas, model, &layout);
    let title = text_title(model.title.as_deref(), ctx);
    finish(&canvas, title.as_ref(), ctx.ascii.max_width)
}
