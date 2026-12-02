//! `org.eclipse.elk.alg.rectpacking.util`: the rows, blocks and stacks the
//! rectangles are packed in, and drawing helpers.
//!
//! Java links rows, blocks, block rows and stacks by reference; here they
//! live in a [`Packing`] arena and refer to each other by index. Rectangles
//! are the child nodes of an [`ElkGraph`](crate::elk::graph::ElkGraph).

pub(crate) mod block;
pub(crate) mod block_row;
pub(crate) mod block_stack;
pub(crate) mod drawing_data;
pub(crate) mod drawing_data_descriptor;
pub(crate) mod drawing_util;
pub(crate) mod rect_row;

use block::Block;
use block_row::BlockRow;
use block_stack::BlockStack;
use rect_row::RectRow;

macro_rules! arena_id {
    ($id:ident, $t:ty, $field:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) struct $id(pub usize);
        impl std::ops::Index<$id> for Packing {
            type Output = $t;
            fn index(&self, i: $id) -> &$t {
                &self.$field[i.0]
            }
        }
        impl std::ops::IndexMut<$id> for Packing {
            fn index_mut(&mut self, i: $id) -> &mut $t {
                &mut self.$field[i.0]
            }
        }
    };
}
arena_id!(BlockId, Block, blocks);
arena_id!(BlockRowId, BlockRow, block_rows);
arena_id!(StackId, BlockStack, stacks);
arena_id!(RowId, RectRow, rows);

/// All rows, blocks, block rows and stacks of one packing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Packing {
    pub blocks: Vec<Block>,
    pub block_rows: Vec<BlockRow>,
    pub stacks: Vec<BlockStack>,
    pub rows: Vec<RectRow>,
}

/// `List.remove(Object)`: removes the first occurrence.
pub(crate) fn remove_item<T: PartialEq>(v: &mut Vec<T>, x: &T) -> bool {
    match v.iter().position(|y| y == x) {
        Some(i) => {
            v.remove(i);
            true
        }
        None => false,
    }
}

/// The value of `InternalProperties.ROWS`: the rows of a packing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rows {
    pub packing: Packing,
    pub rows: Vec<RowId>,
}
