//! V8's `Array.prototype.sort` for arrays of 64 elements or more (`third_party/v8/builtins/
//! array-sort.tq`, a TimSort after CPython's `listsort`): natural runs grown to `minrun` by
//! binary insertion, merged with galloping. Ported step for step, so that a comparator that is
//! not a total order (a hostile graph's NaN, an intransitive tie-break) gives V8's order, and
//! never a panic: every index stays in bounds whatever the comparator answers.
//!
//! It sorts a permutation of indices, then applies it, so `T` needs no `Clone`.

use std::cmp::Ordering;

const MIN_GALLOP_WINS: usize = 7;

struct State<'c, F> {
    cmp: &'c mut F,
    min_gallop: usize,
    /// Pending runs: (base, length).
    runs: Vec<(usize, usize)>,
}

/// `ComputeMinRunLength`.
fn min_run_length(mut n: usize) -> usize {
    let mut r = 0;
    while n >= 64 {
        r |= n & 1;
        n >>= 1;
    }
    n + r
}

/// Sorts `v` as V8 does with comparator `cmp` (`Less` for a negative answer, `Equal` for zero
/// or NaN).
pub(crate) fn timsort<T>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let mut perm: Vec<usize> = (0..n).collect();
    {
        let mut by_index = |a: &usize, b: &usize| cmp(&v[*a], &v[*b]);
        sort_indices(&mut perm, &mut by_index);
    }
    apply_permutation(v, &mut perm);
}

/// Moves `v[perm[i]]` to `v[i]` for every `i`, by swaps along each cycle.
fn apply_permutation<T>(v: &mut [T], perm: &mut [usize]) {
    for start in 0..perm.len() {
        if perm[start] == start {
            continue;
        }
        let mut at = start;
        loop {
            let from = perm[at];
            perm[at] = at;
            if from == start {
                break;
            }
            v.swap(at, from);
            at = from;
        }
    }
}

fn sort_indices<F: FnMut(&usize, &usize) -> Ordering>(a: &mut [usize], cmp: &mut F) {
    let n = a.len();
    let mut s = State {
        cmp,
        min_gallop: MIN_GALLOP_WINS,
        runs: Vec::new(),
    };
    let min_run = min_run_length(n);
    let mut low = 0;
    let mut remaining = n;
    while remaining != 0 {
        let mut current = count_and_make_run(a, &mut s, low, low + remaining);
        if current < min_run {
            let forced = min_run.min(remaining);
            binary_insertion_sort(a, &mut s, low, low + current, low + forced);
            current = forced;
        }
        s.runs.push((low, current));
        merge_collapse(a, &mut s);
        low += current;
        remaining -= current;
    }
    merge_force_collapse(a, &mut s);
}

fn less<F: FnMut(&usize, &usize) -> Ordering>(s: &mut State<'_, F>, x: usize, y: usize) -> bool {
    (s.cmp)(&x, &y) == Ordering::Less
}

/// `CountAndMakeRun`: the length of the run at `low_arg`, reversed in place if descending.
fn count_and_make_run<F: FnMut(&usize, &usize) -> Ordering>(
    a: &mut [usize],
    s: &mut State<'_, F>,
    low_arg: usize,
    high: usize,
) -> usize {
    let low = low_arg + 1;
    if low == high {
        return 1;
    }
    let mut run = 2;
    let descending = less(s, a[low], a[low - 1]);
    let mut previous = a[low];
    for idx in low + 1..high {
        let current = a[idx];
        let is_less = less(s, current, previous);
        if descending {
            if !is_less {
                break;
            }
        } else if is_less {
            break;
        }
        previous = current;
        run += 1;
    }
    if descending {
        a[low_arg..low_arg + run].reverse();
    }
    run
}

/// `BinaryInsertionSort`: `a[low..start]` is sorted; inserts `a[start..high]`.
fn binary_insertion_sort<F: FnMut(&usize, &usize) -> Ordering>(
    a: &mut [usize],
    s: &mut State<'_, F>,
    low: usize,
    start_arg: usize,
    high: usize,
) {
    let mut start = if low == start_arg {
        start_arg + 1
    } else {
        start_arg
    };
    while start < high {
        let pivot = a[start];
        let (mut left, mut right) = (low, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if less(s, pivot, a[mid]) {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        a.copy_within(left..start, left + 1);
        a[left] = pivot;
        start += 1;
    }
}

/// `RunInvariantEstablished`.
fn invariant(runs: &[(usize, usize)], n: usize) -> bool {
    if n < 2 {
        return true;
    }
    runs[n - 2].1 > runs[n - 1].1 + runs[n].1
}

/// `MergeCollapse`.
fn merge_collapse<F: FnMut(&usize, &usize) -> Ordering>(a: &mut [usize], s: &mut State<'_, F>) {
    while s.runs.len() > 1 {
        let mut n = s.runs.len() - 2;
        if !invariant(&s.runs, n + 1) || !invariant(&s.runs, n) {
            if n > 0 && s.runs[n - 1].1 < s.runs[n + 1].1 {
                n -= 1;
            }
            merge_at(a, s, n);
        } else if s.runs[n].1 <= s.runs[n + 1].1 {
            merge_at(a, s, n);
        } else {
            break;
        }
    }
}

/// `MergeForceCollapse`.
fn merge_force_collapse<F: FnMut(&usize, &usize) -> Ordering>(
    a: &mut [usize],
    s: &mut State<'_, F>,
) {
    while s.runs.len() > 1 {
        let mut n = s.runs.len() - 2;
        if n > 0 && s.runs[n - 1].1 < s.runs[n + 1].1 {
            n -= 1;
        }
        merge_at(a, s, n);
    }
}

/// `MergeAt`: merges runs `i` and `i + 1`.
fn merge_at<F: FnMut(&usize, &usize) -> Ordering>(a: &mut [usize], s: &mut State<'_, F>, i: usize) {
    let (mut base_a, mut length_a) = s.runs[i];
    let (base_b, mut length_b) = s.runs[i + 1];
    s.runs[i].1 = length_a + length_b;
    s.runs.remove(i + 1);
    let key_right = a[base_b];
    let k = gallop_right(s, a, key_right, base_a, length_a, 0);
    base_a += k;
    length_a -= k;
    if length_a == 0 {
        return;
    }
    let key_left = a[base_a + length_a - 1];
    length_b = gallop_left(s, a, key_left, base_b, length_b, length_b - 1);
    if length_b == 0 {
        return;
    }
    if length_a <= length_b {
        merge_low(a, s, base_a, length_a, base_b, length_b);
    } else {
        merge_high(a, s, base_a, length_a, base_b, length_b);
    }
}

/// `GallopLeft`: where `key` goes in the sorted `arr[base..base + length]`, leftmost among
/// equals, starting the search at `hint`.
fn gallop_left<F: FnMut(&usize, &usize) -> Ordering>(
    s: &mut State<'_, F>,
    arr: &[usize],
    key: usize,
    base: usize,
    length: usize,
    hint: usize,
) -> usize {
    let mut last_ofs: usize = 0;
    let mut offset: usize = 1;
    if less(s, arr[base + hint], key) {
        let max_ofs = length - hint;
        while offset < max_ofs {
            if !less(s, arr[base + hint + offset], key) {
                break;
            }
            last_ofs = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max_ofs);
        last_ofs += hint;
        offset += hint;
    } else {
        let max_ofs = hint + 1;
        while offset < max_ofs {
            if less(s, arr[base + hint - offset], key) {
                break;
            }
            last_ofs = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max_ofs);
        let tmp = last_ofs;
        // `lastOfs = hint - offset` may be −1 in V8; it is incremented right away.
        last_ofs = (hint + 1) - offset;
        offset = hint - tmp;
        let mut lo = last_ofs;
        while lo < offset {
            let m = lo + ((offset - lo) >> 1);
            if less(s, arr[base + m], key) {
                lo = m + 1;
            } else {
                offset = m;
            }
        }
        return offset;
    }
    let mut lo = last_ofs + 1;
    while lo < offset {
        let m = lo + ((offset - lo) >> 1);
        if less(s, arr[base + m], key) {
            lo = m + 1;
        } else {
            offset = m;
        }
    }
    offset
}

/// `GallopRight`: where `key` goes in the sorted `arr[base..base + length]`, rightmost among
/// equals, starting the search at `hint`.
fn gallop_right<F: FnMut(&usize, &usize) -> Ordering>(
    s: &mut State<'_, F>,
    arr: &[usize],
    key: usize,
    base: usize,
    length: usize,
    hint: usize,
) -> usize {
    let mut last_ofs: usize = 0;
    let mut offset: usize = 1;
    if less(s, key, arr[base + hint]) {
        let max_ofs = hint + 1;
        while offset < max_ofs {
            if !less(s, key, arr[base + hint - offset]) {
                break;
            }
            last_ofs = offset;
            offset = (offset << 1) + 1;
        }
        offset = offset.min(max_ofs);
        let tmp = last_ofs;
        last_ofs = (hint + 1) - offset;
        offset = hint - tmp;
        let mut lo = last_ofs;
        while lo < offset {
            let m = lo + ((offset - lo) >> 1);
            if less(s, key, arr[base + m]) {
                offset = m;
            } else {
                lo = m + 1;
            }
        }
        return offset;
    }
    let max_ofs = length - hint;
    while offset < max_ofs {
        if less(s, key, arr[base + hint + offset]) {
            break;
        }
        last_ofs = offset;
        offset = (offset << 1) + 1;
    }
    offset = offset.min(max_ofs);
    last_ofs += hint;
    offset += hint;
    let mut lo = last_ofs + 1;
    while lo < offset {
        let m = lo + ((offset - lo) >> 1);
        if less(s, key, arr[base + m]) {
            offset = m;
        } else {
            lo = m + 1;
        }
    }
    offset
}

/// `MergeLow`: merges `a[base_a..]` (`length_a`, the shorter) and `a[base_b..]` in place,
/// with run A copied out.
fn merge_low<F: FnMut(&usize, &usize) -> Ordering>(
    a: &mut [usize],
    s: &mut State<'_, F>,
    base_a: usize,
    mut length_a: usize,
    base_b: usize,
    mut length_b: usize,
) {
    let temp: Vec<usize> = a[base_a..base_a + length_a].to_vec();
    let mut dest = base_a;
    let mut cursor_temp = 0;
    let mut cursor_b = base_b;
    a[dest] = a[cursor_b];
    dest += 1;
    cursor_b += 1;
    // `true` ends in `Succeed`, `false` in `CopyB`.
    let succeed = 'merge: {
        length_b -= 1;
        if length_b == 0 {
            break 'merge true;
        }
        if length_a == 1 {
            break 'merge false;
        }
        let mut min_gallop = s.min_gallop;
        loop {
            let mut wins_a = 0;
            let mut wins_b = 0;
            loop {
                if less(s, a[cursor_b], temp[cursor_temp]) {
                    a[dest] = a[cursor_b];
                    dest += 1;
                    cursor_b += 1;
                    wins_b += 1;
                    length_b -= 1;
                    wins_a = 0;
                    if length_b == 0 {
                        break 'merge true;
                    }
                    if wins_b >= min_gallop {
                        break;
                    }
                } else {
                    a[dest] = temp[cursor_temp];
                    dest += 1;
                    cursor_temp += 1;
                    wins_a += 1;
                    length_a -= 1;
                    wins_b = 0;
                    if length_a == 1 {
                        break 'merge false;
                    }
                    if wins_a >= min_gallop {
                        break;
                    }
                }
            }
            min_gallop += 1;
            let mut first = true;
            while wins_a >= MIN_GALLOP_WINS || wins_b >= MIN_GALLOP_WINS || first {
                first = false;
                min_gallop = min_gallop.saturating_sub(1).max(1);
                s.min_gallop = min_gallop;
                wins_a = gallop_right(s, &temp, a[cursor_b], cursor_temp, length_a, 0);
                if wins_a > 0 {
                    a[dest..dest + wins_a]
                        .copy_from_slice(&temp[cursor_temp..cursor_temp + wins_a]);
                    dest += wins_a;
                    cursor_temp += wins_a;
                    length_a -= wins_a;
                    if length_a == 1 {
                        break 'merge false;
                    }
                    // Impossible for a consistent comparator, but it may not be.
                    if length_a == 0 {
                        break 'merge true;
                    }
                }
                a[dest] = a[cursor_b];
                dest += 1;
                cursor_b += 1;
                length_b -= 1;
                if length_b == 0 {
                    break 'merge true;
                }
                wins_b = gallop_left(s, a, temp[cursor_temp], cursor_b, length_b, 0);
                if wins_b > 0 {
                    a.copy_within(cursor_b..cursor_b + wins_b, dest);
                    dest += wins_b;
                    cursor_b += wins_b;
                    length_b -= wins_b;
                    if length_b == 0 {
                        break 'merge true;
                    }
                }
                a[dest] = temp[cursor_temp];
                dest += 1;
                cursor_temp += 1;
                length_a -= 1;
                if length_a == 1 {
                    break 'merge false;
                }
            }
            min_gallop += 1;
            s.min_gallop = min_gallop;
        }
    };
    if succeed {
        if length_a > 0 {
            a[dest..dest + length_a].copy_from_slice(&temp[cursor_temp..cursor_temp + length_a]);
        }
    } else {
        // The last element of run A belongs at the end of the merge.
        a.copy_within(cursor_b..cursor_b + length_b, dest);
        a[dest + length_b] = temp[cursor_temp];
    }
}

/// `MergeHigh`: merges `a[base_a..]` and `a[base_b..]` (`length_b`, the shorter) in place,
/// with run B copied out, from the end.
fn merge_high<F: FnMut(&usize, &usize) -> Ordering>(
    a: &mut [usize],
    s: &mut State<'_, F>,
    base_a: usize,
    mut length_a: usize,
    base_b: usize,
    mut length_b: usize,
) {
    let temp: Vec<usize> = a[base_b..base_b + length_b].to_vec();
    // Cursors one past the element they point at, so that none goes below zero.
    let mut dest = base_b + length_b;
    let mut cursor_temp = length_b;
    let mut cursor_a = base_a + length_a;
    a[dest - 1] = a[cursor_a - 1];
    dest -= 1;
    cursor_a -= 1;
    // `true` ends in `Succeed`, `false` in `CopyA`.
    let succeed = 'merge: {
        length_a -= 1;
        if length_a == 0 {
            break 'merge true;
        }
        if length_b == 1 {
            break 'merge false;
        }
        let mut min_gallop = s.min_gallop;
        loop {
            let mut wins_a = 0;
            let mut wins_b = 0;
            loop {
                if less(s, temp[cursor_temp - 1], a[cursor_a - 1]) {
                    a[dest - 1] = a[cursor_a - 1];
                    dest -= 1;
                    cursor_a -= 1;
                    wins_a += 1;
                    length_a -= 1;
                    wins_b = 0;
                    if length_a == 0 {
                        break 'merge true;
                    }
                    if wins_a >= min_gallop {
                        break;
                    }
                } else {
                    a[dest - 1] = temp[cursor_temp - 1];
                    dest -= 1;
                    cursor_temp -= 1;
                    wins_b += 1;
                    length_b -= 1;
                    wins_a = 0;
                    if length_b == 1 {
                        break 'merge false;
                    }
                    if wins_b >= min_gallop {
                        break;
                    }
                }
            }
            min_gallop += 1;
            let mut first = true;
            while wins_a >= MIN_GALLOP_WINS || wins_b >= MIN_GALLOP_WINS || first {
                first = false;
                min_gallop = min_gallop.saturating_sub(1).max(1);
                s.min_gallop = min_gallop;
                let k = gallop_right(s, a, temp[cursor_temp - 1], base_a, length_a, length_a - 1);
                wins_a = length_a - k;
                if wins_a > 0 {
                    dest -= wins_a;
                    cursor_a -= wins_a;
                    a.copy_within(cursor_a..cursor_a + wins_a, dest);
                    length_a -= wins_a;
                    if length_a == 0 {
                        break 'merge true;
                    }
                }
                a[dest - 1] = temp[cursor_temp - 1];
                dest -= 1;
                cursor_temp -= 1;
                length_b -= 1;
                if length_b == 1 {
                    break 'merge false;
                }
                let k = gallop_left(s, &temp, a[cursor_a - 1], 0, length_b, length_b - 1);
                wins_b = length_b - k;
                if wins_b > 0 {
                    dest -= wins_b;
                    cursor_temp -= wins_b;
                    a[dest..dest + wins_b]
                        .copy_from_slice(&temp[cursor_temp..cursor_temp + wins_b]);
                    length_b -= wins_b;
                    if length_b == 1 {
                        break 'merge false;
                    }
                    // Impossible for a consistent comparator, but it may not be.
                    if length_b == 0 {
                        break 'merge true;
                    }
                }
                a[dest - 1] = a[cursor_a - 1];
                dest -= 1;
                cursor_a -= 1;
                length_a -= 1;
                if length_a == 0 {
                    break 'merge true;
                }
            }
            min_gallop += 1;
            s.min_gallop = min_gallop;
        }
    };
    if succeed {
        if length_b > 0 {
            a[dest - length_b..dest].copy_from_slice(&temp[..length_b]);
        }
    } else {
        // The first element of run B belongs at the front of the merge.
        dest -= length_a;
        cursor_a -= length_a;
        a.copy_within(cursor_a..cursor_a + length_a, dest);
        a[dest - 1] = temp[cursor_temp - 1];
    }
}

#[cfg(test)]
mod tests {
    use super::timsort;
    use std::cmp::Ordering;

    fn rng(seed: u64) -> impl FnMut() -> u64 {
        let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        }
    }

    /// Sorted, stable for a total order; a permutation and no panic for any comparator.
    #[test]
    fn sorts_and_never_panics() {
        for seed in 0..300u64 {
            let mut next = rng(seed);
            let n = 64 + (next() % 3000) as usize;
            let keys: Vec<(u64, usize)> = (0..n).map(|i| (next() % (1 + seed * 7), i)).collect();
            let mut v = keys.clone();
            timsort(&mut v, &mut |a, b| a.0.cmp(&b.0));
            let mut want = keys.clone();
            want.sort_by_key(|p| p.0);
            assert_eq!(v, want, "seed {seed}");
            let mut w = keys.clone();
            let mut coin = rng(seed + 1000);
            timsort(&mut w, &mut |_, _| match coin() % 3 {
                0 => Ordering::Less,
                1 => Ordering::Equal,
                _ => Ordering::Greater,
            });
            w.sort_by_key(|p| p.1);
            assert_eq!(w, keys);
        }
    }
}
