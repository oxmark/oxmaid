//! `BinaryIndexedTree`: a Fenwick tree counting how many entries lie below an index.

/// `BinaryIndexedTree`.
#[derive(Clone, Debug)]
pub(crate) struct BinaryIndexedTree {
    binary_sums: Vec<i32>,
    nums_per_index: Vec<i32>,
    size: i32,
    max_num: usize,
}

impl BinaryIndexedTree {
    /// Creates a tree for the indices `0..max_num`.
    pub fn new(max_num: usize) -> Self {
        BinaryIndexedTree {
            binary_sums: vec![0; max_num + 1],
            nums_per_index: vec![0; max_num],
            size: 0,
            max_num,
        }
    }

    /// Increments the entry at `index`.
    pub fn add(&mut self, index: i32) {
        self.size += 1;
        self.nums_per_index[index as usize] += 1;
        let mut i = index + 1;
        while (i as usize) < self.binary_sums.len() {
            self.binary_sums[i as usize] += 1;
            i += i & -i;
        }
    }

    /// The number of entries below `index`.
    pub fn rank(&self, index: i32) -> i32 {
        let mut i = index;
        let mut sum = 0;
        while i > 0 {
            sum += self.binary_sums[i as usize];
            i -= i & -i;
        }
        sum
    }

    pub fn size(&self) -> i32 {
        self.size
    }

    /// Removes all entries at `index`.
    pub fn remove_all(&mut self, index: i32) {
        let num_entries = self.nums_per_index[index as usize];
        if num_entries == 0 {
            return;
        }
        self.nums_per_index[index as usize] = 0;
        self.size -= num_entries;
        let mut i = index + 1;
        while (i as usize) < self.binary_sums.len() {
            self.binary_sums[i as usize] -= num_entries;
            i += i & -i;
        }
    }

    pub fn clear(&mut self) {
        self.binary_sums = vec![0; self.max_num + 1];
        self.nums_per_index = vec![0; self.max_num];
        self.size = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
}
