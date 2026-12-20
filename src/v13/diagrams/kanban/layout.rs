//! The kanban custom layout.
//!
//! Ports `src/layout/{layout,metrics,adapter,extent}.ts` of `@mermaid-js/diagram-kanban` for the
//! px profile (the text output's cells are not ported).

use super::{is_bar_priority, KanbanItem, KanbanModel};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::source::label_source;
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::shared::config::readers::{is_numeric, js_to_number};
use crate::v13::shared::layout::{union_rects, PlacedLabel, Rect};

const TITLE_INSET: f64 = 20.0;
const COLUMN_GAP: f64 = 5.0;
const TITLE_ROW: f64 = 25.0;
const CARD_INSET: f64 = 15.0;
const CARD_GAP: f64 = 5.0;
const WRAP_INSET: f64 = 35.0;
const MIN_WRAP: f64 = 1.0;
const LABEL_INSET: f64 = 10.0;
const ICON_GAP: f64 = 6.0;
const CARD_PAD_Y: f64 = 10.0;
const STACK_END: f64 = 30.0;
const STACK_MIN: f64 = 50.0;
pub(super) const RADIUS: f64 = 5.0;
const BAR_INSET_X: f64 = 2.0;
const BAR_INSET_Y: f64 = 2.0;
const BAR_WIDTH: f64 = 4.0;
pub(super) const STROKE: f64 = 1.0;
const COLUMN_TOP: f64 = 1.5;
const MAX_LENGTH: f64 = 10000.0;
const MIN_SECTION_WIDTH: f64 = WRAP_INSET + MIN_WRAP;
/// `PX_META_ROW`.
const META_GROW: f64 = 0.5;
const META_LIFT: f64 = 0.25;

/// A column or card's icon slot (the `?` square is drawn there: no icon pack is registered).
#[derive(Debug, Clone)]
pub(super) struct IconSlot {
    pub(super) rect: Rect,
}

pub(super) struct Bar {
    pub(super) x: f64,
    pub(super) y1: f64,
    pub(super) y2: f64,
    pub(super) priority: String,
}

pub(super) struct CardLayout {
    pub(super) item: usize,
    pub(super) rect: Rect,
    pub(super) icon: Option<IconSlot>,
    pub(super) title: Option<PlacedLabel>,
    pub(super) ticket: Option<PlacedLabel>,
    pub(super) assignee: Option<PlacedLabel>,
    pub(super) bar: Option<Bar>,
}

pub(super) struct ColumnLayout {
    pub(super) item: usize,
    pub(super) ordinal: usize,
    pub(super) rect: Rect,
    pub(super) icon: Option<IconSlot>,
    pub(super) title: Option<PlacedLabel>,
}

pub(super) struct KanbanLayout {
    pub(super) column_stroke: f64,
    pub(super) columns: Vec<ColumnLayout>,
    pub(super) cards: Vec<CardLayout>,
    pub(super) bounds: Rect,
}

struct Env<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    section_width: f64,
    padding: f64,
    font: FontKey,
    icon_size: f64,
    icon_min_title: f64,
    title_room: f64,
    always: bool,
}

impl Env<'_, '_> {
    fn measure(&self, text: Option<&str>, wrap: f64, markdown: bool) -> Option<MeasuredLabel> {
        let text = text?;
        let source = label_source(text, markdown, self.always);
        let label = layout_label(
            &source.text,
            &self.font,
            wrap,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        );
        (!label.lines.is_empty()).then_some(label)
    }
}

/// `configLengths` (px): `kanban.sectionWidth` and `kanban.padding`.
fn config_length(value: Option<&Value>, key: &str) -> f64 {
    let fallback = if key == "sectionWidth" { 200.0 } else { 8.0 };
    let n = match value {
        Some(Value::Str(s)) if is_numeric(s) => Some(js_to_number(value)),
        Some(Value::Num(n)) => Some(*n),
        _ => None,
    };
    match n {
        Some(n) if n.is_finite() && (0.0..=MAX_LENGTH).contains(&n) => {
            if key != "sectionWidth" {
                n
            } else if n == 0.0 {
                fallback
            } else {
                n.max(MIN_SECTION_WIDTH)
            }
        }
        _ => fallback,
    }
}

fn height_of(label: Option<&MeasuredLabel>) -> f64 {
    label.map_or(0.0, |l| l.height)
}

fn placed(text: MeasuredLabel, x: f64, y: f64) -> PlacedLabel {
    PlacedLabel {
        x,
        y,
        width: text.width,
        height: text.height,
        text,
    }
}

struct Header {
    title: Option<MeasuredLabel>,
    /// size, beside
    icon: Option<(f64, bool)>,
    height: f64,
}

fn icon_of(item: &KanbanItem) -> Option<String> {
    let icon = crate::v13::core::svg::style::js_trim(item.icon.as_deref()?);
    (!icon.is_empty()).then(|| icon.to_string())
}

fn measure_header(env: &Env<'_, '_>, item: &KanbanItem, room: f64) -> Header {
    if icon_of(item).is_none() {
        let title = env.measure(Some(&item.label), room, item.markdown);
        let height = height_of(title.as_ref());
        return Header {
            title,
            icon: None,
            height,
        };
    }
    let slot = env.icon_size + ICON_GAP;
    let beside = room >= slot + env.icon_min_title;
    let size = if beside {
        env.icon_size
    } else {
        env.icon_size.min(room)
    };
    let title = env.measure(
        Some(&item.label),
        if beside { room - slot } else { room },
        item.markdown,
    );
    let height = match &title {
        Some(t) if beside => t.height.max(size),
        Some(t) => size + ICON_GAP + t.height,
        None => size,
    };
    Header {
        title,
        icon: Some((size, beside)),
        height,
    }
}

fn place_header(
    header: Header,
    anchor: f64,
    y: f64,
    centre: bool,
) -> (Option<IconSlot>, Option<PlacedLabel>) {
    let start = |width: f64| if centre { anchor - width / 2.0 } else { anchor };
    let Some((size, beside)) = header.icon else {
        return (None, header.title.map(|t| placed_at(t, start, y)));
    };
    let slot = |x: f64| IconSlot {
        rect: Rect::new(x, y, size, size),
    };
    let Some(title) = header.title else {
        return (Some(slot(start(size))), None);
    };
    if beside {
        let icon_x = start(size + ICON_GAP + title.width);
        let t = placed(title, icon_x + size + ICON_GAP, y);
        return (Some(slot(icon_x)), Some(t));
    }
    let tx = start(title.width);
    (
        Some(slot(start(size))),
        Some(placed(title, tx, y + size + ICON_GAP)),
    )
}

fn placed_at(t: MeasuredLabel, start: impl Fn(f64) -> f64, y: f64) -> PlacedLabel {
    let x = start(t.width);
    placed(t, x, y)
}

fn card_of(
    env: &Env<'_, '_>,
    model: &KanbanModel,
    index: usize,
    centre: f64,
    top: f64,
) -> CardLayout {
    let item = &model.items[index];
    let wrap = env.section_width - WRAP_INSET;
    let header = measure_header(env, item, wrap);
    let ticket = env.measure(item.ticket.as_deref(), wrap, false);
    let assignee = env.measure(item.assigned.as_deref(), wrap, false);
    let width = env.section_width - CARD_INSET;
    let left = centre - width / 2.0;
    let stacked = match (&ticket, &assignee) {
        (Some(t), Some(a)) => t.width + a.width >= width - 2.0 * LABEL_INSET,
        _ => false,
    };
    let (grow, lift) = if stacked {
        (1.0, 0.0)
    } else {
        (META_GROW, META_LIFT)
    };
    let meta_row = if stacked {
        height_of(ticket.as_ref()) + height_of(assignee.as_ref())
    } else {
        height_of(ticket.as_ref()).max(height_of(assignee.as_ref()))
    };
    let height = header.height + 2.0 * CARD_PAD_Y + meta_row * grow;
    let title_top = top + CARD_PAD_Y - meta_row * lift;
    let meta_top = title_top + header.height;
    let bar = item
        .priority
        .as_deref()
        .filter(|p| is_bar_priority(p))
        .map(|p| Bar {
            x: left + BAR_INSET_X,
            y1: top + BAR_INSET_Y,
            y2: top + height - BAR_INSET_Y,
            priority: p.to_string(),
        });
    let (icon, title) = place_header(header, left + LABEL_INSET, title_top, false);
    let ticket_h = height_of(ticket.as_ref());
    let ticket = ticket.map(|t| placed(t, left + LABEL_INSET, meta_top));
    let assignee = assignee.map(|a| {
        let x = left + width - LABEL_INSET - a.width;
        placed(
            a,
            x,
            if stacked {
                meta_top + ticket_h
            } else {
                meta_top
            },
        )
    });
    CardLayout {
        item: index,
        rect: Rect::new(left, top, width, height),
        icon,
        title,
        ticket,
        assignee,
        bar,
    }
}

/// `growRect`.
fn grow(r: &Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by)
}

pub(super) fn layout(model: &KanbanModel, ctx: &RenderContext<'_>) -> KanbanLayout {
    let section = ctx.config.at("kanban");
    let read = |key: &str| config_length(section.and_then(|s| s.get(key)), key);
    let section_width = read("sectionWidth");
    let padding = read("padding");
    let font = FontKey {
        family: ctx.theme.value("fontFamily").to_string(),
        size: ctx.theme.number("fontSize"),
        weight: 400.0,
    };
    let mut env = Env {
        ctx,
        section_width,
        padding,
        font,
        icon_size: 0.0,
        icon_min_title: 0.0,
        title_room: 0.0,
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let probe = env.measure(Some("M"), section_width - TITLE_INSET, false);
    let line = height_of(probe.as_ref());
    env.icon_size = line;
    env.icon_min_title = probe.map_or(MIN_WRAP, |p| p.width);
    env.title_room = (TITLE_ROW - line).max(0.0);
    let w = section_width;
    let top = -COLUMN_TOP * w;
    let headers: Vec<Header> = model
        .columns
        .iter()
        .map(|c| measure_header(&env, &model.items[c.item], w - TITLE_INSET))
        .collect();
    let mut title_row = TITLE_ROW;
    for h in &headers {
        title_row = crate::v13::core::svg::escape::js_max(title_row, h.height + env.title_room);
    }
    let mut columns = Vec::with_capacity(model.columns.len());
    let mut cards = Vec::new();
    for (k, (column, header)) in model.columns.iter().zip(headers).enumerate() {
        let left = w / 2.0 + k as f64 * (w + COLUMN_GAP);
        let centre = left + w / 2.0;
        let stack_top = top + title_row;
        let mut y = stack_top;
        for &card in &column.cards {
            let laid = card_of(&env, model, card, centre, y);
            y += laid.rect.height + CARD_GAP;
            cards.push(laid);
        }
        let height = (y - stack_top + STACK_END).max(STACK_MIN) + title_row - TITLE_ROW;
        let (icon, title) = place_header(header, centre, top, true);
        columns.push(ColumnLayout {
            item: column.item,
            ordinal: k + 1,
            rect: Rect::new(left, top, w, height),
            icon,
            title,
        });
    }
    let column_stroke = ctx.theme.number("kanbanColumnStrokeWidth");
    let mut rects = Vec::new();
    for c in &columns {
        rects.push(grow(&c.rect, column_stroke / 2.0));
        if let Some(i) = &c.icon {
            rects.push(i.rect);
        }
        if let Some(t) = &c.title {
            rects.push(t.rect());
        }
    }
    for c in &cards {
        rects.push(grow(&c.rect, STROKE / 2.0));
        if let Some(i) = &c.icon {
            rects.push(i.rect);
        }
        for l in [&c.title, &c.ticket, &c.assignee].into_iter().flatten() {
            rects.push(l.rect());
        }
        if let Some(b) = &c.bar {
            rects.push(Rect::new(
                b.x - BAR_WIDTH / 2.0,
                b.y1,
                BAR_WIDTH,
                b.y2 - b.y1,
            ));
        }
    }
    let bounds = grow(&union_rects(&rects), env.padding);
    KanbanLayout {
        column_stroke,
        columns,
        cards,
        bounds,
    }
}

/// The bar's width, for the renderer.
pub(super) const PRIORITY_BAR_WIDTH: f64 = BAR_WIDTH;
