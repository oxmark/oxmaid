//! The open list of the grid searches: `packages/core/src/ascii/heap.ts`.

/// `HeapTies`: which of two items of equal key comes out first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeapTies {
    /// The one pushed first.
    Pushed,
    /// The smaller item.
    Item,
    /// Either, as the heap's layout leaves them.
    None,
}

/// A binary min-heap of items by key.
#[derive(Debug)]
pub(crate) struct Heap {
    entries: Vec<(f64, u64, usize)>,
    count: u64,
    ties: HeapTies,
}

impl Heap {
    pub(crate) fn new(ties: HeapTies) -> Heap {
        Heap {
            entries: Vec::new(),
            count: 0,
            ties,
        }
    }

    pub(crate) fn push(&mut self, key: f64, item: usize) {
        let second = match self.ties {
            HeapTies::Pushed => {
                self.count += 1;
                self.count
            }
            HeapTies::Item => item as u64,
            HeapTies::None => 0,
        };
        self.entries.push((key, second, item));
        let mut i = self.entries.len() - 1;
        while i > 0 {
            let p = (i - 1) >> 1;
            if !self.less(i, p) {
                break;
            }
            self.entries.swap(i, p);
            i = p;
        }
    }

    /// Takes the item of the least key out.
    pub(crate) fn pop(&mut self) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        let (_, _, top) = self.entries.swap_remove(0);
        let n = self.entries.len();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut m = i;
            if l < n && self.less(l, m) {
                m = l;
            }
            if r < n && self.less(r, m) {
                m = r;
            }
            if m == i {
                break;
            }
            self.entries.swap(i, m);
            i = m;
        }
        Some(top)
    }

    fn less(&self, a: usize, b: usize) -> bool {
        let (ka, oa, _) = self.entries[a];
        let (kb, ob, _) = self.entries[b];
        ka < kb || (ka == kb && oa < ob)
    }
}
