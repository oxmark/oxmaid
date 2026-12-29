//! The XY chart's text output, `src/ascii.ts` and `src/ascii/{axes,marks}.ts`: the plots in a
//! grid of cells, a legend, and the ticks and marks that share a cell listed under it.

use std::collections::{HashMap, HashSet};

use super::layout::{
    finite_value, layout, spans_zero, AxisLayout, Layout, Scale, Texts, Value2, XyText,
};
use super::{Datum, Plot, XyChartModel};
use crate::v13::core::ascii::{cell_width, draw_text, Canvas, GlyphSet};
use crate::v13::core::layout::types::IdMap;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_number, js_round};
use crate::v13::diagrams::chart_kit::js_number_of;
use crate::v13::shared::ascii::chart::chart_label;
use crate::Result;

/// `labelOf`: a text of the layout as one line.
fn label_of(text: &XyText) -> String {
    match &text.label {
        Some(label) => chart_label(label),
        None => text.text.clone(),
    }
}

/// An axis scaled to cells.
struct Axis {
    cells: i64,
    scale: Scale,
    ticks: Vec<(i64, String)>,
    title: String,
}

impl Axis {
    fn new(input: &AxisLayout, cells: i64) -> Axis {
        let range = (0.0, (cells - 1) as f64);
        let scale = match &input.categories {
            Some(c) => Scale::band(c, range),
            None => Scale::linear(input.domain, range),
        };
        let mut axis = Axis {
            cells,
            scale,
            ticks: Vec::new(),
            title: input.title.as_ref().map(label_of).unwrap_or_default(),
        };
        for tick in &input.ticks {
            let Some(label) = &tick.label else { continue };
            let at = match &tick.value {
                Value2::Str(s) => axis.at_text(s),
                Value2::Num(n) => axis.at(*n),
            };
            axis.ticks.push((at, label_of(label)));
        }
        axis
    }

    fn cell(&self, n: f64) -> i64 {
        if n.is_finite() {
            (js_round(n) as i64).clamp(0, self.cells - 1)
        } else {
            0
        }
    }

    fn at(&self, value: f64) -> i64 {
        self.cell(self.scale.number(value))
    }

    /// The cell of a category, or of a number as the source writes it.
    fn at_text(&self, value: &str) -> i64 {
        match &self.scale {
            Scale::Band(at) => self.cell(at.get(value).copied().unwrap_or(0.0)),
            Scale::Linear { .. } => self.at(js_number_of(value)),
        }
    }
}

/// `Axes`: the axis across (`h`), the one down (`v`), and the chart's left margin.
struct Axes {
    h: Axis,
    v: Axis,
    horizontal: bool,
    baseline: i64,
    margin: i64,
}

impl Axes {
    fn new(layout: &Layout, width: Option<i64>) -> Axes {
        let (down, across) = if layout.horizontal {
            (&layout.x_axis, &layout.y_axis)
        } else {
            (&layout.y_axis, &layout.x_axis)
        };
        let labels = down.ticks.iter().filter_map(|t| t.label.as_ref());
        let widest = labels.map(|l| cell_width(&label_of(l))).max().unwrap_or(0);
        let margin = widest + 2;
        let columns = width.map_or(32, |w| w - margin - 2).clamp(3, 60);
        let rows = match down.ticks.len() {
            0 => 9,
            n => (n as i64).clamp(3, 20),
        };
        let v = Axis::new(down, rows);
        let h = Axis::new(across, columns);
        let y = if layout.horizontal { &h } else { &v };
        let baseline = if spans_zero(layout.y_axis.domain) {
            y.at(0.0)
        } else if layout.horizontal {
            0
        } else {
            y.cells - 1
        };
        Axes {
            h,
            v,
            horizontal: layout.horizontal,
            baseline,
            margin,
        }
    }

    /// `drawAxes`: the axes from row `top`; gives the ticks whose cell was taken.
    fn draw(&self, canvas: &mut Canvas, top: i64, glyphs: &GlyphSet) -> Vec<String> {
        let (h, v, margin) = (&self.h, &self.v, self.margin);
        let mut detail = Vec::new();
        draw_text(canvas, 0, top, &v.title);
        let y = top + i64::from(!v.title.is_empty());
        for row in 0..v.cells {
            canvas.set(margin - 1, y + row, glyphs.solid.v);
        }
        let bottom = y + v.cells;
        let line = glyphs.solid.h.to_string().repeat(h.cells as usize);
        let line = format!("{}{line}", glyphs.solid.bl);
        draw_text(canvas, margin - 1, bottom, &line);
        let mut taken = HashSet::new();
        for (at, label) in &v.ticks {
            if taken.insert(at) {
                draw_text(canvas, 0, y + at, label);
            } else {
                detail.push(format!("row {}  {label}", at + 1));
            }
        }
        let mut across: Vec<&(i64, String)> = h.ticks.iter().collect();
        across.sort_by_key(|t| t.0);
        let mut end = -1;
        for (at, label) in across {
            if *at < end {
                detail.push(format!("column {}  {label}", at + 1));
            } else {
                draw_text(canvas, margin + at, bottom + 1, label);
                end = at + cell_width(label) + 1;
            }
        }
        draw_text(canvas, margin, bottom + 2, &h.title);
        detail
    }

    /// `point`: the cell of a datum.
    fn point(&self, datum: &Datum, value: f64) -> (i64, i64) {
        if self.horizontal {
            (self.h.at(value), self.v.at_text(&datum.x))
        } else {
            (self.h.at_text(&datum.x), self.v.at(value))
        }
    }
}

/// A plot as the text shows it.
struct Series<'a> {
    plot: &'a Plot,
    name: String,
    /// The labels of its points, after their categories.
    labels: Vec<(String, String)>,
    glyph: char,
}

/// `plotSeries`: every plot with its glyph and a name of its own.
fn plot_series<'a>(
    model: &'a XyChartModel,
    layout: &Layout,
    ctx: &RenderContext<'_>,
) -> Vec<Series<'a>> {
    let texts = Texts::new(model, ctx.config, &ctx.measurer, &ctx.inline, String::new());
    let measure = |text: &str| match &texts.label(text, 1.0).label {
        Some(label) => chart_label(label),
        None => text.to_string(),
    };
    let (bars, lines) = if ctx.ascii.ascii {
        (['#', '%', '&', '='], ['o', '*', '^', '@'])
    } else {
        (['█', '▓', '▒', '▤'], ['●', '◆', '▲', '■'])
    };
    let mut legend: HashMap<usize, &XyText> = HashMap::new();
    for row in layout.legend.iter().flatten() {
        legend.entry(row.index).or_insert(&row.label);
    }
    let mut counts = [0, 0];
    let mut series: Vec<Series<'_>> = Vec::with_capacity(model.plots.len());
    for plot in &model.plots {
        let (kind, marks) = if plot.bar {
            ("bar", &bars)
        } else {
            ("line", &lines)
        };
        let n = counts[usize::from(plot.bar)];
        counts[usize::from(plot.bar)] += 1;
        let name = match legend.get(&plot.index) {
            Some(label) => label_of(label),
            None if plot.name.is_empty() => measure(&format!("{kind} {}", n + 1)),
            None => measure(&plot.name),
        };
        let labels = plot.point_labels.iter().flatten().zip(&plot.data);
        let labels = labels
            .filter(|(raw, datum)| !raw.is_empty() && datum.y.is_some())
            .map(|(raw, datum)| (measure(&datum.x), measure(raw)))
            .collect();
        let letter = (b'A' + (plot.index % 26) as u8) as char;
        series.push(Series {
            plot,
            name,
            labels,
            glyph: marks.get(n).copied().unwrap_or(letter),
        });
    }
    // `uniqueNames`
    let mut names = HashSet::new();
    let mut repeated = HashSet::new();
    for s in &series {
        if !names.insert(s.name.clone()) {
            repeated.insert(s.name.clone());
        }
    }
    for s in &mut series {
        if repeated.contains(&s.name) {
            let suffix = format!(" [{}]", s.plot.index + 1);
            s.name.push_str(&suffix);
            while names.contains(&s.name) {
                s.name.push_str(&suffix);
            }
        }
    }
    series
}

/// What a cell of the plot holds: its glyph and what it stands for, without repeats.
struct Mark {
    x: i64,
    y: i64,
    glyph: char,
    descriptions: IdMap<()>,
}

/// `Marks`: the marked cells, in the order they were first marked.
#[derive(Default)]
struct Marks {
    list: Vec<Mark>,
    by_cell: HashMap<(i64, i64), usize>,
}

impl Marks {
    fn add(&mut self, (x, y): (i64, i64), glyph: char, description: &str) {
        let at = *self.by_cell.entry((x, y)).or_insert_with(|| {
            self.list.push(Mark {
                x,
                y,
                glyph,
                descriptions: IdMap::default(),
            });
            self.list.len() - 1
        });
        self.list[at].descriptions.set(description, ());
    }

    /// `segment`: the cells strictly between two.
    fn segment(&mut self, a: (i64, i64), b: (i64, i64), glyph: char, description: &str) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let steps = dx.abs().max(dy.abs());
        let at = |from: i64, d: i64, i: i64| {
            js_round(from as f64 + (d * i) as f64 / steps as f64) as i64
        };
        for i in 1..steps {
            self.add((at(a.0, dx, i), at(a.1, dy, i)), glyph, description);
        }
    }
}

/// `plotMarks`.
fn plot_marks(axes: &Axes, series: &[Series<'_>], stroke: char) -> Marks {
    let mut marks = Marks::default();
    for s in series {
        let mut previous: Option<((i64, i64), String)> = None;
        for datum in &s.plot.data {
            let Some(y) = datum.y else {
                previous = None;
                continue;
            };
            let value = finite_value(y);
            let p = axes.point(datum, value);
            let coord = format!("({}, {})", datum.x, js_number(value));
            let description = format!("{} {coord}", s.name);
            if s.plot.bar {
                let base = if axes.horizontal {
                    (axes.baseline, p.1)
                } else {
                    (p.0, axes.baseline)
                };
                marks.add(base, s.glyph, &description);
                marks.segment(base, p, s.glyph, &description);
            } else if let Some((from, last)) = &previous {
                let range = format!("{} {last} to {coord}", s.name);
                marks.segment(*from, p, stroke, &range);
            }
            marks.add(p, s.glyph, &description);
            previous = Some((p, coord));
        }
    }
    marks
}

pub(crate) fn ascii(model: &XyChartModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(
        model,
        ctx.config,
        &ctx.measurer,
        &ctx.inline,
        String::new(),
        1.0,
    );
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let axes = Axes::new(&layout, ctx.ascii.max_width);
    let top = i64::from(layout.title.is_some());
    if let Some(title) = &layout.title {
        draw_text(&mut canvas, 0, 0, &label_of(title));
    }
    let ticks = axes.draw(&mut canvas, top, glyphs);
    let series = plot_series(model, &layout, ctx);
    let (stroke, collision) = if glyphs.unicode {
        ('·', '×')
    } else {
        ('.', 'X')
    };
    let y = top + i64::from(!axes.v.title.is_empty());
    let mut keys = Vec::new();
    for m in plot_marks(&axes, &series, stroke).list {
        let shared = m.descriptions.len() > 1;
        let glyph = if shared { collision } else { m.glyph };
        canvas.set(axes.margin + m.x, y + m.y, glyph);
        if shared {
            let all: Vec<&str> = m.descriptions.iter().map(|(d, ())| d).collect();
            let at = format!("{collision} [{},{}]", m.x + 1, m.y + 1);
            keys.push(format!("{at}  {}", all.join(" / ")));
        }
    }
    let mut row = y + axes.v.cells + 3 + i64::from(!axes.h.title.is_empty());
    for s in &series {
        canvas.set(0, row, s.glyph);
        draw_text(&mut canvas, 2, row, &s.name);
        row += 1;
        for (category, label) in s.labels.iter().filter(|l| !l.1.is_empty()) {
            draw_text(&mut canvas, 2, row, &format!("{category}: {label}"));
            row += 1;
        }
    }
    for line in ticks.iter().chain(&keys) {
        draw_text(&mut canvas, 0, row, line);
        row += 1;
    }
    canvas.text()
}
