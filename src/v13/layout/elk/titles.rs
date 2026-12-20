//! Ports `packages/layout-elk/src/titles.ts` (Mermaid 13.0.0): edges kept off group titles
//! (#683). After layout, the vertical run of a route that crosses a title moves sideways to the
//! nearest free column, with the label riding on it, when nothing new is crossed, hit or
//! covered.

use super::spread::ARROWHEAD_WIDTH;
use super::straighten::{
    axis_of, crossing_count, label_box, project_label_onto_straightened_run, segment_hits_box,
    Axis, Bx, Seg, StraightenedRun,
};
use crate::v13::core::layout::types::Point as P;
use crate::v13::core::svg::escape::{js_max, js_min};

/// `TITLE_GAP`.
pub(crate) const TITLE_GAP: f64 = 4.0 + ARROWHEAD_WIDTH / 2.0;
/// `SEPARATION`.
const SEPARATION: f64 = ARROWHEAD_WIDTH;
/// `CORNER`.
const CORNER: f64 = 8.0;

/// `SlideNode`.
pub(crate) struct SlideNode<'a> {
    pub id: &'a str,
    pub bx: Bx,
    pub flat: bool,
}

/// A main label: centre and size.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlideLabel {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `SlideEdge`.
pub(crate) struct SlideEdge<'a> {
    pub id: &'a str,
    pub source: &'a str,
    pub target: &'a str,
    pub points: Vec<P>,
    pub label: Option<SlideLabel>,
}

#[derive(Clone, Copy)]
struct Run {
    first: usize,
    last: usize,
}

fn vertical_runs(points: &[P]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut first = 0;
    for i in 1..=points.len() {
        if i < points.len() && axis_of(points[i - 1], points[i]) == Some(Axis::V) {
            continue;
        }
        if i - 1 > first {
            runs.push(Run { first, last: i - 1 });
        }
        first = i;
    }
    runs
}

fn hits(route: &[P], bx: &Bx) -> bool {
    route.windows(2).any(|w| segment_hits_box(w[0], w[1], bx))
}

fn overlap(a: &Bx, b: &Bx) -> bool {
    a.x1 < b.x2 && b.x1 < a.x2 && a.y1 < b.y2 && b.y1 < a.y2
}

fn box_of(label: Option<SlideLabel>) -> Option<Bx> {
    label.map(|l| label_box(P { x: l.x, y: l.y }, l.width, l.height))
}

/// `legsOf`: the legs either side of a run, each as (far end, the run's end it leaves from).
fn legs_of(points: &[P], run: Run) -> Vec<(P, P)> {
    let mut legs = Vec::with_capacity(2);
    if run.first >= 1 {
        legs.push((points[run.first - 1], points[run.first]));
    }
    if run.last + 1 < points.len() {
        legs.push((points[run.last + 1], points[run.last]));
    }
    legs
}

/// `columns`: where the run at `x` may go, best first.
fn columns(title: &Bx, x: f64, mut neighbours: Vec<f64>) -> Vec<f64> {
    let reach = |to: f64| (to - x).abs();
    let mut sides = [title.x2 + TITLE_GAP, title.x1 - TITLE_GAP];
    // A two-element sort with a comparator that calls a gap of 1 or less a tie.
    let cmp = |a: f64, b: f64| {
        let d = reach(a) - reach(b);
        if d.abs() <= 1.0 {
            0.0
        } else {
            d
        }
    };
    if cmp(sides[1], sides[0]) < 0.0 {
        sides.swap(0, 1);
    }
    js_sort(&mut neighbours, |a, b| reach(a) - reach(b));
    neighbours.extend_from_slice(&sides);
    neighbours
}

/// `Array.prototype.sort` with a numeric comparator: stable, NaN as a tie.
fn js_sort(v: &mut [f64], cmp: impl Fn(f64, f64) -> f64) {
    v.sort_by(|&a, &b| {
        let d = cmp(a, b);
        if d < 0.0 {
            std::cmp::Ordering::Less
        } else if d > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

/// Obstacle keys of `Contacts`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Node(usize),
    Title(usize),
    Label(usize),
    Route(usize),
}

type Contacts = Vec<(Key, usize)>;

struct Context<'c, 'a> {
    titles: &'c [Bx],
    nodes: &'c [SlideNode<'a>],
}

fn add(contacts: &mut Contacts, key: Key, n: usize) {
    if n == 0 {
        return;
    }
    match contacts.iter_mut().find(|(k, _)| *k == key) {
        Some((_, v)) => *v += n,
        None => contacts.push((key, n)),
    }
}

fn contacts_of(
    me: usize,
    route: &[P],
    label: Option<&Bx>,
    edges: &[SlideEdge<'_>],
    ctx: &Context<'_, '_>,
) -> Contacts {
    let mut contacts = Contacts::new();
    let meets = |bx: &Bx| hits(route, bx) || label.is_some_and(|l| overlap(l, bx));
    for (i, n) in ctx.nodes.iter().enumerate() {
        add(&mut contacts, Key::Node(i), usize::from(meets(&n.bx)));
    }
    for (i, t) in ctx.titles.iter().enumerate() {
        add(
            &mut contacts,
            Key::Title(i),
            usize::from(label.is_some_and(|l| overlap(l, t))),
        );
    }
    for (i, other) in edges.iter().enumerate() {
        if i == me {
            continue;
        }
        let theirs = box_of(other.label);
        add(
            &mut contacts,
            Key::Label(i),
            usize::from(theirs.as_ref().is_some_and(|b| meets(b))),
        );
        add(
            &mut contacts,
            Key::Route(i),
            crossing_count(route, &other.points),
        );
        add(
            &mut contacts,
            Key::Route(i),
            usize::from(label.is_some_and(|l| hits(&other.points, l))),
        );
    }
    contacts
}

fn adds_contact(before: &Contacts, after: &Contacts) -> bool {
    after
        .iter()
        .any(|(key, n)| *n > before.iter().find(|(k, _)| k == key).map_or(0, |(_, v)| *v))
}

/// `endsFit`.
fn ends_fit(e: &SlideEdge<'_>, run: Run, last: usize, x: f64, ctx: &Context<'_, '_>) -> bool {
    let mut ends = Vec::with_capacity(2);
    if run.first == 0 {
        ends.push(e.source);
    }
    if run.last == last {
        ends.push(e.target);
    }
    ends.iter().all(|id| {
        ctx.nodes
            .iter()
            .find(|n| n.id == *id)
            .is_some_and(|n| n.flat && x >= n.bx.x1 + CORNER && x <= n.bx.x2 - CORNER)
    })
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `legsFit`.
fn legs_fit(points: &[P], run: Run, x: f64) -> bool {
    legs_of(points, run).iter().all(|&(far, near)| {
        let length = (x - far.x).abs();
        let heading = sign(near.x - far.x) == sign(x - far.x);
        axis_of(far, near) == Some(Axis::H) && (length < 0.01 || (heading && length > SEPARATION))
    })
}

/// `crowds`: whether another edge has a vertical run within `SEPARATION` of the column.
fn crowds(a: P, b: P, me: usize, edges: &[SlideEdge<'_>]) -> bool {
    let (top, bottom) = (js_min(a.y, b.y), js_max(a.y, b.y));
    edges.iter().enumerate().any(|(i, other)| {
        i != me
            && vertical_runs(&other.points).iter().any(|r| {
                let (p, q) = (other.points[r.first], other.points[r.last]);
                (p.x - a.x).abs() < SEPARATION
                    && js_min(p.y, q.y) < bottom
                    && top < js_max(p.y, q.y)
            })
    })
}

fn without_repeats(route: Vec<P>) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(route.len());
    for (i, p) in route.iter().enumerate() {
        if i == 0 || p.x != route[i - 1].x || p.y != route[i - 1].y {
            out.push(*p);
        }
    }
    out
}

/// `runOnTitle`.
fn run_on_title(points: &[P], titles: &[Bx]) -> Option<(Run, Bx)> {
    for run in vertical_runs(points) {
        if let Some(t) = titles
            .iter()
            .find(|t| segment_hits_box(points[run.first], points[run.last], t))
        {
            return Some((run, *t));
        }
    }
    None
}

/// `ridesOn`.
fn rides_on(label: &SlideLabel, s: &Seg) -> bool {
    (label.x - s.a.x).abs() < 1.0
        && label.y >= js_min(s.a.y, s.b.y)
        && label.y <= js_max(s.a.y, s.b.y)
}

/// `slide`: the route and label of edge `me` with its run off the title, or `None`.
fn slide(me: usize, edges: &[SlideEdge<'_>], ctx: &Context<'_, '_>) -> Option<(Vec<P>, Option<P>)> {
    let edge = &edges[me];
    let points = &edge.points;
    let crossed = |route: &[P]| ctx.titles.iter().filter(|t| hits(route, t)).count();
    let titles_before = crossed(points);
    if titles_before == 0 {
        return None;
    }
    let (run, title) = run_on_title(points, ctx.titles)?;
    let before = contacts_of(me, points, box_of(edge.label).as_ref(), edges, ctx);
    let neighbours: Vec<f64> = legs_of(points, run).iter().map(|(far, _)| far.x).collect();
    for x in columns(&title, points[run.first].x, neighbours) {
        // `movedTo`.
        let moved: Vec<P> = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i >= run.first && i <= run.last {
                    P { x, y: p.y }
                } else {
                    *p
                }
            })
            .collect();
        let runs = [StraightenedRun {
            old: Seg {
                a: points[run.first],
                b: points[run.last],
            },
            new: Seg {
                a: moved[run.first],
                b: moved[run.last],
            },
        }];
        let centre = match edge.label {
            Some(l) if rides_on(&l, &runs[0].old) => {
                project_label_onto_straightened_run(P { x: l.x, y: l.y }, &runs)
            }
            _ => None,
        };
        let label = match (edge.label, centre) {
            (Some(l), Some(c)) => Some(SlideLabel {
                x: c.x,
                y: c.y,
                ..l
            }),
            (l, _) => l,
        };
        let column = runs[0].new;
        let route = without_repeats(moved);
        if ends_fit(edge, run, points.len() - 1, x, ctx)
            && legs_fit(points, run, x)
            && crossed(&route) < titles_before
            && !crowds(column.a, column.b, me, edges)
            && !adds_contact(
                &before,
                &contacts_of(me, &route, box_of(label).as_ref(), edges, ctx),
            )
        {
            return Some((route, centre));
        }
    }
    None
}

/// `slideOffTitles`: moves each edge's run that crosses a title beside it, where it may, in
/// edge order. Writes the moved edges' `points` and label centres; returns their indexes.
pub(crate) fn slide_off_titles(
    edges: &mut [SlideEdge<'_>],
    titles: &[Bx],
    nodes: &[SlideNode<'_>],
) -> Vec<usize> {
    let ctx = Context { titles, nodes };
    let mut moved = Vec::new();
    for me in 0..edges.len() {
        let Some((points, label)) = slide(me, edges, &ctx) else {
            continue;
        };
        edges[me].points = points;
        if let (Some(l), Some(c)) = (edges[me].label.as_mut(), label) {
            l.x = c.x;
            l.y = c.y;
        }
        moved.push(me);
    }
    moved
}
