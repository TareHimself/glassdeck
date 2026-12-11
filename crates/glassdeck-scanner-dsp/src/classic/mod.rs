//! The model-free key tracker, used when press refinement is not active (Keyglass
//! `fw_classic_row.c`, `fw_classic_neighbors.c`, `fw_classic_keys.c`). Per scan and row:
//! [`condition_row`], then [`Neighbors::correct`], then [`Keys::step`].

mod keys;
mod neighbors;
mod row;

pub use keys::{Keys, Reversal, Settings};
pub use neighbors::{Neighbors, Thresholds};
pub use row::condition_row;

/// The bottom row, whose busy-row thresholds differ.
const SPACE_ROW: usize = 5;
const ROWS: usize = 6;
