//! Ports `src/render/{render,paint}.ts`: paints the laid-out chart in v12's order.

use std::collections::HashMap;

use super::layout::{
    layout, Axis, Bar, BarKind, GanttLayout, Placed, SectionLabel, Side, BAR_RADIUS,
    MILESTONE_ROTATION, MILESTONE_SCALE, TICK_FONT_SIZE, TITLE_FONT_SIZE, VERT_FONT_SIZE,
};
use super::GanttModel;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{
    check_css_color, declaration_value, is_css_number, is_safe_style_value,
};
use crate::v13::core::svg::{rotate, scale, translate, Attr, SvgWriter};
use crate::v13::core::text::{style, MeasuredLabel};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const STYLED_SLOTS: usize = 4;
const BAR_STROKE_WIDTH: f64 = 2.0;
const TODAY_STROKE_WIDTH: f64 = 2.0;
const BAND_OPACITY: f64 = 0.2;
const TICK_OPACITY: f64 = 0.8;
const CLICKABLE: &str = "#003163";

/// v12's bar state class.
fn state_of(b: &Bar) -> &'static str {
    if b.active {
        if b.crit {
            "activeCrit"
        } else {
            "active"
        }
    } else if b.done {
        if b.crit {
            "doneCrit"
        } else {
            "done"
        }
    } else if b.crit {
        "crit"
    } else {
        "task"
    }
}

fn state_paint(state: &str) -> (&'static str, &'static str) {
    match state {
        "active" => ("activeTaskBkgColor", "activeTaskBorderColor"),
        "done" => ("doneTaskBkgColor", "doneTaskBorderColor"),
        "crit" => ("critBkgColor", "critBorderColor"),
        "activeCrit" => ("activeTaskBkgColor", "critBorderColor"),
        "doneCrit" => ("doneTaskBkgColor", "critBorderColor"),
        _ => ("taskBkgColor", "taskBorderColor"),
    }
}

fn styled(slot: usize) -> bool {
    slot < STYLED_SLOTS
}

/// `barColours`: the fill and stroke variables.
fn bar_colours(b: &Bar) -> (&'static str, Option<&'static str>) {
    let own = styled(b.slot).then(|| state_paint(state_of(b)));
    let stroke = if b.kind == BarKind::Vert {
        Some("vertLineColor")
    } else {
        own.map(|o| o.1)
    };
    (own.map_or("textColor", |o| o.0), stroke)
}

/// `labelColour`: a variable's name, or [`CLICKABLE`].
fn label_colour(b: &Bar) -> &'static str {
    let own = styled(b.slot);
    let outside = b.side != Side::Inside;
    if own && outside && b.done {
        return "taskTextOutsideColor";
    }
    if b.clickable {
        return CLICKABLE;
    }
    if own && b.active && b.crit {
        return "taskTextDarkColor";
    }
    if b.kind == BarKind::Vert {
        return "vertLineColor";
    }
    if own && (b.active || b.done) {
        return "taskTextDarkColor";
    }
    if outside {
        return if own {
            "taskTextOutsideColor"
        } else {
            "taskTextDarkColor"
        };
    }
    if !own {
        "textColor"
    } else if b.crit {
        "critTextColor"
    } else {
        "taskTextColor"
    }
}

fn band_colour(slot: usize) -> &'static str {
    match slot {
        0 => "sectionBkgColor",
        1 | 3 => "altSectionBkgColor",
        2 => "sectionBkgColor2",
        _ => "textColor",
    }
}

struct Paints {
    bars: Vec<(String, Option<String>)>,
    labels: Vec<String>,
    bands: Vec<String>,
    sections: Vec<String>,
    exclude: String,
    grid: String,
    tick_text: String,
    today: String,
    title: String,
}

fn paints(ctx: &RenderContext<'_>, l: &GanttLayout) -> Paints {
    let mut refs: HashMap<&'static str, String> = HashMap::new();
    let mut c = |name: &'static str| -> String {
        refs.entry(name)
            .or_insert_with(|| ctx.theme.color(name))
            .clone()
    };
    let bars = l
        .bars
        .iter()
        .map(|b| {
            let (fill, stroke) = bar_colours(b);
            let f = c(fill);
            (f, stroke.map(&mut c))
        })
        .collect();
    let labels = l
        .bars
        .iter()
        .map(|b| {
            let name = label_colour(b);
            if name == CLICKABLE {
                CLICKABLE.to_string()
            } else {
                c(name)
            }
        })
        .collect();
    let bands = l.bands.iter().map(|b| c(band_colour(b.slot))).collect();
    let sections = l
        .sections
        .iter()
        .map(|s| {
            c(if styled(s.slot) {
                "titleColor"
            } else {
                "textColor"
            })
        })
        .collect();
    let ticks = !l.bottom_axis.ticks.is_empty();
    let mut when = |drawn: bool, name: &'static str| {
        if drawn {
            c(name)
        } else {
            "none".to_string()
        }
    };
    Paints {
        bars,
        labels,
        bands,
        sections,
        exclude: when(!l.excludes.is_empty(), "excludeBkgColor"),
        grid: when(ticks, "gridColor"),
        tick_text: when(ticks, "textColor"),
        today: when(l.today.is_some(), "todayLineColor"),
        title: when(l.title.is_some(), "titleColor"),
    }
}

/// `renderGantt`.
pub(crate) fn render(model: &GanttModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let p = paints(ctx, &l);
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let b = &l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "gantt",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: !matches!(ctx.config.at("gantt.useMaxWidth"), Some(Value::Bool(false))),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("font-size", font_size.as_str().into()),
            ],
        },
    );
    if !l.excludes.is_empty() {
        w.open("g", &[]);
        for r in &l.excludes {
            w.leaf(
                "rect",
                &[
                    ("class", "exclude-range".into()),
                    ("x", r.x.into()),
                    ("y", r.y.into()),
                    ("width", r.width.into()),
                    ("height", r.height.into()),
                    ("fill", p.exclude.as_str().into()),
                ],
            );
        }
        w.close();
    }
    draw_axis(&mut w, &p, &l.bottom_axis);
    if let Some(top) = &l.top_axis {
        draw_axis(&mut w, &p, top);
    }
    if !l.bands.is_empty() {
        w.open("g", &[]);
        for (i, band) in l.bands.iter().enumerate() {
            let class = format!("section section{}", band.slot);
            w.leaf(
                "rect",
                &[
                    ("class", class.into()),
                    ("x", band.r.x.into()),
                    ("y", band.r.y.into()),
                    ("width", band.r.width.into()),
                    ("height", band.r.height.into()),
                    ("fill", p.bands[i].as_str().into()),
                    ("stroke", "none".into()),
                    ("opacity", BAND_OPACITY.into()),
                ],
            );
        }
        w.close();
    }
    draw_tasks(&mut w, &l, &p);
    draw_sections(&mut w, model, &l, &p);
    if let Some(t) = &l.today {
        let st = t.style.as_deref().map(today_style).unwrap_or_default();
        w.open("g", &[("class", "today".into())]);
        let mut attrs: Vec<(&str, Attr<'_>)> = vec![
            ("class", "today".into()),
            ("x1", t.x.into()),
            ("y1", t.y1.into()),
            ("x2", t.x.into()),
            ("y2", t.y2.into()),
            ("fill", "none".into()),
            ("stroke", p.today.as_str().into()),
            ("stroke-width", TODAY_STROKE_WIDTH.into()),
        ];
        for (k, v) in &st {
            if let Some(slot) = attrs.iter_mut().find(|(n, _)| n == k) {
                slot.1 = v.as_str().into();
            } else {
                attrs.push((k, v.as_str().into()));
            }
        }
        w.leaf("line", &attrs);
        w.close();
    }
    if let Some(t) = &l.title {
        draw_text(
            &mut w,
            t,
            &[
                ("class", "titleText".into()),
                ("fill", p.title.as_str().into()),
                ("font-size", TITLE_FONT_SIZE.into()),
            ],
        );
    }
    w.close();
    w.finish()
}

/// The shape side of `checkStyle` for a `todayMarker` style: the properties a line takes.
fn today_style(text: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for decl in text.split(',') {
        let Some((prop, value)) = decl.split_once(':') else {
            continue;
        };
        let prop = crate::v13::core::svg::style::js_trim(prop).to_ascii_lowercase();
        let v = declaration_value(value);
        if !is_safe_style_value(&v) {
            continue;
        }
        let (name, ok): (&'static str, bool) = match prop.as_str() {
            "stroke" => ("stroke", check_css_color(&v).is_some()),
            "fill" => ("fill", check_css_color(&v).is_some()),
            "stroke-width" => ("stroke-width", is_length(&v)),
            "opacity" => ("opacity", is_css_number(&v)),
            "stroke-opacity" => ("stroke-opacity", is_css_number(&v)),
            "stroke-dasharray" => ("stroke-dasharray", is_length(&v)),
            _ => continue,
        };
        if !ok {
            continue;
        }
        if let Some(slot) = out.iter_mut().find(|(n, _)| *n == name) {
            slot.1 = v;
        } else {
            out.push((name, v));
        }
    }
    out
}

/// A CSS length (`5px`, `2`, `1.5em`).
fn is_length(v: &str) -> bool {
    let n = v
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    n > 0 && is_css_number(&v[..n]) && v[n..].bytes().all(|b| b.is_ascii_alphabetic() || b == b'%')
}

/// `drawText`.
fn draw_text(w: &mut SvgWriter, p: &Placed, attrs: &[(&str, Attr<'_>)]) {
    let t = &p.text;
    if t.lines.is_empty() {
        return;
    }
    let run = (t.lines.len() == 1 && t.lines[0].len() == 1).then(|| &t.lines[0][0]);
    let simple = run.filter(|r| {
        let mut plain = (*r).clone();
        plain.style &= !(style::BOLD | style::ITALIC);
        plain.is_plain()
    });
    if let Some(run) = simple {
        let mut a: Vec<(&str, Attr<'_>)> = attrs.to_vec();
        a.push(("x", p.x.into()));
        a.push(("y", p.y.into()));
        a.push(("text-anchor", p.anchor.into()));
        if run.style & style::BOLD != 0 {
            a.push(("font-weight", "bold".into()));
        }
        if run.style & style::ITALIC != 0 {
            a.push(("font-style", "italic".into()));
        }
        w.open("text", &a);
        w.text(&run.text);
        w.close();
        return;
    }
    let shift = match p.anchor {
        "start" => t.width / 2.0,
        "middle" => 0.0,
        _ => -t.width / 2.0,
    };
    let left = p.anchor != "middle" || t.left;
    w.label_with(
        t,
        left,
        p.x + shift,
        p.y - t.baseline + t.height / 2.0,
        attrs,
    );
}

fn draw_axis(w: &mut SvgWriter, p: &Paints, axis: &Axis) {
    if axis.ticks.is_empty() {
        return;
    }
    w.open("g", &[("class", "grid".into())]);
    for t in &axis.ticks {
        w.open(
            "g",
            &[("class", "tick".into()), ("opacity", TICK_OPACITY.into())],
        );
        w.leaf(
            "line",
            &[
                ("x1", t.x.into()),
                ("y1", axis.y1.into()),
                ("x2", t.x.into()),
                ("y2", axis.y2.into()),
                ("stroke", p.grid.as_str().into()),
            ],
        );
        w.open(
            "text",
            &[
                ("x", t.x.into()),
                ("y", axis.label_y.into()),
                ("fill", p.tick_text.as_str().into()),
                ("font-size", TICK_FONT_SIZE.into()),
                ("text-anchor", "middle".into()),
            ],
        );
        w.text(&t.label);
        w.close();
        w.close();
    }
    w.close();
}

fn bar_class(b: &Bar) -> String {
    let mut parts = vec!["task".to_string()];
    if b.kind == BarKind::Vert {
        parts.push("vert".into());
    }
    if b.milestone {
        parts.push("milestone".into());
    }
    parts.push(format!("{}{}", state_of(b), b.slot));
    if b.clickable {
        parts.push("clickable".into());
    }
    parts.join(" ")
}

fn label_class(b: &Bar) -> String {
    let n = b.slot;
    let mut parts: Vec<String> = Vec::new();
    if b.clickable {
        parts.push("clickable".into());
    }
    parts.push(
        match b.side {
            Side::Inside => "taskText",
            Side::Right => "taskTextOutsideRight",
            Side::Left => "taskTextOutsideLeft",
        }
        .into(),
    );
    parts.push(if b.side == Side::Inside {
        format!("taskText{n}")
    } else {
        format!("taskTextOutside{n}")
    });
    if b.active {
        parts.push(if b.crit {
            format!("activeCritText{n}")
        } else {
            format!("activeText{n}")
        });
    }
    if b.done {
        parts.push(if b.crit {
            format!("doneCritText{n}")
        } else {
            format!("doneText{n}")
        });
    }
    if !b.done && b.crit {
        parts.push(format!("critText{n}"));
    }
    if b.milestone {
        parts.push("milestoneText".into());
    }
    if b.kind == BarKind::Vert {
        parts.push("vertText".into());
    }
    parts.join(" ")
}

fn draw_bar(w: &mut SvgWriter, b: &Bar, paint: &(String, Option<String>)) {
    let transform = b.pivot.map(|(x, y)| {
        [
            rotate(MILESTONE_ROTATION, Some((x, y))),
            translate(x, y),
            scale(MILESTONE_SCALE, MILESTONE_SCALE),
            translate(-x, -y),
        ]
        .join(" ")
    });
    w.leaf(
        "rect",
        &[
            ("class", bar_class(b).into()),
            ("cursor", b.clickable.then_some("pointer").into()),
            ("data-id", b.id.as_str().into()),
            ("data-ast", b.ast.as_str().into()),
            ("x", b.r.x.into()),
            ("y", b.r.y.into()),
            ("width", b.r.width.into()),
            ("height", b.r.height.into()),
            ("rx", BAR_RADIUS.into()),
            ("ry", BAR_RADIUS.into()),
            ("fill", paint.0.as_str().into()),
            ("stroke", paint.1.as_deref().into()),
            (
                "stroke-width",
                if paint.1.is_some() {
                    BAR_STROKE_WIDTH.into()
                } else {
                    Attr::None
                },
            ),
            ("transform", transform.as_deref().into()),
        ],
    );
}

fn draw_label(w: &mut SvgWriter, l: &GanttLayout, b: &Bar, fill: &str) {
    draw_text(
        w,
        &b.label,
        &[
            ("class", label_class(b).into()),
            ("cursor", b.clickable.then_some("pointer").into()),
            ("data-id", b.id.as_str().into()),
            ("fill", fill.into()),
            (
                "font-size",
                if b.kind == BarKind::Vert {
                    VERT_FONT_SIZE
                } else {
                    l.font_size
                }
                .into(),
            ),
        ],
    );
}

/// `drawTasks`. Links (`click … href`) wait for the shared kit's URL check: a linked task is
/// drawn unlinked.
fn draw_tasks(w: &mut SvgWriter, l: &GanttLayout, p: &Paints) {
    if l.bars.is_empty() {
        return;
    }
    w.open("g", &[]);
    for (i, b) in l.bars.iter().enumerate() {
        draw_bar(w, b, &p.bars[i]);
    }
    for (i, b) in l.bars.iter().enumerate() {
        draw_label(w, l, b, &p.labels[i]);
    }
    w.close();
}

fn draw_section(w: &mut SvgWriter, l: &GanttLayout, s: &SectionLabel, fill: &str) {
    let t = &s.text;
    if t.lines.is_empty() {
        return;
    }
    let pitch = s.line_height;
    let mut b: MeasuredLabel = t.clone();
    b.line_height = pitch;
    b.height = t.lines.len() as f64 * pitch;
    b.baseline = pitch / 2.0 + t.baseline - t.line_height / 2.0;
    b.left = true;
    let class = format!("sectionTitle sectionTitle{}", s.slot);
    w.label_with(
        &b,
        true,
        s.x + t.width / 2.0,
        s.y,
        &[
            ("class", class.into()),
            ("data-id", s.section.as_str().into()),
            ("data-ast", s.ast.as_deref().into()),
            ("fill", fill.into()),
            ("font-size", l.section_font_size.into()),
        ],
    );
}

fn draw_sections(w: &mut SvgWriter, model: &GanttModel, l: &GanttLayout, p: &Paints) {
    let mut titled = std::collections::HashSet::new();
    for s in &l.sections {
        if let Some(a) = &s.ast {
            if !s.text.lines.is_empty() {
                titled.insert(a.as_str());
            }
        }
    }
    let markers: Vec<_> = model
        .sections
        .iter()
        .filter(|s| !titled.contains(s.ast.as_str()))
        .collect();
    if titled.is_empty() && markers.is_empty() {
        return;
    }
    w.open("g", &[]);
    for (i, s) in l.sections.iter().enumerate() {
        draw_section(w, l, s, &p.sections[i]);
    }
    for s in markers {
        w.leaf(
            "g",
            &[
                ("class", "sectionTitle".into()),
                ("data-id", s.text.as_str().into()),
                ("data-ast", s.ast.as_str().into()),
            ],
        );
    }
    w.close();
}
