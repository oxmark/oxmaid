//! Tables: `mtable.ts`, `mtr.ts` and `mtd.ts` of `output/common/Wrappers`.

use super::font::{params, H, V};
use super::layout::{Extra, Layout, B, W};
use crate::v13::core::svg::escape::{js_max, to_fixed};
use crate::v13::plugins::math::mml::{parse_int, split, Kind};
use crate::v13::plugins::math::Refused;

/// The width of a line of the table.
const LINE: f64 = 0.07;
/// `BREAK_BELOW`.
const BREAK_BELOW: f64 = 0.333;

#[derive(Debug, Clone, Default)]
pub(super) struct Data {
    pub(super) h: Vec<f64>,
    pub(super) d: Vec<f64>,
    pub(super) w: Vec<f64>,
}

#[derive(Debug, Clone)]
pub(super) struct Table {
    pub(super) columns: usize,
    data: Option<Data>,
    percent_cells: Vec<(W, usize)>,
    pub(super) full_width: f64,
    pub(super) container: Option<W>,
    pub(super) place: usize,
    pub(super) top: bool,
    pub(super) frame: bool,
    pub(super) line: f64,
    /// The space at the left, over and under, and at the right.
    pub(super) space: [f64; 3],
    pub(super) column_space: Vec<f64>,
    pub(super) row_space: Vec<f64>,
    pub(super) column_lines: Vec<f64>,
    pub(super) row_lines: Vec<f64>,
    /// Set widths; not a number for a percentage, as where JavaScript adds up its text.
    widths: Vec<Option<f64>>,
}

static NONE: Table = Table {
    columns: 0,
    data: None,
    percent_cells: Vec::new(),
    full_width: 0.0,
    container: None,
    place: 0,
    top: false,
    frame: false,
    line: 0.0,
    space: [0.0; 3],
    column_space: Vec::new(),
    row_space: Vec::new(),
    column_lines: Vec::new(),
    row_lines: Vec::new(),
    widths: Vec::new(),
};

fn is_percent(text: &str) -> bool {
    text.trim_end().ends_with('%')
}

fn sum<'a>(values: impl IntoIterator<Item = &'a f64>) -> f64 {
    values.into_iter().fold(0.0, |a, b| a + b)
}

fn max(values: &[f64]) -> f64 {
    values.iter().copied().fold(0.0, js_max)
}

/// `util/lengths.percent`.
fn percent(m: f64) -> String {
    let text = to_fixed(100.0 * m, 1);
    let text = text.strip_suffix(".0").unwrap_or(&text);
    format!("{text}%")
}

impl Layout<'_> {
    pub(super) fn table(&self, w: W) -> &Table {
        match &self.wraps[w].extra {
            Extra::Table(table) => table,
            _ => &NONE,
        }
    }

    fn change_table(&mut self, w: W, change: impl FnOnce(&mut Table)) {
        if let Extra::Table(table) = &mut self.wraps[w].extra {
            change(table);
        }
    }

    /// `getAttributeArray`.
    fn list(&self, w: W, name: &str) -> Vec<String> {
        let value = self.attr(w, name);
        if value.is_empty() {
            let default = self.tree[self.wraps[w].node].attrs.default(name);
            return vec![default.map_or(String::new(), |v| v.text().into_owned())];
        }
        split(&value).map(str::to_owned).collect()
    }

    /// `getColumnAttributes` and `getRowAttributes`: one for each of `n`.
    fn each(&self, w: W, name: &str, n: Option<usize>) -> Vec<String> {
        let mut list = self.list(w, name);
        // `splice(-1)` takes the last one away.
        let n = n.unwrap_or(list.len().saturating_sub(1));
        if let Some(last) = list.last().cloned() {
            if list.len() < n {
                list.resize(n, last);
            }
        }
        list.truncate(n);
        list
    }

    fn lengths(&self, w: W, list: &[String]) -> Vec<f64> {
        list.iter().map(|x| self.length(w, x, 1.0)).collect()
    }

    pub(super) fn cell(&self, table: W, row: usize, column: usize) -> Option<W> {
        let row = self.wraps[table].children[row];
        self.wraps[row].children.get(column).copied()
    }

    fn rows(&self, w: W) -> usize {
        self.wraps[w].children.len()
    }

    pub(super) fn make_table(&mut self, w: W) -> Result<(), Refused> {
        let rows = self.rows(w);
        let widest = self.wraps[w].children.iter();
        let columns = widest
            .map(|&row| self.wraps[row].children.len())
            .max()
            .unwrap_or(0);
        // `findContainer`.
        let (mut node, mut container) = (w, self.wraps[w].parent);
        while let Some(parent) = container
            .filter(|&p| self.tree.not_parent(self.wraps[p].node) || self.wraps[p].kind.is_row())
        {
            node = parent;
            container = self.wraps[parent].parent;
        }
        let place = self.tree.child_position(self.wraps[node].node).unwrap_or(0);
        let top = container
            .is_none_or(|c| self.wraps[c].kind == Kind::Math && self.wraps[c].parent.is_none());
        if is_percent(&self.attr(w, "width")) {
            self.size_mut(w).percent = true;
        }
        let frame = !self.attr_is(w, "frame", "none");
        let attrs = &self.tree[self.wraps[w].node].attrs;
        let mut space = [0.0; 3];
        if frame || attrs.get("data-frame-styles").is_some() {
            let list = self.lengths(w, &self.list(w, "framespacing"));
            if let [side, over, ..] = list[..] {
                space = [side, over, side];
            } else {
                return Err(Refused);
            }
        }
        let padding = self.attr(w, "data-array-padding");
        if !padding.is_empty() {
            let list: Vec<String> = split(&padding).map(str::to_owned).collect();
            let list = self.lengths(w, &list);
            if let [left, right, ..] = list[..] {
                (space[0], space[2]) = (left, right);
            } else {
                return Err(Refused);
            }
        }
        let between = |n: usize| n.checked_sub(1);
        let lines = |list: Vec<String>| {
            let width = |x: &String| if x == "none" { 0.0 } else { LINE };
            list.iter().map(width).collect()
        };
        let table = Table {
            columns,
            container,
            place,
            top,
            frame,
            line: if frame { LINE } else { 0.0 },
            space,
            column_space: self.lengths(w, &self.each(w, "columnspacing", between(columns))),
            row_space: self.lengths(w, &self.each(w, "rowspacing", between(rows))),
            column_lines: lines(self.each(w, "columnlines", between(columns))),
            row_lines: lines(self.each(w, "rowlines", between(rows))),
            ..NONE.clone()
        };
        self.wraps[w].extra = Extra::Table(Box::new(table));
        let widths = self.column_widths(w);
        self.change_table(w, |table| table.widths = widths);
        if self.attr_is(w, "width", "auto") {
            self.fit_table(w);
        }
        self.stretch_columns(w);
        let equal = self.flag(w, "equalrows");
        for i in 0..rows {
            let size = equal.then(|| {
                let full = self.row_height(w);
                let data = self.table_data(w);
                let (h, d) = (data.h[i], data.d[i]);
                [(full + h - d) / 2.0, (full - h + d) / 2.0]
            });
            self.stretch_cells(self.kid(w, i), size);
        }
        self.check()
    }

    /// `getTableData`.
    pub(super) fn table_data(&mut self, w: W) -> &Data {
        if self.table(w).data.is_none() {
            let rows = self.wraps[w].children.clone();
            let mut data = Data {
                h: vec![0.0; rows.len()],
                d: vec![0.0; rows.len()],
                w: vec![0.0; self.table(w).columns],
            };
            let mut percent = Vec::new();
            for (j, &row) in rows.iter().enumerate() {
                for i in 0..self.wraps[row].children.len() {
                    let cell = self.kid(row, i);
                    self.update_sizes(w, (cell, i, j), &mut data, true);
                    let inner = self.kid(cell, 0);
                    let inner = self.bbox(inner);
                    if self.sizes[inner].percent {
                        percent.push((cell, i));
                    }
                }
                let b = self.size_mut(row);
                (b.h, b.d) = (data.h[j], data.d[j]);
            }
            self.change_table(w, |table| {
                table.data = Some(data);
                table.percent_cells.extend(percent);
            });
        }
        static EMPTY: Data = Data {
            h: Vec::new(),
            d: Vec::new(),
            w: Vec::new(),
        };
        self.table(w).data.as_ref().unwrap_or(&EMPTY)
    }

    /// `updateHDW`.
    fn update_sizes(
        &mut self,
        w: W,
        (cell, i, j): (W, usize, usize),
        data: &mut Data,
        widths: bool,
    ) {
        let b = self.bbox(cell);
        let b = self.sizes[b];
        let row = self.wraps[cell].parent.unwrap_or(w);
        let scale = self.size(row).rscale;
        let (mut h, mut d, width) = (b.h * scale, b.d * scale, b.w * scale);
        if self.tree.prop_true(self.wraps[w].node, "useHeight") {
            if h < 0.75 {
                h = 0.75;
            }
            if d < 0.25 {
                d = 0.25;
            }
        }
        let mut align = self.attr(cell, "rowalign");
        if align.is_empty() {
            align = self.attr(row, "rowalign");
        }
        let (th, td) = (&mut data.h[j], &mut data.d[j]);
        match &*align {
            "top" => {
                if h > *th {
                    *td -= h - *th;
                    *th = h;
                }
                if h + d > *th + *td {
                    *td = h + d - *th;
                }
            }
            "bottom" => {
                if d > *td {
                    *th -= d - *td;
                    *td = d;
                }
                if h + d > *th + *td {
                    *th = h + d - *td;
                }
            }
            "center" => {
                if h + d > *th + *td {
                    *td = (h + d) / 2.0;
                    *th = *td;
                }
            }
            _ => {
                if h > *th {
                    *th = h;
                }
                if d > *td {
                    *td = d;
                }
            }
        }
        if widths && width > data.w[i] {
            data.w[i] = width;
        }
    }

    /// `getEqualRowHeight`.
    pub(super) fn row_height(&mut self, w: W) -> f64 {
        let data = self.table_data(w);
        super::layout::max_of(data.h.iter().zip(&data.d).map(|(h, d)| h + d))
    }

    /// `stretchChildren` of a row.
    fn stretch_cells(&mut self, row: W, size: Option<[f64; 2]>) {
        let cells = self.wraps[row].children.clone();
        let inner: Vec<W> = cells.iter().map(|&cell| self.kid(cell, 0)).collect();
        let stretchy: Vec<W> = inner
            .iter()
            .copied()
            .filter(|&child| self.can_stretch(child, V))
            .collect();
        let mut size = size;
        if !stretchy.is_empty() && cells.len() > 1 && size.is_none() {
            let all = stretchy.len() > 1 && stretchy.len() == cells.len();
            let (mut h, mut d) = (0.0, 0.0);
            for &child in &inner {
                let fixed = self.wraps[child].stretch.dir().is_none();
                if all || fixed {
                    let b = if fixed {
                        self.bbox(child)
                    } else {
                        self.bbox_unsaved(child)
                    };
                    let b = self.sizes[b];
                    if b.h > h {
                        h = b.h;
                    }
                    if b.d > d {
                        d = b.d;
                    }
                }
            }
            size = Some([h, d]);
        }
        let Some([h, d]) = size else {
            return;
        };
        for child in stretchy {
            let rscale = self.core_rscale(child);
            let mo = self.core_mo(child);
            self.stretch(mo, &[h * rscale, d * rscale], false);
        }
    }

    /// `stretchColumns`.
    fn stretch_columns(&mut self, w: W) {
        let kinds = self.each(w, "columnwidth", Some(self.table(w).columns));
        for i in 0..self.table(w).columns {
            let width = self.table(w).widths.get(i).copied().flatten();
            let width = width.filter(|w| !w.is_nan());
            self.stretch_column(w, i, width);
            if let Some(width) = width {
                self.break_column(w, i, width, kinds.get(i).map_or("", |k| k));
            }
        }
    }

    fn stretch_column(&mut self, w: W, i: usize, width: Option<f64>) {
        let rows = self.rows(w);
        let cells = (0..rows).filter_map(|j| self.cell(w, j, i));
        let inner: Vec<W> = cells.map(|cell| self.kid(cell, 0)).collect();
        let stretchy: Vec<W> = inner
            .iter()
            .copied()
            .filter(|&child| {
                self.wraps[child].stretch.dir().is_none() && self.can_stretch(child, H)
            })
            .collect();
        let mut width = width;
        if !stretchy.is_empty() && width.is_none() {
            let all = stretchy.len() == rows;
            let mut widest = 0.0;
            for child in inner {
                let fixed = self.wraps[child].stretch.dir().is_none();
                if all || fixed {
                    let b = if fixed {
                        self.bbox(child)
                    } else {
                        self.bbox_unsaved(child)
                    };
                    if self.sizes[b].w > widest {
                        widest = self.sizes[b].w;
                    }
                }
            }
            width = Some(widest);
        }
        let Some(width) = width else {
            return;
        };
        self.table_data(w);
        for child in stretchy {
            let own = self.bbox(child);
            let own = self.sizes[own].w;
            let mo = self.core_mo(child);
            let to = js_max(width, own) / self.core_rscale(child);
            self.stretch(mo, &[to], false);
            let own = self.bbox(child);
            let own = self.sizes[own].w;
            self.change_table(w, |table| {
                if let Some(data) = &mut table.data {
                    if own > data.w[i] {
                        data.w[i] = own;
                    }
                }
            });
        }
    }

    /// `breakColumn`.
    fn break_column(&mut self, w: W, i: usize, width: f64, kind: &str) {
        if !self.breaks_lines() {
            return;
        }
        let mut data = self.table_data(w).clone();
        let mut widest = 0.0;
        for j in 0..self.rows(w) {
            let row = self.kid(w, j);
            if let Some(cell) = self.cell(w, j, i) {
                let b = self.bbox(row);
                let rscale = self.sizes[b].rscale;
                let b = self.bbox(cell);
                if self.sizes[b].w * rscale > width {
                    self.break_to_width(self.kid(cell, 0), width);
                    self.update_sizes(w, (cell, i, j), &mut data, false);
                }
                if self.sizes[b].w * rscale > widest {
                    widest = self.sizes[b].w * rscale;
                }
            }
            let b = self.bbox(row);
            (self.sizes[b].h, self.sizes[b].d) = (data.h[j], data.d[j]);
        }
        let fits = kind == "fit" || kind == "auto" || is_percent(kind);
        self.change_table(w, |table| {
            table.data = Some(data);
            if fits || table.widths[i].is_some_and(|set| widest > set) {
                table.widths[i] = Some(widest);
            }
        });
    }

    /// The width of the lines and spaces between columns, and of those around the table.
    fn between(&self, w: W) -> f64 {
        let table = self.table(w);
        sum(table.column_lines.iter().chain(&table.column_space))
    }

    /// `getColumnWidths`.
    fn column_widths(&mut self, w: W) -> Vec<Option<f64>> {
        let width = self.attr(w, "width").into_owned();
        let columns = self.table(w).columns;
        if self.flag(w, "equalcolumns") {
            let each = if width == "auto" {
                max(&self.table_data(w).w)
            } else if is_percent(&width) {
                f64::NAN
            } else {
                let [left, _, right] = self.table(w).space;
                let rest = self.between(w) + left + right;
                js_max(0.0, self.length(w, &width, 1.0) - rest) / columns.max(1) as f64
            };
            return vec![Some(each); columns];
        }
        let kinds = self.each(w, "columnwidth", Some(columns));
        if width != "auto" && !is_percent(&width) {
            let width = self.length(w, &width, 1.0);
            return self.fixed_widths(w, &kinds, width);
        }
        let own = (width != "auto" && kinds.iter().any(|kind| kind == "fit"))
            .then(|| self.table_data(w).w.clone());
        let each = |(i, kind): (usize, &String)| match &**kind {
            "fit" => None,
            "auto" => own.as_ref().map(|own| own[i]),
            kind if is_percent(kind) => Some(f64::NAN),
            kind => Some(self.length(w, kind, 1.0)),
        };
        kinds.iter().enumerate().map(each).collect()
    }

    /// `getColumnWidthsFixed`.
    fn fixed_widths(&mut self, w: W, kinds: &[String], width: f64) -> Vec<Option<f64>> {
        let count = |name: &str| kinds.iter().filter(|kind| *kind == name).count();
        let (fit, auto) = (count("fit"), count("auto"));
        let n = if fit > 0 { fit } else { auto };
        let own = if n > 0 {
            self.table_data(w).w.clone()
        } else {
            Vec::new()
        };
        let [left, _, right] = self.table(w).space;
        let inner = width - self.between(w) - left - right;
        let mut rest = inner;
        for (i, kind) in kinds.iter().enumerate() {
            rest -= if kind == "fit" || kind == "auto" {
                own[i]
            } else {
                self.length(w, kind, inner)
            };
        }
        let more = if n > 0 && rest > 0.0 {
            rest / n as f64
        } else {
            0.0
        };
        let each = |(i, kind): (usize, &String)| {
            Some(match &**kind {
                "fit" => own[i] + more,
                "auto" => own[i] + if fit == 0 { more } else { 0.0 },
                kind => self.length(w, kind, inner),
            })
        };
        kinds.iter().enumerate().map(each).collect()
    }

    /// `adjustWideTable`.
    fn fit_table(&mut self, w: W) {
        self.table_data(w);
        let pad = self.attr_length(w, "minlabelspacing", 1.0);
        let width = self.container_width(w);
        let right = if self.table_align(w) == "center" {
            pad
        } else {
            0.0
        };
        let width = js_max(width / 10.0, width - pad - right);
        if self.natural_width(w) > width {
            self.shrink_columns(w, width);
        }
    }

    /// `containerWidth`.
    fn container_width(&self, w: W) -> f64 {
        let mut at = Some(w);
        while let Some(w) = at {
            if self.wraps[w].kind == Kind::Mpadded && self.attr_is(w, "data-overflow", "linebreak")
            {
                let width = self.attr(w, "width");
                if !width.starts_with(['-', '+']) && !width.ends_with('%') {
                    return self.length(w, &width, 1.0);
                }
            }
            at = self.wraps[w].parent;
        }
        self.width
    }

    /// How the table is aligned in what holds it, from `getAlignShift`.
    pub(super) fn table_align(&self, w: W) -> String {
        let table = self.table(w);
        let Some(container) = table.container.filter(|_| !table.top) else {
            let first = self.attr(w, "indentalignfirst");
            let align = if first == "indentalign" {
                self.attr(w, "indentalign")
            } else {
                first
            };
            return if align == "auto" {
                "center".to_owned()
            } else {
                align.into_owned()
            };
        };
        // `getChildAlign`.
        let name = match self.wraps[container].kind {
            Kind::Mfrac if self.flag(container, "bevelled") => return "left".to_owned(),
            Kind::Mfrac if table.place == 0 => "numalign",
            Kind::Mfrac => "denomalign",
            Kind::Mpadded => "data-align",
            Kind::Mtd => "columnalign",
            _ => return "left".to_owned(),
        };
        let align = self.attr(container, name);
        if align.is_empty() && name == "data-align" {
            "left".to_owned()
        } else {
            align.into_owned()
        }
    }

    /// `getWrapWidth` of what holds the table.
    pub(super) fn room(&mut self, w: W) -> f64 {
        let table = self.table(w);
        let (Some(container), i) = (table.container, table.place) else {
            return f64::NAN;
        };
        match self.wraps[container].kind {
            Kind::Mfrac if !self.flag(container, "bevelled") => {
                let b = self.bbox(container);
                let width = self.sizes[b].w;
                let line = self.attr_length(container, "linethickness", 1.0);
                let line = if super::layout::some(line) { 0.2 } else { 0.0 };
                let pad = match self.wraps[container].extra {
                    Extra::Frac { pad, .. } => pad,
                    _ => 0.0,
                };
                width - line - 2.0 * pad
            }
            Kind::Mpadded => {
                let b = self.bbox(container);
                self.sizes[b].w
            }
            Kind::Mtd => {
                let row = self.wraps[container].parent;
                let Some(table) = row.and_then(|row| self.wraps[row].parent) else {
                    return f64::NAN;
                };
                let node = self.wraps[container].node;
                let i = self.tree.child_position(node).unwrap_or(0);
                let set = self.table(table).widths.get(i).copied().flatten();
                match set.filter(|set| !set.is_nan()) {
                    Some(set) => set,
                    None => self.table_data(table).w.get(i).copied().unwrap_or(f64::NAN),
                }
            }
            kind => {
                let Some(&child) = self.wraps[container].children.get(i) else {
                    return f64::NAN;
                };
                let b = if kind == Kind::Mfrac {
                    self.outer(child)
                } else {
                    self.bbox(child)
                };
                self.sizes[b].w
            }
        }
    }

    /// `getComputedWidths`.
    pub(super) fn computed_widths(&mut self, w: W) -> Vec<f64> {
        let mut widths = self.table_data(w).w.clone();
        for (width, set) in widths.iter_mut().zip(&self.table(w).widths) {
            if let Some(set) = set.filter(|set| !set.is_nan()) {
                *width = set;
            }
        }
        if self.flag(w, "equalcolumns") {
            let widest = max(&widths);
            widths.fill(widest);
        }
        widths
    }

    /// `naturalWidth`.
    fn natural_width(&mut self, w: W) -> f64 {
        let widths = self.computed_widths(w);
        let table = self.table(w);
        let parts = widths.iter().chain(&table.column_lines);
        sum(parts.chain(&table.column_space)) + 2.0 * table.line + table.space[0] + table.space[2]
    }

    /// `adjustColumnWidths`.
    fn shrink_columns(&mut self, w: W, width: f64) {
        let own = self.table_data(w).w.clone();
        let kinds = self.each(w, "columnwidth", Some(self.table(w).columns));
        let group = |kind: &str| match kind {
            "fit" => 0,
            "auto" => 1,
            kind if is_percent(kind) => 2,
            _ => 3,
        };
        let mut columns: Vec<usize> = (0..kinds.len()).collect();
        columns.sort_by(|&a, &b| {
            group(&kinds[a])
                .cmp(&group(&kinds[b]))
                .then(own[b].total_cmp(&own[a]))
        });
        if columns.is_empty() {
            return;
        }
        let set = self.table(w).widths.clone();
        let mut widths: Vec<f64> = (0..kinds.len())
            .map(|i| set[i].filter(|set| !set.is_nan()).unwrap_or(own[i]))
            .collect();
        let [left, _, right] = self.table(w).space;
        let inner = width - self.between(w) - left - right;
        let over = sum(&widths) - inner;
        let mut taken = 0.0;
        let mut n = 0;
        while n < columns.len() {
            taken += own[columns[n]];
            n += 1;
            if taken != 0.0 && over / taken < BREAK_BELOW {
                break;
            }
        }
        for &i in &columns[..n] {
            widths[i] *= 1.0 - over / taken;
        }
        let widths = widths.into_iter().map(Some).collect();
        self.change_table(w, |table| table.widths = widths);
    }

    /// `getRowHalfSpacing`.
    pub(super) fn half_row_space(&self, w: W) -> Vec<f64> {
        let table = self.table(w);
        let mut space = vec![table.space[1]];
        space.extend(table.row_space.iter().map(|x| x / 2.0));
        space.push(table.space[1]);
        space
    }

    /// `getColumnHalfSpacing`.
    pub(super) fn half_column_space(&self, w: W) -> Vec<f64> {
        let table = self.table(w);
        let mut space = vec![table.space[0]];
        space.extend(table.column_space.iter().map(|x| x / 2.0));
        space.push(table.space[2]);
        space
    }

    /// `getBBoxHD`.
    fn table_height(&mut self, w: W, height: f64) -> [f64; 2] {
        let align = self.attr(w, "align").into_owned();
        let mut parts = split(&align);
        let align = parts.next().unwrap_or("");
        let rows = self.rows(w) as i32;
        let row = match parts.next() {
            None => None,
            Some(row) => {
                let Some(mut i) = parse_int(row) else {
                    self.failed = true;
                    return [0.0; 2];
                };
                if i < 0 {
                    i += rows + 1;
                }
                (i >= 1 && i <= rows).then(|| i as usize - 1)
            }
        };
        let a = params::AXIS_HEIGHT;
        let half = height / 2.0;
        let Some(i) = row else {
            return match align {
                "top" => [0.0, height],
                "bottom" => [height, 0.0],
                "axis" => [half + a, half - a],
                _ => [half, half],
            };
        };
        // `getVerticalPosition`.
        let equal = self.flag(w, "equalrows");
        let full = if equal { self.row_height(w) } else { 0.0 };
        let data = self.table_data(w).clone();
        let space = self.half_row_space(w);
        let table = self.table(w);
        let mut y = table.line;
        for j in 0..i {
            let own = if equal { full } else { data.h[j] + data.d[j] };
            y += space[j] + own + space[j + 1] + table.row_lines[j];
        }
        let (h, d) = if equal {
            (
                (full + data.h[i] - data.d[i]) / 2.0,
                (full - data.h[i] + data.d[i]) / 2.0,
            )
        } else {
            (data.h[i], data.d[i])
        };
        y += match align {
            "center" => space[i] + (h + d) / 2.0,
            "bottom" => space[i] + h + d + space[i + 1],
            "baseline" => space[i] + h,
            "axis" => space[i] + h - 0.25,
            _ => 0.0,
        };
        [y, height - y]
    }

    pub(super) fn compute_table(&mut self, w: W, b: B) {
        let equal = self.flag(w, "equalrows");
        let full = if equal { self.row_height(w) } else { 0.0 };
        self.table_data(w);
        let table = self.table(w);
        let Some(data) = &table.data else {
            return;
        };
        let between = table.row_lines.iter().chain(&table.row_space);
        let mut height = if equal {
            sum(between) + full * self.rows(w) as f64
        } else {
            sum(data.h.iter().chain(&data.d).chain(between))
        };
        height += 2.0 * (table.line + table.space[1]);
        let line = table.line;
        let mut width = self.natural_width(w);
        let set = self.attr(w, "width").into_owned();
        if set != "auto" {
            width = js_max(self.length(w, &set, 0.0) + 2.0 * line, width);
        }
        let [h, d] = self.table_height(w, height);
        let left = self.size(w).l;
        let b = &mut self.sizes[b];
        (b.h, b.d, b.w, b.r) = (h, d, width, 0.0);
        b.l = if left.is_nan() { 0.0 } else { left };
        if !is_percent(&set) {
            self.set_cell_widths(w);
        }
    }

    /// `setColumnPWidths`.
    fn set_cell_widths(&mut self, w: W) {
        for (cell, i) in self.table(w).percent_cells.clone() {
            let width = self.table(w).widths.get(i).copied().flatten();
            if self.set_percent(cell, false, width, true) {
                self.invalidate(cell);
                self.bbox(cell);
            }
        }
    }

    /// `setChildPWidths`.
    pub(super) fn set_table_width(&mut self, w: W, room: f64) -> bool {
        let set = self.attr(w, "width").into_owned();
        if !is_percent(&set) {
            return false;
        }
        self.size_mut(w).percent = false;
        if let Some(container) = self.table(w).container {
            self.size_mut(container).percent = false;
        }
        let b = *self.size(w);
        let mut width = js_max(b.w, self.length(w, &set, js_max(room, b.l + b.w + b.r)));
        if self.flag(w, "data-width-includes-label") {
            width -= b.l + b.r;
        }
        let columns = self.table(w).columns;
        let kinds = if self.flag(w, "equalcolumns") {
            vec![percent(1.0 / columns.max(1) as f64); columns]
        } else {
            self.each(w, "columnwidth", Some(columns))
        };
        let widths = self.fixed_widths(w, &kinds, width);
        self.change_table(w, |table| table.widths = widths);
        let full = self.natural_width(w);
        self.change_table(w, |table| table.full_width = full);
        if self.table(w).top {
            self.size_mut(w).w = full;
        }
        self.set_cell_widths(w);
        if full != b.w {
            if let Some(parent) = self.wraps[w].parent {
                self.invalidate(parent);
            }
        }
        full != b.w
    }
}
