//! Draws a laid-out railroad diagram: per rule its definition, name, markers and lead tracks.
//!
//! Ports `src/render/{render,paint}.ts` of `@mermaid-js/diagram-railroad`.

use super::layout::{
    keeps_spaces, layout, Expr, Layout, PlacedText, RuleLayout, Segment, TrackPath, COLOUR_KEYS,
    SPECIAL_DASH,
};
use super::{NodeKind, RailroadModel};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{num, translate, Attr, PathBuilder, SvgWriter};
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};

// Colour key indices into `COLOUR_KEYS`.
const TERMINAL_FILL: usize = 0;
const NON_TERMINAL_FILL: usize = 3;
const NON_TERMINAL_STROKE: usize = 4;
const NON_TERMINAL_TEXT: usize = 5;
const LINE_COLOR: usize = 6;
const MARKER_FILL: usize = 7;
const SPECIAL_FILL: usize = 8;
const SPECIAL_STROKE: usize = 9;
const RULE_NAME_COLOR: usize = 10;

/// `BOX_PAINT`: a boxed kind's fill, stroke and text keys.
fn box_paint(kind: NodeKind) -> Option<[usize; 3]> {
    match kind {
        NodeKind::Terminal => Some([TERMINAL_FILL, TERMINAL_FILL + 1, TERMINAL_FILL + 2]),
        NodeKind::Nonterminal => Some([NON_TERMINAL_FILL, NON_TERMINAL_STROKE, NON_TERMINAL_TEXT]),
        NodeKind::Special => Some([SPECIAL_FILL, SPECIAL_STROKE, NON_TERMINAL_TEXT]),
        _ => None,
    }
}

/// `paints`: the colours of the keys the layout draws with, read in `keysOf`'s order.
fn paints(ctx: &RenderContext<'_>, l: &Layout<'_>) -> Vec<String> {
    let mut keys: Vec<usize> = Vec::new();
    let add = |k: usize, keys: &mut Vec<usize>| {
        if !keys.contains(&k) {
            keys.push(k);
        }
    };
    if !l.rules.is_empty() {
        for k in [RULE_NAME_COLOR, MARKER_FILL, LINE_COLOR] {
            add(k, &mut keys);
        }
    }
    let mut stack: Vec<&Expr<'_>> = l.rules.iter().map(|r| &r.definition).collect();
    while let Some(e) = stack.pop() {
        if let Some(b) = box_paint(e.kind) {
            for k in b {
                add(k, &mut keys);
            }
        }
        stack.extend(e.children.iter());
    }
    let mut out = vec![String::new(); COLOUR_KEYS.len()];
    for k in keys {
        out[k] = match &l.config.colours[k] {
            Some(c) => c.clone(),
            None => ctx.theme.color(COLOUR_KEYS[k].1),
        };
    }
    out
}

/// `renderRailroad`, after `layoutRailroad`.
pub(crate) fn render(model: &RailroadModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut w = SvgWriter::new();
    let family = match &l.config.font_family {
        Some(f) => f.clone(),
        None => ctx.theme.font("fontFamily"),
    };
    let size: Attr<'_> = match l.config.font_size {
        Some(s) => s.into(),
        None => ctx.theme.length("fontSize").into(),
    };
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "railroad railroad-diagram",
            role_description: Some(model.notation.name()),
            view_box: [b.x, b.y, b.width, b.height],
            max_width: l.config.use_max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", family.as_str().into()),
                ("font-size", size),
                ("stroke-width", l.config.lengths.stroke_width.into()),
            ],
        },
    );
    for rule in &l.rules {
        draw_rule(&paint, rule, &mut w);
    }
    w.close();
    w.finish()
}

fn draw_rule(paint: &[String], rule: &RuleLayout<'_>, w: &mut SvgWriter) {
    w.open(
        "g",
        &[
            ("class", "railroad-rule".into()),
            ("data-id", rule.ast.into()),
            ("data-ast", rule.ast.into()),
            ("transform", translate(0.0, rule.origin_y).into()),
        ],
    );
    let def = &rule.definition;
    w.open("g", &[("transform", translate(def.x, def.y).into())]);
    draw_expression(paint, def, false, w);
    w.close();
    w.open("g", &[("class", "railroad-rule-name-group".into())]);
    draw_text(
        w,
        &rule.label,
        rule.ast,
        &[
            ("class", "railroad-rule-name".into()),
            ("font-weight", "bold".into()),
            ("fill", paint[RULE_NAME_COLOR].as_str().into()),
        ],
    );
    w.close();
    for (class, m) in [("railroad-start", &rule.start), ("railroad-end", &rule.end)] {
        w.open("g", &[("class", class.into())]);
        w.leaf(
            "circle",
            &[
                ("cx", m.cx.into()),
                ("cy", m.cy.into()),
                ("r", m.r.into()),
                ("fill", paint[MARKER_FILL].as_str().into()),
            ],
        );
        w.close();
    }
    draw_track(paint, &rule.lead_in, w);
    draw_track(paint, &rule.lead_out, w);
    w.close();
}

fn draw_expression(paint: &[String], e: &Expr<'_>, translated: bool, w: &mut SvgWriter) {
    w.open(
        "g",
        &[
            ("class", format!("railroad-{}", e.kind.name()).into()),
            ("data-id", e.ast.into()),
            ("data-ast", e.ast.into()),
            (
                "transform",
                if translated {
                    translate(e.x, e.y).into()
                } else {
                    Attr::None
                },
            ),
        ],
    );
    let mut next = 0;
    for (i, c) in e.children.iter().enumerate() {
        draw_expression(paint, c, true, w);
        let end = next + e.paths_after.get(i).copied().unwrap_or(0);
        while next < end && next < e.paths.len() {
            draw_track(paint, &e.paths[next], w);
            next += 1;
        }
    }
    while next < e.paths.len() {
        draw_track(paint, &e.paths[next], w);
        next += 1;
    }
    if let (Some(bx), Some(text), Some([fill, stroke, ink])) =
        (&e.r#box, &e.text, box_paint(e.kind))
    {
        let r = (bx.corner_radius > 0.0).then_some(bx.corner_radius);
        let dash = bx
            .dash
            .then(|| format!("{},{}", num(SPECIAL_DASH[0]), num(SPECIAL_DASH[1])));
        w.leaf(
            "rect",
            &[
                ("x", 0.0.into()),
                ("y", 0.0.into()),
                ("width", bx.width.into()),
                ("height", bx.height.into()),
                ("rx", r.into()),
                ("ry", r.into()),
                ("fill", paint[fill].as_str().into()),
                ("stroke", paint[stroke].as_str().into()),
                ("stroke-dasharray", dash.into()),
            ],
        );
        let literal = e.kind == NodeKind::Terminal && keeps_spaces(&text.text);
        draw_text(
            w,
            text,
            e.ast,
            &[
                ("fill", paint[ink].as_str().into()),
                ("xml:space", literal.then_some("preserve").into()),
            ],
        );
    }
    w.close();
}

fn draw_text(w: &mut SvgWriter, t: &PlacedText, id: &str, attrs: &[(&str, Attr<'_>)]) {
    let mut a: Vec<(&str, Attr<'_>)> = attrs.to_vec();
    a.push(("data-id", id.into()));
    if let Some(label) = &t.label {
        w.label(label, t.x, t.y, &a);
        return;
    }
    a.push(("x", t.x.into()));
    a.push(("y", t.y.into()));
    a.push(("text-anchor", t.centred.then_some("middle").into()));
    a.push(("dominant-baseline", t.centred.then_some("middle").into()));
    w.open("text", &a);
    w.text(&t.text);
    w.close();
}

fn draw_track(paint: &[String], track: &TrackPath, w: &mut SvgWriter) {
    let mut d = PathBuilder::new();
    d.move_to(track.start.0, track.start.1);
    for s in &track.segments {
        match *s {
            Segment::Line(x, y) => d.line_to(x, y),
            Segment::Arc(r, sweep, x, y) => d.arc_to(r, r, 0.0, false, sweep, x, y),
        };
    }
    w.leaf(
        "path",
        &[
            ("class", "railroad-line".into()),
            ("d", d.done().into()),
            ("fill", "none".into()),
            ("stroke", paint[LINE_COLOR].as_str().into()),
        ],
    );
}
