//! The cells of a layer as text: `"x,z,tile;x,z,tile"` (integers, a tile is an index into the
//! palette). Order does not matter, a cell may be there once (the last one wins).

use std::collections::BTreeMap;

/// One tile in one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cell {
    /// Column.
    pub x: i32,
    /// Row.
    pub z: i32,
    /// The index of the tile in the palette.
    pub tile: u16,
}

/// Reads the text; a malformed piece is skipped. A cell written twice keeps its last tile.
pub fn parse_cells(text: &str) -> Vec<Cell> {
    let mut by_pos: BTreeMap<(i32, i32), u16> = BTreeMap::new();
    for part in text.split(';') {
        let mut it = part.trim().split(',');
        if let (Some(x), Some(z), Some(t), None) = (it.next(), it.next(), it.next(), it.next())
            && let (Ok(x), Ok(z), Ok(t)) = (
                x.trim().parse::<i32>(),
                z.trim().parse::<i32>(),
                t.trim().parse::<u16>(),
            )
        {
            by_pos.insert((x, z), t);
        }
    }
    let mut cells: Vec<Cell> = by_pos
        .into_iter()
        .map(|((x, z), tile)| Cell { x, z, tile })
        .collect();
    cells.sort_by_key(|c| (c.z, c.x));
    cells
}

/// The text of some cells: sorted by row then column, so the same map is the same text.
pub fn write_cells(cells: &[Cell]) -> String {
    let mut sorted: Vec<&Cell> = cells.iter().collect();
    sorted.sort_by_key(|c| (c.z, c.x));
    sorted
        .iter()
        .map(|c| format!("{},{},{}", c.x, c.z, c.tile))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_round_trip_sorted_and_the_last_write_wins() {
        let cells = parse_cells("2,0,1; 0,1,2;0,0,3;2,0,4;junk;1,1");
        assert_eq!(
            cells,
            vec![
                Cell {
                    x: 0,
                    z: 0,
                    tile: 3
                },
                Cell {
                    x: 2,
                    z: 0,
                    tile: 4
                },
                Cell {
                    x: 0,
                    z: 1,
                    tile: 2
                },
            ]
        );
        assert_eq!(write_cells(&cells), "0,0,3;2,0,4;0,1,2");
        assert_eq!(parse_cells(&write_cells(&cells)), cells);
        assert!(parse_cells("").is_empty());
        assert_eq!(
            parse_cells("-3,-4,0")[0],
            Cell {
                x: -3,
                z: -4,
                tile: 0
            }
        );
    }
}
