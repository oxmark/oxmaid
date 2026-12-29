//! `render/group-ink.ts`: keeps what is drawn over a coloured group readable.

use std::borrow::Cow;

use super::super::model::Group;
use crate::v13::core::svg::style::check_filter;
use crate::v13::core::svg::{Attr, Attrs};
use crate::v13::core::theme::color::{composite, contrast_ratio, parse_color, Rgba};
use crate::v13::core::theme::Theme;
use crate::v13::shared::layout::Rect;

/// `NUMBER_BADGE_OPACITY`.
pub(super) const NUMBER_BADGE_OPACITY: f64 = 0.06;

/// `readableInk`.
fn readable(background: Rgba) -> &'static str {
    let black = contrast_ratio([0.0, 0.0, 0.0, 1.0], background);
    if black >= contrast_ratio([255.0, 255.0, 255.0, 1.0], background) {
        "black"
    } else {
        "white"
    }
}

/// `groupTitleInk`.
pub(super) fn title_ink(paint: Rgba, frame: Rgba) -> &'static str {
    readable(composite(paint, frame))
}

/// What is drawn over a group.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    Label,
    /// A sequence number, over its badge or not.
    Number {
        badge: bool,
    },
    Arrow,
    Lifeline,
}

/// `ColorSpan`.
struct Span {
    left: f64,
    right: f64,
    background: Rgba,
}

/// `groupInk`.
pub(super) struct GroupInk {
    spans: Vec<Span>,
    label: Option<Rgba>,
    number: Option<Rgba>,
    arrow: Option<Rgba>,
    lifeline: Option<Rgba>,
}

/// A colour and the filter that gives it an edge (`inkPaint`).
pub(super) struct Ink<'a> {
    pub color: &'a str,
    pub filter: Option<Cow<'static, str>>,
}

impl GroupInk {
    pub(super) fn new(theme: &Theme, groups: &[(&Group, Rect)]) -> Option<GroupInk> {
        if groups.iter().all(|(g, _)| g.color.is_none()) {
            return None;
        }
        let frame = theme.rgba("zenumlFrameBkg").filter(|f| f[3] == 1.0)?;
        let spans: Vec<Span> = groups
            .iter()
            .filter_map(|(g, r)| {
                let fill = parse_color(g.color.as_deref()?).filter(|c| c[3] != 0.0)?;
                Some(Span {
                    left: r.x - 0.5,
                    right: r.x + r.width + 0.5,
                    background: composite(fill, frame),
                })
            })
            .collect();
        if spans.is_empty() {
            return None;
        }
        Some(GroupInk {
            spans,
            number: theme.rgba("zenumlSequenceColor"),
            label: theme.rgba("zenumlMessageTextColor"),
            arrow: theme.rgba("zenumlMessageColor"),
            lifeline: theme.rgba("zenumlLifelineColor"),
        })
    }

    /// The colour a mark needs between two abscissas, and whether it also lies out of the group.
    fn change(&self, mark: Mark, start: f64, end: f64) -> Option<(&'static str, bool)> {
        let ink = match mark {
            Mark::Label => self.label,
            Mark::Number { .. } => self.number,
            Mark::Arrow => self.arrow,
            Mark::Lifeline => self.lifeline,
        }?;
        let least = if mark == Mark::Arrow { 3.0 } else { 4.5 };
        let (low, high) = (start.min(end), start.max(end));
        for span in self.spans.iter().rev() {
            if low >= span.right || high <= span.left {
                continue;
            }
            // `correction`
            let inside = if mark == (Mark::Number { badge: true }) {
                let badge = [ink[0], ink[1], ink[2], ink[3] * NUMBER_BADGE_OPACITY];
                composite(badge, span.background)
            } else {
                span.background
            };
            if contrast_ratio(composite(ink, inside), inside) < least {
                return Some((readable(inside), low < span.left || high > span.right));
            }
            if low >= span.left && high <= span.right {
                return None;
            }
        }
        None
    }
}

/// `inkPaint` of `ink(mark, start, end)`.
pub(super) fn ink<'a>(
    group: Option<&GroupInk>,
    mark: Mark,
    start: f64,
    end: f64,
    fallback: &'a str,
) -> Ink<'a> {
    match group.and_then(|g| g.change(mark, start, end)) {
        None => Ink {
            color: fallback,
            filter: None,
        },
        Some((color, false)) => Ink {
            color,
            filter: None,
        },
        Some((color, true)) => Ink {
            color: fallback,
            filter: check_filter(&format!(
                "drop-shadow(0 1px 0 {color}) drop-shadow(0 -1px 0 {color})"
            ))
            .map(Cow::Owned),
        },
    }
}

/// `labelInk`: pushes the fill of a text of `width`, whose anchor at `x` is `offset` of it
/// (0 for `start`, 0.5 for `middle`, 1 for `end`).
pub(super) fn push_label_ink<'a>(
    attrs: &mut Attrs<'a>,
    group: Option<&GroupInk>,
    mark: Mark,
    (x, width, offset): (f64, f64, f64),
    fallback: &'a str,
) {
    let left = x - offset * width;
    let paint = ink(group, mark, left, left + width, fallback);
    attrs.push(("fill", paint.color.into()));
    let filter = paint.filter.map_or(Attr::None, |f| f.into_owned().into());
    attrs.push(("filter", filter));
}
