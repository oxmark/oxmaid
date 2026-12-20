//! Draws a laid-out kanban board.
//!
//! Ports `src/render/{render,paint,assets,links}.ts` of `@mermaid-js/diagram-kanban`. No icons
//! extension is ported, so an item icon is v12's `?` square
//! (`shared/src/svg/unknown-icon.ts`).

use super::layout::{self, KanbanLayout, PRIORITY_BAR_WIDTH, RADIUS, STROKE};
use super::KanbanModel;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::url::{check_url, SecurityLevel};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{translate, SvgWriter};
use crate::v13::shared::layout::PlacedLabel;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::unknown_icon::unknown_icon;

/// `PALETTE_LIMIT`.
const PALETTE_LIMIT: usize = 12;

/// `cls`: each class with its non-word characters removed, each after a space.
fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

struct Paints {
    /// Per slot: fill, stroke, label.
    columns: Vec<Option<(String, String)>>,
    labels: Vec<Option<String>>,
    low: Option<String>,
    text: String,
    card: Option<(String, String)>,
}

fn paints(ctx: &RenderContext<'_>, l: &KanbanLayout) -> Paints {
    let theme = &ctx.theme;
    let mut columns: Vec<Option<(String, String)>> = vec![None; PALETTE_LIMIT];
    let mut labels: Vec<Option<String>> = vec![None; PALETTE_LIMIT];
    let outlined = theme.value("kanbanColumnOutlined") == "true";
    for c in &l.columns {
        let n = (c.ordinal + 1) % PALETTE_LIMIT;
        if columns[n].is_none() {
            let fill = theme.color(&format!("kanbanColumn{n}"));
            let stroke = if outlined {
                theme.color(&format!("kanbanColumnStroke{n}"))
            } else {
                fill.clone()
            };
            columns[n] = Some((fill, stroke));
        }
        if (c.title.is_some() || c.icon.is_some()) && labels[n].is_none() {
            labels[n] = Some(theme.color(&format!("kanbanColumnLabel{n}")));
        }
    }
    let low = (l
        .cards
        .iter()
        .any(|c| c.bar.as_ref().is_some_and(|b| b.priority == "Low"))
        && theme.value("kanbanLowPriorityColor") != "currentColor")
        .then(|| theme.color("kanbanLowPriorityColor"));
    let text = theme.color("textColor");
    let card =
        (!l.cards.is_empty()).then(|| (theme.color("background"), theme.color("nodeBorder")));
    Paints {
        columns,
        labels,
        low,
        text,
        card,
    }
}

/// `PRIORITY_COLORS`, `Low` the theme's where it sets one.
fn priority_paint<'a>(p: &str, paint: &'a Paints) -> &'a str {
    match p {
        "Very High" => "red",
        "High" => "orange",
        "Low" => paint.low.as_deref().unwrap_or("blue"),
        _ => "lightblue",
    }
}

/// Writes the whole `<svg>` document.
pub(crate) fn render(model: &KanbanModel, ctx: &RenderContext<'_>) -> String {
    let l = layout::layout(model, ctx);
    let paint = paints(ctx, &l);
    let family = ctx.theme.font("fontFamily");
    let size = ctx.theme.length("fontSize");
    let mut w = ctx.writer("kanban");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "kanban",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("kanban.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", family.as_str().into()),
                ("font-size", size.as_str().into()),
            ],
        },
    );
    if !l.columns.is_empty() {
        w.open("g", &[("class", "sections".into())]);
        for c in &l.columns {
            let item = &model.items[c.item];
            let n = (c.ordinal + 1) % PALETTE_LIMIT;
            let class = format!("cluster section-{}{}", c.ordinal, cls(&item.classes));
            w.open(
                "g",
                &[
                    ("class", class.into()),
                    ("data-id", item.ast.as_str().into()),
                    ("data-ast", item.ast.as_str().into()),
                ],
            );
            let (fill, stroke) = paint.columns[n].clone().unwrap_or_default();
            w.outline(
                OutlineRole::Group,
                OutlineTag::Rect,
                &[
                    ("x", c.rect.x.into()),
                    ("y", c.rect.y.into()),
                    ("width", c.rect.width.into()),
                    ("height", c.rect.height.into()),
                    ("rx", RADIUS.into()),
                    ("ry", RADIUS.into()),
                    ("fill", fill.as_str().into()),
                    ("stroke", stroke.as_str().into()),
                    ("stroke-width", l.column_stroke.into()),
                ],
            );
            let ink = paint.labels[n].clone().unwrap_or_default();
            if let Some(icon) = &c.icon {
                draw_icon(&mut w, icon);
            }
            if let Some(t) = &c.title {
                draw_label(&mut w, t, "cluster-label", &ink, false);
            }
            w.close();
        }
        w.close();
    }
    if let Some((fill, stroke)) = &paint.card {
        w.open("g", &[("class", "items".into())]);
        for card in &l.cards {
            let item = &model.items[card.item];
            w.open(
                "g",
                &[
                    ("class", format!("node{}", cls(&item.classes)).into()),
                    ("data-id", item.ast.as_str().into()),
                    ("data-ast", item.ast.as_str().into()),
                ],
            );
            w.outline(
                OutlineRole::Node,
                OutlineTag::Rect,
                &[
                    ("class", "basic label-container".into()),
                    ("x", card.rect.x.into()),
                    ("y", card.rect.y.into()),
                    ("width", card.rect.width.into()),
                    ("height", card.rect.height.into()),
                    ("rx", RADIUS.into()),
                    ("ry", RADIUS.into()),
                    ("fill", fill.as_str().into()),
                    ("stroke", stroke.as_str().into()),
                    ("stroke-width", STROKE.into()),
                ],
            );
            if let Some(bar) = &card.bar {
                w.leaf(
                    "line",
                    &[
                        ("class", "kanban-priority".into()),
                        ("x1", bar.x.into()),
                        ("y1", bar.y1.into()),
                        ("x2", bar.x.into()),
                        ("y2", bar.y2.into()),
                        ("stroke", priority_paint(&bar.priority, &paint).into()),
                        ("stroke-width", PRIORITY_BAR_WIDTH.into()),
                    ],
                );
            }
            if let Some(icon) = &card.icon {
                draw_icon(&mut w, icon);
            }
            if let Some(t) = &card.title {
                draw_label(&mut w, t, "label", &paint.text, true);
            }
            if let Some(t) = &card.ticket {
                match ticket_url(item.ticket.as_deref(), ctx) {
                    Some(href) => {
                        w.open(
                            "a",
                            &[
                                ("class", "kanban-ticket-link".into()),
                                ("href", href.into()),
                                ("target", "_blank".into()),
                                ("text-decoration", "underline".into()),
                            ],
                        );
                        draw_label(&mut w, t, "label", &paint.text, true);
                        w.close();
                    }
                    None => draw_label(&mut w, t, "label", &paint.text, true),
                }
            }
            if let Some(a) = &card.assignee {
                draw_assignee(&mut w, a, &paint.text);
            }
            w.close();
        }
        w.close();
    }
    w.close();
    w.finish()
}

fn draw_icon(w: &mut SvgWriter, icon: &layout::IconSlot) {
    w.open(
        "g",
        &[
            ("class", "kanban-icon".into()),
            ("transform", translate(icon.rect.x, icon.rect.y).into()),
        ],
    );
    unknown_icon(w, Some(icon.rect.width));
    w.close();
}

fn draw_label(w: &mut SvgWriter, label: &PlacedLabel, class: &str, fill: &str, left: bool) {
    w.open("g", &[("class", class.into()), ("fill", fill.into())]);
    w.label_with(
        &label.text,
        left || label.text.left,
        label.centre_x(),
        label.centre_y(),
        &[],
    );
    w.close();
}

/// A card's assignee, right-aligned at the card's right inset.
fn draw_assignee(w: &mut SvgWriter, label: &PlacedLabel, fill: &str) {
    let t = &label.text;
    if t.left || !t.lines.iter().all(|line| line.iter().all(|r| r.is_plain())) {
        draw_label(w, label, "label", fill, true);
        return;
    }
    let x = label.x + label.width;
    let y = |i: usize| label.y + i as f64 * t.line_height + t.baseline;
    let line = |i: usize| {
        let s: String = t.lines[i].iter().map(|r| r.text.as_str()).collect();
        if s.is_empty() {
            " ".to_string()
        } else {
            s
        }
    };
    w.open("g", &[("class", "label".into()), ("fill", fill.into())]);
    if t.lines.len() == 1 {
        w.open(
            "text",
            &[
                ("x", x.into()),
                ("y", y(0).into()),
                ("text-anchor", "end".into()),
            ],
        );
        w.text(&line(0));
    } else {
        w.open(
            "text",
            &[
                ("text-anchor", "end".into()),
                ("xml:space", "preserve".into()),
            ],
        );
        for i in 0..t.lines.len() {
            w.open("tspan", &[("x", x.into()), ("y", y(i).into())]);
            w.text(&line(i));
            w.close();
        }
    }
    w.close();
    w.close();
}

/// `RE_DRAWN_TAG` removed: `<b>`, `<br>` and the other drawn tags.
fn without_drawn_tags(s: &str) -> String {
    const TAGS: &[&str] = &[
        "strong", "strike", "sub", "sup", "del", "ins", "em", "br", "b", "i", "u", "s",
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt + 1..];
        let body = after.strip_prefix('/').unwrap_or(after);
        let name = TAGS.iter().find(|t| {
            body.get(..t.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(t))
                && match body[t.len()..].chars().next() {
                    Some('>' | '/') => true,
                    Some(c) => c.is_whitespace(),
                    None => false,
                }
        });
        let end = name.and_then(|t| {
            let tail = &body[t.len()..];
            let close = tail.find(['>', '<'])?;
            (tail.as_bytes()[close] == b'>').then(|| {
                let consumed = after.len() - tail.len() + close + 1;
                lt + 1 + consumed
            })
        });
        match end {
            Some(e) => rest = &rest[e..],
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `ticketUrl`: `kanban.ticketBaseUrl` with its first `#TICKET#` replaced, checked.
fn ticket_url(ticket: Option<&str>, ctx: &RenderContext<'_>) -> Option<String> {
    let base = ctx.config.str("kanban.ticketBaseUrl")?;
    let text = without_drawn_tags(ticket?);
    if text.is_empty() || base.is_empty() {
        return None;
    }
    let url = base.replacen("#TICKET#", &text, 1);
    let level = SecurityLevel::resolve(ctx.config.str("securityLevel"));
    check_url(&url, level, None)
}
