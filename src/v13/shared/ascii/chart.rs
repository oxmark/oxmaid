//! What the chart diagrams' text renderers share: `packages/shared/src/ascii/chart.ts`.

use super::diagram::text_of;
use crate::v13::core::ascii::{cell, draw_text, Canvas};
use crate::v13::core::svg::escape::{js_max, js_min, js_round};
use crate::v13::core::text::MeasuredLabel;

/// `chartLabel`: a label's lines as one row.
pub(crate) fn chart_label(label: &MeasuredLabel) -> String {
    let lines: Vec<String> = (0..label.lines.len()).map(|i| text_of(label, i)).collect();
    lines.join(" ")
}

/// `drawMeasuredLabel` and `ChartGrid.label`: a label's lines from (x, y), and the row after
/// the last one.
pub(crate) fn draw_label(canvas: &mut Canvas, x: i64, y: i64, label: &MeasuredLabel) -> i64 {
    for i in 0..label.lines.len() {
        let indent = cell(label.indents.get(i).copied().unwrap_or(0.0));
        draw_text(canvas, x + indent, y + i as i64, &text_of(label, i));
    }
    y + label.lines.len() as i64
}

/// `scaledBar`: a share of `capacity` cells, a dot for a positive one under a cell.
pub(crate) fn scaled_bar(share: f64, capacity: i64, ascii: bool) -> String {
    let count = js_round(js_max(0.0, js_min(1.0, share)) * capacity as f64);
    if count == 0.0 && share > 0.0 {
        return ".".to_string();
    }
    (if ascii { "#" } else { "█" }).repeat(count as usize)
}
