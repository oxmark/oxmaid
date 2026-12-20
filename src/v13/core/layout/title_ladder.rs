//! Ports `packages/core/src/layout/title-ladder.ts` (Mermaid 13.0.0): where
//! `ctx.layout` calls the layout engine. The place of each group title core
//! is to find (`auto`, D899), and the room of a bottom title.

use super::title_room::with_title_room;
use super::types::{
    LayoutError, LayoutGraph, LayoutModel, LayoutWarning, TitleLadder, TitlePosition,
};
use super::validate::count_title_crossings;

/// The places an `auto` title is tried at, in order.
const LADDER: [TitlePosition; 4] = [
    TitlePosition::TopLeft,
    TitlePosition::TopCenter,
    TitlePosition::TopRight,
    TitlePosition::BottomCenter,
];

fn ladder_end(l: TitleLadder) -> usize {
    match l {
        TitleLadder::TopRight => 2,
        TitleLadder::BottomCenter => 3,
    }
}

/// A layout engine: the graph in, the model out, warnings to `warn`.
pub(crate) type Engine<'a> =
    &'a dyn Fn(&LayoutGraph, &mut Vec<LayoutWarning>) -> Result<LayoutModel, LayoutError>;

/// `ctx.layout`'s call of the engine (`layoutTitles`): without a group on the
/// ladder one call, after `with_title_room`; with one, up to four layouts
/// that move each crossed `auto` title one step along its ladder. Only the
/// winning layout's warnings reach `warnings`.
pub(crate) fn layout_titles(
    engine: Engine,
    graph: &LayoutGraph,
    warnings: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    if !graph.groups.iter().any(|g| g.title_ladder.is_some()) {
        return engine(&with_title_room(graph), warnings);
    }
    let mut steps = vec![0usize; graph.groups.len()];
    let mut best: Option<(LayoutModel, Vec<LayoutWarning>, u32)> = None;
    let mut before = String::new();
    for _ in 0..LADDER.len() {
        let mut ladder = graph.clone();
        for (i, g) in ladder.groups.iter_mut().enumerate() {
            if g.title_ladder.take().is_some() {
                g.title_position = Some(LADDER[steps[i]]);
            }
        }
        let tried = with_title_room(&ladder);
        let mut own = Vec::new();
        let model = engine(&tried, &mut own)?;
        let crossed = count_title_crossings(&tried, &model);
        let crossings: u32 = crossed.iter().sum();
        let crossed_on_ladder: Vec<usize> = (0..graph.groups.len())
            .filter(|&i| graph.groups[i].title_ladder.is_some() && crossed[i] > 0)
            .collect();
        // To a thousandth: ELK returns the same place as 172.34 and 172.34000000000003.
        let mut places = String::new();
        for (k, g) in model.groups.values().enumerate() {
            if k > 0 {
                places.push(',');
            }
            places.push_str(&crate::v13::core::layout::to_fixed3(g.title.x));
            places.push(',');
            places.push_str(&crate::v13::core::layout::to_fixed3(g.title.y));
        }
        let stop = crossed_on_ladder.is_empty()
            || places == before
            || crossed_on_ladder
                .iter()
                .any(|&i| steps[i] == ladder_end(graph.groups[i].title_ladder.expect("ladder")));
        let take = match &best {
            None => true,
            Some((_, _, c)) => crossings < *c || crossed_on_ladder.is_empty(),
        };
        if stop {
            if take {
                best = Some((model, own, crossings));
            }
            break;
        }
        // A crossed group whose title and side padding fill its box goes
        // straight to the end of its ladder.
        for &i in &crossed_on_ladder {
            let g = &graph.groups[i];
            let width = model.groups.get(&g.id).map_or(0.0, |b| b.width);
            let filled =
                g.title.map_or(0.0, |t| t.width) + g.padding.left + g.padding.right + 1.0 >= width;
            steps[i] = if filled {
                ladder_end(g.title_ladder.expect("ladder"))
            } else {
                steps[i] + 1
            };
        }
        if take {
            best = Some((model, own, crossings));
        }
        before = places;
    }
    let (model, own, _) = best.expect("one layout at least");
    warnings.extend(own);
    Ok(model)
}
