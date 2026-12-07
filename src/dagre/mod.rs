#![allow(dead_code, unused_imports)]
//! A port of dagre's layered layout (dagre-d3-es 7.0.14, the version that
//! Mermaid 12.3 bundles) and of the graphlib `Graph` it runs on.
//!
//! The port follows the JavaScript closely, including the places where
//! the result depends on JavaScript object key order, lodash helpers and
//! V8's `Array.prototype.sort`, so that layouts match Mermaid's to the bit.

pub(crate) mod graph;
pub(crate) mod jsmap;
mod layout;
pub(crate) mod mermaid;
mod order;
mod position;
mod rank;

#[cfg(test)]
mod tests;

pub(crate) use graph::{EdgeObj, Graph};
pub(crate) use jsmap::{Id, JsMap};
pub(crate) use layout::{layout, EdgeAttrs, EdgeResult, GraphAttrs, InputEdge, InputNode, Point};

/// `Math.max(a, b)`.
pub(crate) fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_positive() {
            a
        } else {
            b
        }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `Math.min(a, b)`.
pub(crate) fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

/// lodash `_.max` over numbers: skips `undefined` and `NaN`.
pub(crate) fn lmax(it: impl IntoIterator<Item = Option<f64>>) -> Option<f64> {
    let mut best: Option<f64> = None;
    for v in it.into_iter().flatten() {
        match best {
            None if !v.is_nan() => best = Some(v),
            Some(b) if v > b => best = Some(v),
            _ => {}
        }
    }
    best
}

/// lodash `_.min` over numbers: skips `undefined` and `NaN`.
pub(crate) fn lmin(it: impl IntoIterator<Item = Option<f64>>) -> Option<f64> {
    let mut best: Option<f64> = None;
    for v in it.into_iter().flatten() {
        match best {
            None if !v.is_nan() => best = Some(v),
            Some(b) if v < b => best = Some(v),
            _ => {}
        }
    }
    best
}

/// lodash `_.minBy`: the first item with the smallest defined key.
pub(crate) fn lmin_by<T>(items: Vec<T>, mut key: impl FnMut(&T) -> Option<f64>) -> Option<T> {
    let mut best: Option<(f64, T)> = None;
    for item in items {
        let Some(k) = key(&item) else { continue };
        match &best {
            None if !k.is_nan() => best = Some((k, item)),
            Some((b, _)) if k < *b => best = Some((k, item)),
            _ => {}
        }
    }
    best.map(|(_, t)| t)
}

/// lodash `_.sortBy` with one numeric key (stable; `NaN` last).
pub(crate) fn sort_by_num<T>(items: &mut [T], key: impl Fn(&T) -> f64) {
    items.sort_by(|a, b| {
        let (x, y) = (key(a), key(b));
        match (x.is_nan(), y.is_nan()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => x.partial_cmp(&y).unwrap(),
        }
    });
}

/// V8's `Array.prototype.sort` with a comparator returning a number.
/// Short arrays get V8's exact TimSort steps (one run, binary insertion),
/// so that inconsistent comparators give the same order as in Chromium.
pub(crate) fn v8_sort<T: Clone>(a: &mut [T], cmp: impl Fn(&T, &T) -> f64) {
    let n = a.len();
    if n < 2 {
        return;
    }
    if n >= 64 {
        a.sort_by(|x, y| {
            let c = cmp(x, y);
            if c < 0.0 {
                std::cmp::Ordering::Less
            } else if c > 0.0 {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        return;
    }
    // CountAndMakeRun.
    let mut run = 2;
    let desc = cmp(&a[1], &a[0]) < 0.0;
    let mut prev = 1;
    for idx in 2..n {
        let order = cmp(&a[idx], &a[prev]);
        if (desc && order >= 0.0) || (!desc && order < 0.0) {
            break;
        }
        prev = idx;
        run += 1;
    }
    if desc {
        a[..run].reverse();
    }
    // BinaryInsertionSort.
    for start in run..n {
        let pivot = a[start].clone();
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if cmp(&pivot, &a[mid]) < 0.0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        for p in (left + 1..=start).rev() {
            a[p] = a[p - 1].clone();
        }
        a[left] = pivot;
    }
}
