//! Tile grid math from `TileLayoutHelper.cs`.

/// Tile margin (left + right) added to the button width.
pub const TILE_MARGIN_TOTAL: f64 = 16.0;

/// Arrow-key direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Right,
    Left,
    Down,
    Up,
}

/// Number of grid columns (at least 1, at most `item_count`).
/// Unusable widths fall back to one row (`item_count` columns).
pub fn calculate_columns(available_width: f64, tile_width: f64, item_count: usize) -> usize {
    if item_count == 0 {
        return 1;
    }
    // Written as a positive test so NaN falls through to the fallback.
    if !(available_width.is_finite() && available_width > 0.0 && tile_width > 0.0) {
        return item_count;
    }
    ((available_width / tile_width) as usize).clamp(1, item_count)
}

/// Index after an arrow-key move, wrapping at the edges. `None` when there are no items.
pub fn move_index(
    current: usize,
    item_count: usize,
    columns: usize,
    direction: Direction,
) -> Option<usize> {
    if item_count == 0 {
        return None;
    }
    let columns = columns.max(1);
    let current = current.min(item_count - 1);
    let (mut row, mut col) = (current / columns, current % columns);
    let row_count = item_count.div_ceil(columns);

    match direction {
        Direction::Right => {
            col += 1;
            if col >= columns || row * columns + col >= item_count {
                col = 0;
                row = (row + 1) % row_count;
            }
        }
        Direction::Left => {
            if col == 0 {
                row = if row == 0 { row_count - 1 } else { row - 1 };
                col = columns.min(item_count - row * columns) - 1;
            } else {
                col -= 1;
            }
        }
        Direction::Down => {
            row += 1;
            if row >= row_count || row * columns + col >= item_count {
                row = 0;
            }
        }
        Direction::Up => {
            if row == 0 {
                row = row_count - 1;
                if row * columns + col >= item_count {
                    row -= 1; // last row is shorter than this column
                }
            } else {
                row -= 1;
            }
        }
    }
    Some((row * columns + col).min(item_count - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;

    #[test]
    fn columns() {
        assert_eq!(calculate_columns(500.0, 120.0, 10), 4);
        assert_eq!(calculate_columns(1000.0, 120.0, 3), 3);
        assert_eq!(calculate_columns(120.0, 120.0, 10), 1);
        assert_eq!(calculate_columns(50.0, 120.0, 10), 1);
        assert_eq!(calculate_columns(500.0, 120.0, 0), 1);
        assert_eq!(calculate_columns(1000.0, 200.0 + TILE_MARGIN_TOTAL, 10), 4);
    }

    #[test]
    fn columns_with_bad_width_fall_back_to_item_count() {
        for w in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(calculate_columns(w, 120.0, 5), 5);
        }
        assert_eq!(calculate_columns(500.0, 0.0, 5), 5);
    }

    #[test]
    fn moves() {
        assert_eq!(move_index(0, 6, 3, Right), Some(1));
        assert_eq!(move_index(2, 6, 3, Right), Some(3));
        assert_eq!(move_index(5, 6, 3, Right), Some(0));
        assert_eq!(move_index(3, 6, 3, Left), Some(2));
        assert_eq!(move_index(0, 6, 3, Left), Some(5));
        assert_eq!(move_index(0, 6, 3, Down), Some(3));
        assert_eq!(move_index(3, 6, 3, Down), Some(0));
        assert_eq!(move_index(0, 6, 3, Up), Some(3));
        assert_eq!(move_index(0, 0, 3, Right), None);
    }

    #[test]
    fn incomplete_last_row() {
        // 3 columns, 5 items: last row has two.
        assert_eq!(move_index(4, 5, 3, Right), Some(0));
        assert_eq!(move_index(2, 5, 3, Down), Some(2));
        assert_eq!(move_index(2, 5, 3, Up), Some(2));
        assert_eq!(move_index(0, 5, 3, Left), Some(4));
        assert_eq!(move_index(1, 5, 3, Down), Some(4));
    }

    #[test]
    fn single_row_and_out_of_range() {
        assert_eq!(move_index(1, 3, 3, Up), Some(1));
        assert_eq!(move_index(1, 3, 3, Down), Some(1));
        assert_eq!(move_index(99, 3, 0, Right), Some(0));
    }
}
