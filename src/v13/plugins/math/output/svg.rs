//! The SVG elements MathJax would write, and the plain paths Mermaid makes of them: `engine.ts`
//! of `packages/plugin-math`.

use super::font;
use super::path::{
    apply, clip_polygon, draw, ellipse, flatten, multiply, polygon, ring_of, stroke, translate,
    uniform, within, Cap, Clip, Matrix, Point, Segment, IDENTITY,
};
use crate::v13::core::svg::escape::{js_max, js_min, to_fixed};
use crate::v13::core::svg::fragment::{FragChild, Fragment};
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::style::check_color;
use crate::v13::core::svg::writer::Attr;
use crate::v13::plugins::math::Refused;

pub(super) type El = usize;

/// `fixed` of a length in em: thousandths, to one decimal.
pub(super) fn fixed(em: f64) -> f64 {
    fixed_to(em * 1000.0, 1)
}

/// `jax.fixed`, read back as the number it writes.
pub(super) fn fixed_to(value: f64, digits: usize) -> f64 {
    if value.abs() < 0.0006 {
        return 0.0;
    }
    let unit = [1.0, 10.0, 100.0, 1000.0][digits.min(3)];
    let scaled = value * unit;
    let half = (scaled.abs() % 1.0 - 0.5).abs();
    if half > 1e-4 && scaled.abs() < 1e11 {
        return scaled.round() / unit;
    }
    to_fixed(value, digits).parse().unwrap_or(f64::NAN)
}

#[derive(Debug, Clone)]
pub(super) enum Shape {
    Group,
    /// An outline of the font.
    Outline(u32),
    Path(Vec<Segment>),
    Rect([f64; 4]),
    Polygon([Point; 4]),
    Line(Point, Point),
    Ellipse([f64; 4]),
    /// Characters the font lacks, with their size and whether they are italic and bold.
    Text(String, f64, bool, bool),
    /// A nested `<svg>`: x, y, width, height and the corner of its `viewBox`.
    View([f64; 4], Point),
}

#[derive(Debug, Clone)]
pub(super) struct Element {
    pub(super) shape: Shape,
    /// The steps of `transform`, in their order.
    pub(super) transform: Vec<Matrix>,
    pub(super) fill: Option<String>,
    pub(super) stroke: Option<String>,
    /// `stroke-width`, for what is stroked and not filled.
    pub(super) width: f64,
    pub(super) hollow: bool,
    pub(super) cap: Cap,
    pub(super) children: Vec<El>,
}

#[derive(Debug, Default)]
pub(super) struct Drawing {
    elements: Vec<Element>,
}

impl std::ops::Index<El> for Drawing {
    type Output = Element;

    fn index(&self, id: El) -> &Element {
        &self.elements[id]
    }
}

impl std::ops::IndexMut<El> for Drawing {
    fn index_mut(&mut self, id: El) -> &mut Element {
        &mut self.elements[id]
    }
}

/// A colour handed down: the label's own, none, or a checked one.
#[derive(Debug, Clone, PartialEq)]
enum Ink {
    Label,
    None,
    Color(String),
}

fn ink(value: Option<&str>, parent: &Ink) -> Result<Ink, Refused> {
    Ok(match value {
        None | Some("" | "currentColor") => parent.clone(),
        Some("none") => Ink::None,
        Some(value) => Ink::Color(check_color(value).ok_or(Refused)?.to_owned()),
    })
}

#[derive(Debug, Clone)]
struct State {
    m: Matrix,
    fill: Ink,
    stroke: Ink,
    clip: Option<Clip>,
}

impl Drawing {
    pub(super) fn len(&self) -> usize {
        self.elements.len()
    }

    pub(super) fn add(&mut self, shape: Shape) -> El {
        self.elements.push(Element {
            shape,
            transform: Vec::new(),
            fill: None,
            stroke: None,
            width: 0.0,
            hollow: false,
            cap: Cap::Butt,
            children: Vec::new(),
        });
        self.elements.len() - 1
    }

    /// A new element, the last child of `parent`.
    pub(super) fn append(&mut self, parent: El, shape: Shape) -> El {
        let id = self.add(shape);
        self.elements[parent].children.push(id);
        id
    }

    pub(super) fn remove(&mut self, parent: El, child: El) {
        self.elements[parent].children.retain(|c| *c != child);
    }

    /// `place` of an element: a translation before its transform.
    pub(super) fn place(&mut self, id: El, x: f64, y: f64) {
        let nothing = |v: f64| v == 0.0 || v.is_nan();
        if nothing(x) && nothing(y) {
            return;
        }
        self.elements[id]
            .transform
            .insert(0, translate(fixed(x), fixed(y)));
    }

    /// Mermaid's paths for the elements in `root`, whose own transform is `m`.
    pub(super) fn paths(&self, root: El, m: Matrix) -> Result<Vec<FragChild>, Refused> {
        let state = State {
            m,
            fill: Ink::Label,
            stroke: Ink::Label,
            clip: None,
        };
        let mut out = Vec::new();
        let mut todo = vec![(root, state)];
        while let Some((id, parent)) = todo.pop() {
            let element = &self.elements[id];
            let mut m = IDENTITY;
            for step in &element.transform {
                if step.iter().any(|v| !v.is_finite()) {
                    return Err(Refused);
                }
                m = multiply(&m, step);
            }
            let state = State {
                m: multiply(&parent.m, &m),
                fill: ink(element.fill.as_deref(), &parent.fill)?,
                stroke: ink(element.stroke.as_deref(), &parent.stroke)?,
                clip: parent.clip,
            };
            let state = match &element.shape {
                Shape::Group => state,
                Shape::View(place, corner) => view(place, *corner, state)?,
                _ => {
                    out.extend(leaf(element, &state)?);
                    continue;
                }
            };
            for &child in element.children.iter().rev() {
                todo.push((child, state.clone()));
            }
        }
        Ok(out)
    }
}

/// What a nested `<svg>` hands its children.
fn view(&[x, y, w, h]: &[f64; 4], corner: Point, state: State) -> Result<State, Refused> {
    if !(w >= 0.0 && h >= 0.0 && w.is_finite() && h.is_finite()) {
        return Err(Refused);
    }
    let (ax, ay) = apply(&state.m, (x, y));
    let (bx, by) = apply(&state.m, (x + w, y + h));
    let outer = state.clip.unwrap_or([
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::INFINITY,
    ]);
    Ok(State {
        m: multiply(&state.m, &translate(x - corner.0, y - corner.1)),
        clip: Some([
            js_max(js_min(ax, bx), outer[0]),
            js_max(js_min(ay, by), outer[1]),
            js_min(js_max(ax, bx), outer[2]),
            js_min(js_max(ay, by), outer[3]),
        ]),
        ..state
    })
}

fn leaf(element: &Element, state: &State) -> Result<Option<FragChild>, Refused> {
    let m = &state.m;
    let is_path = matches!(element.shape, Shape::Outline(_) | Shape::Path(_));
    if !element.width.is_finite() || (state.clip.is_some() && !is_path) {
        return Err(Refused);
    }
    let finite = |p: &Point| p.0.is_finite() && p.1.is_finite();
    let numbers = match &element.shape {
        Shape::Rect(v) | Shape::Ellipse(v) => v.iter().all(|v| v.is_finite()),
        Shape::Line(from, to) => finite(from) && finite(to),
        Shape::Polygon(points) => points.iter().all(finite),
        _ => true,
    };
    if !numbers {
        return Err(Refused);
    }
    let hollow = element.hollow;
    let k = uniform(m);
    let stroked = state.stroke != Ink::None && element.width > 0.0;
    if stroked && (!hollow || k.is_none()) {
        return Err(Refused);
    }
    let width = if stroked {
        element.width * k.unwrap_or(0.0)
    } else {
        0.0
    };
    if hollow && width == 0.0 {
        return Ok(None);
    }
    let paint = if hollow { &state.stroke } else { &state.fill };
    let mut b = PathBuilder::new();
    match &element.shape {
        Shape::Text(text, size, italic, bold) => {
            let k = k.ok_or(Refused)?;
            let (x, y) = apply(m, (0.0, 0.0));
            let mut attrs = vec![
                ("x", Attr::Num(x)),
                ("y", Attr::Num(y)),
                ("font-size", Attr::Num(size * k)),
                ("aria-hidden", Attr::Str("true")),
            ];
            if *italic {
                attrs.push(("font-style", Attr::Str("italic")));
            }
            if *bold {
                attrs.push(("font-weight", Attr::Str("bold")));
            }
            if let Ink::Color(color) = &state.fill {
                attrs.push(("fill", Attr::Owned(color.clone())));
            }
            return Ok(Some(FragChild::Node(Fragment {
                tag: "text",
                attrs,
                children: vec![FragChild::Text(text.clone())],
            })));
        }
        Shape::Outline(place) => outline(&mut b, &font::outline(*place), state),
        Shape::Path(segments) if hollow => {
            for line in flatten(segments, m, true) {
                stroke(&mut b, &line, width, element.cap);
            }
        }
        Shape::Path(segments) => outline(&mut b, segments, state),
        Shape::Rect([x, y, w, h]) => {
            let corners = [(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)].map(|p| apply(m, p));
            if hollow {
                let [a, b2, c, d] = corners;
                stroke(&mut b, &[a, b2, c, d, a], width, Cap::Square);
            } else {
                polygon(&mut b, &corners);
            }
        }
        Shape::Polygon(points) => {
            polygon(&mut b, &points.map(|p| apply(m, p)));
        }
        Shape::Line(from, to) => {
            stroke(
                &mut b,
                &[apply(m, *from), apply(m, *to)],
                width,
                element.cap,
            );
        }
        Shape::Ellipse([cx, cy, rx, ry]) => {
            let k = k.ok_or(Refused)?;
            let center = apply(m, (*cx, *cy));
            let (rx, ry) = (rx * k, ry * k);
            let h = width / 2.0;
            ellipse(&mut b, center, rx + h, ry + h, false);
            ellipse(
                &mut b,
                center,
                js_max(rx - h, 0.0),
                js_max(ry - h, 0.0),
                true,
            );
        }
        Shape::Group | Shape::View(..) => return Ok(None),
    }
    let d = b.done();
    if d.is_empty() || *paint == Ink::None {
        return Ok(None);
    }
    let mut attrs = vec![("d", Attr::Owned(d))];
    if let Ink::Color(color) = paint {
        attrs.push(("fill", Attr::Owned(color.clone())));
    }
    Ok(Some(FragChild::Node(Fragment {
        tag: "path",
        attrs,
        children: Vec::new(),
    })))
}

/// A filled outline, cut where it leaves its view.
fn outline(b: &mut PathBuilder, segments: &[Segment], state: &State) {
    match &state.clip {
        Some(clip) if !within(segments, &state.m, clip) => {
            for polygon in flatten(segments, &state.m, false) {
                let cut = clip_polygon(polygon, clip);
                if cut.len() >= 3 {
                    ring_of(b, &cut);
                }
            }
        }
        _ => draw(b, segments, &state.m),
    }
}
