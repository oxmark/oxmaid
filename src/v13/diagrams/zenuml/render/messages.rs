//! `render/arrows.ts`, `render/core-msg.ts`, `render/core-return.ts` and
//! `render/core-text.ts`: the messages.

use super::super::emoji;
use super::super::layout::measure::{self_call, FRAME_HEADER, HEAD_HALF_WIDTH, HEAD_LENGTH};
use super::super::layout::rows::{Message, MessageKind};
use super::icons::draw_return_icon;
use super::ink::{ink, push_label_ink, GroupInk, Ink, Mark, NUMBER_BADGE_OPACITY};
use super::Paints;
use crate::v13::core::svg::{scale, set_attr, translate, Attr, Attrs, PathBuilder, SvgWriter};

/// `paint.dash.message`.
const MESSAGE_DASH: &str = "6 4";

/// `drawCoreText`: an empty text is moved to the origin of the content below the frame header.
pub(super) fn core_text(w: &mut SvgWriter, mut attrs: Attrs<'_>, y: f64, text: &str) {
    if text.is_empty() {
        set_attr(&mut attrs, "y", (y - FRAME_HEADER).into());
        attrs.push(("transform", translate(0.0, FRAME_HEADER).into()));
    }
    w.open("text", &attrs);
    w.text(text);
    w.close();
}

pub(super) struct Messages<'a> {
    pub paint: &'a Paints,
    pub ink: Option<&'a GroupInk>,
}

fn filter<'a>(paint: &'a Ink<'_>) -> Attr<'a> {
    paint.filter.as_deref().into()
}

impl Messages<'_> {
    fn arrow(&self, start: f64, end: f64) -> Ink<'_> {
        ink(self.ink, Mark::Arrow, start, end, &self.paint.message_line)
    }

    /// `drawMessage`.
    pub(super) fn draw(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let class = match m.kind {
            MessageKind::Sync => "zenuml-message zenuml-message-sync",
            MessageKind::Async => "zenuml-message zenuml-message-async",
            MessageKind::Create => "zenuml-message zenuml-message-create",
            MessageKind::Return => "zenuml-message zenuml-message-return",
        };
        w.open(
            "g",
            &[
                ("class", class.into()),
                ("data-id", m.ast.into()),
                ("data-ast", m.ast.into()),
            ],
        );
        match m.kind {
            MessageKind::Create => self.creation(w, m),
            MessageKind::Return if m.to_self => self.self_return(w, m),
            _ => {
                if let Some((top, ..)) = m.self_loop {
                    self.self_call(w, m, top);
                } else {
                    if m.kind == MessageKind::Return {
                        self.return_arrow(w, m);
                    } else {
                        self.call_arrow(w, m);
                    }
                    self.label(w, m);
                }
                self.number(w, m);
            }
        }
        w.close();
    }

    /// `drawSequenceNumber`.
    fn number(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let Some(badge) = &m.badge else { return };
        let r = &badge.rect;
        let color = self.paint.sequence.as_str();
        w.leaf(
            "rect",
            &[
                ("x", r.x.into()),
                ("y", r.y.into()),
                ("width", r.width.into()),
                ("height", r.height.into()),
                ("class", "zenuml-seq-num-badge".into()),
                ("rx", 2.into()),
                ("fill", color.into()),
                ("fill-opacity", NUMBER_BADGE_OPACITY.into()),
            ],
        );
        let x = r.x + r.width - 4.0;
        let mut a: Attrs<'_> = vec![("class", "zenuml-seq-num".into()), ("font-size", 12.into())];
        let mark = Mark::Number { badge: true };
        push_label_ink(&mut a, self.ink, mark, (x, r.width - 8.0, 1.0), color);
        a.extend([
            ("x", x.into()),
            ("y", (r.y + 12.0).into()),
            ("text-anchor", "end".into()),
        ]);
        w.open("text", &a);
        w.text(&badge.text);
        w.close();
    }

    /// `drawMessageLabel`.
    fn label(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let text = self.paint.message_text.as_str();
        let mut a: Attrs<'_> = vec![
            ("class", "zenuml-message-label".into()),
            ("data-id", m.ast.into()),
        ];
        let span = (m.label_x, m.label_box.width, 0.5);
        push_label_ink(&mut a, self.ink, Mark::Label, span, text);
        a.push(("font-size", self.paint.message_size.into()));
        if let Some(kind) = m.return_type {
            a.extend([
                ("x", m.label_x.into()),
                ("y", (m.y.floor() - 2.0).into()),
                ("text-anchor", "middle".into()),
            ]);
            w.open("text", &a);
            w.text(&emoji::resolve(&m.label));
            for part in [":", &emoji::resolve(kind)] {
                w.open("tspan", &[("dx", 4.into())]);
                w.text(part);
                w.close();
            }
            w.close();
            return;
        }
        let plain = super::plain_label(&m.label_box);
        if m.label.is_empty() || plain.is_some() {
            // The label of a return is one pixel below its number.
            let y = if m.kind == MessageKind::Return {
                m.y.floor() - 2.0
            } else {
                m.y - 2.5
            };
            a.extend([
                ("x", m.label_x.into()),
                ("y", y.into()),
                ("text-anchor", "middle".into()),
            ]);
            core_text(w, a, y, plain.unwrap_or(""));
            return;
        }
        w.label(&m.label_box, m.label_x, m.label_y, &a);
    }

    /// `drawReturnArrow`.
    fn return_arrow(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let direction = if m.to_x > m.from_x {
            1.0
        } else if m.to_x < m.from_x {
            -1.0
        } else {
            0.0
        };
        let y = m.y.floor() + 0.5;
        let shoulder = m.to_x - direction * HEAD_LENGTH;
        let shaft = self.arrow(m.from_x, m.to_x);
        let head = self.arrow(shoulder + direction, m.to_x + direction);
        w.leaf(
            "line",
            &[
                ("class", "zenuml-message-line zenuml-message-dashed".into()),
                ("x1", m.from_x.into()),
                ("y1", y.into()),
                ("x2", m.to_x.into()),
                ("y2", y.into()),
                ("stroke", shaft.color.into()),
                ("filter", filter(&shaft)),
                ("stroke-width", 1.into()),
                ("stroke-dasharray", MESSAGE_DASH.into()),
            ],
        );
        w.leaf(
            "polyline",
            &[
                ("class", "zenuml-arrowhead zenuml-arrowhead-open".into()),
                (
                    "points",
                    Attr::Points(vec![
                        shoulder,
                        y - HEAD_HALF_WIDTH,
                        m.to_x,
                        y,
                        shoulder,
                        y + HEAD_HALF_WIDTH,
                    ]),
                ),
                ("transform", translate(direction, 0.0).into()),
                ("fill", "none".into()),
                ("stroke", head.color.into()),
                ("filter", filter(&head)),
                ("stroke-width", 1.into()),
                ("stroke-linecap", "round".into()),
            ],
        );
    }

    /// `drawCallArrow` and `drawMessageHead`.
    fn call_arrow(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let line = self.arrow(m.from_x, m.to_x);
        let ltr = m.to_x >= m.from_x;
        let tip = m.to_x + if ltr { 0.0 } else { 1.0 };
        w.leaf(
            "line",
            &[
                ("class", "zenuml-message-line".into()),
                ("fill", "none".into()),
                ("stroke", line.color.into()),
                ("filter", filter(&line)),
                ("stroke-width", 1.into()),
                ("x1", (m.from_x + if ltr { 1.0 } else { 0.0 }).into()),
                ("y1", m.y.into()),
                ("x2", tip.into()),
                ("y2", m.y.into()),
            ],
        );
        let left = if ltr { tip - 5.0 } else { tip };
        let head = self.arrow(left, left + HEAD_LENGTH);
        let filled = m.kind == MessageKind::Sync;
        let class = if filled {
            "zenuml-arrowhead zenuml-arrowhead-filled"
        } else {
            "zenuml-arrowhead zenuml-arrowhead-open"
        };
        let at = translate(if ltr { tip - 7.0 } else { tip }, m.y - 5.0);
        w.open("g", &[("class", class.into()), ("transform", at.into())]);
        w.open("g", &[("transform", (!ltr).then(mirrored).into())]);
        w.leaf(
            "path",
            &[
                ("d", head_path(filled).into()),
                ("transform", translate(1.0, 0.5).into()),
                ("stroke-linecap", "round".into()),
                ("stroke-width", 1.into()),
                ("stroke", head.color.into()),
                ("filter", filter(&head)),
                ("fill", if filled { head.color } else { "none" }.into()),
            ],
        );
        w.close();
        w.close();
    }

    /// `renderCoreSelfReturn`.
    fn self_return(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let text = self.paint.message_text.as_str();
        let x = m.from_x + 4.0;
        let icon = ink(self.ink, Mark::Label, x, x + 12.0, text);
        draw_return_icon(w, x, m.y - 12.0, 12.0, icon.color, icon.filter.as_deref());
        let x = x + 16.0;
        let y = m.y - 1.0;
        let mut a: Attrs<'_> = vec![
            ("x", x.into()),
            ("y", y.into()),
            ("text-anchor", "start".into()),
            ("class", "zenuml-message-label return-label".into()),
        ];
        let span = (x, m.label_box.width, 0.0);
        push_label_ink(&mut a, self.ink, Mark::Label, span, text);
        a.push(("font-size", self.paint.message_size.into()));
        core_text(w, a, y, &emoji::resolve(&m.label));
    }

    /// `drawCoreSelfCall`.
    fn self_call(&self, w: &mut SvgWriter, m: &Message<'_>, top: f64) {
        let x = m.from_x;
        let is_async = m.kind == MessageKind::Async;
        let offsets = self_call(is_async);
        let line = self.arrow(x + 1.0, x + 29.0);
        let tip = x + if is_async { 1.0 } else { 8.0 };
        let head = self.arrow(tip, tip + 7.0);
        w.open(
            "svg",
            &[
                ("x", (x + 1.0).into()),
                ("y", (top + offsets.arrow_top).into()),
                ("width", 30.into()),
                ("height", 24.into()),
                ("viewBox", Attr::List(vec![0.0, 0.0, 30.0, 24.0])),
            ],
        );
        let path = PathBuilder::new()
            .move_to(0.0, 2.0)
            .line_to(26.0, 2.0)
            .quad_to(28.0, 2.0, 28.0, 4.0)
            .line_to(28.0, 13.0)
            .quad_to(28.0, 15.0, 26.0, 15.0)
            .line_to(if is_async { 1.0 } else { 14.0 }, 15.0)
            .done();
        w.leaf(
            "path",
            &[
                ("d", path.into()),
                ("fill", "none".into()),
                ("stroke", line.color.into()),
                ("filter", filter(&line)),
                ("stroke-width", 1.into()),
                ("class", "self-call-line".into()),
            ],
        );
        let at = translate(if is_async { 0.0 } else { 7.0 }, 10.0);
        w.open("g", &[("transform", at.into())]);
        w.open(
            "svg",
            &[
                ("height", 10.into()),
                ("width", 7.into()),
                ("viewBox", Attr::List(vec![0.0, 0.0, 7.0, 9.0])),
            ],
        );
        w.open("g", &[("transform", mirrored().into())]);
        w.leaf(
            "path",
            &[
                ("d", head_path(!is_async).into()),
                ("stroke", head.color.into()),
                ("filter", filter(&head)),
                ("fill", if is_async { "none" } else { head.color }.into()),
                ("stroke-linecap", "round".into()),
                ("stroke-width", 1.into()),
            ],
        );
        for _ in 0..4 {
            w.close();
        }
        let y = top + offsets.label_baseline;
        let mut a: Attrs<'_> = vec![
            ("x", (x + 6.0).into()),
            ("y", y.into()),
            ("text-anchor", "start".into()),
        ];
        let span = (x + 6.0, m.label_box.width, 0.0);
        let text = self.paint.message_text.as_str();
        push_label_ink(&mut a, self.ink, Mark::Label, span, text);
        a.extend([
            ("font-size", self.paint.message_size.into()),
            ("class", "zenuml-message-label message-label".into()),
        ]);
        let label = crate::v13::core::svg::style::js_trim(&m.label);
        let signature = emoji::resolve(label);
        let Some(assignment) = &m.assignment else {
            core_text(w, a, y, &signature);
            return;
        };
        w.open("text", &a);
        for (text, x) in [
            (assignment.name.as_str(), None),
            ("=", Some(assignment.equals_x)),
            (&signature, Some(assignment.signature_x)),
        ] {
            w.open("tspan", &[("x", x.into())]);
            w.text(text);
            w.close();
        }
        w.close();
    }

    /// `drawCoreCreation`.
    fn creation(&self, w: &mut SvgWriter, m: &Message<'_>) {
        let (to_x, y) = (m.to_x, m.y);
        let rtl = to_x < m.from_x;
        let from_x = m.from_x + if rtl { 0.0 } else { 1.0 };
        let back = if rtl { 1.0 } else { -1.0 };
        let shaft = self.arrow(from_x, to_x);
        let edge = to_x - back;
        let head = self.arrow(edge, edge + back * HEAD_LENGTH);
        w.leaf(
            "line",
            &[
                ("x1", from_x.into()),
                ("y1", y.into()),
                ("x2", to_x.into()),
                ("y2", y.into()),
                ("stroke", shaft.color.into()),
                ("filter", filter(&shaft)),
                ("stroke-width", 1.into()),
                ("stroke-dasharray", MESSAGE_DASH.into()),
                ("class", "message-line".into()),
            ],
        );
        let shoulder = to_x + back * HEAD_LENGTH;
        w.leaf(
            "polyline",
            &[
                (
                    "points",
                    Attr::Points(vec![
                        shoulder,
                        y - HEAD_HALF_WIDTH,
                        to_x,
                        y,
                        shoulder,
                        y + HEAD_HALF_WIDTH,
                    ]),
                ),
                ("transform", translate(-back, 0.0).into()),
                ("fill", "none".into()),
                ("stroke", head.color.into()),
                ("filter", filter(&head)),
                ("stroke-linecap", "round".into()),
            ],
        );
        let label_x = from_x + (to_x - from_x) / 2.0 + if rtl { 3.5 } else { -3.0 };
        let mut a: Attrs<'_> = vec![("x", label_x.into()), ("y", (y - 3.0).into())];
        let span = (label_x, m.label_box.width, 0.5);
        let text = self.paint.message_text.as_str();
        push_label_ink(&mut a, self.ink, Mark::Label, span, text);
        a.extend([
            ("font-size", self.paint.message_size.into()),
            ("text-anchor", "middle".into()),
            ("class", "zenuml-message-label message-label".into()),
        ]);
        w.open("text", &a);
        let payload = m
            .label
            .strip_prefix('«')
            .and_then(|l| l.strip_suffix('»'))
            .filter(|p| !p.is_empty() && *p != "create");
        match payload {
            Some(payload) => {
                for (text, dx) in [("«", None), (payload, Some(4.0)), ("»", Some(4.0))] {
                    w.open("tspan", &[("dx", dx.into())]);
                    w.text(text);
                    w.close();
                }
            }
            None => {
                w.open("tspan", &[]);
                w.text(&m.label);
                w.close();
            }
        }
        w.close();
        if let Some(badge) = &m.badge {
            let x = from_x.min(to_x) - 4.0;
            let mut a: Attrs<'_> = vec![
                ("x", x.into()),
                ("y", (y - 3.0).into()),
                ("text-anchor", "end".into()),
                ("font-size", 12.into()),
            ];
            let mark = Mark::Number { badge: false };
            let span = (x, badge.rect.width - 8.0, 1.0);
            push_label_ink(&mut a, self.ink, mark, span, &self.paint.sequence);
            a.push(("class", "zenuml-seq-num seq-number".into()));
            w.open("text", &a);
            w.text(&badge.text);
            w.close();
        }
    }
}

/// `transforms(scale(-1, 1), translate(-7, 0))`.
fn mirrored() -> String {
    format!("{} {}", scale(-1.0, 1.0), translate(-7.0, 0.0))
}

/// The head of an arrow to the right, in a 7 by 9 box.
fn head_path(closed: bool) -> String {
    let mut path = PathBuilder::new();
    path.move_to(1.0, 1.25)
        .line_to(6.15, 4.5)
        .line_to(1.0, 7.75);
    if closed {
        path.close();
    }
    path.done()
}
