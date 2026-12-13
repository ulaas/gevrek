use super::Layout;
use crate::container::{Container, Padding, Rect};

/// Columns layout - arranges containers in vertical columns
pub struct ColumnsLayout;

impl ColumnsLayout {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ColumnsLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout for ColumnsLayout {
    fn calculate(&self, work_area: Rect, containers: &mut [Container], padding: Padding) {
        // Use equal ratios when none provided
        self.calculate_with_ratios(work_area, containers, padding, &[]);
    }

    fn calculate_with_ratios(
        &self,
        work_area: Rect,
        containers: &mut [Container],
        padding: Padding,
        ratios: &[f32],
    ) {
        if containers.is_empty() {
            return;
        }

        let work_area = work_area.with_padding(padding);
        let container_count = containers.len();

        let parts = super::divisions(work_area.width, container_count, ratios);
        for (container, (offset, length)) in containers.iter_mut().zip(parts) {
            container.set_rect(Rect::new(
                work_area.x + offset,
                work_area.y,
                length,
                work_area.height,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_columns_layout() {
        let layout = ColumnsLayout::new();
        let mut containers = vec![Container::new(0), Container::new(1), Container::new(2)];
        let work_area = Rect::new(0, 0, 900, 1000);

        layout.calculate(work_area, &mut containers, Padding::default());

        assert_eq!(containers[0].rect, Rect::new(0, 0, 300, 1000));
        assert_eq!(containers[1].rect, Rect::new(300, 0, 300, 1000));
        assert_eq!(containers[2].rect, Rect::new(600, 0, 300, 1000));
    }
}
