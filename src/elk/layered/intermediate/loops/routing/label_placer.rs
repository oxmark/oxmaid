//! `LabelPlacer`: decides on which side and with which alignment the labels
//! of each self hyper loop go, and computes their coordinates.

use super::super::self_hyper_loop_labels::LabelAlignment;
use super::super::self_loop_holder::SelfLoopHolder;
use super::super::self_loop_type::SelfLoopType;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{PortSide, SelfLoopOrderingStrategy};
use crate::elk::layered::props::{EdgeLabelsInline, EdgeRoutingSelfLoopOrdering};

/// `placeLabels(slHolder, labelManager, monitor)` without a label manager.
pub(crate) fn place_labels(a: &mut Arena, h: &mut SelfLoopHolder) {
    assign_side_and_alignment(a, h);
    for l in 0..h.sl_hyper_loops.len() {
        if h.sl_hyper_loops[l].sl_labels.is_some() {
            compute_coordinates(a, h, l);
        }
    }
}

fn set(h: &mut SelfLoopHolder, l: usize, side: PortSide, al: LabelAlignment, r: Option<usize>) {
    let labels = h.sl_hyper_loops[l].sl_labels.as_mut().unwrap();
    labels.side = Some(side);
    labels.alignment = Some(al);
    labels.alignment_reference_sl_port = r;
}

fn clear_inline(a: &mut Arena, h: &SelfLoopHolder, l: usize) {
    for &lb in &h.sl_hyper_loops[l].sl_labels.as_ref().unwrap().l_labels {
        a[lb].props.remove::<EdgeLabelsInline>();
    }
}

fn assign_side_and_alignment(a: &mut Arena, h: &mut SelfLoopHolder) {
    let ordering = a[h.l_node].props.get::<EdgeRoutingSelfLoopOrdering>();
    let sequenced = ordering == SelfLoopOrderingStrategy::Sequenced;
    let mut northern = Vec::new();
    let mut southern = Vec::new();
    for l in 0..h.sl_hyper_loops.len() {
        if h.sl_hyper_loops[l].sl_labels.is_none() {
            continue;
        }
        let lp = &h.sl_hyper_loops[l];
        let lm = lp.leftmost_port.expect("leftmost");
        let rm = lp.rightmost_port.expect("rightmost");
        match lp.self_loop_type.expect("self loop type") {
            SelfLoopType::OneSide => {
                let side = lp.occupied_port_sides.iter().next().expect("side");
                if sequenced && side == PortSide::North {
                    northern.push(l);
                } else if sequenced && side == PortSide::South {
                    southern.push(l);
                } else {
                    clear_inline(a, h, l);
                    match side {
                        PortSide::East | PortSide::West => {
                            let mut top = lm;
                            if a[h.l_port(rm)].pos.y < a[h.l_port(top)].pos.y {
                                top = rm;
                            }
                            set(h, l, side, LabelAlignment::Top, Some(top));
                        }
                        _ => set(h, l, side, LabelAlignment::Center, None),
                    }
                }
            }
            SelfLoopType::TwoSidesCorner => {
                let ls = a[h.l_port(lm)].side;
                let rs = a[h.l_port(rm)].side;
                clear_inline(a, h, l);
                if ls == PortSide::North {
                    set(h, l, PortSide::North, LabelAlignment::Left, Some(lm));
                } else if rs == PortSide::North {
                    set(h, l, PortSide::North, LabelAlignment::Right, Some(rm));
                } else if ls == PortSide::South {
                    set(h, l, PortSide::South, LabelAlignment::Right, Some(lm));
                } else if rs == PortSide::South {
                    set(h, l, PortSide::South, LabelAlignment::Left, Some(rm));
                }
            }
            SelfLoopType::TwoSidesOpposing | SelfLoopType::ThreeSides => {
                let occ = lp.occupied_port_sides;
                let inline = lp
                    .sl_labels
                    .as_ref()
                    .unwrap()
                    .l_labels
                    .iter()
                    .any(|&x| a[x].props.get::<EdgeLabelsInline>());
                if !occ.contains(PortSide::North) {
                    set(h, l, PortSide::South, LabelAlignment::Center, None);
                } else if !occ.contains(PortSide::South) {
                    set(h, l, PortSide::North, LabelAlignment::Center, None);
                } else if !occ.contains(PortSide::West) {
                    if inline {
                        set(h, l, PortSide::East, LabelAlignment::Center, None);
                    } else {
                        set(h, l, PortSide::North, LabelAlignment::Left, Some(lm));
                    }
                } else if !occ.contains(PortSide::East) {
                    if inline {
                        set(h, l, PortSide::West, LabelAlignment::Center, None);
                    } else {
                        set(h, l, PortSide::North, LabelAlignment::Right, Some(rm));
                    }
                }
            }
            SelfLoopType::FourSides => {
                let ls = a[h.l_port(lm)].side;
                let rs = a[h.l_port(rm)].side;
                clear_inline(a, h, l);
                if ls == PortSide::North || rs == PortSide::North {
                    set(h, l, PortSide::South, LabelAlignment::Center, None);
                } else {
                    set(h, l, PortSide::North, LabelAlignment::Center, None);
                }
            }
        }
    }
    if sequenced {
        if !northern.is_empty() {
            assign_one_sided_sequenced(a, h, northern, PortSide::North);
        }
        if !southern.is_empty() {
            assign_one_sided_sequenced(a, h, southern, PortSide::South);
        }
    }
}

fn assign_one_sided_sequenced(
    a: &mut Arena,
    h: &mut SelfLoopHolder,
    mut loops: Vec<usize>,
    side: PortSide,
) {
    for (i, p) in a[h.l_node].ports.clone().into_iter().enumerate() {
        a[p].id = i as i32;
    }
    let lm_id = |l: usize| a[h.l_port(h.sl_hyper_loops[l].leftmost_port.unwrap())].id;
    if side == PortSide::North {
        loops.sort_by_key(|&x| lm_id(x));
    } else {
        loops.sort_by_key(|&x| std::cmp::Reverse(lm_id(x)));
    }
    let mut left = 0usize;
    let mut right = loops.len() as isize - 1;
    while (left as isize) < right {
        let ll = loops[left];
        let rl = loops[right as usize];
        let (llp, rlp) = (&h.sl_hyper_loops[ll], &h.sl_hyper_loops[rl]);
        let lref = if side == PortSide::North {
            llp.rightmost_port
        } else {
            llp.leftmost_port
        };
        let rref = if side == PortSide::North {
            rlp.leftmost_port
        } else {
            rlp.rightmost_port
        };
        set(h, ll, side, LabelAlignment::Right, lref);
        set(h, rl, side, LabelAlignment::Left, rref);
        left += 1;
        right -= 1;
    }
    if left as isize == right {
        set(h, loops[left], side, LabelAlignment::Center, None);
    }
}

fn compute_coordinates(a: &Arena, h: &mut SelfLoopHolder, l: usize) {
    let node_w = a[h.l_node].size.x;
    let labels = h.sl_hyper_loops[l].sl_labels.as_ref().unwrap();
    let anchor = labels
        .alignment_reference_sl_port
        .map(|p| a[h.l_port(p)].pos + a[h.l_port(p)].anchor);
    let size = labels.size;
    let al = labels.alignment;
    let labels = h.sl_hyper_loops[l].sl_labels.as_mut().unwrap();
    match al {
        Some(LabelAlignment::Center) => labels.position.x = (node_w - size.x) / 2.0,
        Some(LabelAlignment::Left) => labels.position.x = anchor.expect("reference").x,
        Some(LabelAlignment::Right) => labels.position.x = anchor.expect("reference").x - size.x,
        Some(LabelAlignment::Top) => labels.position.y = anchor.expect("reference").y,
        None => {}
    }
}
