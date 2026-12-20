//! Draws a laid-out packet diagram. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-packet`.

use super::layout::{layout, PieceLayout, Role};
use super::PacketModel;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{js_number, Attr, SvgWriter};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

/// `PALETTE_LIMIT`.
const PALETTE_LIMIT: usize = 12;

/// `Paints`.
struct Paints {
    fills: Vec<String>,
    strokes: Vec<String>,
    label: String,
    start_byte: String,
    end_byte: String,
    title: Option<String>,
}

impl Paints {
    fn pick(list: &[String], field: usize) -> &str {
        if list.len() == 1 {
            &list[0]
        } else {
            &list[field % PALETTE_LIMIT]
        }
    }
}

/// `paints`.
fn paints(ctx: &RenderContext<'_>, fields: usize, titled: bool) -> Paints {
    let theme = &ctx.theme;
    let slots = if theme.value("packetSlotColors") == "true" {
        fields.min(PALETTE_LIMIT)
    } else {
        0
    };
    let read = |one: &str, slot: &str| -> Vec<String> {
        if slots == 0 {
            vec![theme.color(one)]
        } else {
            (0..slots)
                .map(|n| theme.color(&format!("{slot}{n}")))
                .collect()
        }
    };
    let fills = read("packetBlockFillColor", "packetBlockFill");
    let strokes = read("packetBlockStrokeColor", "packetBlockStroke");
    Paints {
        fills,
        strokes,
        label: theme.color("packetLabelColor"),
        start_byte: theme.color("packetStartByteColor"),
        end_byte: theme.color("packetEndByteColor"),
        title: titled.then(|| theme.color("packetTitleColor")),
    }
}

/// `layoutPacket`, then `renderPacket`.
pub(crate) fn render(model: &PacketModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, model.fields.len(), l.title.is_some());
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "packet",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("packet.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("fill", paint.label.as_str().into()),
                ("font-size", l.byte_size.into()),
                ("stroke-width", l.stroke_width.into()),
            ],
        },
    );
    for row in &l.rows {
        w.open("g", &[]);
        for p in row {
            draw_piece(model, &paint, p, &mut w);
        }
        w.close();
    }
    if let Some(t) = &l.title {
        w.label(
            &t.text,
            t.centre_x(),
            t.centre_y(),
            &[
                ("class", "packetTitle".into()),
                ("fill", paint.title.as_deref().into()),
                ("font-size", t.font_size.into()),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_piece(model: &PacketModel, paint: &Paints, p: &PieceLayout, w: &mut SvgWriter) {
    let field = &model.fields[p.field];
    let id = format!("{}-{}", js_number(field.start), js_number(field.end));
    let rect: [(&str, Attr<'_>); 9] = [
        ("class", "packetBlock".into()),
        ("data-id", id.as_str().into()),
        (
            "data-ast",
            if p.first {
                field.ast_id.as_str().into()
            } else {
                Attr::None
            },
        ),
        ("x", p.bx.x.into()),
        ("y", p.bx.y.into()),
        ("width", p.bx.width.into()),
        ("height", p.bx.height.into()),
        ("fill", Paints::pick(&paint.fills, p.field).into()),
        ("stroke", Paints::pick(&paint.strokes, p.field).into()),
    ];
    let full = p.label.full_text.as_deref();
    if let Some(full) = full {
        w.open("rect", &rect);
        w.open("title", &[]);
        w.text(full);
        w.close();
        w.close();
    } else {
        w.leaf("rect", &rect);
    }
    w.label(
        &p.label.text,
        p.label.centre_x(),
        p.label.centre_y(),
        &[
            ("class", "packetLabel".into()),
            ("font-size", p.label.font_size.into()),
            (
                "pointer-events",
                if full.is_some() {
                    "none".into()
                } else {
                    Attr::None
                },
            ),
        ],
    );
    for n in &p.bit_numbers {
        let start = n.role == Role::Start;
        w.open(
            "text",
            &[
                (
                    "class",
                    if start {
                        "packetByte start"
                    } else {
                        "packetByte end"
                    }
                    .into(),
                ),
                ("x", n.x.into()),
                ("y", n.y.into()),
                ("text-anchor", n.anchor.name().into()),
                (
                    "fill",
                    if start {
                        paint.start_byte.as_str()
                    } else {
                        paint.end_byte.as_str()
                    }
                    .into(),
                ),
            ],
        );
        w.text(&n.text);
        w.close();
    }
}
