//! The ishikawa's text output, `src/ascii.ts` and `src/ascii/outline.ts`: the effect in a box,
//! its causes a tree outline hanging from it.

use super::render::{collapse, plain_label};
use super::IshikawaModel;
use crate::v13::core::ascii::{
    arm_of, cell_width, draw_box, draw_text, glyph_for, BoxOptions, Canvas, CellRect, DOWN, LEFT,
    RIGHT,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::text::label_source;
use crate::v13::shared::ascii::{ascii_bullet, cell_label, markdown_always, text_of, widest};
use crate::Result;

/// The columns between the box's border and its text, and before the outline's trunk.
const TRUNK: i64 = 2;

pub(crate) fn ascii(model: &IshikawaModel, ctx: &RenderContext<'_>) -> Result<String> {
    let title = model
        .title
        .as_deref()
        .map(collapse)
        .filter(|t| !t.is_empty());
    let Some(effect) = &model.effect else {
        return Ok(title.unwrap_or_default());
    };
    let glyphs = ctx.ascii.glyphs();
    let always = markdown_always(ctx.config);
    let plain = |text: &str| -> String {
        let source = label_source(text, false, always);
        let label = cell_label(&source, f64::INFINITY, Some(&ctx.inline));
        if ctx.ascii.ascii && label.left {
            let lines: Vec<String> = (0..label.lines.len())
                .map(|i| ascii_bullet(&text_of(&label, i)))
                .collect();
            return collapse(&lines.join(" "));
        }
        plain_label(&label)
    };
    let head = plain(effect);
    let mut canvas = Canvas::new();
    let rect = CellRect::new(0, 0, cell_width(&head) + 2 * TRUNK, 3);
    draw_box(&mut canvas, glyphs, &rect, &BoxOptions::default());
    draw_text(&mut canvas, TRUNK, 1, &head);
    if !model.causes.is_empty() {
        let arms = arm_of(LEFT, 1) | arm_of(RIGHT, 1) | arm_of(DOWN, 1);
        if let Some(g) = glyph_for(arms, glyphs) {
            canvas.set(TRUNK, 2, g);
        }
    }
    let mut lines = canvas.lines()?;
    let (tee, end, bar) = if ctx.ascii.ascii {
        ("|-- ", "`-- ", "|   ")
    } else {
        ("├── ", "└── ", "│   ")
    };
    // Each cause with its depth and whether it is its parent's last; `prefixes` holds the
    // connectors of the causes above, by depth.
    let mut prefixes = vec![" ".repeat(TRUNK as usize)];
    let mut stack: Vec<(usize, usize, bool)> = Vec::new();
    let push = |stack: &mut Vec<_>, causes: &[usize], depth: usize| {
        for (i, &c) in causes.iter().rev().enumerate() {
            stack.push((c, depth, i == 0));
        }
    };
    push(&mut stack, &model.causes, 0);
    while let Some((c, depth, last)) = stack.pop() {
        let cause = &model.arena[c];
        let prefix = &prefixes[depth];
        let line = format!(
            "{prefix}{}{}",
            if last { end } else { tee },
            plain(&cause.text)
        );
        let next = format!("{prefix}{}", if last { "    " } else { bar });
        lines.push(line.trim_end_matches(is_js_space).to_string());
        prefixes.truncate(depth + 1);
        prefixes.push(next);
        push(&mut stack, &cause.causes, depth + 1);
    }
    if let Some(title) = title {
        let room = (widest(&lines) - cell_width(&title)).div_euclid(2).max(0);
        lines.insert(0, " ".repeat(room as usize) + &title);
    }
    Ok(lines.join("\n"))
}
