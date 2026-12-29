//! The sankey's text output, `src/ascii.ts` and `src/ascii/network.ts`: a column per node, a
//! row per link.

use super::layout::{config_of, layout, SankeyLayout};
use super::SankeyModel;
use crate::v13::core::ascii::{cell_width, check_cell_work, GlyphSet, LEFT, RIGHT};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::svg::style::is_js_space;
use crate::v13::shared::ascii::text_of;
use crate::Result;

/// A node's column: its heading, and the last link that touches it.
#[derive(Default)]
struct Station {
    lines: Vec<String>,
    x: i64,
    last_link: Option<usize>,
}

/// A text too wide for its column, and the name that stands for it there.
struct Key {
    name: String,
    text: String,
}

struct Network {
    /// By node index.
    stations: Vec<Station>,
    /// Node indices, from left to right.
    order: Vec<usize>,
    quantities: Vec<String>,
    legend: Vec<Key>,
    width: i64,
    heading_rows: usize,
}

/// `keyed`: the text, or the name of its new key.
fn keyed(kind: char, index: usize, text: String, compact: bool, legend: &mut Vec<Key>) -> String {
    let name = format!("{kind}{}", index + 1);
    let multiline = kind == 'L' && text.contains('\n');
    if !multiline && (!compact || name.len() as i64 >= cell_width(&text)) {
        return text;
    }
    legend.push(Key {
        name: name.clone(),
        text,
    });
    name
}

/// `network`: the columns, with keys for the texts that need one.
fn network(layout: &SankeyLayout, values: &[String], compact: bool) -> Network {
    let mut legend = Vec::new();
    let mut stations: Vec<Station> = Vec::with_capacity(layout.nodes.len());
    let mut widths = Vec::with_capacity(layout.nodes.len());
    for (i, n) in layout.nodes.iter().enumerate() {
        let label = &n.label.text;
        let lines: Vec<String> = (0..label.lines.len()).map(|l| text_of(label, l)).collect();
        let text = keyed('N', i, lines.join("\n"), compact, &mut legend);
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        widths.push(
            lines
                .iter()
                .map(|l| cell_width(l))
                .max()
                .unwrap_or(0)
                .max(1),
        );
        stations.push(Station {
            lines,
            ..Station::default()
        });
    }
    let quantities: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(i, text)| keyed('L', i, text.clone(), compact, &mut legend))
        .collect();
    let mut pitches: Vec<i64> = widths.iter().map(|w| w + 1).collect();
    for (i, link) in layout.links.iter().enumerate() {
        let room = 5 + cell_width(&quantities[i]);
        pitches[link.source] = pitches[link.source].max(room);
        stations[link.source].last_link = Some(i);
        stations[link.target].last_link = Some(i);
    }
    let mut order: Vec<usize> = (0..stations.len()).collect();
    order.sort_by_key(|&i| layout.nodes[i].layer);
    let (mut x, mut width) = (0, 0);
    for &i in &order {
        stations[i].x = x;
        width = x + widths[i];
        x += pitches[i];
    }
    let heading_rows = stations.iter().map(|s| s.lines.len()).max().unwrap_or(0);
    Network {
        stations,
        order,
        quantities,
        legend,
        width,
        heading_rows,
    }
}

impl Network {
    /// `checkNetworkWork`.
    fn check(&self, links: usize, max: usize) -> Result<()> {
        let mut work = self.width as f64 * (self.heading_rows + links) as f64;
        work += if self.legend.is_empty() { 0.0 } else { 1.0 };
        check_cell_work(work, max)?;
        for key in &self.legend {
            for line in key.text.split('\n') {
                work += (key.name.len() as i64 + 2 + cell_width(line)) as f64;
                check_cell_work(work, max)?;
            }
        }
        Ok(())
    }

    /// `headings`: the nodes' labels, resting on the row above the first link.
    fn headings(&self) -> Vec<String> {
        let row = |i: usize| {
            let mut line = String::new();
            let mut end = 0;
            for s in self.order.iter().map(|&s| &self.stations[s]) {
                let label = (i + s.lines.len())
                    .checked_sub(self.heading_rows)
                    .and_then(|l| s.lines.get(l))
                    .filter(|l| !l.is_empty());
                if let Some(label) = label {
                    pad(&mut line, ' ', s.x - end);
                    line.push_str(label);
                    end = s.x + cell_width(label);
                }
            }
            line.trim_end_matches(is_js_space).to_string()
        };
        (0..self.heading_rows).map(row).collect()
    }

    /// `flowRow`: a link from its source's column to its target's, past the columns between.
    fn flow_row(&self, link: usize, source: usize, target: usize, g: &GlyphSet) -> String {
        let (from, to) = (&self.stations[source], &self.stations[target]);
        let mut row = String::new();
        let mut end = 0;
        for &i in &self.order {
            let s = &self.stations[i];
            // The column ends with the last link that touches the node.
            if s.last_link.is_none_or(|last| last < link) {
                continue;
            }
            let last = s.last_link == Some(link);
            let gap = s.x - end;
            end = s.x + 1;
            if i == source {
                pad(&mut row, ' ', gap);
                row.push(if last {
                    g.solid.bl
                } else {
                    g.tee[usize::from(RIGHT)]
                });
                row.push(g.solid.h);
                row.push_str(&self.quantities[link]);
                end += 1 + cell_width(&self.quantities[link]);
            } else if i == target {
                pad(&mut row, g.solid.h, gap - 1);
                row.push(g.head[usize::from(RIGHT)]);
                row.push(if last {
                    g.solid.br
                } else {
                    g.tee[usize::from(LEFT)]
                });
            } else if from.x < s.x && s.x < to.x {
                pad(&mut row, g.solid.h, gap);
                row.push(if g.unicode { '╪' } else { 'x' });
            } else {
                pad(&mut row, ' ', gap);
                row.push(g.solid.v);
            }
        }
        row
    }
}

/// `count` times `glyph`.
fn pad(line: &mut String, glyph: char, count: i64) {
    line.extend(std::iter::repeat_n(glyph, count.max(0) as usize));
}

pub(crate) fn ascii(model: &SankeyModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let config = config_of(ctx);
    let max_work = ctx.limits.max_layout_work;
    let units = config.prefix.chars().count() + config.suffix.chars().count();
    let links = layout.links.len();
    check_cell_work(units as f64 * links as f64, max_work)?;
    let values: Vec<String> = model
        .links
        .iter()
        .map(|l| format!("{}{}{}", config.prefix, js_number(l.flow), config.suffix))
        .collect();
    let mut net = network(&layout, &values, false);
    if ctx.ascii.max_width.is_some_and(|max| net.width > max) {
        net = network(&layout, &values, true);
    }
    net.check(links, max_work)?;
    let glyphs = ctx.ascii.glyphs();
    let mut lines = net.headings();
    for (i, link) in layout.links.iter().enumerate() {
        lines.push(net.flow_row(i, link.source, link.target, glyphs));
    }
    if !net.legend.is_empty() {
        lines.push(String::new());
    }
    for key in &net.legend {
        for (i, part) in key.text.split('\n').enumerate() {
            let name = if i == 0 { key.name.as_str() } else { "" };
            let line = format!("{name:<width$}  {part}", width = key.name.len());
            lines.push(line.trim_end_matches(is_js_space).to_string());
        }
    }
    Ok(lines.join("\n"))
}
