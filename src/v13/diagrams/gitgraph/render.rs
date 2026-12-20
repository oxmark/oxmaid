//! Draws a laid-out git graph, in v12's stacking order: the branch lanes, the arrows, the
//! commit bullets, the commit labels and tags, then the title.
//!
//! Ports `src/render/{render,paint,variables}.ts` of `@mermaid-js/diagram-gitgraph`.

use std::cell::RefCell;
use std::collections::HashMap;

use super::layout::{layout, CommitLayout, GitLayout, GitText, Lane, PathCommand, Transform};
use super::{CommitType, GitModel};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{num, rotate, translate, Attr, PathBuilder, SvgWriter};
use crate::v13::core::theme::Theme;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

/// What a theme gives a colour variable it has no value or rule for.
const UNSET: &str = "currentColor";
/// v12 `THEME_COLOR_LIMIT`.
const GIT_SLOTS: usize = 8;

/// `drawCommitBullet`'s cherry-pick mark.
const CHERRY_DOT_X: f64 = 3.0;
const CHERRY_DOT_Y: f64 = 2.0;
const CHERRY_STEM_X: f64 = 3.0;
const CHERRY_STEM_Y: f64 = 1.0;
const CHERRY_TIP_Y: f64 = 5.0;

fn type_class(t: CommitType) -> &'static str {
    match t {
        CommitType::Normal => "commit-normal",
        CommitType::Reverse => "commit-reverse",
        CommitType::Highlight => "commit-highlight",
        CommitType::Merge => "commit-merge",
        CommitType::CherryPick => "commit-cherry-pick",
    }
}

/// `SlotPaint`.
struct SlotPaint {
    ink: String,
    highlight_fill: String,
    highlight_stroke: String,
    box_fill: String,
    box_stroke: Option<String>,
    box_stroke_width: Option<String>,
    name: String,
}

/// `Paints`.
struct Paints<'t> {
    theme: &'t Theme,
    node_colors: bool,
    palette_colors: bool,
    border: Vec<String>,
    main_ink: String,
    text_ink: String,
    main_bkg: String,
    stroke_width: String,
    box_outline: Option<String>,
    palettes: RefCell<HashMap<&'static str, Vec<String>>>,
    lanes: RefCell<HashMap<usize, std::rc::Rc<SlotPaint>>>,
    inset: String,
    cross_width: Attr<'static>,
    cherry_fill: String,
    cherry_ink: String,
    line_stroke: String,
    line_dash: &'static str,
    label_text: String,
    label_fill: String,
    label_opacity: Option<f64>,
    label_size: String,
    tag_fill: String,
    tag_stroke: String,
    tag_filter: Option<String>,
    tag_text: String,
    tag_hole: String,
    tag_size: String,
    box_filter: Option<String>,
    weight: Option<String>,
    title: String,
    highlight_inner: f64,
    merge_radius: f64,
    reverse_cross: f64,
    cherry_pick_dot: f64,
}

impl<'t> Paints<'t> {
    fn new(theme: &'t Theme, titled: bool) -> Paints<'t> {
        let flag = |name: &str| theme.value(name) == "true";
        let color_or = |name: &str, fallback: String| {
            if theme.value(name) == UNSET {
                fallback
            } else {
                theme.color(name)
            }
        };
        let node_colors = flag("gitNodeColors");
        let palette_colors = flag("gitPaletteColors");
        let border = theme.palette("borderColorArray");
        let node_border = theme.color("nodeBorder");
        let main_ink = color_or("gitInk", node_border.clone());
        let text_ink = color_or("gitTextInk", node_border);
        let main_bkg = theme.color("mainBkg");
        let stroke_width = theme.length("strokeWidth");
        // `theme.outline`: no gradient is ported, so the colour.
        let box_outline = node_colors.then(|| {
            theme.color(if theme.value("gitInk") == UNSET {
                "nodeBorder"
            } else {
                "gitInk"
            })
        });
        let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
        let (label_text, label_fill, label_opacity) = if node_colors {
            (text_ink.clone(), "none".to_string(), None)
        } else {
            (
                theme.color("commitLabelColor"),
                theme.color("commitLabelBackground"),
                Some(0.5),
            )
        };
        let (tag_fill, tag_stroke, tag_filter) = if node_colors {
            (main_bkg.clone(), main_ink.clone(), shadow.clone())
        } else {
            (
                theme.color("tagLabelBackground"),
                theme.color("tagLabelBorder"),
                None,
            )
        };
        let inset = if node_colors {
            main_bkg.clone()
        } else {
            theme.color("primaryColor")
        };
        let cross_width = if node_colors {
            Attr::Owned(stroke_width.clone())
        } else {
            Attr::Num(3.0)
        };
        let cherry_fill = if node_colors {
            main_ink.clone()
        } else {
            theme.color("textColor")
        };
        let cherry_ink = color_or("gitCherryPickInk", "#ffffff".to_string());
        let line_color = theme.color("lineColor");
        let line_stroke = color_or("commitLineColor", line_color);
        let label_size = theme.length("commitLabelFontSize");
        let tag_text = theme.color("tagLabelColor");
        let tag_hole = theme.color("textColor");
        let tag_size = theme.length("tagLabelFontSize");
        let fw = theme.value("fontWeight");
        let weight = (fw != "normal" && fw != "400").then_some(fw);
        let title = if titled {
            theme.color("textColor")
        } else {
            "none".to_string()
        };
        Paints {
            theme,
            node_colors,
            palette_colors,
            border,
            main_ink,
            text_ink,
            main_bkg,
            stroke_width,
            box_outline,
            palettes: RefCell::new(HashMap::new()),
            lanes: RefCell::new(HashMap::new()),
            inset,
            cross_width,
            cherry_fill,
            cherry_ink,
            line_stroke,
            line_dash: if node_colors { "4 2" } else { "2" },
            label_text,
            label_fill,
            label_opacity,
            label_size,
            tag_fill,
            tag_stroke,
            tag_filter,
            tag_text,
            tag_hole,
            tag_size,
            box_filter: shadow,
            weight,
            title,
            highlight_inner: theme.number("gitHighlightInnerSize"),
            merge_radius: theme.number("gitMergeRadius"),
            reverse_cross: theme.number("gitReverseCrossSize"),
            cherry_pick_dot: theme.number("gitCherryPickDotRadius"),
        }
    }

    /// The palette slot of branch `index`.
    fn slot(&self, index: usize) -> usize {
        if self.border.is_empty() {
            return index % GIT_SLOTS;
        }
        if index == 0 {
            0
        } else {
            (index - 1) % (GIT_SLOTS - 1) + 1
        }
    }

    fn at(&self, name: &'static str, slot: usize) -> String {
        let mut p = self.palettes.borrow_mut();
        let list = p.entry(name).or_insert_with(|| self.theme.palette(name));
        if list.is_empty() {
            self.main_ink.clone()
        } else {
            list[slot % list.len()].clone()
        }
    }

    fn lane(&self, slot: usize) -> std::rc::Rc<SlotPaint> {
        if let Some(p) = self.lanes.borrow().get(&slot) {
            return p.clone();
        }
        let p = std::rc::Rc::new(self.lane_of(slot));
        self.lanes.borrow_mut().insert(slot, p.clone());
        p
    }

    fn lane_of(&self, slot: usize) -> SlotPaint {
        let bordered = !self.border.is_empty();
        let plain = if bordered {
            slot == 0
        } else {
            !self.palette_colors || (self.node_colors && slot == 0)
        };
        let sw = Some(self.stroke_width.clone());
        if plain {
            return SlotPaint {
                ink: self.main_ink.clone(),
                highlight_fill: if bordered {
                    self.main_bkg.clone()
                } else {
                    self.main_ink.clone()
                },
                highlight_stroke: self.main_ink.clone(),
                box_fill: self.main_bkg.clone(),
                box_stroke: Some(
                    self.box_outline
                        .clone()
                        .unwrap_or_else(|| self.main_ink.clone()),
                ),
                box_stroke_width: sw,
                name: self.text_ink.clone(),
            };
        }
        if bordered {
            let c = self.border[slot % self.border.len()].clone();
            let box_fill = if self.node_colors {
                let fallback = if self.theme.dark {
                    self.main_bkg.clone()
                } else {
                    c.clone()
                };
                let name = format!("gitBranchLabelBkg{slot}");
                if self.theme.value(&name) == UNSET {
                    fallback
                } else {
                    self.theme.color(&name)
                }
            } else {
                c.clone()
            };
            return SlotPaint {
                ink: c.clone(),
                highlight_fill: c.clone(),
                highlight_stroke: c.clone(),
                box_fill,
                box_stroke: Some(c),
                box_stroke_width: sw,
                name: self.text_ink.clone(),
            };
        }
        let ink = self.at("git", slot);
        let inv = self.at("gitInv", slot);
        let (box_fill, box_stroke, box_stroke_width) = if self.node_colors {
            (self.main_bkg.clone(), self.box_outline.clone(), sw)
        } else {
            (ink.clone(), None, None)
        };
        SlotPaint {
            ink,
            highlight_fill: inv.clone(),
            highlight_stroke: inv,
            box_fill,
            box_stroke,
            box_stroke_width,
            name: self.at("gitBranchLabel", slot),
        }
    }
}

struct Scene<'a, 't> {
    layout: &'a GitLayout,
    paint: Paints<'t>,
    slots: Vec<usize>,
}

/// `layoutGitGraph`, then `renderGitGraph`.
pub(crate) fn render(model: &GitModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = Paints::new(&ctx.theme, l.title.is_some());
    let slots: Vec<usize> = l.lanes.iter().map(|lane| paint.slot(lane.index)).collect();
    for &s in &slots {
        paint.lane(s);
    }
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "gitGraph",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("gitGraph.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("font-size", font_size.as_str().into()),
            ],
        },
    );
    let scene = Scene {
        layout: &l,
        paint,
        slots,
    };
    draw_lanes(&scene, model, &mut w);
    draw_arrows(&scene, model, &mut w);
    draw_bullets(&scene, model, &mut w);
    draw_labels(&scene, model, &mut w);
    if let Some(t) = &l.title {
        draw_text(
            &mut w,
            t,
            &[
                ("class", "gitTitleText".into()),
                ("fill", scene.paint.title.as_str().into()),
                ("font-size", t.font.size.into()),
            ],
        );
    }
    w.close();
    w.finish()
}

/// SVG `translate(dx, dy) rotate(angle, cx, cy)`.
fn transform_of(t: Option<&Transform>) -> Option<String> {
    let t = t?;
    let turn = rotate(t.angle, Some((t.cx, t.cy)));
    Some(if t.dx == 0.0 && t.dy == 0.0 {
        turn
    } else {
        format!("{} {turn}", translate(t.dx, t.dy))
    })
}

/// Plain text, left-aligned where the layout put it (`drawText`, through `label()`).
fn draw_text(w: &mut SvgWriter, t: &GitText, attrs: &[(&str, Attr<'_>)]) {
    if t.lines.is_empty() {
        return;
    }
    let cx = t.x + t.width / 2.0;
    let cy = t.y + t.height / 2.0;
    let left = cx - t.width / 2.0;
    let top = cy - t.height / 2.0;
    let mut a: Vec<(&str, Attr<'_>)> = attrs.to_vec();
    if t.lines.len() == 1 {
        a.push(("x", left.into()));
        a.push(("y", (top + t.baseline).into()));
        a.push(("text-anchor", "start".into()));
        w.open("text", &a);
        w.text(&t.lines[0]);
        w.close();
        return;
    }
    a.push(("text-anchor", "start".into()));
    a.push(("xml:space", "preserve".into()));
    w.open("text", &a);
    for (i, line) in t.lines.iter().enumerate() {
        let y = top + i as f64 * t.line_height + t.baseline;
        w.open("tspan", &[("x", left.into()), ("y", y.into())]);
        w.text(line);
        w.close();
    }
    w.close();
}

fn draw_lanes(scene: &Scene<'_, '_>, model: &GitModel, w: &mut SvgWriter) {
    w.open("g", &[("class", "branches".into())]);
    for lane in &scene.layout.lanes {
        let slot = scene.slots[lane.index];
        w.open(
            "g",
            &[
                ("class", "branch-lane".into()),
                ("data-id", lane.branch.as_str().into()),
                (
                    "data-ast",
                    model
                        .branches
                        .get(lane.index)
                        .and_then(|b| b.ast_id.as_deref())
                        .into(),
                ),
            ],
        );
        draw_lane(scene, lane, slot, w);
        w.close();
    }
    w.close();
}

fn draw_lane(scene: &Scene<'_, '_>, lane: &Lane, slot: usize, w: &mut SvgWriter) {
    let paint = &scene.paint;
    let p = paint.lane(slot);
    if let Some(l) = &lane.line {
        w.leaf(
            "line",
            &[
                ("class", format!("branch branch{slot}").into()),
                ("x1", l.x1.into()),
                ("y1", l.y1.into()),
                ("x2", l.x2.into()),
                ("y2", l.y2.into()),
                ("stroke", paint.line_stroke.as_str().into()),
                ("stroke-width", scene.layout.line_width.into()),
                ("stroke-dasharray", paint.line_dash.into()),
            ],
        );
    }
    let Some(label) = &lane.label else { return };
    let r = (label.radius != 0.0 && !label.radius.is_nan()).then_some(label.radius);
    let bx = label.r#box;
    w.leaf(
        "rect",
        &[
            ("class", format!("branchLabelBkg label{slot}").into()),
            ("x", bx.x.into()),
            ("y", bx.y.into()),
            ("width", bx.width.into()),
            ("height", bx.height.into()),
            ("rx", r.into()),
            ("ry", r.into()),
            ("fill", p.box_fill.as_str().into()),
            ("stroke", p.box_stroke.as_deref().into()),
            (
                "stroke-width",
                match p.box_stroke {
                    None => Attr::None,
                    Some(_) => p.box_stroke_width.as_deref().into(),
                },
            ),
            ("filter", paint.box_filter.as_deref().into()),
        ],
    );
    w.open("g", &[("class", "branchLabel".into())]);
    draw_text(
        w,
        &label.text,
        &[
            ("class", format!("label branch-label{slot}").into()),
            ("fill", p.name.as_str().into()),
            ("font-weight", paint.weight.as_deref().into()),
        ],
    );
    w.close();
}

fn arrow_path(path: &[PathCommand]) -> String {
    let mut b = PathBuilder::new();
    for c in path {
        match *c {
            PathCommand::A(r, sweep, x, y) => b.arc_to(r, r, 0.0, false, sweep, x, y),
            PathCommand::M(x, y) => b.move_to(x, y),
            PathCommand::L(x, y) => b.line_to(x, y),
        };
    }
    b.done()
}

/// A commit id in an arrow's `data-id`: `%` and `>` percent-encoded.
fn arrow_end(id: &str, out: &mut String) {
    for c in id.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            c => out.push(c),
        }
    }
}

fn draw_arrows(scene: &Scene<'_, '_>, model: &GitModel, w: &mut SvgWriter) {
    let paint = &scene.paint;
    w.open("g", &[("class", "commit-arrows".into())]);
    for a in &scene.layout.arrows {
        let slot = scene.slots[a.lane];
        let mut id = String::new();
        arrow_end(&model.commits[a.from].id, &mut id);
        id.push('>');
        arrow_end(&model.commits[a.to].id, &mut id);
        let ink = paint.lane(slot);
        w.leaf(
            "path",
            &[
                ("class", format!("arrow arrow{slot}").into()),
                ("data-id", id.into()),
                ("d", arrow_path(&a.path).into()),
                ("fill", "none".into()),
                ("stroke", ink.ink.as_str().into()),
                ("stroke-width", scene.layout.arrow_width.into()),
                ("stroke-linecap", "round".into()),
            ],
        );
    }
    w.close();
}

fn draw_bullets(scene: &Scene<'_, '_>, model: &GitModel, w: &mut SvgWriter) {
    w.open("g", &[("class", "commit-bullets".into())]);
    for (i, c) in scene.layout.commits.iter().enumerate() {
        let commit = &model.commits[i];
        w.open(
            "g",
            &[
                (
                    "class",
                    format!("commit-bullet {}", type_class(c.symbol)).into(),
                ),
                ("data-id", commit.id.as_str().into()),
                ("data-ast", commit.ast_id.as_str().into()),
            ],
        );
        draw_bullet(scene, c, w);
        w.close();
    }
    w.close();
}

fn draw_bullet(scene: &Scene<'_, '_>, c: &CommitLayout, w: &mut SvgWriter) {
    let paint = &scene.paint;
    let slot = scene.slots[c.lane];
    let p = paint.lane(slot);
    let ty = type_class(c.symbol);
    let (x, y, r) = (c.x, c.y, c.radius);
    match c.symbol {
        CommitType::Highlight => {
            w.leaf(
                "rect",
                &[
                    (
                        "class",
                        format!("commit commit-highlight{slot} {ty}-outer").into(),
                    ),
                    ("x", (x - r).into()),
                    ("y", (y - r).into()),
                    ("width", (2.0 * r).into()),
                    ("height", (2.0 * r).into()),
                    ("fill", p.highlight_fill.as_str().into()),
                    ("stroke", p.highlight_stroke.as_str().into()),
                ],
            );
            let s = paint.highlight_inner;
            w.leaf(
                "rect",
                &[
                    ("class", format!("commit commit{slot} {ty}-inner").into()),
                    ("x", (x - s / 2.0).into()),
                    ("y", (y - s / 2.0).into()),
                    ("width", s.into()),
                    ("height", s.into()),
                    ("fill", paint.inset.as_str().into()),
                    ("stroke", paint.inset.as_str().into()),
                ],
            );
        }
        CommitType::CherryPick => {
            let class = format!("commit {ty}");
            let ink = paint.cherry_ink.as_str();
            w.leaf(
                "circle",
                &[
                    ("class", class.as_str().into()),
                    ("cx", x.into()),
                    ("cy", y.into()),
                    ("r", r.into()),
                    ("fill", paint.cherry_fill.as_str().into()),
                ],
            );
            for side in [-1.0, 1.0] {
                w.leaf(
                    "circle",
                    &[
                        ("class", class.as_str().into()),
                        ("cx", (x + side * CHERRY_DOT_X).into()),
                        ("cy", (y + CHERRY_DOT_Y).into()),
                        ("r", paint.cherry_pick_dot.into()),
                        ("fill", ink.into()),
                    ],
                );
            }
            for side in [1.0, -1.0] {
                w.leaf(
                    "line",
                    &[
                        ("class", class.as_str().into()),
                        ("x1", (x + side * CHERRY_STEM_X).into()),
                        ("y1", (y + CHERRY_STEM_Y).into()),
                        ("x2", x.into()),
                        ("y2", (y - CHERRY_TIP_Y).into()),
                        ("stroke", ink.into()),
                    ],
                );
            }
        }
        _ => {
            w.leaf(
                "circle",
                &[
                    ("class", format!("commit commit{slot}").into()),
                    ("cx", x.into()),
                    ("cy", y.into()),
                    ("r", r.into()),
                    ("fill", p.ink.as_str().into()),
                    ("stroke", p.ink.as_str().into()),
                ],
            );
            if c.symbol == CommitType::Merge {
                w.leaf(
                    "circle",
                    &[
                        ("class", format!("commit {ty} commit{slot}").into()),
                        ("cx", x.into()),
                        ("cy", y.into()),
                        ("r", paint.merge_radius.into()),
                        ("fill", paint.inset.as_str().into()),
                        ("stroke", paint.inset.as_str().into()),
                    ],
                );
            } else if c.symbol == CommitType::Reverse {
                let k = paint.reverse_cross;
                let d = PathBuilder::new()
                    .move_to(x - k, y - k)
                    .line_to(x + k, y + k)
                    .move_to(x - k, y + k)
                    .line_to(x + k, y - k)
                    .done();
                w.leaf(
                    "path",
                    &[
                        ("class", format!("commit {ty} commit{slot}").into()),
                        ("d", d.into()),
                        ("fill", "none".into()),
                        ("stroke", paint.inset.as_str().into()),
                        ("stroke-width", paint.cross_width.clone()),
                    ],
                );
            }
        }
    }
}

fn draw_labels(scene: &Scene<'_, '_>, model: &GitModel, w: &mut SvgWriter) {
    let paint = &scene.paint;
    w.open("g", &[("class", "commit-labels".into())]);
    for (i, c) in scene.layout.commits.iter().enumerate() {
        let id = model.commits[i].id.as_str();
        if let Some(label) = &c.label {
            w.open(
                "g",
                &[
                    ("data-id", id.into()),
                    ("transform", transform_of(label.transform.as_ref()).into()),
                ],
            );
            let bx = label.r#box;
            w.leaf(
                "rect",
                &[
                    ("class", "commit-label-bkg".into()),
                    ("x", bx.x.into()),
                    ("y", bx.y.into()),
                    ("width", bx.width.into()),
                    ("height", bx.height.into()),
                    ("fill", paint.label_fill.as_str().into()),
                    ("opacity", paint.label_opacity.into()),
                ],
            );
            draw_text(
                w,
                &label.text,
                &[
                    ("class", "commit-label".into()),
                    ("fill", paint.label_text.as_str().into()),
                    ("font-size", paint.label_size.as_str().into()),
                    ("font-weight", paint.weight.as_deref().into()),
                ],
            );
            w.close();
        }
        for t in &c.tags {
            let transform = transform_of(t.transform.as_ref());
            let mut points = String::new();
            for (k, pt) in t.points.iter().enumerate() {
                if k > 0 {
                    points.push(' ');
                }
                points.push_str(&num(pt.x));
                points.push(',');
                points.push_str(&num(pt.y));
            }
            w.leaf(
                "polygon",
                &[
                    ("class", "tag-label-bkg".into()),
                    ("data-id", id.into()),
                    ("points", points.into()),
                    ("fill", paint.tag_fill.as_str().into()),
                    ("stroke", paint.tag_stroke.as_str().into()),
                    ("filter", paint.tag_filter.as_deref().into()),
                    ("transform", transform.as_deref().into()),
                ],
            );
            w.leaf(
                "circle",
                &[
                    ("class", "tag-hole".into()),
                    ("data-id", id.into()),
                    ("cx", t.hole.x.into()),
                    ("cy", t.hole.y.into()),
                    ("r", t.hole_r.into()),
                    ("fill", paint.tag_hole.as_str().into()),
                    ("transform", transform.as_deref().into()),
                ],
            );
            draw_text(
                w,
                &t.text,
                &[
                    ("class", "tag-label".into()),
                    ("data-id", id.into()),
                    ("fill", paint.tag_text.as_str().into()),
                    ("font-size", paint.tag_size.as_str().into()),
                    ("transform", transform_of(t.text_transform.as_ref()).into()),
                ],
            );
        }
    }
    w.close();
}
