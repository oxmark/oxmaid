//! `org.eclipse.elk.alg.layered.intermediate.preserveorder`.

pub(crate) mod cm_group_model_order_calculator;
pub(crate) mod model_order_node_comparator;
pub(crate) mod model_order_port_comparator;

/// `Collections.sort(list, comparator)` for comparators whose result can
/// depend on the comparison order: GWT's merge sort ([`gwt_sort`]), or in
/// tests with `ELK_JDKSORT` set, the JDK's ([`jdk_sort`]) to match the Java
/// step oracle.
pub(crate) fn collections_sort<T: Copy, F: FnMut(T, T) -> i32>(list: &mut [T], cmp: F) {
    #[cfg(test)]
    if list.len() < 32 && std::env::var_os("ELK_JDKSORT").is_some() {
        return jdk_sort(list, cmp);
    }
    gwt_sort(list, cmp)
}

/// `Collections.sort(list, comparator)` as elkjs runs it: GWT's
/// `Arrays.mergeSort` (insertion sort below 7 elements, top-down merge sort
/// otherwise). Stateful or inconsistent comparators see exactly the
/// comparisons GWT makes.
pub(crate) fn gwt_sort<T: Copy, F: FnMut(T, T) -> i32>(list: &mut [T], mut cmp: F) {
    let mut temp = list.to_vec();
    let n = list.len();
    merge_sort(&mut temp, list, 0, n, 0, &mut cmp);
}

fn merge_sort<T: Copy, F: FnMut(T, T) -> i32>(
    temp: &mut [T],
    array: &mut [T],
    low: usize,
    high: usize,
    ofs: isize,
    cmp: &mut F,
) {
    let length = high - low;
    if length < 7 {
        insertion_sort(array, low, high, cmp);
        return;
    }
    let temp_low = (low as isize + ofs) as usize;
    let temp_high = (high as isize + ofs) as usize;
    let temp_mid = temp_low + ((temp_high - temp_low) >> 1);
    merge_sort(array, temp, temp_low, temp_mid, -ofs, cmp);
    merge_sort(array, temp, temp_mid, temp_high, -ofs, cmp);
    if cmp(temp[temp_mid - 1], temp[temp_mid]) <= 0 {
        let (mut l, mut tl) = (low, temp_low);
        while l < high {
            array[l] = temp[tl];
            l += 1;
            tl += 1;
        }
        return;
    }
    merge(temp, temp_low, temp_mid, temp_high, array, low, high, cmp);
}

fn insertion_sort<T: Copy, F: FnMut(T, T) -> i32>(
    array: &mut [T],
    low: usize,
    high: usize,
    cmp: &mut F,
) {
    for i in low + 1..high {
        let mut j = i;
        while j > low && cmp(array[j - 1], array[j]) > 0 {
            array.swap(j, j - 1);
            j -= 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn merge<T: Copy, F: FnMut(T, T) -> i32>(
    src: &[T],
    mut src_low: usize,
    src_mid: usize,
    src_high: usize,
    dest: &mut [T],
    mut dest_low: usize,
    dest_high: usize,
    cmp: &mut F,
) {
    let mut top = src_mid;
    while dest_low < dest_high {
        if top >= src_high || (src_low < src_mid && cmp(src[src_low], src[top]) <= 0) {
            dest[dest_low] = src[src_low];
            src_low += 1;
        } else {
            dest[dest_low] = src[top];
            top += 1;
        }
        dest_low += 1;
    }
}

/// `Collections.sort` as the JDK runs it for short lists (TimSort's binary
/// insertion sort below 32 elements); used to compare with the Java oracle.
#[cfg(test)]
pub(crate) fn jdk_sort<T: Copy, F: FnMut(T, T) -> i32>(a: &mut [T], mut c: F) {
    let hi = a.len();
    if hi < 2 {
        return;
    }
    assert!(hi < 32, "jdk_sort: only short lists");
    let mut run_hi = 1;
    if c(a[run_hi], a[0]) < 0 {
        run_hi += 1;
        while run_hi < hi && c(a[run_hi], a[run_hi - 1]) < 0 {
            run_hi += 1;
        }
        a[..run_hi].reverse();
    } else {
        run_hi += 1;
        while run_hi < hi && c(a[run_hi], a[run_hi - 1]) >= 0 {
            run_hi += 1;
        }
    }
    let mut start = run_hi;
    if start == 0 {
        start += 1;
    }
    while start < hi {
        let pivot = a[start];
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = (left + right) >> 1;
            if c(pivot, a[mid]) < 0 {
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

#[cfg(test)]
mod tests {
    #[test]
    fn gwt_sort_is_a_stable_sort() {
        let mut v: Vec<(i32, usize)> = [5, 3, 9, 1, 3, 7, 2, 8, 1, 0, 4, 6, 5, 3, 2, 9, 1]
            .iter()
            .enumerate()
            .map(|(i, &x)| (x, i))
            .collect();
        let mut w = v.clone();
        super::gwt_sort(&mut v, |a, b| a.0 - b.0);
        w.sort_by_key(|x| x.0);
        assert_eq!(v, w);
    }
}
