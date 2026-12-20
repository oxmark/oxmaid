//! Participant symbols, one per kind, drawn in the participant's box as v12 drew them, in
//! classic geometry or standing on the glyph band: `src/render/symbols.ts`.

use super::arrows::{place_points, points_attr};
use super::layout::{ParticipantLayout, FIGURE_LABEL_HEIGHT, FIGURE_RADIUS, STACK_OFFSET};
use super::ParticipantKind;
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::{Attr, SvgWriter};

/// v12's figure lines and circles take its `line` / `.actor-man circle` CSS width.
const FIGURE_STROKE: f64 = 2.0;
// The stick figure (v12 `ACTOR_GLYPH_*`), unscaled, down from its classic top.
const STICK_HEAD: f64 = 10.0;
const STICK_HEAD_RADIUS: f64 = 15.0;
const STICK_NECK: f64 = 25.0;
const STICK_HIP: f64 = 45.0;
const STICK_ARMS: f64 = 33.0;
const STICK_FEET: f64 = 60.0;
const STICK_HALF_SPAN: f64 = 18.0;
const STICK_RIGHT_FOOT: f64 = 16.0;
// Classic centres of the round symbols below the box top.
const CONTROL_CY: f64 = 32.0;
const ENTITY_CY: f64 = 31.0;
const BOUNDARY_CY: f64 = 33.0;
const BOUNDARY_BAR_RADII: f64 = 2.5;
const BOUNDARY_GAP: f64 = 15.0;
const BOUNDARY_TICK: f64 = 10.0;
/// v12's database cylinder is the middle third of its box.
const CYLINDER_PARTS: f64 = 3.0;
const CYLINDER_RY_BASE: f64 = 2.5;
const CYLINDER_RY_PER: f64 = 50.0;
// The control symbol's arrowhead (v12 `-filled-head-control` marker, on a 2px line).
const CONTROL_HEAD_POINTS: [(f64, f64); 4] = [(14.4, 5.6), (7.2, 10.4), (8.8, 5.6), (7.2, 0.8)];
const CONTROL_HEAD_REF: (f64, f64) = (11.0, 5.8);
const CONTROL_HEAD_STROKE: f64 = 1.2 * FIGURE_STROKE;

/// `ActorPaint`.
pub(crate) struct ActorPaint {
    pub fill: String,
    pub stroke: String,
    pub stroke_width: String,
    pub text: String,
    pub line: String,
    pub radius: f64,
}

/// `PaletteTint`: a participant's palette slot.
pub(crate) struct Tint {
    pub id: String,
    pub stroke: String,
    pub fill: Option<String>,
}

/// `SymbolScene`: what one symbol is drawn from.
#[derive(Clone, Copy)]
pub(crate) struct SymbolScene<'a> {
    pub p: &'a ParticipantLayout,
    pub id: &'a str,
    pub kind: ParticipantKind,
    /// Top of the box: the header or the mirrored footer.
    pub y: f64,
    pub paint: &'a ActorPaint,
    pub tint: Option<&'a Tint>,
    pub shadow: Option<&'a str>,
}

struct Scene<'a> {
    s: SymbolScene<'a>,
    glyph_bottom: Option<f64>,
}

impl<'a> Scene<'a> {
    fn fill(&self) -> &'a str {
        self.s
            .tint
            .and_then(|t| t.fill.as_deref())
            .unwrap_or(&self.s.paint.fill)
    }

    fn stroke(&self) -> &'a str {
        self.s.tint.map_or(&self.s.paint.stroke, |t| &t.stroke)
    }

    fn box_attrs(&self) -> Vec<(&'static str, Attr<'a>)> {
        vec![
            ("class", "actor".into()),
            ("fill", self.fill().into()),
            ("stroke", self.stroke().into()),
            ("stroke-width", self.s.paint.stroke_width.as_str().into()),
        ]
    }

    fn figure_attrs(&self, shadow: bool) -> Vec<(&'static str, Attr<'a>)> {
        vec![
            ("fill", self.fill().into()),
            ("stroke", self.stroke().into()),
            ("stroke-width", FIGURE_STROKE.into()),
            ("filter", if shadow { self.s.shadow } else { None }.into()),
        ]
    }
}

fn participant(w: &mut SvgWriter, s: &Scene<'_>) {
    let p = s.s.p;
    let r = s.s.paint.radius;
    let mut a = s.box_attrs();
    a.extend([
        ("x", p.x.into()),
        ("y", s.s.y.into()),
        ("width", p.width.into()),
        ("height", p.height.into()),
        ("rx", r.into()),
        ("ry", r.into()),
        ("filter", s.s.shadow.into()),
    ]);
    w.leaf("rect", &a);
}

fn collections(w: &mut SvgWriter, s: &Scene<'_>) {
    let p = s.s.p;
    w.open("g", &[("filter", s.s.shadow.into())]);
    let height = p.height - p.stack_inset.unwrap_or(0.0);
    for (x, y) in [(p.x, s.s.y), (p.x - STACK_OFFSET, s.s.y + STACK_OFFSET)] {
        let mut a = s.box_attrs();
        a.extend([
            ("width", p.width.into()),
            ("height", height.into()),
            ("x", x.into()),
            ("y", y.into()),
        ]);
        w.leaf("rect", &a);
    }
    w.close();
}

fn queue(w: &mut SvgWriter, s: &Scene<'_>) {
    let p = s.s.p;
    let y = s.s.y;
    let h = p.height;
    let ry = h / 2.0;
    let rx = ry / (CYLINDER_RY_BASE + h / CYLINDER_RY_PER);
    let left = p.x + rx;
    let right = p.x + p.width - rx;
    let body = PathBuilder::new()
        .move_to(left, y)
        .arc_to(rx, ry, 0.0, false, false, left, y + h)
        .line_to(right, y + h)
        .arc_to(rx, ry, 0.0, false, false, right, y)
        .close()
        .done();
    let cap = PathBuilder::new()
        .move_to(right, y)
        .arc_to(rx, ry, 0.0, false, false, right, y + h)
        .done();
    let mut a = s.box_attrs();
    a.push(("filter", s.s.shadow.into()));
    w.open("g", &a);
    w.leaf("path", &[("d", body.into())]);
    w.leaf("path", &[("d", cap.into())]);
    w.close();
}

fn database(w: &mut SvgWriter, s: &Scene<'_>) {
    let p = s.s.p;
    let third = p.width / CYLINDER_PARTS;
    let rx = third / 2.0;
    let h = p.band.map_or(third, |b| b.height);
    let ry = (rx / (CYLINDER_RY_BASE + third / CYLINDER_RY_PER)).min(h / 2.0);
    let y0 = s.glyph_bottom.map_or(s.s.y, |b| b - h - ry);
    let x0 = p.x + third;
    let x1 = x0 + third;
    let top = y0 + 2.0 * ry;
    let d = PathBuilder::new()
        .move_to(x0, top)
        .arc_to(rx, ry, 0.0, false, false, x1, top)
        .arc_to(rx, ry, 0.0, false, false, x0, top)
        .line_to(x0, y0 + h)
        .arc_to(rx, ry, 0.0, false, false, x1, y0 + h)
        .line_to(x1, top)
        .done();
    let mut a = s.box_attrs();
    a.push(("d", d.into()));
    a.push(("filter", s.s.shadow.into()));
    w.leaf("path", &a);
}

fn actor(w: &mut SvgWriter, s: &Scene<'_>) {
    let p = s.s.p;
    let y = s.s.y;
    let cx = p.x + p.width / 2.0;
    let bottom = s.glyph_bottom;
    let k = match (p.band, bottom) {
        (Some(b), Some(_)) => b.height / FIGURE_LABEL_HEIGHT,
        _ => 1.0,
    };
    let gy = |o: f64| bottom.map_or(y + o, |b| b - (STICK_FEET - o) * k);
    let gx = |o: f64| cx + o * k;
    w.open("g", &s.figure_attrs(false));
    let mut line = |x1: f64, y1: f64, x2: f64, y2: f64| {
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
    line(cx, gy(STICK_NECK), cx, gy(STICK_HIP));
    line(
        gx(-STICK_HALF_SPAN),
        gy(STICK_ARMS),
        gx(STICK_HALF_SPAN),
        gy(STICK_ARMS),
    );
    line(gx(-STICK_HALF_SPAN), gy(STICK_FEET), cx, gy(STICK_HIP));
    line(cx, gy(STICK_HIP), gx(STICK_RIGHT_FOOT), gy(STICK_FEET));
    w.leaf(
        "circle",
        &[
            ("cx", cx.into()),
            ("cy", gy(STICK_HEAD).into()),
            ("r", (STICK_HEAD_RADIUS * k).into()),
        ],
    );
    w.close();
}

/// `round`: a round symbol's centre, radius and scale.
fn round(s: &Scene<'_>, classic_cy: f64) -> (f64, f64, f64, f64) {
    let p = s.s.p;
    let cx = p.x + p.width / 2.0;
    match (p.band, s.glyph_bottom) {
        (Some(b), Some(bottom)) => {
            let r = b.height / 2.0;
            (cx, bottom - r, r, r / FIGURE_RADIUS)
        }
        _ => (cx, s.s.y + classic_cy, FIGURE_RADIUS, 1.0),
    }
}

fn control(w: &mut SvgWriter, s: &Scene<'_>) {
    let (cx, cy, r, k) = round(s, CONTROL_CY);
    w.open("g", &s.figure_attrs(false));
    w.leaf(
        "circle",
        &[
            ("cx", cx.into()),
            ("cy", cy.into()),
            ("r", r.into()),
            ("filter", s.s.shadow.into()),
        ],
    );
    let angle = (172.5 * std::f64::consts::PI) / 180.0;
    let points = place_points(
        &CONTROL_HEAD_POINTS,
        CONTROL_HEAD_REF,
        FIGURE_STROKE * k.min(1.0),
        (cx, cy - r),
        angle,
    );
    w.leaf(
        "polygon",
        &[
            ("points", points_attr(&points).into()),
            ("stroke-width", CONTROL_HEAD_STROKE.into()),
        ],
    );
    w.close();
}

fn entity(w: &mut SvgWriter, s: &Scene<'_>) {
    let (cx, cy, r, _) = round(s, ENTITY_CY);
    w.open("g", &s.figure_attrs(true));
    w.leaf(
        "circle",
        &[("cx", cx.into()), ("cy", cy.into()), ("r", r.into())],
    );
    w.leaf(
        "line",
        &[
            ("x1", (cx - r).into()),
            ("y1", (cy + r).into()),
            ("x2", (cx + r).into()),
            ("y2", (cy + r).into()),
        ],
    );
    w.close();
}

fn boundary(w: &mut SvgWriter, s: &Scene<'_>) {
    let (cx, cy, r, k) = round(s, BOUNDARY_CY);
    let bar = cx - BOUNDARY_BAR_RADII * r;
    let tick = BOUNDARY_TICK * k;
    w.open("g", &s.figure_attrs(true));
    w.leaf(
        "line",
        &[
            ("x1", bar.into()),
            ("y1", cy.into()),
            ("x2", (cx - BOUNDARY_GAP * k).into()),
            ("y2", cy.into()),
        ],
    );
    w.leaf(
        "line",
        &[
            ("x1", bar.into()),
            ("y1", (cy - tick).into()),
            ("x2", bar.into()),
            ("y2", (cy + tick).into()),
        ],
    );
    w.leaf(
        "circle",
        &[("cx", cx.into()), ("cy", cy.into()), ("r", r.into())],
    );
    w.close();
}

/// Kinds drawn as a figure above their label (v12 `actor-man`).
fn is_figure(kind: ParticipantKind) -> bool {
    matches!(
        kind,
        ParticipantKind::Actor
            | ParticipantKind::Control
            | ParticipantKind::Entity
            | ParticipantKind::Boundary
    )
}

/// `drawSymbol`: one participant symbol and its label, in a group classed like v12's.
pub(crate) fn draw_symbol(w: &mut SvgWriter, scene: &SymbolScene<'_>, bottom: bool) {
    let p = scene.p;
    let figure = is_figure(scene.kind);
    let glyph_bottom = p
        .band
        .map(|b| scene.y + if bottom { b.bottom } else { b.top });
    let s = Scene {
        s: *scene,
        glyph_bottom,
    };
    let class = match (figure, bottom) {
        (true, true) => "actor-man actor-bottom",
        (true, false) => "actor-man actor-top",
        (false, true) => "actor-bottom",
        (false, false) => "actor-top",
    };
    w.open(
        "g",
        &[("class", class.into()), ("data-id", scene.id.into())],
    );
    match scene.kind {
        ParticipantKind::Participant => participant(w, &s),
        ParticipantKind::Collections => collections(w, &s),
        ParticipantKind::Queue => queue(w, &s),
        ParticipantKind::Database => database(w, &s),
        ParticipantKind::Actor => actor(w, &s),
        ParticipantKind::Control => control(w, &s),
        ParticipantKind::Entity => entity(w, &s),
        ParticipantKind::Boundary => boundary(w, &s),
    }
    let dx = if scene.kind == ParticipantKind::Collections {
        -STACK_OFFSET
    } else {
        0.0
    };
    let label_y = if bottom {
        p.bottom_label_y.unwrap_or(p.label_y)
    } else {
        p.label_y
    };
    w.label(
        &p.label,
        p.x + dx + p.width / 2.0,
        scene.y + label_y,
        &[
            (
                "class",
                if figure {
                    "actor actor-man"
                } else {
                    "actor actor-box"
                }
                .into(),
            ),
            ("data-id", scene.id.into()),
            ("fill", scene.paint.text.as_str().into()),
        ],
    );
    w.close();
}
