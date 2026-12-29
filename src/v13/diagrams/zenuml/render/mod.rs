//! `render/render.ts` and `render/paint.ts`, with `render/core-group.ts`,
//! `render/core-divider.ts`, `render/frame-tab.ts` and `render/fragment-header.ts`: the SVG of
//! a ZenUML diagram, drawn from the back to the front.
//!
//! Adapted from <https://github.com/mermaid-js/zenuml-core> (MIT), Copyright (c) 2022 Peng Xiao,
//! as Mermaid's own renderer is. See LICENSE-ZENUML-CORE.

mod icons;
mod ink;
mod messages;
pub(super) mod reserved;
mod symbols;

use self::icons::draw_fragment_icon;
use self::ink::{ink, title_ink, GroupInk, Mark, NUMBER_BADGE_OPACITY};
use self::messages::{core_text, Messages};
use self::symbols::Symbol;
use super::emoji;
use super::layout::measure::{
    FragmentText, COMMENT_FONT_ASCENT, COMMENT_LINE_HEIGHT, DIVIDER_BOX_HEIGHT, DIVIDER_PADDING_X,
    FRAGMENT_TAB_HEIGHT, FRAME_HEADER, FRAME_TAB_CUT,
};
use super::layout::rows::{
    number_inset, ref_body_offset, Divider, Fragment, MessageKind, SectionLine,
};
use super::layout::{drawn_model, layout, Layout};
use super::model::{FragmentKind, Group, ZenumlModel};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::style::{check_css_color, js_trim};
use crate::v13::core::svg::{translate, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::core::theme::color::{parse_color, Rgba};
use crate::v13::core::theme::Theme;
use crate::v13::shared::layout::Rect;
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};

/// `ZenumlPaints`.
struct Paints {
    font_family: String,
    font_size: String,
    actor_stroke_width: String,
    actor_radius: f64,
    glyph_band: f64,
    actor_fill: String,
    actor_stroke: String,
    actor_text: String,
    lifeline: String,
    starter: String,
    message_line: String,
    message_text: String,
    message_size: f64,
    activation_fill: String,
    activation_stroke: String,
    sequence: String,
    fragment_text: String,
    fragment_fill: String,
    fragment_border: String,
    divider_fill: String,
    divider_border: String,
    divider_text: String,
    frame_fill: String,
    frame_border: String,
    comment: String,
}

impl Paints {
    /// `paints`: the root's style declares the variables in the order they are read in.
    fn new(theme: &Theme) -> Paints {
        let radius = theme.number("zenumlActorRadius");
        let band = theme.number("zenumlGlyphBand");
        Paints {
            font_family: theme.font("zenumlFontFamily"),
            font_size: theme.length("fontSize"),
            actor_stroke_width: theme.length("zenumlActorStrokeWidth"),
            actor_radius: if radius.is_finite() && radius >= 0.0 {
                radius
            } else {
                3.0
            },
            glyph_band: if band.is_finite() && band > 0.0 {
                band
            } else {
                0.0
            },
            actor_fill: theme.color("zenumlActorBkg"),
            actor_stroke: theme.color("zenumlActorBorder"),
            actor_text: theme.color("zenumlActorTextColor"),
            lifeline: theme.color("zenumlLifelineColor"),
            starter: theme.color("zenumlStarterColor"),
            message_line: theme.color("zenumlMessageColor"),
            message_text: theme.color("zenumlMessageTextColor"),
            message_size: theme.number("fontSize") + 1.0,
            activation_fill: theme.color("zenumlActivationBkg"),
            activation_stroke: theme.color("zenumlActivationBorder"),
            sequence: theme.color("zenumlSequenceColor"),
            fragment_text: theme.color("zenumlFragmentTextColor"),
            fragment_fill: theme.color("zenumlFragmentBkg"),
            fragment_border: theme.color("zenumlFragmentBorder"),
            divider_fill: theme.color("zenumlDividerBkg"),
            divider_border: theme.color("zenumlDividerBorder"),
            divider_text: theme.color("zenumlDividerTextColor"),
            frame_fill: theme.color("zenumlFrameBkg"),
            frame_border: theme.color("zenumlFrameBorder"),
            comment: theme.color("zenumlCommentColor"),
        }
    }
}

/// `plainLabel`: the text of a label of one line in one style.
fn plain_label(label: &MeasuredLabel) -> Option<&str> {
    match label.lines.as_slice() {
        [line] => match line.as_slice() {
            [run] if run.style == 0 => Some(&run.text),
            _ => None,
        },
        _ => None,
    }
}

struct Scene<'a> {
    layout: &'a Layout<'a>,
    paint: &'a Paints,
    ink: Option<GroupInk>,
    frame: Option<Rgba>,
}

/// `renderZenuml`.
pub(crate) fn render(model: &ZenumlModel, ctx: &RenderContext<'_>) -> String {
    let drawn = drawn_model(model);
    let mut w = SvgWriter::new();
    // Without a work limit there is always a layout.
    let Some(l) = layout(&drawn, ctx) else {
        return String::new();
    };
    let paint = Paints::new(&ctx.theme);
    let scene = Scene {
        ink: GroupInk::new(&ctx.theme, &l.groups),
        frame: ctx.theme.rgba("zenumlFrameBkg"),
        layout: &l,
        paint: &paint,
    };
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "zenuml",
            role_description: None,
            view_box: [0.0, 0.0, l.bounds.width, l.bounds.height],
            max_width: !matches!(
                ctx.config.at("zenuml.useMaxWidth"),
                Some(Value::Bool(false))
            ),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", paint.font_family.as_str().into()),
                ("font-size", paint.font_size.as_str().into()),
            ],
        },
    );
    scene.frame(&mut w);
    scene.title(&mut w);
    let at = translate(-l.bounds.x, 0.0);
    w.open(
        "g",
        &[("class", "zenuml-content".into()), ("transform", at.into())],
    );
    scene.groups(&mut w);
    scene.lifelines(&mut w);
    scene.participants(&mut w, false);
    scene.activations(&mut w);
    scene.participants(&mut w, true);
    scene.messages(&mut w);
    scene.fragments(&mut w);
    scene.dividers(&mut w);
    scene.comments(&mut w);
    w.close();
    w.close();
    w.finish()
}

fn layer(w: &mut SvgWriter, class: &'static str) {
    w.open("g", &[("class", class.into())]);
}

/// `drawFrameTab`: a tab in the corner of a frame.
fn frame_tab(
    w: &mut SvgWriter,
    r: &Rect,
    (fill_class, fill, opacity): (&str, &str, Option<f64>),
    (rule_class, rule): (&str, &str),
    radius: f64,
) {
    let (x, y) = (r.x, r.y);
    let (right, bottom) = (x + r.width, y + r.height);
    let cut = FRAME_TAB_CUT;
    let mut shape = PathBuilder::new();
    shape.move_to(x, y + radius);
    if radius != 0.0 {
        shape.quad_to(x, y, x + radius, y);
    }
    shape
        .line_to(right, y)
        .line_to(right, bottom - cut)
        .line_to(right - cut, bottom)
        .line_to(x, bottom)
        .close();
    w.leaf(
        "path",
        &[
            ("class", fill_class.into()),
            ("fill", fill.into()),
            ("fill-opacity", opacity.into()),
            ("d", shape.done().into()),
        ],
    );
    // The frame already has its top and left edges.
    let (right, bottom) = (right - 0.5, bottom - 0.5);
    let edge = PathBuilder::new()
        .move_to(right, y)
        .line_to(right, bottom - cut)
        .line_to(right - cut, bottom)
        .line_to(x, bottom)
        .done();
    w.leaf(
        "path",
        &[
            ("class", rule_class.into()),
            ("stroke", rule.into()),
            ("d", edge.into()),
            ("fill", "none".into()),
            ("stroke-width", 1.into()),
        ],
    );
}

impl Scene<'_> {
    /// `drawFrame`.
    fn frame(&self, w: &mut SvgWriter) {
        let b = &self.layout.bounds;
        w.leaf(
            "rect",
            &[
                ("class", "zenuml-frame-outline".into()),
                ("x", 0.into()),
                ("y", 0.into()),
                ("width", b.width.into()),
                ("height", b.height.into()),
                ("rx", 4.into()),
                ("fill", self.paint.frame_border.as_str().into()),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("class", "zenuml-frame-background".into()),
                ("x", 1.into()),
                ("y", 1.into()),
                ("width", js_max(0.0, b.width - 2.0).into()),
                ("height", js_max(0.0, b.height - 2.0).into()),
                ("rx", 3.into()),
                ("fill", self.paint.frame_fill.as_str().into()),
            ],
        );
    }

    /// `drawTitle`.
    fn title(&self, w: &mut SvgWriter) {
        let Some(t) = &self.layout.title else { return };
        frame_tab(
            w,
            &t.tab,
            ("zenuml-frame-header-bg", &self.paint.frame_fill, None),
            ("zenuml-frame-header", &self.paint.frame_border),
            3.0,
        );
        let text = emoji::resolve(t.text);
        let fill = self.paint.actor_text.as_str();
        let as_written = match t.label.lines.as_slice() {
            [line] => line.len() == 1 && line[0].text == text,
            _ => false,
        };
        if as_written {
            w.open(
                "text",
                &[
                    ("class", "zenuml-title".into()),
                    ("x", 5.into()),
                    ("y", t.y.into()),
                    ("fill", fill.into()),
                    ("dominant-baseline", "central".into()),
                ],
            );
            w.text(&text);
            w.close();
        } else {
            w.label(
                &t.label,
                5.0 + t.label.width / 2.0,
                t.y,
                &[("class", "zenuml-title".into()), ("fill", fill.into())],
            );
        }
    }

    fn groups(&self, w: &mut SvgWriter) {
        if self.layout.groups.is_empty() {
            return;
        }
        layer(w, "zenuml-groups");
        for (g, r) in &self.layout.groups {
            self.group(w, g, r);
        }
        w.close();
    }

    /// `renderCoreGroup`.
    fn group(&self, w: &mut SvgWriter, g: &Group, r: &Rect) {
        let color = g.color.as_deref().filter(|c| !js_trim(c).is_empty());
        let fill = color.and_then(check_css_color);
        let title = match (fill.and_then(parse_color), self.frame) {
            (Some(rgb), Some(frame)) if frame[3] == 1.0 => title_ink(rgb, frame),
            _ => &self.paint.actor_text,
        };
        let top = r.y - 2.0;
        w.open(
            "g",
            &[
                ("class", "zenuml-group participant-group".into()),
                ("data-id", g.id.as_str().into()),
                ("data-ast", g.id.as_str().into()),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("x", (r.x - 0.5).into()),
                ("y", top.into()),
                ("width", (r.width + 1.0).into()),
                ("height", (r.height + 1.0 + 0.5).into()),
                ("class", "zenuml-group-rect group-outline".into()),
                ("fill", fill.unwrap_or("none").into()),
                ("stroke", self.paint.frame_border.as_str().into()),
                ("stroke-width", 1.into()),
                ("stroke-dasharray", "4 3".into()),
            ],
        );
        if let Some(label) = g.label.as_deref().filter(|l| !l.is_empty()) {
            if fill.is_none() {
                w.leaf(
                    "rect",
                    &[
                        ("x", (r.x + 0.5).into()),
                        ("y", (top + 0.5).into()),
                        ("width", js_max(0.0, r.width - 1.0).into()),
                        ("height", 19.5.into()),
                        ("class", "group-title-bg".into()),
                        ("fill", self.paint.frame_fill.as_str().into()),
                    ],
                );
            }
            w.open(
                "text",
                &[
                    ("x", (r.x + r.width / 2.0).into()),
                    ("y", (r.y + 9.0 + 1.0).into()),
                    ("text-anchor", "middle".into()),
                    ("dominant-baseline", "middle".into()),
                    ("class", "zenuml-group-label group-title-text".into()),
                    ("fill", title.into()),
                    ("font-size", 13.into()),
                    ("font-weight", "normal".into()),
                ],
            );
            w.text(&emoji::resolve(label));
            w.close();
        }
        w.close();
    }

    /// `drawLifelines`.
    fn lifelines(&self, w: &mut SvgWriter) {
        layer(w, "zenuml-lifelines");
        for p in &self.layout.participants {
            let top = p.lifeline_top();
            if p.bottom <= top {
                continue;
            }
            let x = p.column.center + 0.5;
            let paint = ink(
                self.ink.as_ref(),
                Mark::Lifeline,
                x,
                x,
                &self.paint.lifeline,
            );
            w.leaf(
                "line",
                &[
                    ("class", "zenuml-lifeline".into()),
                    ("data-id", p.column.id.into()),
                    ("x1", x.into()),
                    ("y1", top.into()),
                    ("x2", x.into()),
                    ("y2", p.bottom.ceil().into()),
                    ("stroke", paint.color.into()),
                    ("filter", paint.filter.as_deref().into()),
                    ("stroke-width", 1.into()),
                    ("stroke-dasharray", "5 5".into()),
                    ("stroke-dashoffset", 5.into()),
                ],
            );
        }
        w.close();
    }

    /// `drawParticipants`.
    fn participants(&self, w: &mut SvgWriter, created: bool) {
        let mut drawn = self
            .layout
            .participants
            .iter()
            .filter(|p| p.created == created)
            .peekable();
        if drawn.peek().is_none() {
            return;
        }
        layer(w, "zenuml-participants");
        for p in drawn {
            let c = &p.column;
            let class = format!("zenuml-participant zenuml-participant-{}", c.kind.name());
            w.open(
                "g",
                &[
                    ("class", class.into()),
                    ("data-id", c.id.into()),
                    ("data-ast", c.participant.map(|p| p.ast.as_str()).into()),
                ],
            );
            let symbol = Symbol::new(p, self.paint, self.frame);
            symbol.draw(w, p.top, "top");
            if self.layout.mirror_actors && c.participant.is_some() {
                symbol.draw(w, p.bottom, "bottom");
            }
            w.close();
        }
        w.close();
    }

    /// `drawActivations`.
    fn activations(&self, w: &mut SvgWriter) {
        let mut bars: Vec<_> = self.layout.activations.iter().collect();
        if bars.is_empty() {
            return;
        }
        bars.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        let at = translate(0.0, FRAME_HEADER);
        w.open(
            "g",
            &[
                ("class", "zenuml-activations".into()),
                ("transform", at.into()),
            ],
        );
        for a in bars {
            let class = [
                "zenuml-activation zenuml-activation-0",
                "zenuml-activation zenuml-activation-1",
                "zenuml-activation zenuml-activation-2",
            ][a.depth % 3];
            w.leaf(
                "rect",
                &[
                    ("class", class.into()),
                    ("data-id", a.ast.into()),
                    ("data-ast", a.ast.into()),
                    ("x", (a.rect.x + 0.5).into()),
                    ("y", (a.rect.y + 0.5 - FRAME_HEADER).into()),
                    ("width", js_max(0.0, a.rect.width - 1.0).into()),
                    ("height", js_max(0.0, a.rect.height - 1.0).into()),
                    ("rx", 1.5.into()),
                    ("fill", self.paint.activation_fill.as_str().into()),
                    ("stroke", self.paint.activation_stroke.as_str().into()),
                    ("stroke-width", 1.into()),
                ],
            );
        }
        w.close();
    }

    /// `drawMessages`: calls, then self calls, creations and returns.
    fn messages(&self, w: &mut SvgWriter) {
        let all = &self.layout.messages;
        if all.is_empty() {
            return;
        }
        let draw = Messages {
            paint: self.paint,
            ink: self.ink.as_ref(),
        };
        layer(w, "zenuml-messages");
        for layer in 0..4 {
            for m in all {
                let own = match m.kind {
                    MessageKind::Create => 2,
                    MessageKind::Return => 3,
                    _ => usize::from(m.self_loop.is_some()),
                };
                if own == layer {
                    draw.draw(w, m);
                }
            }
        }
        w.close();
    }

    /// `drawFragments`.
    fn fragments(&self, w: &mut SvgWriter) {
        let mut order: Vec<_> = self.layout.fragments.iter().collect();
        if order.is_empty() {
            return;
        }
        order.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.depth.cmp(&b.depth)));
        layer(w, "zenuml-fragments");
        for f in order {
            self.fragment(w, f);
        }
        w.close();
    }

    /// `drawFragment`.
    fn fragment(&self, w: &mut SvgWriter, f: &Fragment<'_>) {
        let paint = self.paint;
        let class = format!("zenuml-fragment zenuml-fragment-{}", f.kind.name());
        w.open(
            "g",
            &[
                ("class", class.into()),
                ("data-id", f.ast.into()),
                ("data-ast", f.ast.into()),
            ],
        );
        let fill = if f.ref_title.is_some() {
            paint.frame_fill.as_str()
        } else {
            "none"
        };
        w.leaf(
            "rect",
            &[
                ("class", "zenuml-fragment-frame".into()),
                ("x", (f.rect.x + 0.5).into()),
                ("y", (f.rect.y + 0.5).into()),
                ("width", (f.rect.width - 1.0).into()),
                ("height", (f.rect.height - 1.0).into()),
                ("rx", 3.5.into()),
                ("fill", fill.into()),
                ("stroke", paint.fragment_border.as_str().into()),
                ("stroke-width", 1.into()),
            ],
        );
        self.fragment_header(w, f);
        if let Some(title) = &f.ref_title {
            // `drawRefContent`
            w.label(
                title,
                f.rect.x + f.rect.width / 2.0 + ref_body_offset(f.ref_inset),
                f.rect.y + f.rect.height / 2.0 + 2.0,
                &[
                    ("class", "zenuml-ref-label".into()),
                    ("data-id", f.ast.into()),
                    ("fill", paint.message_text.as_str().into()),
                ],
            );
        }
        if !f.guard.is_empty() {
            let baseline = f.tab.y + FRAGMENT_TAB_HEIGHT + 19.0;
            let keyword = f.guard_keyword.as_ref();
            self.guard(w, f.rect.x + 5.0, baseline, &f.guard, keyword);
        }
        for s in &f.sections {
            w.open(
                "g",
                &[
                    ("class", "zenuml-fragment-section".into()),
                    ("data-id", s.ast.unwrap_or(f.ast).into()),
                    ("data-ast", s.ast.into()),
                ],
            );
            self.section(w, f, s);
            w.close();
        }
        w.close();
    }

    /// `drawFragmentHeader`.
    fn fragment_header(&self, w: &mut SvgWriter, f: &Fragment<'_>) {
        let paint = self.paint;
        let (x, y) = (f.tab.x, f.tab.y);
        let text = paint.fragment_text.as_str();
        frame_tab(
            w,
            &f.tab,
            ("zenuml-fragment-header", &paint.fragment_fill, Some(1.0)),
            ("zenuml-fragment-header-rule", &paint.fragment_border),
            if f.kind == FragmentKind::Opt {
                0.0
            } else {
                3.0
            },
        );
        let inset = number_inset(f.number.as_ref());
        let title_y = y + FRAGMENT_TAB_HEIGHT / 2.0 - 0.5;
        if let Some((number, width)) = &f.number {
            w.leaf(
                "rect",
                &[
                    ("class", "zenuml-fragment-number-badge".into()),
                    ("x", (x + 4.0).into()),
                    ("y", (y + (FRAGMENT_TAB_HEIGHT - 17.0) / 2.0).into()),
                    ("width", (width + 8.0).into()),
                    ("height", 16.into()),
                    ("rx", 2.into()),
                    ("fill", paint.sequence.as_str().into()),
                    ("fill-opacity", NUMBER_BADGE_OPACITY.into()),
                ],
            );
            w.open(
                "text",
                &[
                    ("class", "zenuml-fragment-number".into()),
                    ("x", (x + 8.0).into()),
                    ("y", (title_y - 0.5).into()),
                    ("fill", text.into()),
                    ("font-size", 12.into()),
                    ("dominant-baseline", "central".into()),
                ],
            );
            w.text(number);
            w.close();
        }
        draw_fragment_icon(w, f.kind, x + 4.0 + inset, y, text);
        w.open(
            "text",
            &[
                ("class", "zenuml-fragment-tab-label".into()),
                ("data-id", f.ast.into()),
                ("x", (x + 26.0 + inset).into()),
                ("y", (title_y - 1.5).into()),
                ("font-size", f.tab_label.font_size.into()),
                ("fill", text.into()),
                ("dominant-baseline", "central".into()),
            ],
        );
        w.text(&f.tab_label.text);
        w.close();
    }

    /// `drawGuard`.
    fn guard(
        &self,
        w: &mut SvgWriter,
        x: f64,
        baseline: f64,
        text: &str,
        keyword: Option<&FragmentText>,
    ) {
        layer(w, "guard-row");
        if let Some(k) = keyword {
            w.open(
                "text",
                &[
                    ("x", x.into()),
                    ("y", baseline.into()),
                    ("fill", self.paint.sequence.as_str().into()),
                    ("font-size", k.font_size.into()),
                    ("class", "guard-keyword".into()),
                ],
            );
            w.text(&k.text);
            w.close();
        }
        if !text.is_empty() {
            w.open(
                "text",
                &[
                    ("x", keyword.map_or(x, |k| x + k.width + 4.0).into()),
                    ("y", baseline.into()),
                    ("fill", self.paint.message_text.as_str().into()),
                    ("class", "fragment-condition".into()),
                ],
            );
            w.text(&emoji::resolve(text));
            w.close();
        }
        w.close();
    }

    /// `drawCoreFragmentSection`.
    fn section(&self, w: &mut SvgWriter, f: &Fragment<'_>, s: &SectionLine<'_>) {
        let paint = self.paint;
        let (x, y) = (f.rect.x + 5.0, s.y);
        w.leaf(
            "line",
            &[
                ("x1", (f.rect.x + 1.0 + s.inset).into()),
                ("y1", (y + 0.5).into()),
                ("x2", (f.rect.x + f.rect.width - 1.0).into()),
                ("y2", (y + 0.5).into()),
                ("stroke", paint.fragment_border.as_str().into()),
                ("stroke-width", 1.into()),
                ("class", "zenuml-fragment-divider fragment-separator".into()),
            ],
        );
        if f.kind == FragmentKind::Alt {
            self.guard(w, x, y + 20.0, &s.condition, s.keyword.as_ref());
            return;
        }
        let Some(keyword) = &s.keyword else { return };
        let is_catch = s.kind == "catch";
        if !is_catch && s.kind != "finally" {
            return;
        }
        layer(w, "fragment-section-dim");
        let width = keyword.width
            + if is_catch {
                s.condition_width + 16.0
            } else {
                8.0
            };
        w.leaf(
            "rect",
            &[
                ("x", (x - 4.0).into()),
                ("y", (y + 1.0).into()),
                ("width", width.into()),
                ("height", 20.into()),
                ("fill", paint.frame_fill.as_str().into()),
            ],
        );
        let text = paint.message_text.as_str();
        w.open(
            "text",
            &[
                ("x", x.into()),
                ("y", (y + 16.0).into()),
                ("fill", text.into()),
                ("font-size", keyword.font_size.into()),
                (
                    "class",
                    "fragment-section-label fragment-section-keyword".into(),
                ),
            ],
        );
        w.text(&keyword.text);
        w.close();
        if is_catch {
            let attrs: Attrs<'_> = vec![
                ("x", (x + keyword.width + 8.0).into()),
                ("y", (y + 16.0).into()),
                ("fill", text.into()),
                ("class", "fragment-section-label".into()),
            ];
            core_text(w, attrs, y + 16.0, &emoji::resolve(&s.condition));
        }
        w.close();
    }

    fn dividers(&self, w: &mut SvgWriter) {
        if self.layout.dividers.is_empty() {
            return;
        }
        layer(w, "zenuml-dividers");
        for d in &self.layout.dividers {
            self.divider(w, d);
        }
        w.close();
    }

    /// `renderCoreDivider`.
    fn divider(&self, w: &mut SvgWriter, d: &Divider<'_>) {
        let paint = self.paint;
        let center = (d.x1 + d.x2) / 2.0;
        let width = d.label_width + DIVIDER_PADDING_X * 2.0 + 2.0 - 1.0;
        let height = DIVIDER_BOX_HEIGHT - 1.0;
        let x = center - width / 2.0;
        w.open(
            "g",
            &[
                ("class", "zenuml-divider divider".into()),
                ("data-id", d.ast.into()),
                ("data-ast", d.ast.into()),
            ],
        );
        let border = paint.divider_border.as_str();
        for (x1, x2) in [
            (d.x1, js_max(d.x1, x - 0.5)),
            (d.x2.min(x + width + 0.5), d.x2),
        ] {
            w.leaf(
                "line",
                &[
                    ("class", "zenuml-divider-line divider-line".into()),
                    ("y1", d.y.into()),
                    ("y2", d.y.into()),
                    ("stroke", border.into()),
                    ("x1", x1.into()),
                    ("x2", x2.into()),
                ],
            );
        }
        w.leaf(
            "rect",
            &[
                ("x", x.into()),
                ("y", (d.y - height / 2.0).into()),
                ("width", width.into()),
                ("height", height.into()),
                ("rx", 2.into()),
                ("class", "zenuml-divider-box divider-bg".into()),
                ("fill", paint.divider_fill.as_str().into()),
                ("stroke", border.into()),
            ],
        );
        w.open(
            "text",
            &[
                ("x", center.into()),
                ("y", d.y.into()),
                ("text-anchor", "middle".into()),
                ("dominant-baseline", "central".into()),
                ("class", "zenuml-divider-label divider-label".into()),
                ("fill", paint.divider_text.as_str().into()),
            ],
        );
        // `dividerText`
        w.text(js_trim(d.label.trim_matches('=')));
        w.close();
        w.close();
    }

    /// `drawComments`.
    fn comments(&self, w: &mut SvgWriter) {
        if self.layout.comments.is_empty() {
            return;
        }
        layer(w, "zenuml-comments");
        for c in &self.layout.comments {
            w.open(
                "g",
                &[
                    ("class", "zenuml-comment".into()),
                    ("data-id", c.ast.into()),
                    ("data-ast", c.ast.into()),
                ],
            );
            let baseline = |line: usize| c.baseline + line as f64 * COMMENT_LINE_HEIGHT;
            for (i, boxes) in c.comment.code_boxes.iter().enumerate() {
                for (x, width) in boxes {
                    w.leaf(
                        "rect",
                        &[
                            ("class", "zenuml-comment-code".into()),
                            ("x", (c.rect.x + x).into()),
                            ("y", (baseline(i) - COMMENT_FONT_ASCENT).into()),
                            ("width", (*width).into()),
                            ("height", COMMENT_LINE_HEIGHT.into()),
                            ("rx", 2.into()),
                            ("fill", self.paint.fragment_fill.as_str().into()),
                        ],
                    );
                }
            }
            w.open(
                "text",
                &[
                    ("class", "zenuml-comment-text comment-text".into()),
                    ("fill", self.paint.comment.as_str().into()),
                ],
            );
            for (i, line) in c.comment.lines.iter().enumerate() {
                let indent = c.comment.indents.get(i).copied().unwrap_or(0.0);
                w.open(
                    "tspan",
                    &[("x", (c.rect.x + indent).into()), ("y", baseline(i).into())],
                );
                if line.is_empty() {
                    w.text(" ");
                }
                for r in line {
                    // `drawCommentSpan`
                    let mut a: Attrs<'_> = Vec::new();
                    r.run.span_attrs(&mut a);
                    if let Some(dx) = r.dx {
                        a.push(("dx", dx.into()));
                    }
                    if r.isolated {
                        a.push(("fill", self.paint.fragment_text.as_str().into()));
                    }
                    if a.is_empty() {
                        w.text(&r.run.text);
                    } else {
                        w.open("tspan", &a);
                        w.text(&r.run.text);
                        w.close();
                    }
                }
                w.close();
            }
            w.close();
            w.close();
        }
        w.close();
    }
}
