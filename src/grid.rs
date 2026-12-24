//! The part of CSS grid that Home Assistant sections need: auto placement in
//! row order with spans, and rows that grow with their content.

#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub columns: usize,
    pub rows: usize,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Returns the area of every cell and the total height.
pub fn place(cells: &[Cell], columns: usize, width: f32, gap_x: f32, gap_y: f32) -> (Vec<Rect>, f32) {
    place_flow(cells, columns, width, gap_x, gap_y, false)
}

/// The same. If it is `dense`, later cells also fill the holes before them.
pub fn place_flow(cells: &[Cell], columns: usize, width: f32, gap_x: f32, gap_y: f32, dense: bool) -> (Vec<Rect>, f32) {
    let columns = columns.max(1);
    let mut taken: Vec<Vec<bool>> = Vec::new();
    let mut spots = Vec::with_capacity(cells.len());
    let (mut row, mut column) = (0, 0);
    for cell in cells {
        let (span, rows) = (cell.columns.clamp(1, columns), cell.rows.max(1));
        if dense {
            (row, column) = (0, 0);
        }
        loop {
            if column + span > columns {
                row += 1;
                column = 0;
            }
            while taken.len() < row + rows {
                taken.push(vec![false; columns]);
            }
            if (row..row + rows).all(|r| taken[r][column..column + span].iter().all(|t| !t)) {
                break;
            }
            column += 1;
        }
        for line in &mut taken[row..row + rows] {
            line[column..column + span].fill(true);
        }
        spots.push((row, column, span, rows));
        column += span;
    }

    let mut heights = vec![0.0f32; taken.len()];
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by_key(|&i| spots[i].3);
    // Rows that have a height from cells with fewer rows only grow if a cell
    // has no other rows.
    let mut done = vec![false; taken.len()];
    for same in order.chunk_by(|&a, &b| spots[a].3 == spots[b].3) {
        let mut grown = heights.clone();
        for &i in same {
            let (row, _, _, rows) = spots[i];
            let have: f32 = heights[row..row + rows].iter().sum::<f32>() + gap_y * (rows - 1) as f32;
            let missing = (cells[i].height - have).max(0.0);
            let open = (row..row + rows).filter(|r| !done[*r]).count();
            for r in (row..row + rows).filter(|r| open == 0 || !done[*r]) {
                grown[r] = grown[r].max(heights[r] + missing / if open == 0 { rows } else { open } as f32);
            }
        }
        heights = grown;
        for &i in same {
            done[spots[i].0..spots[i].0 + spots[i].3].fill(true);
        }
    }

    let track = (width - gap_x * (columns - 1) as f32) / columns as f32;
    let rects = spots
        .iter()
        .map(|&(row, column, span, rows)| Rect {
            x: column as f32 * (track + gap_x),
            y: heights[..row].iter().sum::<f32>() + gap_y * row as f32,
            w: track * span as f32 + gap_x * (span - 1) as f32,
            h: heights[row..row + rows].iter().sum::<f32>() + gap_y * (rows - 1) as f32,
        })
        .collect();
    let total = heights.iter().sum::<f32>() + gap_y * heights.len().saturating_sub(1) as f32;
    (rects, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_cards_like_a_section() {
        let tile = Cell { columns: 6, rows: 1, height: 56.0 };
        let tall = Cell { columns: 6, rows: 2, height: 120.0 };
        let heading = Cell { columns: 12, rows: 1, height: 26.0 };
        let (r, height) = place(&[heading, tall, tile, tile, tile], 12, 500.0, 8.0, 8.0);
        assert_eq!(r[0], Rect { x: 0.0, y: 0.0, w: 500.0, h: 26.0 });
        assert_eq!(r[1], Rect { x: 0.0, y: 34.0, w: 246.0, h: 120.0 });
        assert_eq!(r[2], Rect { x: 254.0, y: 34.0, w: 246.0, h: 56.0 });
        // The next tile goes below the first one, beside the tall card.
        assert_eq!(r[3], Rect { x: 254.0, y: 98.0, w: 246.0, h: 56.0 });
        assert_eq!(r[4], Rect { x: 0.0, y: 162.0, w: 246.0, h: 56.0 });
        assert_eq!(height, 218.0);
    }

    #[test]
    fn rows_with_a_height_keep_it() {
        // Measured in the original: three rows beside one with its own height.
        let (r, _) = place(&[Cell { columns: 3, rows: 3, height: 184.0 }, Cell { columns: 6, rows: 1, height: 110.0 }], 12, 376.0, 8.0, 8.0);
        assert_eq!((r[0].h, r[1].h), (184.0, 110.0));
    }
}
