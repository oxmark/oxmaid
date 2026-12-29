//! Paints a laid-out timeline. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-timeline`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use super::layout::{
    box_strokes, gradient_on, layout, scale_colors, weight_of, Line, TBox, TITLE_FONT_SIZE,
    TITLE_FONT_WEIGHT,
};
use super::TimelineModel;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{check_color, check_css_color};
use crate::v13::core::svg::{js_number, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::theme::color::Rgba;
use crate::v13::diagrams::charts_common::font_size_px;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

pub(super) const PALETTE_SLOTS: usize = 12;
const EVENT_BRIGHTNESS: f64 = 1.2;
const EVENT_OFFSET_SHARE: f64 = 0.5;
const NORMAL_WEIGHT: f64 = 400.0;
const MAX_PALETTE: usize = 64;
const DASH: &str = "5, 5";
const FIRST_LINE_EM: f64 = 1.0;

/// `BoxPaint`.
#[derive(Clone)]
struct BoxPaint {
    fill: String,
    stroke: Option<String>,
    stroke_width: Option<String>,
    text: String,
    rule: Option<(String, f64)>,
    color_id: Option<String>,
}

/// JavaScript's `Math.round`.
fn js_round(n: f64) -> f64 {
    (n + 0.5).floor()
}

/// `byte`.
fn byte(n: f64) -> String {
    let v = js_round(n.clamp(0.0, 255.0));
    format!("{:02x}", v as u32)
}

/// `brighter`.
fn brighter(c: &str, rgba: Option<Rgba>) -> String {
    let Some(rgba) = rgba else {
        return c.to_string();
    };
    let up = |v: f64| byte(js_round(v.clamp(0.0, 255.0)) * EVENT_BRIGHTNESS);
    let alpha = if rgba[3] >= 1.0 {
        String::new()
    } else {
        byte(rgba[3] * 255.0)
    };
    let hex = format!(
        "#{}{}{}{}",
        up(rgba[0]),
        up(rgba[1]),
        up(rgba[2]),
        if alpha == "ff" { "" } else { &alpha }
    );
    check_color(&hex).map_or_else(|| c.to_string(), str::to_string)
}

/// `splitPalette`.
fn split_palette(raw: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut depth: i32 = 0;
    let mut start = 0;
    let mut push = |end: usize, start: &mut usize| {
        let item = crate::v13::core::svg::style::js_trim(&raw[*start..end]);
        if !item.is_empty() {
            out.push(item.to_string());
        }
        *start = end + 1;
    };
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => push(i, &mut start),
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    push(raw.len(), &mut start);
    Some(out)
}

/// `scaleOverrides`.
struct Overrides<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    authored: HashSet<String>,
    lists: RefCell<HashMap<&'static str, bool>>,
}

impl Overrides<'_, '_> {
    fn has_list(&self, name: &'static str) -> bool {
        if let Some(&hit) = self.lists.borrow().get(name) {
            return hit;
        }
        let raw = self
            .ctx
            .config
            .at("themeVariables")
            .and_then(Value::as_obj)
            .and_then(|vars| vars.get(name));
        let hit = match raw {
            Some(Value::Arr(items)) => {
                !items.is_empty()
                    && items.len() <= MAX_PALETTE
                    && items
                        .iter()
                        .all(|i| matches!(i, Value::Str(s) if check_css_color(s).is_some()))
            }
            Some(Value::Str(s)) => split_palette(s).is_some_and(|items| {
                !items.is_empty()
                    && items.len() <= MAX_PALETTE
                    && items.iter().all(|i| check_css_color(i).is_some())
            }),
            _ => false,
        };
        self.lists.borrow_mut().insert(name, hit);
        hit
    }

    fn has(&self, name: &'static str, slot: usize) -> bool {
        !self.ctx.theme.palette(name).is_empty()
            && (self.has_list(name)
                || self
                    .authored
                    .contains(&format!("{name}{}", slot % PALETTE_SLOTS)))
    }

    fn color(&self, name: &'static str, slot: usize, bright: bool) -> Option<String> {
        if !self.has(name, slot) {
            return None;
        }
        let list = self.ctx.theme.palette(name);
        let i = (slot % PALETTE_SLOTS) % list.len();
        Some(if bright {
            brighter(&list[i], self.ctx.theme.palette_rgba(name)[i])
        } else {
            list[i].clone()
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Scale,
    Tinted,
    Plain,
}

/// `Paints`.
struct Paints<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    overrides: Overrides<'a, 'c>,
    scheme: Scheme,
    gradient: Option<String>,
    rule_width: f64,
    outline_width: f64,
    stroke_width: Option<String>,
    border_len: usize,
    solid: bool,
    tints: RefCell<HashMap<usize, BoxPaint>>,
    line: String,
    title: String,
    radius: f64,
    shift: f64,
    shadow: Option<String>,
    label_weight: Option<String>,
}

impl Paints<'_, '_> {
    fn named(&self, name: &str, bright: bool) -> String {
        let r = self.ctx.theme.color(name);
        // Under `theme: 'auto'` a colour switches with the page, so events keep the variable.
        if bright && !self.ctx.theme.is_auto() {
            brighter(&r, self.ctx.theme.rgba(name))
        } else {
            r
        }
    }

    /// `on`: the colour of what is drawn on a fill. On a `literal` fill (a palette entry, from the
    /// light theme under `auto`) it is literal too, so that the pair never flips separately.
    fn on(&self, literal: bool, name: &str, bright: bool) -> String {
        let theme = &self.ctx.theme;
        if !theme.is_auto() || !literal {
            return self.named(name, bright);
        }
        let value = theme.value(name);
        match check_color(&value) {
            None => self.named(name, bright),
            Some(c) if bright => brighter(c, theme.rgba(name)),
            Some(c) => c.to_string(),
        }
    }

    fn slotted(&self, name: &str, slot: usize, bright: bool) -> Option<String> {
        let list = self.ctx.theme.palette(name);
        if list.is_empty() {
            return None;
        }
        let i = (slot % PALETTE_SLOTS) % list.len();
        Some(if bright {
            brighter(&list[i], self.ctx.theme.palette_rgba(name)[i])
        } else {
            list[i].clone()
        })
    }

    fn paint_of(&self, slot: usize, bright: bool) -> BoxPaint {
        match self.scheme {
            Scheme::Scale => {
                let tint = if self.gradient.is_some() {
                    self.overrides.color("cScale", slot, bright)
                } else {
                    self.slotted("cScale", slot, bright)
                };
                let lit = tint.is_some();
                let fill = tint.unwrap_or_else(|| self.named("mainBkg", bright));
                let text = self
                    .slotted("cScaleLabel", slot, bright)
                    .unwrap_or_else(|| self.on(lit, "nodeBorder", bright));
                let rule = if self.gradient.is_some() {
                    self.overrides
                        .color("cScaleInv", slot, bright)
                        .unwrap_or_else(|| self.named("nodeBorder", bright))
                } else {
                    self.slotted("cScaleInv", slot, bright)
                        .unwrap_or_else(|| self.on(lit, "nodeBorder", bright))
                };
                BoxPaint {
                    fill,
                    stroke: self.gradient.clone(),
                    stroke_width: self
                        .gradient
                        .as_ref()
                        .map(|_| js_number(self.outline_width)),
                    text,
                    rule: Some((rule, self.rule_width)),
                    color_id: None,
                }
            }
            Scheme::Tinted => {
                let k = slot % PALETTE_SLOTS;
                if let Some(p) = self.tints.borrow().get(&k) {
                    return p.clone();
                }
                let b = k % self.border_len.max(1);
                let custom_fill = self.overrides.color("cScale", slot, false);
                let custom_label = self.overrides.color("cScaleLabel", slot, false);
                let p =
                    BoxPaint {
                        fill: custom_fill
                            .clone()
                            .unwrap_or_else(|| self.named(&format!("timelineSlotFill{b}"), false)),
                        stroke: Some(custom_fill.clone().unwrap_or_else(|| {
                            self.named(&format!("timelineSlotBorder{b}"), false)
                        })),
                        stroke_width: self.stroke_width.clone(),
                        text: custom_label
                            .unwrap_or_else(|| self.on(custom_fill.is_some(), "textColor", false)),
                        rule: None,
                        color_id: Some(format!("color-{b}")),
                    };
                self.tints.borrow_mut().insert(k, p.clone());
                p
            }
            Scheme::Plain => {
                let custom = self.overrides.color("cScale", slot, bright);
                let tint = custom
                    .clone()
                    .or_else(|| self.slotted("borderColorArray", slot, bright));
                let solid_fill = custom.or_else(|| if self.solid { tint.clone() } else { None });
                let stroke = tint.unwrap_or_else(|| match &self.gradient {
                    Some(g) => g.clone(),
                    None => self.named("nodeBorder", bright),
                });
                BoxPaint {
                    fill: solid_fill
                        .clone()
                        .unwrap_or_else(|| self.named("mainBkg", bright)),
                    stroke: Some(stroke),
                    stroke_width: self.stroke_width.clone(),
                    text: self
                        .overrides
                        .color("cScaleLabel", slot, bright)
                        .unwrap_or_else(|| self.on(solid_fill.is_some(), "nodeBorder", bright)),
                    rule: None,
                    color_id: (self.border_len > 0)
                        .then(|| format!("color-{}", (slot % PALETTE_SLOTS) % self.border_len)),
                }
            }
        }
    }
}

/// `authoredColours`.
fn authored_colours(ctx: &RenderContext<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    if let Some(vars) = ctx.config.at("themeVariables").and_then(Value::as_obj) {
        for (name, v) in vars.iter() {
            if let Value::Str(s) = v {
                if check_css_color(s).is_some() {
                    names.insert(name.to_string());
                }
            }
        }
    }
    names
}

fn paints<'a, 'c>(ctx: &'a RenderContext<'c>, titled: bool, slots: &[usize]) -> Paints<'a, 'c> {
    let th = &ctx.theme;
    let gradient_on = gradient_on(ctx);
    let gradient = gradient_on.then(|| th.outline("nodeBorder"));
    let (outline_width, rule_width) = box_strokes(ctx);
    let weight = weight_of(&th.value("fontWeight"), 700.0, NORMAL_WEIGHT);
    let border_len = th.palette("borderColorArray").len();
    let scheme = if scale_colors(ctx) {
        Scheme::Scale
    } else if th.value("timelineTintedBoxes") == "true" && !gradient_on && border_len > 0 {
        Scheme::Tinted
    } else {
        Scheme::Plain
    };
    let mut p = Paints {
        ctx,
        overrides: Overrides {
            ctx,
            authored: authored_colours(ctx),
            lists: RefCell::new(HashMap::new()),
        },
        scheme,
        gradient,
        rule_width,
        outline_width,
        stroke_width: None,
        border_len,
        solid: !th.palette("bkgColorArray").is_empty(),
        tints: RefCell::new(HashMap::new()),
        line: String::new(),
        title: String::new(),
        radius: 0.0,
        shift: 0.0,
        shadow: None,
        label_weight: (weight != NORMAL_WEIGHT).then(|| js_number(weight)),
    };
    let shadow = |p: &Paints<'_, '_>| {
        (p.ctx.theme.value("dropShadow") != "none").then(|| p.ctx.theme.filter("dropShadow"))
    };
    match scheme {
        Scheme::Scale => {
            let fill = th.palette("cScale");
            let inv = th.palette("cScaleInv");
            let text = th.palette("cScaleLabel");
            p.line = p
                .slotted("cScaleLabel", PALETTE_SLOTS - 1, false)
                .unwrap_or_else(|| p.named("nodeBorder", false));
            if p.gradient.is_some() || fill.is_empty() {
                p.named("mainBkg", false);
            }
            if p.gradient.is_some() || inv.is_empty() || text.is_empty() {
                p.named("nodeBorder", false);
            }
        }
        Scheme::Tinted => {
            p.line = p.named("lineColor", false);
            p.shadow = shadow(&p);
            p.stroke_width = Some(th.length("strokeWidth"));
            p.named("textColor", false);
            for &slot in slots {
                p.paint_of(slot, false);
            }
        }
        Scheme::Plain => {
            p.line = p.named("nodeBorder", false);
            p.shadow = shadow(&p);
            p.stroke_width = Some(th.length("strokeWidth"));
            if !p.solid || border_len == 0 {
                p.named("mainBkg", false);
            }
        }
    }
    p.radius = th.number("timelineRadius");
    p.shift = th.number("timelineEventLabelShift");
    p.title = if titled {
        th.color("textColor")
    } else {
        "none".to_string()
    };
    p
}

/// `renderTimeline`.
pub(crate) fn render(model: &TimelineModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let mut slots = Vec::new();
    for s in &l.sections {
        slots.push(s.slot);
    }
    for p in &l.periods {
        slots.push(p.b.slot);
        slots.extend(p.events.iter().map(|e| e.slot));
    }
    let paint = paints(ctx, l.title.is_some(), &slots);
    let mut w = ctx.writer("timeline");
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let b = &l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "timeline",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: !matches!(
                ctx.config.at("timeline.useMaxWidth"),
                Some(Value::Bool(false))
            ),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("font-size", font_size.as_str().into()),
            ],
        },
    );
    if l.td {
        draw_axis(&mut w, &paint, &l.axis);
    }
    for s in &l.sections {
        let offset = ctx.theme.padding("timelineLabelOffset", s.padding);
        draw_node(
            &mut w,
            &paint,
            s,
            &paint.paint_of(s.slot, false),
            offset,
            Some(&s.ast),
        );
    }
    for (i, p) in l.periods.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", "taskWrapper".into()),
                ("data-id", p.b.ast.as_str().into()),
                ("data-ast", p.b.ast.as_str().into()),
            ],
        );
        let offset = ctx.theme.padding("timelineLabelOffset", p.b.padding);
        draw_node(
            &mut w,
            &paint,
            &p.b,
            &paint.paint_of(p.b.slot, false),
            offset,
            None,
        );
        w.close();
        let connectors = l.connectors.iter().filter(|c| c.period == i);
        if !l.td {
            for c in connectors.clone() {
                draw_connector(&mut w, &paint, &c.line, &p.b.ast);
            }
        }
        for (k, e) in p.events.iter().enumerate() {
            w.open(
                "g",
                &[
                    ("class", "eventWrapper".into()),
                    ("data-id", e.ast.as_str().into()),
                    ("data-ast", e.ast.as_str().into()),
                ],
            );
            let offset = e.padding * EVENT_OFFSET_SHARE + paint.shift;
            draw_node(
                &mut w,
                &paint,
                e,
                &paint.paint_of(e.slot, true),
                offset,
                None,
            );
            w.close();
            if l.td {
                for c in connectors.clone().filter(|c| c.event == Some(k)) {
                    draw_connector(&mut w, &paint, &c.line, &e.ast);
                }
            }
        }
    }
    if let Some(t) = &l.title {
        let size = font_size_px(
            Some(&Value::Str(TITLE_FONT_SIZE.into())),
            ctx.theme.number("fontSize"),
        )
        .unwrap_or(f64::NAN);
        let weight = js_number(TITLE_FONT_WEIGHT);
        w.label_with(
            &t.text,
            true,
            t.x + t.text.width / 2.0,
            t.y + t.height / 2.0,
            &[
                ("class", "timeline-title".into()),
                ("fill", paint.title.as_str().into()),
                ("font-size", size.into()),
                ("font-weight", weight.as_str().into()),
            ],
        );
    }
    if !l.td {
        draw_axis(&mut w, &paint, &l.axis);
    }
    w.close();
    w.finish()
}

fn draw_node(
    w: &mut SvgWriter,
    paints: &Paints<'_, '_>,
    b: &TBox,
    paint: &BoxPaint,
    offset: f64,
    ast: Option<&str>,
) {
    let n = (b.slot % PALETTE_SLOTS) as i64 - 1;
    let class = format!("timeline-node section-{n}");
    w.open(
        "g",
        &[
            ("class", class.as_str().into()),
            ("data-id", b.ast.as_str().into()),
            ("data-ast", ast.into()),
            ("data-color-id", paint.color_id.as_deref().into()),
        ],
    );
    let r = 0f64.max(paints.radius.min(b.width / 2.0).min(b.height / 2.0));
    let x2 = b.x + b.width;
    let y2 = b.y + b.height;
    let mut path = PathBuilder::new();
    path.move_to(b.x, y2);
    if r > 0.0 {
        path.line_to(b.x, b.y + r)
            .quad_to(b.x, b.y, b.x + r, b.y)
            .line_to(x2 - r, b.y)
            .quad_to(x2, b.y, x2, b.y + r);
    } else {
        path.line_to(b.x, b.y).line_to(x2, b.y);
    }
    let d = path.line_to(x2, y2).close().done();
    let filter = paint.stroke.as_ref().and(paints.shadow.as_deref());
    w.leaf(
        "path",
        &[
            ("class", "node-bkg".into()),
            ("d", d.as_str().into()),
            ("fill", paint.fill.as_str().into()),
            ("stroke", paint.stroke.as_deref().into()),
            ("stroke-width", paint.stroke_width.as_deref().into()),
            ("filter", filter.into()),
        ],
    );
    if let Some((stroke, width)) = &paint.rule {
        let class = format!("node-line-{n}");
        w.leaf(
            "line",
            &[
                ("class", class.as_str().into()),
                ("x1", b.x.into()),
                ("y1", y2.into()),
                ("x2", x2.into()),
                ("y2", y2.into()),
                ("stroke", stroke.as_str().into()),
                ("stroke-width", (*width).into()),
            ],
        );
    }
    let label = &b.label;
    let lead = paints.ctx.theme.number("fontSize") * FIRST_LINE_EM;
    let top = b.y + offset + lead - label.line_height / 2.0;
    let mut a: Attrs<'_> = vec![
        ("data-id", b.ast.as_str().into()),
        ("fill", paint.text.as_str().into()),
    ];
    a.push(("font-weight", paints.label_weight.as_deref().into()));
    w.label(label, b.x + b.width / 2.0, top + label.height / 2.0, &a);
    w.close();
}

fn draw_connector(w: &mut SvgWriter, paint: &Paints<'_, '_>, l: &Line, id: &str) {
    w.open(
        "g",
        &[("class", "lineWrapper".into()), ("data-id", id.into())],
    );
    draw_line(w, paint, l, true);
    w.close();
}

fn draw_line(w: &mut SvgWriter, paint: &Paints<'_, '_>, l: &Line, dashed: bool) {
    w.leaf(
        "line",
        &[
            ("x1", l.x1.into()),
            ("y1", l.y1.into()),
            ("x2", l.x2.into()),
            ("y2", l.y2.into()),
            ("stroke", paint.line.as_str().into()),
            ("stroke-width", l.width.into()),
            (
                "stroke-dasharray",
                if dashed { Attr::Str(DASH) } else { Attr::None },
            ),
        ],
    );
    let (tip, left, right) = (&l.arrow.tip, &l.arrow.left, &l.arrow.right);
    let d = PathBuilder::new()
        .move_to(left.x, left.y)
        .line_to(tip.x, tip.y)
        .line_to(right.x, right.y)
        .close()
        .done();
    w.leaf(
        "path",
        &[
            ("class", "arrowhead".into()),
            ("d", d.as_str().into()),
            ("fill", paint.line.as_str().into()),
        ],
    );
}

fn draw_axis(w: &mut SvgWriter, paint: &Paints<'_, '_>, axis: &Line) {
    w.open("g", &[("class", "lineWrapper".into())]);
    draw_line(w, paint, axis, false);
    w.close();
}
