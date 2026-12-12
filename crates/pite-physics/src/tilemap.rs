// SPDX-License-Identifier: MIT OR Apache-2.0
//! Coalesces contiguous solid tilemap cells into minimal non-overlapping rectangles.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedTileRect {
    pub col: i32,
    pub row: i32,
    pub width: u32,
    pub height: u32,
}

pub fn merge_tile_cells(cells: &[(i32, i32)]) -> Vec<MergedTileRect> {
    if cells.is_empty() {
        return Vec::new();
    }

    let mut unvisited: HashSet<(i32, i32)> = cells.iter().copied().collect();
    let mut sorted_cells: Vec<(i32, i32)> = cells.to_vec();
    sorted_cells.sort_by_key(|&(col, row)| (row, col));
    sorted_cells.dedup();

    let mut rects = Vec::new();
    for &(col, row) in &sorted_cells {
        if unvisited.contains(&(col, row)) {
            rects.push(consume_greedy_rect(&mut unvisited, col, row));
        }
    }
    rects
}

fn consume_greedy_rect(unvisited: &mut HashSet<(i32, i32)>, col: i32, row: i32) -> MergedTileRect {
    let width = expand_width(unvisited, col, row);
    let height = expand_height(unvisited, col, row, width);
    for dy in 0..height {
        for dx in 0..width {
            unvisited.remove(&(col + dx, row + dy));
        }
    }
    MergedTileRect {
        col,
        row,
        width: width as u32,
        height: height as u32,
    }
}

fn expand_width(unvisited: &HashSet<(i32, i32)>, col: i32, row: i32) -> i32 {
    let mut width = 1;
    while unvisited.contains(&(col + width, row)) {
        width += 1;
    }
    width
}

fn expand_height(unvisited: &HashSet<(i32, i32)>, col: i32, row: i32, width: i32) -> i32 {
    let mut height = 1;
    while (0..width).all(|dx| unvisited.contains(&(col + dx, row + height))) {
        height += 1;
    }
    height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_single() {
        assert_eq!(merge_tile_cells(&[]), vec![]);

        let single = merge_tile_cells(&[(5, 10)]);
        assert_eq!(
            single,
            vec![MergedTileRect {
                col: 5,
                row: 10,
                width: 1,
                height: 1
            }]
        );
    }

    #[test]
    fn test_contiguous_rectangle() {
        let cells = vec![(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)];
        let merged = merge_tile_cells(&cells);
        assert_eq!(
            merged,
            vec![MergedTileRect {
                col: 0,
                row: 0,
                width: 3,
                height: 2
            }]
        );
    }

    #[test]
    fn test_l_shape() {
        let cells = vec![(0, 0), (1, 0), (2, 0), (0, 1)];
        let merged = merge_tile_cells(&cells);
        assert_eq!(
            merged,
            vec![
                MergedTileRect {
                    col: 0,
                    row: 0,
                    width: 3,
                    height: 1
                },
                MergedTileRect {
                    col: 0,
                    row: 1,
                    width: 1,
                    height: 1
                },
            ]
        );
    }

    #[test]
    fn test_negative_coordinates() {
        let cells = vec![(-2, -3), (-1, -3), (-2, -2), (-1, -2)];
        let merged = merge_tile_cells(&cells);
        assert_eq!(
            merged,
            vec![MergedTileRect {
                col: -2,
                row: -3,
                width: 2,
                height: 2
            }]
        );
    }
}
