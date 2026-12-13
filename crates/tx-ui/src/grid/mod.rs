mod cells;
mod driven;
mod geometry;
mod print;

#[cfg(test)]
mod tests;

pub use cells::Grid;
pub(crate) use cells::grid;
pub(crate) use driven::{picked, request};
pub(crate) use geometry::{lines, size};
pub use print::printed;

use crate::Drawing;

pub(crate) fn drawn(grid: &Grid, available: u32) -> Drawing {
    Drawing {
        rows: lines(grid, available),
    }
}
