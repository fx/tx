use gpui::ScrollDelta;
use tx_ui::Spot;

const FALLBACK_ADVANCE: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub columns: u16,
    pub rows: u16,
}

impl Cell {
    #[must_use]
    pub fn new(advance: Option<f32>, font_size: f32, line_height: f32) -> Self {
        let width = advance
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(font_size * FALLBACK_ADVANCE);
        Self {
            width,
            height: line_height,
        }
    }

    #[must_use]
    pub fn grid(self, width: f32, height: f32) -> Grid {
        Grid {
            columns: fit(width, self.width),
            rows: fit(height, self.height),
        }
    }

    #[must_use]
    pub fn spot(self, x: f32, y: f32, grid: Grid) -> Option<Spot> {
        if !(x >= 0.0 && y >= 0.0) {
            return None;
        }
        let spot = Spot {
            column: fit(x, self.width),
            row: fit(y, self.height),
        };
        (spot.column < grid.columns && spot.row < grid.rows).then_some(spot)
    }

    #[must_use]
    pub fn turned(self, delta: ScrollDelta) -> f64 {
        match delta {
            ScrollDelta::Lines(lines) => -f64::from(lines.y),
            ScrollDelta::Pixels(pixels) => -f64::from(pixels.y) / f64::from(self.height),
        }
    }
}

fn fit(extent: f32, step: f32) -> u16 {
    if step.is_nan() || step <= 0.0 {
        return 0;
    }
    (1..=u16::MAX)
        .take_while(|count| f32::from(*count) * step <= extent)
        .last()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, point, px};
    use tx_ui::Spot;

    use super::{Cell, Grid};

    #[test]
    fn a_wheel_s_lines_are_rows_and_its_pixels_are_measured_in_cells_towards_the_end() {
        let cell = Cell::new(Some(8.0), 14.0, 20.0);
        for (delta, rows) in [
            (ScrollDelta::Lines(point(0.0, -3.0)), 3.0),
            (ScrollDelta::Lines(point(0.0, 0.5)), -0.5),
            (ScrollDelta::Pixels(point(px(0.0), px(-20.0))), 1.0),
            (ScrollDelta::Pixels(point(px(0.0), px(5.0))), -0.25),
            (ScrollDelta::Lines(point(4.0, 0.0)), 0.0),
            (ScrollDelta::Pixels(point(px(40.0), px(0.0))), 0.0),
        ] {
            assert_eq!(cell.turned(delta), rows, "{delta:?}");
        }
    }

    #[test]
    fn a_position_falls_in_the_cell_that_holds_it_or_in_none() {
        let cell = Cell::new(Some(8.0), 14.0, 20.0);
        let grid = Grid {
            columns: 10,
            rows: 4,
        };
        assert_eq!(cell.spot(0.0, 0.0, grid), Some(Spot { column: 0, row: 0 }));
        assert_eq!(
            cell.spot(15.9, 20.0, grid),
            Some(Spot { column: 1, row: 1 })
        );
        assert_eq!(
            cell.spot(79.9, 79.9, grid),
            Some(Spot { column: 9, row: 3 })
        );
        for (x, y) in [(80.0, 0.0), (0.0, 80.0), (-0.1, 0.0), (0.0, f32::NAN)] {
            assert_eq!(cell.spot(x, y, grid), None, "{x},{y}");
        }
    }

    #[test]
    fn cell_takes_the_font_advance() {
        assert_eq!(
            Cell::new(Some(8.5), 14.0, 20.0),
            Cell {
                width: 8.5,
                height: 20.0
            }
        );
    }

    #[test]
    fn cell_falls_back_when_the_advance_is_unknown() {
        assert_eq!(Cell::new(None, 10.0, 20.0).width, 6.0);
        assert_eq!(Cell::new(Some(0.0), 10.0, 20.0).width, 6.0);
        assert_eq!(Cell::new(Some(f32::NAN), 10.0, 20.0).width, 6.0);
        assert_eq!(Cell::new(Some(f32::INFINITY), 10.0, 20.0).width, 6.0);
    }

    #[test]
    fn grid_counts_whole_cells_only() {
        let cell = Cell::new(Some(8.0), 14.0, 20.0);
        assert_eq!(
            cell.grid(720.0, 420.0),
            Grid {
                columns: 90,
                rows: 21
            }
        );
        assert_eq!(
            cell.grid(727.9, 439.9),
            Grid {
                columns: 90,
                rows: 21
            }
        );
    }

    #[test]
    fn grid_is_empty_when_nothing_fits() {
        let cell = Cell::new(Some(8.0), 14.0, 20.0);
        assert_eq!(
            cell.grid(7.9, 19.9),
            Grid {
                columns: 0,
                rows: 0
            }
        );
        assert_eq!(
            cell.grid(-1.0, f32::NAN),
            Grid {
                columns: 0,
                rows: 0
            }
        );
    }

    #[test]
    fn grid_is_empty_for_a_degenerate_cell() {
        let cell = Cell {
            width: 0.0,
            height: f32::NAN,
        };
        assert_eq!(
            cell.grid(720.0, 420.0),
            Grid {
                columns: 0,
                rows: 0
            }
        );
    }

    #[test]
    fn grid_saturates_at_the_largest_count() {
        let cell = Cell {
            width: 1.0,
            height: 1.0,
        };
        assert_eq!(
            cell.grid(f32::INFINITY, 1.0e9),
            Grid {
                columns: u16::MAX,
                rows: u16::MAX
            }
        );
    }
}
