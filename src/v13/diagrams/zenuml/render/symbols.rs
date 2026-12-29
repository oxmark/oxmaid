//! `render/symbols.ts` and `render/icons/participants.ts`: the participants.

use super::super::layout::measure::{GLYPH_HEIGHT, PARTICIPANT_EMOJI_WIDTH, PARTICIPANT_LINE_GAP};
use super::super::layout::PlacedParticipant;
use super::super::model::Kind;
use super::icons::{draw_actor_paths, draw_robustness_icon};
use super::ink::title_ink;
use super::{plain_label, Paints};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::style::{check_css_color, js_trim};
use crate::v13::core::svg::{translate, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::theme::color::{parse_color, Rgba};
use crate::v13::shared::layout::Rect;

/// `STACK_OFFSET`.
const STACK_OFFSET: f64 = 5.0;

/// `drawParticipantSymbol` of one participant.
pub(super) struct Symbol<'a> {
    p: &'a PlacedParticipant<'a>,
    paint: &'a Paints,
    fill: &'a str,
    text: &'a str,
    /// `glyphBandHeight`.
    band: f64,
}

impl<'a> Symbol<'a> {
    pub(super) fn new(
        p: &'a PlacedParticipant<'a>,
        paint: &'a Paints,
        frame: Option<Rgba>,
    ) -> Symbol<'a> {
        let mut symbol = Symbol {
            p,
            paint,
            fill: &paint.actor_fill,
            text: &paint.actor_text,
            band: p.column.glyph_band.unwrap_or(if paint.glyph_band > 0.0 {
                paint.glyph_band
            } else {
                GLYPH_HEIGHT
            }),
        };
        // `participantPaint`
        let color = p.column.participant.and_then(|p| p.color.as_deref());
        let color = color.filter(|c| !js_trim(c).is_empty());
        if let Some(fill) = color.and_then(check_css_color) {
            symbol.fill = fill;
            if let (Some(rgb), Some(frame)) = (parse_color(fill), frame) {
                symbol.text = title_ink(rgb, frame);
            }
        }
        symbol
    }

    /// Draws the symbol with its top at `y`, in the header or, mirrored, at the bottom.
    pub(super) fn draw(&self, w: &mut SvgWriter, y: f64, position: &str) {
        let c = &self.p.column;
        let class = format!(
            "zenuml-participant-box zenuml-participant-{position} zenuml-kind-{}",
            c.kind.name()
        );
        w.open("g", &[("class", class.into()), ("data-id", c.id.into())]);
        match c.kind {
            Kind::Collections => self.collections(w, y),
            Kind::Queue => self.queue(w, y),
            Kind::Starter => {
                self.actor_box(w, y);
                if c.participant.is_none() {
                    let at = translate(c.center - 14.0, y + (c.height - 24.0) / 2.0);
                    w.open(
                        "g",
                        &[
                            ("class", "zenuml-starter".into()),
                            ("transform", at.into()),
                            ("fill", "none".into()),
                            ("stroke", self.paint.starter.as_str().into()),
                        ],
                    );
                    draw_actor_paths(w);
                    w.close();
                }
            }
            kind if kind.has_glyph() => {
                self.actor_box(w, y);
                // `participantIconOrigin`
                let x = if self.band == GLYPH_HEIGHT {
                    let emoji = self.emoji_width();
                    c.center - (44.0 + emoji + c.label_width) / 2.0 + 4.0
                } else {
                    c.x + 4.0
                };
                let drop = if kind == Kind::Boundary && self.band == GLYPH_HEIGHT {
                    2.75
                } else {
                    0.0
                };
                let at = translate(x, y + (c.height - self.band) / 2.0 + drop);
                w.open(
                    "g",
                    &[
                        ("class", "zenuml-participant-icon".into()),
                        ("transform", at.into()),
                    ],
                );
                if self.band == GLYPH_HEIGHT {
                    self.core_glyph(w);
                } else {
                    self.glyph(w);
                }
                w.close();
            }
            _ => self.actor_box(w, y),
        }
        self.labels(w, y);
        w.close();
    }

    fn emoji_width(&self) -> f64 {
        if self.p.column.emoji.is_some() {
            PARTICIPANT_EMOJI_WIDTH
        } else {
            0.0
        }
    }

    /// `boxAttrs`.
    fn box_attrs(&self) -> Attrs<'_> {
        vec![
            ("class", "zenuml-actor-box".into()),
            ("fill", self.fill.into()),
            ("stroke", self.paint.actor_stroke.as_str().into()),
            (
                "stroke-width",
                self.paint.actor_stroke_width.as_str().into(),
            ),
        ]
    }

    fn rect(&self, w: &mut SvgWriter, r: Rect) {
        let radius = self.paint.actor_radius;
        let mut a = self.box_attrs();
        a.extend([
            ("x", r.x.into()),
            ("y", r.y.into()),
            ("width", r.width.into()),
            ("height", r.height.into()),
            ("rx", radius.into()),
            ("ry", radius.into()),
        ]);
        w.leaf("rect", &a);
    }

    /// `drawParticipantBox`.
    fn actor_box(&self, w: &mut SvgWriter, y: f64) {
        let c = &self.p.column;
        self.rect(
            w,
            Rect::new(
                c.x + 0.5,
                y + 0.5,
                js_max(0.0, c.width - 1.0),
                js_max(0.0, c.height - 1.0),
            ),
        );
    }

    /// `drawCollections`.
    fn collections(&self, w: &mut SvgWriter, y: f64) {
        let c = &self.p.column;
        let width = c.width - STACK_OFFSET;
        let height = js_max(12.0, c.height - STACK_OFFSET);
        w.open("g", &[]);
        self.rect(w, Rect::new(c.x + STACK_OFFSET, y, width, height));
        self.rect(w, Rect::new(c.x, y + STACK_OFFSET, width, height));
        w.close();
    }

    /// `drawQueue`.
    fn queue(&self, w: &mut SvgWriter, y: f64) {
        let c = &self.p.column;
        let rx = (c.width / 6.0).min(10.0);
        let ry = c.height / 2.0;
        let (left, right) = (c.x + rx, c.x + c.width - rx);
        let bottom = y + c.height;
        let shell = PathBuilder::new()
            .move_to(left, y)
            .arc_to(rx, ry, 0.0, false, false, left, bottom)
            .line_to(right, bottom)
            .arc_to(rx, ry, 0.0, false, false, right, y)
            .close()
            .done();
        let cap = PathBuilder::new()
            .move_to(right, y)
            .arc_to(rx, ry, 0.0, false, false, right, bottom)
            .done();
        w.open("g", &self.box_attrs());
        w.leaf("path", &[("d", shell.into())]);
        w.leaf("path", &[("d", cap.into())]);
        w.close();
    }

    /// The icons of ZenUML Core, 24 pixels high.
    fn core_glyph(&self, w: &mut SvgWriter) {
        let kind = self.p.column.kind;
        if !matches!(kind, Kind::Actor | Kind::Database) {
            draw_robustness_icon(w, kind, self.text);
            return;
        }
        w.open(
            "g",
            &[
                ("fill", "none".into()),
                ("stroke", self.text.into()),
                ("stroke-width", 1.into()),
            ],
        );
        if kind == Kind::Actor {
            draw_actor_paths(w);
        } else {
            // `drawCoreDatabase`
            w.leaf(
                "ellipse",
                &[
                    ("cx", 12.into()),
                    ("cy", 4.5.into()),
                    ("rx", 9.75.into()),
                    ("ry", 2.75.into()),
                ],
            );
            let arc = |path: &mut PathBuilder, y: f64| {
                path.arc_to(9.75, 2.75, 0.0, false, false, 21.75, y);
            };
            let mut shell = PathBuilder::new();
            shell.move_to(2.25, 4.5).line_to(2.25, 19.5);
            arc(&mut shell, 19.5);
            w.leaf("path", &[("d", shell.line_to(21.75, 4.5).done().into())]);
            for y in [9.5, 14.5] {
                let mut line = PathBuilder::new();
                line.move_to(2.25, y);
                arc(&mut line, y);
                w.leaf("path", &[("d", line.done().into())]);
            }
        }
        w.close();
    }

    /// The icons Mermaid draws in a band of another height.
    fn glyph(&self, w: &mut SvgWriter) {
        let band = self.band;
        let cx = band / 2.0;
        let line = |w: &mut SvgWriter, x1: f64, y1: f64, x2: f64, y2: f64| {
            w.leaf(
                "line",
                &[
                    ("x1", x1.into()),
                    ("y1", y1.into()),
                    ("x2", x2.into()),
                    ("y2", y2.into()),
                ],
            );
        };
        let circle = |w: &mut SvgWriter, cx: f64, cy: f64, r: f64| {
            w.leaf(
                "circle",
                &[("cx", cx.into()), ("cy", cy.into()), ("r", r.into())],
            );
        };
        if self.p.column.kind == Kind::Database {
            let rx = (band * 0.5).min(44.0) / 2.0;
            let ry = (band / 5.0).min(7.0);
            let height = js_max(ry * 3.0, band - 4.0);
            let (x0, x1) = (cx - rx, cx + rx);
            let (top, bottom) = (2.0 + ry, 2.0 + height - ry);
            let d = PathBuilder::new()
                .move_to(x0, top)
                .arc_to(rx, ry, 0.0, false, false, x1, top)
                .arc_to(rx, ry, 0.0, false, false, x0, top)
                .line_to(x0, bottom)
                .arc_to(rx, ry, 0.0, false, false, x1, bottom)
                .line_to(x1, top)
                .done();
            let mut a = self.box_attrs();
            a.push(("d", d.into()));
            w.leaf("path", &a);
            return;
        }
        // `figureAttrs`
        w.open(
            "g",
            &[
                ("fill", self.fill.into()),
                ("stroke", self.paint.actor_stroke.as_str().into()),
                ("stroke-width", 1.into()),
            ],
        );
        match self.p.column.kind {
            Kind::Actor => {
                let r = (band * 0.2).min(8.0);
                let cy = r + 2.0;
                let neck = cy + r;
                let arm = neck + band * 0.16;
                let hip = neck + band * 0.4;
                let foot = band - 2.0;
                circle(w, cx, cy, r);
                line(w, cx, neck, cx, hip);
                line(w, cx - r * 1.8, arm, cx + r * 1.8, arm);
                line(w, cx, hip, cx - r * 1.4, foot);
                line(w, cx, hip, cx + r * 1.4, foot);
            }
            Kind::Boundary => {
                let r = ((band - 6.0) / 2.0).min(16.0);
                let cx = cx + r * 0.35;
                let cy = band / 2.0;
                let bar = cx - r * 2.1;
                line(w, bar, cy - r * 0.75, bar, cy + r * 0.75);
                line(w, bar, cy, cx - r, cy);
                circle(w, cx, cy, r);
            }
            Kind::Control => {
                let r = ((band - 8.0) / 2.0).min(16.0);
                let cy = band / 2.0 + 2.0;
                let tip = cy - r;
                circle(w, cx, cy, r);
                w.leaf(
                    "polyline",
                    &[
                        (
                            "points",
                            Attr::Points(vec![
                                cx + 5.0,
                                tip - 5.0,
                                cx - 2.0,
                                tip,
                                cx + 5.0,
                                tip + 5.0,
                            ]),
                        ),
                        ("fill", "none".into()),
                    ],
                );
            }
            _ => {
                let r = ((band - 6.0) / 2.0).min(16.0);
                let cy = band / 2.0;
                circle(w, cx, cy, r);
                line(w, cx - r, cy + r, cx + r, cy + r);
            }
        }
        w.close();
    }

    /// `drawParticipantLabels`.
    fn labels(&self, w: &mut SvgWriter, y: f64) {
        let c = &self.p.column;
        if c.participant.is_none() {
            return;
        }
        let stereotype = c.stereotype.as_ref().and_then(plain_label);
        let plain = c.badge.is_none()
            && (c.stereotype.is_none() || (stereotype.is_some() && c.emoji.is_none()));
        let core = matches!(c.kind, Kind::Starter | Kind::Participant)
            || (c.kind.has_glyph() && self.band == GLYPH_HEIGHT);
        if let Some(label) = plain_label(&c.label).filter(|_| plain && core) {
            self.plain_labels(w, y, label, stereotype);
            return;
        }
        let items = [
            (c.badge.as_ref(), true),
            (c.stereotype.as_ref(), true),
            (Some(&c.label), false),
        ];
        let items = items.into_iter().filter_map(|(l, small)| Some((l?, small)));
        let total = items.clone().map(|(l, _)| l.height).sum::<f64>()
            + (items.clone().count() - 1) as f64 * PARTICIPANT_LINE_GAP;
        // `labelStackStartY`
        let (cx, mut top) = if c.kind == Kind::Collections {
            let height = js_max(12.0, c.height - STACK_OFFSET);
            (
                c.x + (c.width - STACK_OFFSET) / 2.0,
                y + STACK_OFFSET + (height - total) / 2.0,
            )
        } else {
            let shift = if c.kind.has_glyph() {
                (self.band + 4.0) / 2.0
            } else {
                0.0
            };
            (c.center + shift, y + (c.height - total) / 2.0)
        };
        for (label, small) in items {
            let class = if small {
                "zenuml-actor-meta"
            } else {
                "zenuml-actor-label"
            };
            w.label(
                label,
                cx,
                top + label.height / 2.0,
                &[
                    ("class", class.into()),
                    ("data-id", c.id.into()),
                    ("fill", self.text.into()),
                    ("font-weight", "normal".into()),
                ],
            );
            top += label.height + PARTICIPANT_LINE_GAP;
        }
    }

    /// `drawPlainParticipantLabel`.
    fn plain_labels(&self, w: &mut SvgWriter, y: f64, label: &str, stereotype: Option<&str>) {
        let c = &self.p.column;
        let baseline = y + c.height / 2.0 - 0.25;
        let width = c.label_width;
        let has_icon = c.kind.has_glyph() || c.reserved_icon;
        let emoji_width = self.emoji_width();
        let row = emoji_width + width + 8.0;
        let row_x = c.center + (if has_icon { 28.0 } else { 0.0 } - row) / 2.0;
        let label_x = if has_icon || c.emoji.is_some() {
            row_x + emoji_width + 4.0
        } else {
            c.center
        };
        if let Some(emoji) = c.emoji {
            w.open(
                "text",
                &[
                    ("class", "zenuml-participant-emoji".into()),
                    ("x", row_x.into()),
                    ("y", baseline.into()),
                    ("dominant-baseline", "central".into()),
                    ("font-size", 14.into()),
                ],
            );
            w.text(emoji);
            w.close();
        }
        let stereotype = stereotype.filter(|s| !s.is_empty());
        if let Some(text) = stereotype {
            let x = if has_icon {
                label_x + width / 2.0
            } else {
                c.center
            };
            w.open(
                "text",
                &[
                    ("class", "zenuml-actor-meta".into()),
                    ("data-id", c.id.into()),
                    ("x", x.into()),
                    ("y", (baseline - 8.0).into()),
                    ("text-anchor", "middle".into()),
                    ("dominant-baseline", "central".into()),
                    ("fill", self.text.into()),
                ],
            );
            w.text(text);
            w.close();
        }
        let anchor = if c.emoji.is_none() && !has_icon {
            "middle"
        } else {
            "start"
        };
        let drop = if stereotype.is_some() { 8.0 } else { 0.0 };
        w.open(
            "text",
            &[
                ("class", "zenuml-actor-label".into()),
                ("data-id", c.id.into()),
                ("fill", self.text.into()),
                ("x", label_x.into()),
                ("y", (baseline + drop).into()),
                ("text-anchor", anchor.into()),
                ("dominant-baseline", "central".into()),
            ],
        );
        w.text(label);
        w.close();
    }
}
