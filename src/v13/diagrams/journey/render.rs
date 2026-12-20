//! Paints a laid-out user journey. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-journey`.

use std::collections::{HashMap, HashSet};

use super::layout::{
    layout, Band, JourneyLayout, Mouth, Placed, TaskBox, BOX_STROKE, CORNER_RADIUS, DOT_STROKE,
    EYE_STROKE, FACE_STROKE, MOUTH_STROKE, NORMAL, SECTION_SLOTS, TASK_DASH, TASK_GAP,
    TASK_LINE_STROKE,
};
use super::JourneyModel;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{check_css_color, check_font_family, js_trim};
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::core::text::{FontKey, MeasuredLabel};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const BOX: &str = "#666";
const FEATURE: &str = "#666";
const FACE: &str = "#999";
const DOT: &str = "#000";
const V12_ACTOR_COLOURS: [&str; 6] = [
    "#8FBC8F", "#7CFC00", "#00FFFF", "#20B2AA", "#B0E0E6", "#FFFFE0",
];
const FILL_TYPES: [&str; 8] = [
    "fillType0",
    "fillType1",
    "fillType2",
    "fillType3",
    "fillType4",
    "fillType5",
    "fillType6",
    "fillType7",
];
const AUTHOR_ACTORS: [&str; 6] = ["actor0", "actor1", "actor2", "actor3", "actor4", "actor5"];

/// The font attributes of a group: what differs from the root's.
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
            weight: (f.weight != NORMAL).then(|| crate::v13::core::svg::js_number(f.weight)),
        }
    }

    fn push<'a>(&'a self, a: &mut Attrs<'a>) {
        a.push(("font-family", self.family.as_deref().into()));
        a.push(("font-size", self.size.map_or(Attr::None, Attr::Num)));
        a.push(("font-weight", self.weight.as_deref().into()));
    }
}

/// `Paints`.
struct Paints {
    text: String,
    fills: HashMap<usize, String>,
    section_colours: Vec<Option<String>>,
    face: String,
    actors: HashMap<usize, String>,
    title: String,
    task: FontAttrs,
    legend: FontAttrs,
    title_font: FontAttrs,
}

impl Paints {
    fn label_of(&self, band: Option<usize>) -> &str {
        let n = self.section_colours.len();
        band.and_then(|b| {
            if n == 0 {
                None
            } else {
                self.section_colours[b % n].as_deref()
            }
        })
        .unwrap_or(&self.text)
    }
}

fn colour_list(ctx: &RenderContext<'_>, key: &str) -> Vec<Option<String>> {
    match ctx.config.at(&format!("journey.{key}")) {
        Some(Value::Arr(items)) => items
            .iter()
            .map(|c| match c {
                Value::Str(s) => check_css_color(s).map(str::to_string),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn paints(ctx: &RenderContext<'_>, l: &JourneyLayout) -> Paints {
    let th = &ctx.theme;
    let text = th.color("textColor");
    let mut fills = HashMap::new();
    for s in l
        .bands
        .iter()
        .map(|b| b.slot)
        .chain(l.tasks.iter().map(|t| t.slot))
    {
        fills
            .entry(s)
            .or_insert_with(|| th.color(FILL_TYPES[s % SECTION_SLOTS]));
    }
    let section_colours = colour_list(ctx, "sectionColours");
    let configured = colour_list(ctx, "actorColours");
    let mut actors = HashMap::new();
    let dots = l
        .legend
        .iter()
        .map(|e| &e.dot)
        .chain(l.tasks.iter().flat_map(|t| t.dots.iter()));
    for dot in dots {
        let slot = dot.slot;
        if actors.contains_key(&slot) {
            continue;
        }
        let author = AUTHOR_ACTORS
            .get(slot)
            .filter(|name| th.value(name) != "currentColor")
            .map(|name| th.color(name));
        let paint = author.unwrap_or_else(|| {
            let n = configured.len();
            let from_config = if n == 0 {
                None
            } else {
                configured[slot % n].clone()
            };
            from_config
                .unwrap_or_else(|| V12_ACTOR_COLOURS[slot % V12_ACTOR_COLOURS.len()].to_string())
        });
        actors.insert(slot, paint);
    }
    let mut title = text.clone();
    if l.title.is_some() {
        if let Some(Value::Str(tc)) = ctx.config.at("journey.titleColor") {
            if !js_trim(tc).is_empty() {
                if let Some(safe) = check_css_color(tc) {
                    title = safe.to_string();
                }
            }
        }
    }
    let face = if l.tasks.is_empty() {
        text.clone()
    } else {
        th.color("faceColor")
    };
    let family = th.value("fontFamily");
    let size = th.number("fontSize");
    let f = &l.fonts;
    Paints {
        task: FontAttrs::of(&f.task, &family, size),
        legend: FontAttrs::of(&f.legend, &family, size),
        title_font: FontAttrs::of(&f.title, &family, size),
        text,
        fills,
        section_colours,
        face,
        actors,
        title,
    }
}

/// `plainText`.
fn plain_text(label: &MeasuredLabel) -> String {
    label
        .lines
        .iter()
        .map(|line| line.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `renderJourney`.
pub(crate) fn render(model: &JourneyModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let b = &l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "journey",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: !matches!(
                ctx.config.at("journey.useMaxWidth"),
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
    if !l.legend.is_empty() {
        let mut a: Attrs<'_> = vec![("class", "legend-entries".into())];
        paint.legend.push(&mut a);
        w.open("g", &a);
        for e in &l.legend {
            let id = format!("a:{}", e.actor);
            w.open(
                "g",
                &[
                    ("class", "legend-entry".into()),
                    ("data-id", id.as_str().into()),
                ],
            );
            let d = &e.dot;
            let class = format!("actor-{}", d.slot);
            w.leaf(
                "circle",
                &[
                    ("class", class.as_str().into()),
                    ("cx", d.c.cx.into()),
                    ("cy", d.c.cy.into()),
                    ("r", d.c.r.into()),
                    ("fill", paint.actors[&d.slot].as_str().into()),
                    ("stroke", DOT.into()),
                    ("stroke-width", DOT_STROKE.into()),
                ],
            );
            let (cx, cy) = e.label.centre();
            w.label_with(
                &e.label.text,
                true,
                cx,
                cy,
                &[
                    ("class", "legend".into()),
                    ("data-id", id.as_str().into()),
                    ("fill", paint.text.as_str().into()),
                ],
            );
            w.close();
        }
        w.close();
    }
    draw_sections(&mut w, model, &l, &paint);
    if !l.tasks.is_empty() {
        let names: HashMap<&str, String> = l
            .legend
            .iter()
            .map(|e| (e.actor.as_str(), plain_text(&e.label.text)))
            .collect();
        let mut a: Attrs<'_> = vec![("class", "tasks".into())];
        paint.task.push(&mut a);
        w.open("g", &a);
        for t in &l.tasks {
            draw_task(&mut w, t, &paint, &names);
        }
        w.close();
    }
    if let Some(t) = &l.title {
        let (cx, cy) = t.centre();
        let mut a: Attrs<'_> = vec![
            ("class", "journey-title".into()),
            ("fill", paint.title.as_str().into()),
        ];
        paint.title_font.push(&mut a);
        w.label_with(&t.text, true, cx, cy, &a);
    }
    let a = &l.activity;
    w.open("g", &[("class", "activity".into())]);
    w.leaf(
        "line",
        &[
            ("class", "activity-line".into()),
            ("x1", a.x1.into()),
            ("y1", a.y.into()),
            ("x2", a.x2.into()),
            ("y2", a.y.into()),
            ("stroke", paint.text.as_str().into()),
            ("stroke-width", a.stroke_width.into()),
        ],
    );
    w.leaf(
        "path",
        &[
            ("class", "arrowhead".into()),
            ("d", a.head.as_str().into()),
            ("fill", paint.text.as_str().into()),
        ],
    );
    w.close();
    w.close();
    w.finish()
}

fn draw_sections(w: &mut SvgWriter, model: &JourneyModel, l: &JourneyLayout, paint: &Paints) {
    let banded: HashSet<usize> = l.bands.iter().filter_map(|b| b.section).collect();
    let empty: Vec<_> = model
        .sections
        .iter()
        .enumerate()
        .filter(|(i, _)| !banded.contains(i))
        .map(|(_, s)| s)
        .collect();
    if l.bands.is_empty() && empty.is_empty() {
        return;
    }
    let mut a: Attrs<'_> = vec![("class", "sections".into())];
    paint.task.push(&mut a);
    w.open("g", &a);
    for (i, b) in l.bands.iter().enumerate() {
        draw_band(w, b, i, paint);
    }
    for s in empty {
        w.leaf(
            "g",
            &[
                ("class", "journey-section empty".into()),
                ("data-id", s.ast.as_str().into()),
                ("data-ast", s.ast.as_str().into()),
            ],
        );
    }
    w.close();
}

fn draw_band(w: &mut SvgWriter, b: &Band, index: usize, paint: &Paints) {
    let class = format!("journey-section section-type-{}", b.slot);
    let ast = b.section.map(|_| b.ast.as_str());
    w.open(
        "g",
        &[
            ("class", class.as_str().into()),
            ("data-id", b.ast.as_str().into()),
            ("data-ast", ast.into()),
        ],
    );
    w.leaf(
        "rect",
        &[
            ("x", b.rect.x.into()),
            ("y", b.rect.y.into()),
            ("width", b.rect.width.into()),
            ("height", b.rect.height.into()),
            ("rx", CORNER_RADIUS.into()),
            ("ry", CORNER_RADIUS.into()),
            ("fill", paint.fills[&b.slot].as_str().into()),
            ("stroke", BOX.into()),
            ("stroke-width", BOX_STROKE.into()),
        ],
    );
    if let Some(label) = &b.label {
        draw_name(
            w,
            label,
            &b.ast,
            "section-label",
            paint.label_of(Some(index)),
        );
    }
    w.close();
}

fn draw_name(w: &mut SvgWriter, label: &Placed, id: &str, class: &str, fill: &str) {
    let (cx, cy) = label.centre();
    w.label(
        &label.text,
        cx,
        cy,
        &[
            ("class", class.into()),
            ("data-id", id.into()),
            ("fill", fill.into()),
        ],
    );
}

fn draw_task(w: &mut SvgWriter, t: &TaskBox, paint: &Paints, names: &HashMap<&str, String>) {
    let class = format!("task task-type-{}", t.slot);
    w.open(
        "g",
        &[
            ("class", class.as_str().into()),
            ("data-id", t.ast.as_str().into()),
            ("data-ast", t.ast.as_str().into()),
        ],
    );
    let dash = format!(
        "{} {}",
        crate::v13::core::svg::js_number(TASK_DASH),
        crate::v13::core::svg::js_number(TASK_GAP)
    );
    w.leaf(
        "line",
        &[
            ("class", "task-line".into()),
            ("x1", t.line.0.into()),
            ("y1", t.line.1.into()),
            ("x2", t.line.0.into()),
            ("y2", t.line.2.into()),
            ("stroke", paint.text.as_str().into()),
            ("stroke-width", TASK_LINE_STROKE.into()),
            ("stroke-dasharray", dash.as_str().into()),
        ],
    );
    let face = &t.face;
    w.leaf(
        "circle",
        &[
            ("class", "face".into()),
            ("cx", face.c.cx.into()),
            ("cy", face.c.cy.into()),
            ("r", face.c.r.into()),
            ("fill", paint.face.as_str().into()),
            ("stroke", FACE.into()),
            ("stroke-width", FACE_STROKE.into()),
        ],
    );
    for eye in &face.eyes {
        w.leaf(
            "circle",
            &[
                ("class", "eye".into()),
                ("cx", eye.cx.into()),
                ("cy", eye.cy.into()),
                ("r", eye.r.into()),
                ("fill", FEATURE.into()),
                ("stroke", FEATURE.into()),
                ("stroke-width", EYE_STROKE.into()),
            ],
        );
    }
    let (mouth_class, mouth_fill) = match face.mouth {
        Mouth::Smile => ("mouth mouth-smile", FEATURE),
        Mouth::Sad => ("mouth mouth-sad", FEATURE),
        Mouth::Flat => ("mouth mouth-flat", "none"),
    };
    w.leaf(
        "path",
        &[
            ("class", mouth_class.into()),
            ("d", face.mouth_path.as_str().into()),
            ("fill", mouth_fill.into()),
            ("stroke", FEATURE.into()),
            ("stroke-width", MOUTH_STROKE.into()),
        ],
    );
    w.leaf(
        "rect",
        &[
            ("x", t.rect.x.into()),
            ("y", t.rect.y.into()),
            ("width", t.rect.width.into()),
            ("height", t.rect.height.into()),
            ("rx", CORNER_RADIUS.into()),
            ("ry", CORNER_RADIUS.into()),
            ("fill", paint.fills[&t.slot].as_str().into()),
            ("stroke", BOX.into()),
            ("stroke-width", BOX_STROKE.into()),
        ],
    );
    for d in &t.dots {
        let class = format!("actor-{}", d.slot);
        let id = format!("a:{}", d.actor);
        w.open(
            "circle",
            &[
                ("class", class.as_str().into()),
                ("data-id", id.as_str().into()),
                ("data-ast", d.ast.as_deref().into()),
                ("cx", d.c.cx.into()),
                ("cy", d.c.cy.into()),
                ("r", d.c.r.into()),
                ("fill", paint.actors[&d.slot].as_str().into()),
                ("stroke", DOT.into()),
                ("stroke-width", DOT_STROKE.into()),
            ],
        );
        w.open("title", &[]);
        w.text(names.get(d.actor.as_str()).map_or(&d.actor, |s| s));
        w.close();
        w.close();
    }
    if let Some(label) = &t.label {
        draw_name(w, label, &t.ast, "task-label", paint.label_of(t.band));
    }
    w.close();
}
