//! Where the tabs of a stackbar are: the same on every system.

/// Where each tab starts and how wide it is: the bar divided evenly, the
/// first tabs one pixel wider where it does not divide, so that the tabs
/// cover the bar.
pub fn tab_spans(bar_width: i32, tab_count: usize) -> Vec<(i32, i32)> {
    if tab_count == 0 || bar_width <= 0 {
        return Vec::new();
    }
    let count = tab_count as i32;
    let (base, remainder) = (bar_width / count, bar_width % count);
    let mut start = 0;
    (0..count)
        .map(|index| {
            let width = base + i32::from(index < remainder);
            start += width;
            (start - width, width)
        })
        .collect()
}

/// The tab at a horizontal position of the bar.
pub fn tab_at(bar_width: i32, tab_count: usize, x: i32) -> Option<usize> {
    tab_spans(bar_width, tab_count)
        .iter()
        .position(|(start, width)| x >= *start && x < start + width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tabs_cover_the_bar() {
        assert_eq!(tab_spans(300, 3), [(0, 100), (100, 100), (200, 100)]);
        assert_eq!(tab_spans(302, 3), [(0, 101), (101, 101), (202, 100)]);
        assert!(tab_spans(300, 0).is_empty());
        assert!(tab_spans(0, 3).is_empty());
        for count in 1..9 {
            for width in [1, 7, 300, 1919] {
                let spans = tab_spans(width, count);
                assert_eq!(spans.iter().map(|(_, wide)| wide).sum::<i32>(), width);
            }
        }
    }

    #[test]
    fn a_press_is_on_the_tab_under_it() {
        assert_eq!(tab_at(300, 3, 0), Some(0));
        assert_eq!(tab_at(300, 3, 150), Some(1));
        assert_eq!(tab_at(300, 3, 299), Some(2));
        assert_eq!(tab_at(300, 3, 300), None);
        assert_eq!(tab_at(300, 3, -1), None);
    }
}
