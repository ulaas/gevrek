use super::Layout;
use crate::container::{Container, Padding, Rect};

/// Grid layout - evenly divides space into a grid
pub struct GridLayout;

impl GridLayout {
    pub fn new() -> Self {
        Self
    }

    /// Calculate optimal grid dimensions for n containers
    fn calculate_grid_dimensions(count: usize) -> (usize, usize) {
        if count == 0 {
            return (0, 0);
        }

        let sqrt = (count as f64).sqrt();
        let cols = sqrt.ceil() as usize;
        let rows = (count as f64 / cols as f64).ceil() as usize;

        (cols, rows)
    }
}

impl Default for GridLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout for GridLayout {
    fn calculate(&self, work_area: Rect, containers: &mut [Container], padding: Padding) {
        if containers.is_empty() {
            return;
        }

        let work_area = work_area.with_padding(padding);

        let n = containers.len();
        let (cols, rows) = Self::calculate_grid_dimensions(n);
        // Keep reading order, with fewer columns on a portrait display.
        // Ultrawide displays can fit more columns without crowding a tile.
        let rows = if work_area.height > work_area.width {
            cols
        } else if work_area.width as i64 * 10 >= work_area.height as i64 * 23 {
            ((n as f64 * work_area.height.max(1) as f64 * 1.4 / work_area.width.max(1) as f64)
                .sqrt()
                .round() as usize)
                .clamp(1, rows)
        } else {
            rows
        };
        // Divide at shared boundaries. Extra tiles and rounding pixels
        // are spread across rows instead of accumulating in the last one.
        let boundary =
            |span: i32, i: usize, count: usize| (span as i64 * i as i64 / count as i64) as i32;
        let mut tiles = containers.iter_mut();
        for row in 0..rows {
            let count = n / rows + usize::from(row < n % rows);
            let top = boundary(work_area.height, row, rows);
            let bottom = boundary(work_area.height, row + 1, rows);
            for (col, container) in tiles.by_ref().take(count).enumerate() {
                let left = boundary(work_area.width, col, count);
                let right = boundary(work_area.width, col + 1, count);
                container.set_rect(Rect::new(
                    work_area.x + left,
                    work_area.y + top,
                    right - left,
                    bottom - top,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grid_dimensions() {
        assert_eq!(GridLayout::calculate_grid_dimensions(1), (1, 1));
        assert_eq!(GridLayout::calculate_grid_dimensions(2), (2, 1));
        assert_eq!(GridLayout::calculate_grid_dimensions(3), (2, 2));
        assert_eq!(GridLayout::calculate_grid_dimensions(4), (2, 2));
        assert_eq!(GridLayout::calculate_grid_dimensions(5), (3, 2));
        assert_eq!(GridLayout::calculate_grid_dimensions(9), (3, 3));
    }

    #[test]
    fn adaptive_grid_balances_rows_and_conserves_every_pixel() {
        for (w, h, n, expected) in [
            (901, 1601, 2, vec![1, 1]),
            (3440, 1440, 3, vec![3]),
            (1901, 1081, 7, vec![3, 2, 2]),
            (901, 1601, 5, vec![2, 2, 1]),
        ] {
            let mut tiles: Vec<_> = (0..n).map(Container::new).collect();
            GridLayout.calculate(Rect::new(-200, 17, w, h), &mut tiles, Padding::default());
            let mut rows = Vec::new();
            let mut y = 17;
            for row in tiles.chunk_by(|a, b| a.rect.y == b.rect.y) {
                rows.push(row.len());
                let mut x = -200;
                for tile in row {
                    assert_eq!((tile.rect.x, tile.rect.y), (x, y));
                    x += tile.rect.width;
                }
                assert_eq!(x, w - 200);
                y += row[0].rect.height;
            }
            assert_eq!(rows, expected);
            assert_eq!(y, h + 17);
        }
    }

    #[test]
    fn test_grid_layout() {
        let layout = GridLayout::new();
        let mut containers = vec![
            Container::new(0),
            Container::new(1),
            Container::new(2),
            Container::new(3),
        ];
        let work_area = Rect::new(0, 0, 1000, 1000);

        layout.calculate(work_area, &mut containers, Padding::default());

        // 4 containers should be 2x2 grid
        assert_eq!(containers[0].rect, Rect::new(0, 0, 500, 500));
        assert_eq!(containers[1].rect, Rect::new(500, 0, 500, 500));
        assert_eq!(containers[2].rect, Rect::new(0, 500, 500, 500));
        assert_eq!(containers[3].rect, Rect::new(500, 500, 500, 500));
    }
}
