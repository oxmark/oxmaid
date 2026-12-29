//! The packet's text output, `src/ascii.ts` and `src/ascii/draw.ts`: each row a run of boxes
//! sharing borders, two columns a bit, the title centred below.

use super::{packet_config, PacketModel, PacketPiece};
use crate::v13::core::ascii::{cell_width, draw_box, draw_text, BoxOptions, Canvas, CellRect};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::js_number;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{label_source, MeasuredLabel};
use crate::v13::shared::ascii::{
    cell_label, centred_title_lines, cut, markdown_always, text_of, widest,
};
use crate::Result;

/// Columns a bit takes; a piece of `n` bits is `COLUMNS * n + 1` wide, borders included.
const COLUMNS: i64 = 2;

/// `bitNumbers`: a one-bit piece's number centred over its cell, a wider piece's leading bit
/// from its first cell and trailing bit up to its last.
fn bit_numbers(p: &PacketPiece, x: i64, bits: i64, descending: bool, out: &mut Vec<(i64, String)>) {
    let (leading, trailing) = if descending {
        (p.end, p.start)
    } else {
        (p.start, p.end)
    };
    let first = x + 1;
    let last = x + COLUMNS * bits - 1;
    let text = js_number(leading);
    if bits == 1 {
        out.push(((first - (text.len() as i64 - 1) / 2).max(0), text));
        return;
    }
    out.push((first, text));
    let text = js_number(trailing);
    out.push((last - text.len() as i64 + 1, text));
}

pub(crate) fn ascii(model: &PacketModel, ctx: &RenderContext<'_>) -> Result<String> {
    let config = packet_config(ctx.config);
    let glyphs = ctx.ascii.glyphs();
    let mark = if glyphs.unicode { "…" } else { "~" };
    let always = markdown_always(ctx.config);
    let measure = |text: &str, markdown: bool| -> MeasuredLabel {
        let source = label_source(text, markdown, always);
        cell_label(&source, f64::INFINITY, Some(&ctx.inline))
    };
    let lines_of = |label: &MeasuredLabel| -> Vec<String> {
        (0..label.lines.len()).map(|i| text_of(label, i)).collect()
    };
    // A label is one line in text: its lines join with a space.
    let labels: Vec<String> = model
        .fields
        .iter()
        .map(|f| {
            let text = match f.label.as_str() {
                l if f.markdown && l.len() >= 2 => &l[1..l.len() - 1],
                l => l,
            };
            let joined = lines_of(&measure(text, f.markdown)).join(" ");
            js_trim(&joined).to_string()
        })
        .collect();
    let pad = i64::from(ctx.ascii.roomy);
    let box_height = 3 + 2 * pad;
    // Without bit numbers the rows share their borders; with them, a line of numbers sits
    // above each row's boxes.
    let (stride, first_line) = if config.show_bits {
        (box_height + 1, 1)
    } else {
        (box_height - 1, 0)
    };
    let mut canvas = Canvas::new();
    for (r, pieces) in model.rows.iter().enumerate() {
        let y = r as i64 * stride + first_line;
        let mut numbers = Vec::new();
        for p in pieces {
            let bits = p.end - p.start + 1.0;
            let first = p.start % model.bits_per_row;
            let column = if config.descending {
                model.bits_per_row - first - bits
            } else {
                first
            };
            let x = (column as i64).saturating_mul(COLUMNS);
            let bits = bits as i64;
            let width = bits.saturating_mul(COLUMNS).saturating_add(1);
            let rect = CellRect::new(x, y, width, box_height);
            draw_box(&mut canvas, glyphs, &rect, &BoxOptions::default());
            let inner = width - 2;
            let label = cut(&labels[p.field], inner, mark, false);
            if !label.is_empty() {
                let left = x + 1 + (inner - cell_width(&label)).div_euclid(2);
                draw_text(&mut canvas, left, y + 1 + pad, &label);
            }
            if config.show_bits {
                bit_numbers(p, x, bits, config.descending, &mut numbers);
            }
        }
        // A number that would touch the one drawn before it is left out.
        numbers.sort_by_key(|n| n.0);
        let mut next_free = 0;
        for (x, text) in numbers {
            if x >= next_free {
                draw_text(&mut canvas, x, y - 1, &text);
                next_free = x + text.len() as i64 + 1;
            }
        }
    }
    let mut lines = canvas.lines()?;
    if let Some(title) = model.title.as_deref().filter(|t| !t.is_empty()) {
        let raw: Vec<String> = lines_of(&measure(title, false))
            .iter()
            .map(|l| js_trim(l).to_string())
            .collect();
        let width = widest(&lines);
        lines.extend(centred_title_lines(&raw, width, ctx.ascii.max_width));
    }
    Ok(lines.join("\n"))
}
