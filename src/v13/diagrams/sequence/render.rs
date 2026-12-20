//! Draws a laid-out sequence diagram: `src/render/render.ts` and `src/render/paint.ts`.
//! Sections are drawn in v12's stacking order: participant boxes and `rect` blocks at the
//! back, then participants with their lifelines, activations, fragment frames, notes and
//! messages.

use std::collections::HashMap;

use super::arrows::{draw_central, draw_message_line, draw_number, points_attr, MessagePaint};
use super::layout::{layout, BoxLayout, FragmentLayout, ParticipantLayout, SequenceLayout};
use super::symbols::{draw_symbol, ActorPaint, SymbolScene, Tint};
use super::SequenceModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{check_css_color, check_font_family, js_trim};
use crate::v13::core::svg::{js_number, Attr, SvgWriter};
use crate::v13::core::text::{FontKey, MeasuredLabel};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const FRAME_STROKE: f64 = 2.0;
const FRAME_DASH: &str = "2, 2";
const SECTION_DASH: &str = "3, 3";
const TAB_CUT: f64 = 7.0;
const TAB_SLANT: f64 = 1.2;
const LIFELINE_STROKE: f64 = 2.0;

/// Font attributes of a section's group: those that differ from the root's.
#[derive(Default)]
struct FontAttrs {
    family: Option<String>,
    size: Option<f64>,
    weight: Option<String>,
}

impl FontAttrs {
    fn of(f: &FontKey, family: &str, size: f64) -> FontAttrs {
        FontAttrs {
            family: if f.family == family {
                None
            } else {
                check_font_family(&f.family)
            },
            size: (f.size != size).then_some(f.size),
            weight: (f.weight != 400.0).then(|| js_number(f.weight)),
        }
    }

    fn push<'a>(&'a self, attrs: &mut Vec<(&'a str, Attr<'a>)>) {
        attrs.push(("font-family", self.family.as_deref().into()));
        attrs.push(("font-size", self.size.into()));
        attrs.push(("font-weight", self.weight.as_deref().into()));
    }
}

struct NotePaint {
    fill: String,
    stroke: String,
    text: String,
}

struct FramePaint {
    line: String,
    tab_fill: String,
    tab_text: String,
    title: String,
}

struct ActivationPaint {
    fill: String,
    stroke: String,
    opaque: String,
}

/// `Paints`.
struct Paints {
    actor: ActorPaint,
    signal_line: String,
    signal_text: String,
    number: Option<(String, String)>,
    note: Option<NotePaint>,
    frame: Option<FramePaint>,
    activation: Option<ActivationPaint>,
    boxed: Option<(String, String)>,
    rect: Option<String>,
    title: Option<String>,
    shadow: Option<String>,
    border: Vec<String>,
    bkg: Vec<String>,
    actor_font: FontAttrs,
    message_font: FontAttrs,
    note_font: FontAttrs,
}

impl Paints {
    /// `paletteSlots`: the palette slot of the `order`-th participant.
    fn slot_of(&self, order: usize) -> Option<Tint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(Tint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[order % self.bkg.len()].clone()),
        })
    }
}

fn paints(ctx: &RenderContext<'_>, l: &SequenceLayout<'_>) -> Paints {
    let theme = &ctx.theme;
    let family = theme.value("fontFamily");
    let size = theme.number("fontSize");
    let f = &l.fonts;
    let actor = ActorPaint {
        fill: theme.color("actorBkg"),
        stroke: theme.color("actorBorder"),
        stroke_width: theme.length("strokeWidth"),
        text: theme.color("actorTextColor"),
        line: theme.color("actorLineColor"),
        radius: theme.number("actorRadius"),
    };
    let signal_line = theme.color("signalColor");
    let signal_text = theme.color("signalTextColor");
    let number = l.messages.iter().any(|m| m.number.is_some()).then(|| {
        (
            theme.color("signalColor"),
            theme.color("sequenceNumberColor"),
        )
    });
    let note = (!l.notes.is_empty()).then(|| NotePaint {
        fill: theme.color("noteBkgColor"),
        stroke: theme.color("noteBorderColor"),
        text: theme.color("noteTextColor"),
    });
    let frame = (!l.fragments.is_empty()).then(|| FramePaint {
        line: theme.color("labelBoxBorderColor"),
        tab_fill: theme.color("labelBoxBkgColor"),
        tab_text: theme.color("labelTextColor"),
        title: theme.color("loopTextColor"),
    });
    let activation = (!l.activations.is_empty()).then(|| ActivationPaint {
        fill: theme.color("activationBkgColor"),
        stroke: theme.color("activationBorderColor"),
        opaque: theme.color("mainBkg"),
    });
    let boxed =
        (!l.boxes.is_empty()).then(|| (theme.color("nodeBorder"), theme.color("textColor")));
    let rect = l
        .rects
        .iter()
        .any(|r| {
            let c = &r.rect_stmt.color;
            js_trim(c).is_empty() || check_css_color(c).is_none()
        })
        .then(|| theme.color("rectBkgColor"));
    let title = l.title.as_ref().map(|_| theme.color("textColor"));
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    Paints {
        actor,
        signal_line,
        signal_text,
        number,
        note,
        frame,
        activation,
        boxed,
        rect,
        title,
        shadow,
        border: theme.palette("borderColorArray"),
        bkg: theme.palette("bkgColorArray"),
        actor_font: FontAttrs::of(&f.actor, &family, size),
        message_font: FontAttrs::of(&f.message, &family, size),
        note_font: FontAttrs::of(&f.note, &family, size),
    }
}

/// An author colour (`rect`, `box`), checked; a refused one takes `fallback`.
fn author_color(color: &str, fallback: &str) -> String {
    if js_trim(color).is_empty() {
        return fallback.to_string();
    }
    check_css_color(color).map_or_else(|| fallback.to_string(), str::to_string)
}

/// A multi-line label's lines at the edge `messageAlign` or `noteAlign` names.
fn aligned(text: &MeasuredLabel, align: Option<&Value>) -> Option<MeasuredLabel> {
    if text.lines.len() < 2 {
        return None;
    }
    match align.and_then(Value::as_str) {
        Some("left") => {
            let mut t = text.clone();
            t.left = true;
            Some(t)
        }
        Some("right") => {
            let mut t = text.clone();
            t.left = true;
            t.indents = text
                .widths
                .iter()
                .enumerate()
                .map(|(i, w)| text.width - w + text.indents.get(i).copied().unwrap_or(0.0))
                .collect();
            Some(t)
        }
        _ => None,
    }
}

/// `layoutSequence`, then `renderSequence`.
pub(crate) fn render(model: &SequenceModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut w = SvgWriter::new();
    // The root.
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let b = l.bounds;
    let max_width = ctx.config.at("sequence.useMaxWidth") != Some(&Value::Bool(false));
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "sequence",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("font-size", font_size.as_str().into()),
            ],
        },
    );
    let seq = ctx.config.at("sequence").and_then(Value::as_obj);
    if !l.boxes.is_empty() {
        draw_boxes(&mut w, &l.boxes, &paint);
    }
    if !l.rects.is_empty() {
        w.open("g", &[("class", "rects".into())]);
        for r in &l.rects {
            let fill = author_color(&r.rect_stmt.color, paint.rect.as_deref().unwrap_or("none"));
            let ast = r.rect_stmt.ast.as_str();
            w.leaf(
                "rect",
                &[
                    ("class", "rect".into()),
                    ("data-id", ast.into()),
                    ("data-ast", ast.into()),
                    ("x", r.rect.x.into()),
                    ("y", r.rect.y.into()),
                    ("width", r.rect.width.into()),
                    ("height", r.rect.height.into()),
                    ("fill", fill.into()),
                ],
            );
        }
        w.close();
    }
    // Participants.
    let mut attrs: Vec<(&str, Attr<'_>)> = vec![("class", "participants".into())];
    paint.actor_font.push(&mut attrs);
    w.open("g", &attrs);
    for p in &l.participants {
        draw_participant(&mut w, model, p, &paint);
    }
    w.close();
    if let (false, Some(a)) = (l.activations.is_empty(), paint.activation.as_ref()) {
        w.open("g", &[("class", "activations".into())]);
        for bar in &l.activations {
            let order = model
                .participants
                .iter()
                .position(|p| p.id == bar.participant)
                .unwrap_or(0);
            let tint = paint.slot_of(order);
            let fill = match &tint {
                Some(t) => t.fill.clone().unwrap_or_else(|| a.opaque.clone()),
                None => a.fill.clone(),
            };
            let stroke = tint
                .as_ref()
                .map_or_else(|| a.stroke.clone(), |t| t.stroke.clone());
            let class = format!("activation{}", bar.depth % 3);
            w.leaf(
                "rect",
                &[
                    ("class", class.into()),
                    (
                        "data-id",
                        bar.ast.or(bar.message).unwrap_or(bar.participant).into(),
                    ),
                    ("data-ast", bar.ast.into()),
                    ("data-color-id", tint.as_ref().map(|t| t.id.as_str()).into()),
                    ("x", bar.rect.x.into()),
                    ("y", bar.rect.y.into()),
                    ("width", bar.rect.width.into()),
                    ("height", bar.rect.height.into()),
                    ("fill", fill.into()),
                    ("stroke", stroke.into()),
                ],
            );
        }
        w.close();
    }
    if !l.fragments.is_empty() {
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![("class", "fragments".into())];
        paint.message_font.push(&mut attrs);
        w.open("g", &attrs);
        for f in &l.fragments {
            draw_fragment(&mut w, f, &paint);
        }
        w.close();
    }
    if let (false, Some(note)) = (l.notes.is_empty(), paint.note.as_ref()) {
        let align = seq.and_then(|s| s.get("noteAlign"));
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![("class", "notes".into())];
        paint.note_font.push(&mut attrs);
        w.open("g", &attrs);
        for n in &l.notes {
            let ast = n.note.ast.as_str();
            let class = format!("note-{}", n.note.placement.name());
            w.open(
                "g",
                &[
                    ("class", class.into()),
                    ("data-id", ast.into()),
                    ("data-ast", ast.into()),
                ],
            );
            w.leaf(
                "rect",
                &[
                    ("class", "note".into()),
                    ("x", n.rect.x.into()),
                    ("y", n.rect.y.into()),
                    ("width", n.rect.width.into()),
                    ("height", n.rect.height.into()),
                    ("fill", note.fill.as_str().into()),
                    ("stroke", note.stroke.as_str().into()),
                    ("filter", paint.shadow.as_deref().into()),
                ],
            );
            let text = aligned(&n.label.text, align);
            w.label(
                text.as_ref().unwrap_or(&n.label.text),
                n.label.cx(),
                n.label.cy(),
                &[
                    ("class", "noteText".into()),
                    ("data-id", ast.into()),
                    ("fill", note.text.as_str().into()),
                ],
            );
            w.close();
        }
        w.close();
    }
    // Messages.
    let right_angles = seq.and_then(|s| s.get("rightAngles")) == Some(&Value::Bool(true));
    let align = seq.and_then(|s| s.get("messageAlign"));
    let lifelines: HashMap<&str, f64> = l
        .participants
        .iter()
        .filter_map(|p| {
            model
                .participants
                .get(p.index)
                .map(|part| (part.id.as_str(), p.lifeline_x))
        })
        .collect();
    let mp = MessagePaint {
        line: &paint.signal_line,
        number: paint.number.as_ref(),
    };
    let mut attrs: Vec<(&str, Attr<'_>)> = vec![("class", "messages".into())];
    paint.message_font.push(&mut attrs);
    w.open("g", &attrs);
    for m in &l.messages {
        let ast = m.msg.ast.as_str();
        w.open(
            "g",
            &[
                ("class", "message".into()),
                ("data-id", ast.into()),
                ("data-ast", ast.into()),
            ],
        );
        if let Some(label) = &m.label {
            let text = aligned(&label.text, align);
            w.label(
                text.as_ref().unwrap_or(&label.text),
                label.cx(),
                label.cy(),
                &[
                    ("class", "messageText".into()),
                    ("data-id", ast.into()),
                    ("fill", paint.signal_text.as_str().into()),
                ],
            );
        }
        draw_message_line(&mut w, m, right_angles, &mp);
        draw_central(&mut w, m, &lifelines, &paint.signal_line);
        draw_number(&mut w, m, &mp);
        w.close();
    }
    w.close();
    if let (Some(t), Some(fill)) = (&l.title, &paint.title) {
        w.label(
            &t.text,
            t.cx(),
            t.cy(),
            &[
                ("class", "sequenceTitle".into()),
                ("fill", fill.as_str().into()),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_boxes(w: &mut SvgWriter, boxes: &[BoxLayout<'_>], paint: &Paints) {
    let Some((stroke, text)) = paint.boxed.as_ref() else {
        return;
    };
    w.open("g", &[("class", "boxes".into())]);
    for b in boxes {
        let ast = b.seq_box.ast.as_str();
        w.open(
            "g",
            &[
                ("class", "box".into()),
                ("data-id", ast.into()),
                ("data-ast", ast.into()),
            ],
        );
        let fill = b
            .seq_box
            .color
            .as_deref()
            .map_or_else(|| "none".to_string(), |c| author_color(c, "none"));
        w.leaf(
            "rect",
            &[
                ("class", "rect".into()),
                ("x", b.rect.x.into()),
                ("y", b.rect.y.into()),
                ("width", b.rect.width.into()),
                ("height", b.rect.height.into()),
                ("fill", fill.into()),
                ("stroke", stroke.as_str().into()),
                ("filter", paint.shadow.as_deref().into()),
            ],
        );
        if let Some(label) = &b.label {
            let mut attrs: Vec<(&str, Attr<'_>)> = vec![
                ("class", "text".into()),
                ("data-id", ast.into()),
                ("fill", text.as_str().into()),
            ];
            paint.message_font.push(&mut attrs);
            w.label(&label.text, label.cx(), label.cy(), &attrs);
        }
        w.close();
    }
    w.close();
}

fn draw_participant(
    w: &mut SvgWriter,
    model: &SequenceModel,
    p: &ParticipantLayout,
    paint: &Paints,
) {
    let part = &model.participants[p.index];
    let tint = paint.slot_of(p.index);
    let class = format!("participant participant-{}", part.kind.name());
    w.open(
        "g",
        &[
            ("class", class.into()),
            ("data-id", part.id.as_str().into()),
            ("data-ast", part.ast.as_str().into()),
            ("data-color-id", tint.as_ref().map(|t| t.id.as_str()).into()),
        ],
    );
    if p.y2 > p.y1 {
        w.leaf(
            "line",
            &[
                ("class", "actor-line".into()),
                ("data-id", part.id.as_str().into()),
                ("x1", p.lifeline_x.into()),
                ("y1", p.y1.into()),
                ("x2", p.lifeline_x.into()),
                ("y2", p.y2.into()),
                ("stroke", paint.actor.line.as_str().into()),
                ("stroke-width", LIFELINE_STROKE.into()),
            ],
        );
    }
    let scene = SymbolScene {
        p,
        id: &part.id,
        kind: part.kind,
        y: p.top,
        paint: &paint.actor,
        tint: tint.as_ref(),
        shadow: paint.shadow.as_deref(),
    };
    draw_symbol(w, &scene, false);
    if let Some(bottom) = p.bottom {
        draw_symbol(w, &SymbolScene { y: bottom, ..scene }, true);
    }
    w.close();
}

fn draw_fragment(w: &mut SvgWriter, f: &FragmentLayout<'_>, paint: &Paints) {
    let Some(frame) = paint.frame.as_ref() else {
        return;
    };
    let r = f.rect;
    let x2 = r.x + r.width;
    let y2 = r.y + r.height;
    let ast = f.fragment.ast.as_str();
    let class = format!("fragment fragment-{}", f.fragment.fragment.name());
    w.open(
        "g",
        &[
            ("class", class.into()),
            ("data-id", ast.into()),
            ("data-ast", ast.into()),
        ],
    );
    let line = |w: &mut SvgWriter, dash: &str, x1: f64, y1: f64, x2: f64, y2: f64| {
        w.leaf(
            "line",
            &[
                ("class", "loopLine".into()),
                ("stroke", frame.line.as_str().into()),
                ("stroke-width", FRAME_STROKE.into()),
                ("stroke-dasharray", dash.into()),
                ("x1", x1.into()),
                ("y1", y1.into()),
                ("x2", x2.into()),
                ("y2", y2.into()),
            ],
        );
    };
    line(w, FRAME_DASH, r.x, r.y, x2, r.y);
    line(w, FRAME_DASH, x2, r.y, x2, y2);
    line(w, FRAME_DASH, r.x, y2, x2, y2);
    line(w, FRAME_DASH, r.x, r.y, r.x, y2);
    let t = &f.tab;
    let cut = TAB_CUT.min(t.height).min(t.width / TAB_SLANT);
    w.leaf(
        "polygon",
        &[
            ("class", "labelBox".into()),
            (
                "points",
                points_attr(&[
                    t.x,
                    t.y,
                    t.x + t.width,
                    t.y,
                    t.x + t.width,
                    t.y + t.height - cut,
                    t.x + t.width - cut * TAB_SLANT,
                    t.y + t.height,
                    t.x,
                    t.y + t.height,
                ])
                .into(),
            ),
            ("fill", frame.tab_fill.as_str().into()),
            ("stroke", frame.line.as_str().into()),
            ("filter", paint.shadow.as_deref().into()),
        ],
    );
    w.label(
        &t.text,
        t.cx(),
        t.cy(),
        &[
            ("class", "labelText".into()),
            ("data-id", ast.into()),
            ("fill", frame.tab_text.as_str().into()),
        ],
    );
    if let Some(title) = &f.title {
        w.label(
            &title.text,
            title.cx(),
            title.cy(),
            &[
                ("class", "loopText".into()),
                ("data-id", ast.into()),
                ("fill", frame.title.as_str().into()),
            ],
        );
    }
    for section in &f.sections {
        let id = section.ast.unwrap_or(ast);
        w.open(
            "g",
            &[
                ("class", "loopSection".into()),
                ("data-id", id.into()),
                ("data-ast", section.ast.into()),
            ],
        );
        line(w, SECTION_DASH, r.x, section.y, x2, section.y);
        if let Some(label) = &section.label {
            w.label(
                &label.text,
                label.cx(),
                label.cy(),
                &[
                    ("class", "sectionTitle".into()),
                    ("data-id", id.into()),
                    ("fill", frame.title.as_str().into()),
                ],
            );
        }
        w.close();
    }
    w.close();
}
