//! The cynefin's text output, `src/ascii.ts`: the four domains as boxes sharing borders, the
//! fifth between their rows, the transitions listed under them.

use super::layout::{layout, CynefinLayout};
use super::{domain_title, CynefinModel, Domain, CHAOTIC, CLEAR, COMPLEX, COMPLICATED, CONFUSION};
use crate::v13::core::ascii::{
    cell_width, check_cell_work, draw_box, draw_text, BoxOptions, Canvas, CellRect, GlyphSet,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::{
    label_source, layout_label, FontKey, LabelOptions, LabelSource, MeasuredLabel,
};
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::{label_cells, markdown_always, text_of};
use crate::Result;

/// A domain's lines and the box that holds them.
#[derive(Default)]
struct Block {
    lines: Vec<MeasuredLabel>,
    width: i64,
    height: i64,
}

/// `domainsOf`: each domain's heading, practice and items, wrapped to half of `maxWidth`.
fn blocks(model: &CynefinModel, layout: &CynefinLayout, ctx: &RenderContext<'_>) -> [Block; 5] {
    let target = match ctx.ascii.max_width {
        Some(max) => (max - 7).div_euclid(2).max(1) as f64,
        None => f64::INFINITY,
    };
    let always = markdown_always(ctx.config);
    let wrap = |source: &LabelSource, key: &FontKey, inline| {
        let options = LabelOptions {
            markup: source.markup,
            keep_words: true,
            inline,
            ..LabelOptions::default()
        };
        layout_label(&source.text, key, target, &ctx.measurer, options)
    };
    let mut out: [Block; 5] = Default::default();
    for heading in &layout.labels {
        let block = &mut out[heading.domain];
        block.lines.push(heading.label.text.clone());
        for subtitle in &layout.subtitles {
            if subtitle.domain != heading.domain {
                continue;
            }
            let label = &subtitle.label.text;
            let mut text: String = (0..label.lines.len()).map(|i| text_of(label, i)).collect();
            if ctx.ascii.ascii {
                text = text.replace('→', "->");
            }
            let source = LabelSource {
                text,
                markup: Default::default(),
            };
            block
                .lines
                .push(wrap(&source, &layout.fonts.subtitle.key, None));
        }
        let domain = model.domains.iter().rfind(|d| d.name == heading.domain);
        for item in domain.iter().flat_map(|d| &d.items) {
            let text = match item.label.as_str() {
                l if item.markdown && l.len() >= 2 => &l[1..l.len() - 1],
                l => l,
            };
            let source = label_source(text, item.markdown, always);
            block
                .lines
                .push(wrap(&source, &layout.fonts.item.key, Some(&ctx.inline)));
        }
        let widths = block.lines.iter().map(|l| label_cells(l).0);
        block.width = widths.max().unwrap_or(0) + 4;
        let heights = block.lines.iter().map(|l| l.lines.len().max(1) as i64);
        block.height = heights.sum::<i64>() + 2;
    }
    out
}

fn draw_domain(canvas: &mut Canvas, glyphs: &GlyphSet, block: &Block, rect: CellRect) {
    draw_box(canvas, glyphs, &rect, &BoxOptions::default());
    let mut y = rect.y + 1;
    for line in &block.lines {
        let x = rect.x + (rect.width - label_cells(line).0).div_euclid(2);
        y = draw_label(canvas, x, y, line);
    }
}

pub(crate) fn ascii(model: &CynefinModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let max_work = ctx.limits.max_layout_work;
    let glyphs = ctx.ascii.glyphs();
    let blocks = blocks(model, &layout, ctx);
    let middle = &blocks[CONFUSION];
    let widths = layout.quadrants.iter().map(|q| blocks[q.name].width);
    let half = (middle.width + 1 + 1).div_euclid(2);
    let width = widths.max().unwrap_or(0).max(half);
    let height = |a: Domain, b: Domain| blocks[a].height.max(blocks[b].height);
    let arrow = if ctx.ascii.ascii { " -> " } else { " → " };
    let label_of = |i: usize| {
        let placed = layout.transitions.get(i)?.label.as_ref()?;
        Some(&placed.text)
    };

    // `checkDrawingSize`
    let title = layout.title.as_ref().map(|t| &t.text);
    let mut rows = title.map_or(0, |t| t.lines.len() as i64)
        + height(COMPLEX, COMPLICATED)
        + middle.height
        + height(CHAOTIC, CLEAR)
        - 2;
    let mut columns = (2 * width - 1).max(title.map_or(0, |t| label_cells(t).0));
    for (i, t) in model.transitions.iter().enumerate() {
        let names = domain_title(t.from).len() + domain_title(t.to).len();
        let prefix = names as i64 + cell_width(arrow);
        let label = label_of(i);
        columns = columns.max(prefix + label.map_or(0, |l| 2 + label_cells(l).0));
        rows += label.map_or(1, |l| l.lines.len() as i64);
    }
    check_cell_work(columns as f64 * rows as f64, max_work)?;

    let mut canvas = Canvas::with_max(max_work);
    let mut y = title.map_or(0, |t| draw_label(&mut canvas, 0, 0, t));
    let pair = |canvas: &mut Canvas, left: Domain, right: Domain, y: i64| {
        let height = height(left, right);
        for (x, domain) in [(0, left), (width - 1, right)] {
            let rect = CellRect::new(x, y, width, height);
            draw_domain(canvas, glyphs, &blocks[domain], rect);
        }
        y + height - 1
    };
    y = pair(&mut canvas, COMPLEX, COMPLICATED, y);
    let x = (2 * width - 1 - middle.width).div_euclid(2);
    let rect = CellRect::new(x, y, middle.width, middle.height);
    draw_domain(&mut canvas, glyphs, middle, rect);
    y = pair(&mut canvas, CHAOTIC, CLEAR, y + middle.height - 1);
    let mut row = y + 1;
    for (i, t) in model.transitions.iter().enumerate() {
        let line = [domain_title(t.from), arrow, domain_title(t.to)].concat();
        draw_text(&mut canvas, 0, row, &line);
        row = match label_of(i) {
            Some(label) => draw_label(&mut canvas, cell_width(&line) + 2, row, label),
            None => row + 1,
        };
    }
    canvas.text()
}
