//! Where each relation runs among the others between the same two shapes (the sideways shift,
//! a self-loop's place, how its tag stands), and the gaps row neighbours keep for the tags on
//! the lines between them.
//!
//! Ports `packages/diagram-c4/src/layout/pairs.ts` and `layout/gaps.ts`.

use std::collections::HashMap;

use crate::v13::core::svg::escape::{js_max, js_min};

use super::labels::{step_for, tag_end_clear, MeasuredTag};
use super::layout::{Group, Node, M};
use super::route::{pair_room, LoopPlace};
use super::shapes::{port_box, Outline};
use super::C4Model;

/// The end of its line a staggered tag keeps to (`Stagger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stagger {
    Start,
    End,
}

/// `Place`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Place {
    pub shift: f64,
    pub loop_place: Option<LoopPlace>,
    pub spaced: bool,
    pub stagger: Option<Stagger>,
}

#[derive(PartialEq, Eq)]
enum Stack {
    Column,
    Stagger,
    Squeezed,
}

/// `stackOf`.
fn stack_of(count: usize, room: f64, tag_step: f64) -> Stack {
    let span = js_max(0.0, count as f64 - 1.0) * tag_step;
    if span <= 2.0 * room {
        return Stack::Column;
    }
    if span / 2.0 <= 2.0 * room {
        Stack::Stagger
    } else {
        Stack::Squeezed
    }
}

/// The relations between two shapes (`Between`).
struct Between {
    a: Outline,
    b: Outline,
    count: usize,
    tag_step: f64,
    step: Option<f64>,
}

/// `pairPlaces`: `drawn` holds each drawn relation's index, ends and tag step.
pub(crate) fn pair_places(drawn: &[(usize, Outline, Outline, f64)]) -> Vec<Place> {
    let mut index: HashMap<(usize, usize), usize> = HashMap::new();
    let mut groups: Vec<Between> = Vec::new();
    let places: Vec<(usize, usize)> = drawn
        .iter()
        .map(|&(_, a, b, tag_step)| {
            let g = match index
                .get(&(a.id, b.id))
                .or_else(|| index.get(&(b.id, a.id)))
            {
                Some(&g) => g,
                None => {
                    groups.push(Between {
                        a,
                        b,
                        count: 0,
                        tag_step: 0.0,
                        step: None,
                    });
                    index.insert((a.id, b.id), groups.len() - 1);
                    groups.len() - 1
                }
            };
            let between = &mut groups[g];
            between.tag_step = js_max(between.tag_step, tag_step);
            between.count += 1;
            (g, between.count - 1)
        })
        .collect();
    drawn
        .iter()
        .zip(places)
        .map(|(&(_, a, ..), (g, nth))| {
            let between = &mut groups[g];
            if between.a.id == between.b.id {
                return Place {
                    loop_place: Some(LoopPlace {
                        nth,
                        count: between.count,
                    }),
                    ..Place::default()
                };
            }
            if between.count < 2 {
                return Place::default();
            }
            place_in(between, nth, &a)
        })
        .collect()
}

/// `placeIn`.
fn place_in(g: &mut Between, nth: usize, a: &Outline) -> Place {
    let tagged = g.tag_step > 0.0 && across(&g.a, &g.b);
    let step = *g.step.get_or_insert_with(|| {
        js_min(
            js_max(2.0 * M::PAIR_SHIFT, if tagged { g.tag_step } else { 0.0 }),
            (2.0 * pair_room(&g.a, &g.b)) / (g.count as f64 - 1.0),
        )
    });
    let side = ((g.count as f64 - 1.0) / 2.0 - nth as f64) * step;
    let first = a.id == g.a.id;
    let shift = if first { side } else { -side };
    if !tagged {
        return Place {
            shift,
            ..Place::default()
        };
    }
    let mut p = Place {
        shift,
        ..Place::default()
    };
    if step < g.tag_step / 2.0 {
        return p;
    }
    p.spaced = true;
    if step >= g.tag_step {
        return p;
    }
    let at_first = nth % 2 == 0;
    p.stagger = Some(if at_first == first {
        Stagger::Start
    } else {
        Stagger::End
    });
    p
}

fn contains(outer: &Outline, inner: &Outline) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
}

/// `across`: lines between `a` and `b` run more across than up and down.
fn across(a: &Outline, b: &Outline) -> bool {
    if contains(a, b) || contains(b, a) {
        return false;
    }
    let dx = b.x + b.width / 2.0 - (a.x + a.width / 2.0);
    let dy = b.y + b.height / 2.0 - (a.y + a.height / 2.0);
    dx.abs() > dy.abs()
}

/// A relation's tag: its width (0 for none) and the step it needs from the next line.
struct Tag {
    w: f64,
    step: f64,
}

/// `widenForLabels`: sets `gap_after` on every element that labelled relations join to the
/// next element of its group.
pub(crate) fn widen_for_labels(
    groups: &[Group],
    nodes: &mut [Node],
    model: &C4Model,
    narrow: &[Option<MeasuredTag>],
    base: f64,
) {
    // `firstByAlias`: the node each alias names.
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        first
            .entry(model.elements[n.index].alias.as_str())
            .or_insert(i);
    }
    // `tagsByPair`: one list per pair, either way.
    let mut lists: Vec<Vec<Tag>> = Vec::new();
    let mut pairs: HashMap<(usize, usize), usize> = HashMap::new();
    for (index, rel) in model.relations.iter().enumerate() {
        let (Some(&a), Some(&b)) = (first.get(rel.from.as_str()), first.get(rel.to.as_str()))
        else {
            continue;
        };
        if a == b {
            continue;
        }
        let key = (a.min(b), a.max(b));
        let list = *pairs.entry(key).or_insert_with(|| {
            lists.push(Vec::new());
            lists.len() - 1
        });
        let measured = narrow[index].as_ref();
        lists[list].push(Tag {
            w: measured.map_or(0.0, |m| m.lw),
            step: step_for(base, measured),
        });
    }
    if lists.is_empty() {
        return;
    }
    // Node indexes are element indexes: `nodes[i].index == i`.
    for g in groups {
        for pair in g.nodes.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let Some(&list) = pairs.get(&(p.min(q), p.max(q))) else {
                continue;
            };
            let room = shared_room(&nodes[p], &nodes[q]);
            nodes[p].gap_after = Some(gap_for(&lists[list], room));
        }
    }
}

/// `sharedRoom`.
fn shared_room(p: &Node, q: &Node) -> f64 {
    let side = |n: &Node| {
        port_box(&Outline {
            id: 0,
            x: 0.0,
            y: 0.0,
            width: n.w,
            height: n.h,
            form: n.form,
        })
        .height
    };
    js_max(0.0, js_min(side(p), side(q)) / 2.0 - M::PORT_INSET)
}

/// `gapFor`.
fn gap_for(tags: &[Tag], room: f64) -> f64 {
    let widest = |parity: usize| {
        tags.iter()
            .enumerate()
            .filter(|(i, _)| i % 2 == parity)
            .fold(0.0, |acc, (_, t)| js_max(acc, t.w))
    };
    let both = js_max(widest(0), widest(1));
    if both == 0.0 {
        return 0.0;
    }
    let step = tags
        .iter()
        .fold(f64::NEG_INFINITY, |acc, t| js_max(acc, t.step));
    let stagger = stack_of(tags.len(), room, step) == Stack::Stagger;
    let across = if stagger {
        widest(0) + widest(1) + M::TAG_CLEAR
    } else {
        both
    };
    across + 2.0 * tag_end_clear()
}
